use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use directories::ProjectDirs;
use rusqlite::{
    Connection, Error, ErrorCode, OpenFlags, OptionalExtension, TransactionBehavior, params,
};

use crate::{
    AccountState, ActiveProfileRecord, ApprovedRoot, CACHE_SCHEMA_VERSION, CacheSnapshot,
    CatalogEntry, ContextAlertLevel, ContextAlertWatermark, Database, LedgerEntry,
    NavigationAnchor, Preferences, Profile, ProfileMetadata, QuotaAlertWatermark, QuotaSnapshotRow,
    RETAINED_SCHEMA_VERSION, RecoveryState, RelayConsent, RelayProfileRecord, RetainedState,
    ShellRetainedState, SignalSettingsRecord, SourcePosition, UsageAggregateRow, UsagePreferences,
    UsageRetainedState, Write, WriteOutcome,
};

const BUSY_TIMEOUT: Duration = Duration::from_millis(250);
const MAX_ID_BYTES: usize = 256;
const MAX_PATH_BYTES: usize = 32 * 1024;
const MAX_SOURCE_ROWS: usize = 4096;
const MAX_JSON_BYTES: usize = 16 * 1024;
const CACHE_FILENAME: &str = "derived.sqlite3";

const RETAINED_MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("schema/retained-v1.sql")),
    (2, include_str!("schema/retained-v2.sql")),
    (3, include_str!("schema/retained-v3.sql")),
    (4, include_str!("schema/retained-v4.sql")),
];
const CACHE_MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("schema/cache-v1.sql")),
    (2, include_str!("schema/cache-v2.sql")),
];

const PREFERENCES: &str = "SELECT private_display FROM settings WHERE singleton = 1";
const ROOTS: &str = "SELECT id, path FROM approved_roots ORDER BY id";
const PROFILES: &str = "SELECT id, provider_id, root_id FROM profiles ORDER BY id";
const ANCHORS: &str =
    "SELECT view_id, session_id, row_key FROM navigation_anchors ORDER BY view_id";
const USAGE_PREFERENCES: &str = "SELECT quota_notifications_enabled, quota_warning_percent, quota_critical_percent FROM usage_settings WHERE singleton = 1";
const RELAY_PROFILES: &str = "SELECT profile_id, consent, prior_status_line_json, managed_command, updated_at FROM claude_relay_profiles ORDER BY profile_id";
const QUOTA_WATERMARKS: &str = "SELECT alert_scope_key, resets_at, highest_threshold FROM quota_alert_watermarks ORDER BY alert_scope_key";
const PROFILE_METADATA: &str = "SELECT profile_id, label, is_default_home, last_checked_at, account_state, unknown_reason FROM profile_metadata ORDER BY profile_id";
const ACTIVE_PROFILES: &str =
    "SELECT provider_id, profile_id FROM active_profiles ORDER BY provider_id";
const SIGNAL_SETTINGS: &str = "SELECT loop_threshold, ignore_globs_json, check_patterns_json, project_check_patterns_json, context_high_percent, context_critical_percent, context_alerts_enabled FROM signal_settings WHERE singleton = 1";
const CONTEXT_WATERMARKS: &str = "SELECT alert_scope_key, compaction_epoch, highest_level FROM context_alert_watermarks ORDER BY alert_scope_key";
const POSITION: &str = "SELECT generation, cursor FROM source_positions WHERE source_id = ?1";
const CATALOG: &str = "SELECT session_id FROM catalog WHERE source_id = ?1 ORDER BY session_id";
const LEDGER: &str =
    "SELECT session_id, event_count FROM ledger WHERE source_id = ?1 ORDER BY session_id";
const USAGE_AGGREGATES: &str = "SELECT day_key, provider_id, profile_id, project_key, session_id, lane_id, model, effort, fresh_input, cache_read, cache_write, output, reasoning, total, partial FROM usage_daily_aggregates ORDER BY day_key, provider_id, profile_id";
const QUOTA_SNAPSHOTS: &str = "SELECT scope_key, provider_id, profile_id, account_generation, bucket, window_minutes, used_percent, resets_at, observed_at, provenance FROM usage_quota_snapshots ORDER BY scope_key";

#[derive(Clone, Debug)]
pub struct StoragePaths {
    config: PathBuf,
    retained: PathBuf,
    cache: PathBuf,
}

impl StoragePaths {
    pub fn local() -> Result<Self, RecoveryState> {
        let dirs = ProjectDirs::from_path(PathBuf::from("agent-lens"))
            .ok_or(RecoveryState::Inaccessible(Database::Retained))?;
        Ok(Self::new(
            dirs.config_local_dir().to_owned(),
            dirs.data_local_dir().to_owned(),
            dirs.cache_dir().to_owned(),
        ))
    }

    /// Accept explicit app-owned directories for isolated runs.
    pub fn new(config_dir: PathBuf, data_dir: PathBuf, cache_dir: PathBuf) -> Self {
        Self {
            config: config_dir,
            retained: data_dir.join("retained.sqlite3"),
            cache: cache_dir.join(CACHE_FILENAME),
        }
    }

    pub fn config_dir(&self) -> &Path {
        &self.config
    }

    pub fn data_dir(&self) -> &Path {
        self.retained.parent().expect("retained directory")
    }

    pub fn cache_dir(&self) -> &Path {
        self.cache.parent().expect("cache directory")
    }

    pub fn retained_db(&self) -> &Path {
        &self.retained
    }

    pub fn cache_db(&self) -> &Path {
        &self.cache
    }
}

struct Cache {
    connection: Connection,
    // Hold the shared lock until SQLite closes the connection. Recovery needs an exclusive lock.
    _lock: File,
}

pub struct Store {
    paths: StoragePaths,
    retained: Connection,
    cache: Result<Cache, RecoveryState>,
}

impl Store {
    pub fn open(paths: StoragePaths) -> Result<Self, RecoveryState> {
        let retained = open_database(paths.retained_db(), Database::Retained)?;
        let cache = open_cache(&paths);
        Ok(Self {
            paths,
            retained,
            cache,
        })
    }

    pub fn cache_status(&self) -> Result<(), RecoveryState> {
        self.cache.as_ref().map(|_| ()).map_err(|state| *state)
    }

    pub fn retained(&self) -> Result<RetainedState, RecoveryState> {
        read_retained(&self.retained).map_err(|error| recovery(Database::Retained, error))
    }

    pub fn usage_retained(&self) -> Result<UsageRetainedState, RecoveryState> {
        read_usage_retained(&self.retained).map_err(|error| recovery(Database::Retained, error))
    }

    pub fn shell_retained(&self) -> Result<ShellRetainedState, RecoveryState> {
        read_shell_retained(&self.retained).map_err(|error| recovery(Database::Retained, error))
    }

    pub fn source(&mut self, source_id: &str) -> Result<Option<CacheSnapshot>, RecoveryState> {
        self.reopen_unavailable_cache();
        let cache = self.cache.as_ref().map_err(|state| *state)?;
        let result = read_source(&cache.connection, source_id)
            .map_err(|error| recovery(Database::Cache, error));
        self.remember_cache_damage(result)
    }

    pub fn usage_aggregates(&mut self) -> Result<Vec<UsageAggregateRow>, RecoveryState> {
        self.reopen_unavailable_cache();
        let cache = self.cache.as_ref().map_err(|state| *state)?;
        let result = read_usage_aggregates(&cache.connection)
            .map_err(|error| recovery(Database::Cache, error));
        self.remember_cache_damage(result)
    }

    pub fn quota_snapshots(&mut self) -> Result<Vec<QuotaSnapshotRow>, RecoveryState> {
        self.reopen_unavailable_cache();
        let cache = self.cache.as_ref().map_err(|state| *state)?;
        let result = read_quota_snapshots(&cache.connection)
            .map_err(|error| recovery(Database::Cache, error));
        self.remember_cache_damage(result)
    }

    pub fn apply(&mut self, write: Write) -> Result<WriteOutcome, RecoveryState> {
        match write {
            Write::Preferences(preferences) => retained_write(self.retained.execute(
                "UPDATE settings SET private_display = ?1 WHERE singleton = 1",
                [preferences.private_display],
            )),
            Write::ApproveRoot(root) if valid_id(&root.id) && valid_path(&root.path) => {
                retained_write(self.retained.execute(
                    "INSERT INTO approved_roots VALUES (?1, ?2)
                     ON CONFLICT(id) DO UPDATE SET path = excluded.path",
                    params![root.id, root.path],
                ))
            }
            Write::SaveProfile(profile)
                if valid_id(&profile.id) && valid_id(&profile.provider_id) && valid_id(&profile.root_id) =>
            {
                retained_write(self.retained.execute(
                    "INSERT INTO profiles VALUES (?1, ?2, ?3)
                     ON CONFLICT(id) DO UPDATE SET provider_id = excluded.provider_id, root_id = excluded.root_id",
                    params![profile.id, profile.provider_id, profile.root_id],
                ))
            }
            Write::SaveAnchor(anchor)
                if valid_id(&anchor.view_id) && valid_id(&anchor.session_id) && valid_id(&anchor.row_key) =>
            {
                retained_write(self.retained.execute(
                    "INSERT INTO navigation_anchors VALUES (?1, ?2, ?3)
                     ON CONFLICT(view_id) DO UPDATE SET session_id = excluded.session_id, row_key = excluded.row_key",
                    params![anchor.view_id, anchor.session_id, anchor.row_key],
                ))
            }
            Write::ReplaceSource { source_id, expected, snapshot }
                if valid_source(&source_id, expected.as_ref(), &snapshot) =>
            {
                self.replace_source(&source_id, expected.as_ref(), &snapshot, &[])
            }
            Write::SaveUsagePreferences(prefs)
                if (1..=99).contains(&prefs.quota_warning_percent)
                    && (2..=100).contains(&prefs.quota_critical_percent)
                    && prefs.quota_warning_percent < prefs.quota_critical_percent =>
            {
                retained_write(self.retained.execute(
                    "UPDATE usage_settings SET quota_notifications_enabled = ?1, quota_warning_percent = ?2, quota_critical_percent = ?3 WHERE singleton = 1",
                    params![
                        prefs.quota_notifications_enabled,
                        i64::from(prefs.quota_warning_percent),
                        i64::from(prefs.quota_critical_percent),
                    ],
                ))
            }
            Write::SaveRelayProfile(relay)
                if valid_id(&relay.profile_id)
                    && relay.updated_at >= 0
                    && relay.prior_status_line_json.as_deref().is_none_or(valid_json_field)
                    && relay.managed_command.as_deref().is_none_or(valid_json_field) =>
            {
                let consent = match relay.consent {
                    RelayConsent::Unset => "unset",
                    RelayConsent::Declined => "declined",
                    RelayConsent::Enabled => "enabled",
                };
                retained_write(self.retained.execute(
                    "INSERT INTO claude_relay_profiles VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(profile_id) DO UPDATE SET
                        consent = excluded.consent,
                        prior_status_line_json = excluded.prior_status_line_json,
                        managed_command = excluded.managed_command,
                        updated_at = excluded.updated_at",
                    params![
                        relay.profile_id,
                        consent,
                        relay.prior_status_line_json,
                        relay.managed_command,
                        relay.updated_at,
                    ],
                ))
            }
            Write::SaveQuotaWatermark(watermark) if valid_id(&watermark.alert_scope_key) => {
                retained_write(self.retained.execute(
                    "INSERT INTO quota_alert_watermarks VALUES (?1, ?2, ?3)
                     ON CONFLICT(alert_scope_key) DO UPDATE SET
                        resets_at = excluded.resets_at,
                        highest_threshold = excluded.highest_threshold",
                    params![
                        watermark.alert_scope_key,
                        watermark.resets_at,
                        i64::from(watermark.highest_threshold),
                    ],
                ))
            }
            Write::ReplaceUsageSource {
                source_id,
                expected,
                snapshot,
                aggregates,
            } if valid_source(&source_id, expected.as_ref(), &snapshot)
                && valid_aggregates(&aggregates) =>
            {
                self.replace_source(&source_id, expected.as_ref(), &snapshot, &aggregates)
            }
            Write::SaveQuotaSnapshot(row)
                if valid_id(&row.scope_key)
                    && valid_id(&row.provider_id)
                    && valid_id(&row.profile_id)
                    && valid_id(&row.account_generation)
                    && valid_id(&row.bucket)
                    && valid_id(&row.provenance)
                    && row.window_minutes > 0
                    && row.used_percent.is_finite()
                    && (0.0..=100.0).contains(&row.used_percent) =>
            {
                self.save_quota_snapshot(&row)
            }
            Write::RegisterProfile {
                root,
                profile,
                metadata,
                active,
            } if valid_id(&root.id)
                && valid_path(&root.path)
                && valid_id(&profile.id)
                && matches!(profile.provider_id.as_str(), "claude" | "codex")
                && root.id == profile.root_id
                && profile.id == metadata.profile_id
                && valid_profile_metadata(&metadata)
                && active.as_ref().is_none_or(|active| {
                    profile.id == active.profile_id && profile.provider_id == active.provider_id
                }) =>
            {
                write_result(
                    Database::Retained,
                    register_profile(&mut self.retained, &root, &profile, &metadata, active.as_ref()),
                )
            }
            Write::RemoveProfile {
                profile_id,
                next_active,
            } if valid_id(&profile_id)
                && next_active.as_ref().is_none_or(|active| {
                    valid_id(&active.provider_id)
                        && valid_id(&active.profile_id)
                        && active.profile_id != profile_id
                }) =>
            {
                write_result(
                    Database::Retained,
                    remove_profile(&mut self.retained, &profile_id, next_active.as_ref()),
                )
            }
            Write::SaveProfileMetadata(meta) if valid_profile_metadata(&meta) => {
                retained_write(save_profile_metadata(&self.retained, &meta))
            }
            Write::SetActiveProfile(active)
                if valid_id(&active.provider_id) && valid_id(&active.profile_id) =>
            {
                write_result(
                    Database::Retained,
                    set_active_profile(&self.retained, &active).map(|changed| {
                        if changed == 1 {
                            WriteOutcome::Committed
                        } else {
                            WriteOutcome::InvalidMetadata
                        }
                    }),
                )
            }
            Write::SaveSignalSettings(settings)
                if settings.loop_threshold >= 2
                    && valid_json_field(&settings.ignore_globs_json)
                    && settings.check_patterns_json.as_deref().is_none_or(valid_json_field)
                    && valid_json_field(&settings.project_check_patterns_json)
                    && (1..=99).contains(&settings.context_high_percent)
                    && (2..=100).contains(&settings.context_critical_percent)
                    && settings.context_high_percent < settings.context_critical_percent =>
            {
                retained_write(self.retained.execute(
                    "UPDATE signal_settings SET
                        loop_threshold = ?1,
                        ignore_globs_json = ?2,
                        check_patterns_json = ?3,
                        project_check_patterns_json = ?4,
                        context_high_percent = ?5,
                        context_critical_percent = ?6,
                        context_alerts_enabled = ?7
                     WHERE singleton = 1",
                    params![
                        i64::from(settings.loop_threshold),
                        settings.ignore_globs_json,
                        settings.check_patterns_json,
                        settings.project_check_patterns_json,
                        i64::from(settings.context_high_percent),
                        i64::from(settings.context_critical_percent),
                        settings.context_alerts_enabled,
                    ],
                ))
            }
            Write::SaveContextAlertWatermark(watermark)
                if valid_id(&watermark.alert_scope_key) =>
            {
                let level = match watermark.highest_level {
                    ContextAlertLevel::High => "high",
                    ContextAlertLevel::Critical => "critical",
                };
                write_result(Database::Retained, self.retained.execute(
                    "INSERT INTO context_alert_watermarks VALUES (?1, ?2, ?3)
                     ON CONFLICT(alert_scope_key) DO UPDATE SET
                        compaction_epoch = excluded.compaction_epoch,
                        highest_level = excluded.highest_level
                     WHERE excluded.compaction_epoch > context_alert_watermarks.compaction_epoch
                        OR (excluded.compaction_epoch = context_alert_watermarks.compaction_epoch
                            AND context_alert_watermarks.highest_level = 'high'
                            AND excluded.highest_level = 'critical')",
                    params![
                        watermark.alert_scope_key,
                        i64::try_from(watermark.compaction_epoch).unwrap_or(i64::MAX),
                        level,
                    ],
                ).map(|changed| if changed == 1 {
                    WriteOutcome::Committed
                } else {
                    WriteOutcome::StaleSource
                }))
            }
            Write::ResetDamagedCache => self.reset_cache(),
            _ => Ok(WriteOutcome::InvalidMetadata),
        }
    }

    fn replace_source(
        &mut self,
        source_id: &str,
        expected: Option<&SourcePosition>,
        snapshot: &CacheSnapshot,
        aggregates: &[UsageAggregateRow],
    ) -> Result<WriteOutcome, RecoveryState> {
        self.reopen_unavailable_cache();
        let cache = self.cache.as_mut().map_err(|state| *state)?;
        let result = write_source(
            &mut cache.connection,
            source_id,
            expected,
            snapshot,
            aggregates,
        );
        self.remember_cache_damage(write_result(Database::Cache, result))
    }

    fn save_quota_snapshot(
        &mut self,
        row: &QuotaSnapshotRow,
    ) -> Result<WriteOutcome, RecoveryState> {
        self.reopen_unavailable_cache();
        let cache = self.cache.as_mut().map_err(|state| *state)?;
        let result = cache.connection.execute(
            "INSERT INTO usage_quota_snapshots VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(scope_key) DO UPDATE SET
                provider_id = excluded.provider_id,
                profile_id = excluded.profile_id,
                account_generation = excluded.account_generation,
                bucket = excluded.bucket,
                window_minutes = excluded.window_minutes,
                used_percent = excluded.used_percent,
                resets_at = excluded.resets_at,
                observed_at = excluded.observed_at,
                provenance = excluded.provenance",
            params![
                row.scope_key,
                row.provider_id,
                row.profile_id,
                row.account_generation,
                row.bucket,
                row.window_minutes,
                row.used_percent,
                row.resets_at,
                row.observed_at,
                row.provenance,
            ],
        );
        self.remember_cache_damage(write_result(
            Database::Cache,
            result.map(|_| WriteOutcome::Committed),
        ))
    }

    fn reopen_unavailable_cache(&mut self) {
        if matches!(
            self.cache,
            Err(RecoveryState::Busy(_) | RecoveryState::Inaccessible(_))
        ) {
            self.cache = open_cache(&self.paths);
        }
    }

    fn remember_cache_damage<T>(
        &mut self,
        result: Result<T, RecoveryState>,
    ) -> Result<T, RecoveryState> {
        if matches!(result, Err(RecoveryState::CacheNeedsRebuild)) {
            self.cache = Err(RecoveryState::CacheNeedsRebuild);
        }
        result
    }

    fn reset_cache(&mut self) -> Result<WriteOutcome, RecoveryState> {
        // Close our connection before taking the exclusive recovery lock.
        self.cache = Err(RecoveryState::CacheNeedsRebuild);
        let result = reset_damaged_cache(&self.paths);
        self.cache = result.and_then(|()| open_cache(&self.paths));
        self.cache_status()?;
        Ok(WriteOutcome::Committed)
    }
}

fn open_cache(paths: &StoragePaths) -> Result<Cache, RecoveryState> {
    let lock = cache_lock(paths, false)?;
    let connection = open_database(paths.cache_db(), Database::Cache)?;
    Ok(Cache {
        connection,
        _lock: lock,
    })
}

fn cache_lock(paths: &StoragePaths, exclusive: bool) -> Result<File, RecoveryState> {
    use Database::Cache;
    fs::create_dir_all(paths.cache_dir()).map_err(|_| RecoveryState::Inaccessible(Cache))?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(paths.cache_dir().join("derived.lock"))
        .map_err(|_| RecoveryState::Inaccessible(Cache))?;
    let result = if exclusive {
        lock.try_lock()
    } else {
        lock.try_lock_shared()
    };
    result.map_err(|error| match error {
        TryLockError::WouldBlock => RecoveryState::Busy(Cache),
        TryLockError::Error(_) => RecoveryState::Inaccessible(Cache),
    })?;
    Ok(lock)
}

fn reset_damaged_cache(paths: &StoragePaths) -> Result<(), RecoveryState> {
    let _lock = cache_lock(paths, true)?;
    match open_database(paths.cache_db(), Database::Cache) {
        Ok(_) => return Ok(()),
        Err(RecoveryState::CacheNeedsRebuild) => {}
        Err(state) => return Err(state),
    }

    // Remove SQLite's sidecars before the damaged file so an interrupted reset can be retried.
    for name in [
        "derived.sqlite3-journal",
        "derived.sqlite3-wal",
        "derived.sqlite3-shm",
        CACHE_FILENAME,
    ] {
        match fs::remove_file(paths.cache_dir().join(name)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(RecoveryState::Inaccessible(Database::Cache)),
        }
    }
    Ok(())
}

fn open_database(path: &Path, database: Database) -> Result<Connection, RecoveryState> {
    fs::create_dir_all(path.parent().expect("database directory"))
        .map_err(|_| RecoveryState::Inaccessible(database))?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX
        | OpenFlags::SQLITE_OPEN_NOFOLLOW;
    let mut connection =
        Connection::open_with_flags(path, flags).map_err(|error| recovery(database, error))?;
    connection
        .busy_timeout(BUSY_TIMEOUT)
        .map_err(|error| recovery(database, error))?;
    connection
        .execute_batch("PRAGMA foreign_keys = ON; PRAGMA trusted_schema = OFF;")
        .map_err(|error| recovery(database, error))?;
    migrate(&mut connection, database)?;
    Ok(connection)
}

fn migrate(connection: &mut Connection, database: Database) -> Result<(), RecoveryState> {
    let (supported, migrations, reads) = match database {
        Database::Retained => (
            RETAINED_SCHEMA_VERSION,
            RETAINED_MIGRATIONS,
            &[
                PREFERENCES,
                ROOTS,
                PROFILES,
                ANCHORS,
                USAGE_PREFERENCES,
                RELAY_PROFILES,
                QUOTA_WATERMARKS,
                PROFILE_METADATA,
                ACTIVE_PROFILES,
                SIGNAL_SETTINGS,
                CONTEXT_WATERMARKS,
            ][..],
        ),
        Database::Cache => (
            CACHE_SCHEMA_VERSION,
            CACHE_MIGRATIONS,
            &[POSITION, CATALOG, LEDGER, USAGE_AGGREGATES, QUOTA_SNAPSHOTS][..],
        ),
    };
    let classify = |error| recovery(database, error);
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(classify)?;
    let found = transaction
        .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
        .map_err(classify)?;
    let unversioned_with_schema = found == 0
        && transaction
            .query_row("SELECT EXISTS (SELECT 1 FROM sqlite_schema)", [], |row| {
                row.get::<_, bool>(0)
            })
            .map_err(classify)?;
    if !(0..=supported).contains(&found) || unversioned_with_schema {
        return Err(RecoveryState::IncompatibleSchema {
            database,
            found,
            supported,
        });
    }

    for &(version, sql) in migrations.iter().filter(|(version, _)| *version > found) {
        transaction.execute_batch(sql).map_err(classify)?;
        transaction
            .pragma_update(None, "user_version", version)
            .map_err(classify)?;
    }
    let integrity = transaction
        .query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0))
        .map_err(classify)?;
    if integrity != "ok" {
        return Err(damaged(database));
    }
    for sql in reads {
        transaction.prepare(sql).map_err(|error| {
            if matches!(&error, Error::SqlInputError { error, .. } if error.code == ErrorCode::Unknown)
                || error.sqlite_error_code() == Some(ErrorCode::Unknown)
            {
                damaged(database)
            } else {
                classify(error)
            }
        })?;
    }
    if database == Database::Retained {
        transaction
            .query_row(PREFERENCES, [], |row| row.get::<_, bool>(0))
            .map_err(classify)?;
    }

    transaction.commit().map_err(classify)
}

fn damaged(database: Database) -> RecoveryState {
    match database {
        Database::Cache => RecoveryState::CacheNeedsRebuild,
        Database::Retained => RecoveryState::Inaccessible(Database::Retained),
    }
}

fn recovery(database: Database, error: Error) -> RecoveryState {
    match error.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => RecoveryState::Busy(database),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => damaged(database),
        _ => RecoveryState::Inaccessible(database),
    }
}

fn retained_write(result: rusqlite::Result<usize>) -> Result<WriteOutcome, RecoveryState> {
    match result {
        Ok(0) => Err(RecoveryState::Inaccessible(Database::Retained)),
        result => write_result(Database::Retained, result.map(|_| WriteOutcome::Committed)),
    }
}

fn write_result(
    database: Database,
    result: rusqlite::Result<WriteOutcome>,
) -> Result<WriteOutcome, RecoveryState> {
    match result {
        Err(error) if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
            Ok(WriteOutcome::InvalidMetadata)
        }
        Err(error) => Err(recovery(database, error)),
        Ok(outcome) => Ok(outcome),
    }
}

fn register_profile(
    connection: &mut Connection,
    root: &ApprovedRoot,
    profile: &Profile,
    metadata: &ProfileMetadata,
    active: Option<&ActiveProfileRecord>,
) -> rusqlite::Result<WriteOutcome> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let candidate = approved_home_key(&root.path);
    {
        let mut roots = tx.prepare("SELECT path FROM approved_roots")?;
        let paths = roots.query_map([], |row| row.get::<_, String>(0))?;
        for path in paths {
            let path = approved_home_key(&path?);
            if candidate.starts_with(&path) || path.starts_with(&candidate) {
                return Ok(WriteOutcome::InvalidMetadata);
            }
        }
    }
    tx.execute(
        "INSERT INTO approved_roots VALUES (?1, ?2)",
        params![root.id, root.path],
    )?;
    tx.execute(
        "INSERT INTO profiles VALUES (?1, ?2, ?3)",
        params![profile.id, profile.provider_id, profile.root_id],
    )?;
    save_profile_metadata(&tx, metadata)?;
    if let Some(active) = active {
        let changed = tx.execute(
            "INSERT INTO active_profiles VALUES (?1, ?2) ON CONFLICT(provider_id) DO NOTHING",
            params![active.provider_id, active.profile_id],
        )?;
        if changed != 1 {
            return Ok(WriteOutcome::InvalidMetadata);
        }
    }
    tx.commit()?;
    Ok(WriteOutcome::Committed)
}

fn remove_profile(
    connection: &mut Connection,
    profile_id: &str,
    next_active: Option<&ActiveProfileRecord>,
) -> rusqlite::Result<WriteOutcome> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let Some((root_id, provider)) = tx
        .query_row(
            "SELECT root_id, provider_id FROM profiles WHERE id = ?1",
            [profile_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?
    else {
        return Ok(WriteOutcome::InvalidMetadata);
    };
    let has_relay: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM claude_relay_profiles
         WHERE profile_id = ?1 AND consent = 'enabled')",
        [profile_id],
        |row| row.get(0),
    )?;
    if has_relay {
        return Ok(WriteOutcome::ProfileRelayEnabled);
    }
    tx.execute("DELETE FROM profiles WHERE id = ?1", [profile_id])?;
    let remaining: i64 = tx.query_row(
        "SELECT COUNT(*) FROM profiles WHERE root_id = ?1",
        [&root_id],
        |row| row.get(0),
    )?;
    if remaining == 0 {
        tx.execute("DELETE FROM approved_roots WHERE id = ?1", [&root_id])?;
    }
    if let Some(active) = next_active {
        let canonical_provider = if provider == "claude-code" {
            "claude"
        } else {
            &provider
        };
        if active.provider_id != canonical_provider {
            return Ok(WriteOutcome::InvalidMetadata);
        }
        let already_selected: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM active_profiles
             WHERE provider_id = ?1 OR (?1 = 'claude' AND provider_id = 'claude-code'))",
            [canonical_provider],
            |row| row.get(0),
        )?;
        if !already_selected && set_active_profile(&tx, active)? != 1 {
            return Ok(WriteOutcome::InvalidMetadata);
        }
    }
    tx.commit()?;
    Ok(WriteOutcome::Committed)
}

fn approved_home_key(path: &str) -> PathBuf {
    #[cfg(windows)]
    let path = path
        .strip_prefix(r"\\?\")
        .unwrap_or(path)
        .replace('/', "\\")
        .to_lowercase();
    PathBuf::from(path)
}

fn save_profile_metadata(
    connection: &Connection,
    metadata: &ProfileMetadata,
) -> rusqlite::Result<usize> {
    let state = match metadata.account_state {
        AccountState::SignedIn => "signed_in",
        AccountState::SignedOut => "signed_out",
        AccountState::ExternalConfiguration => "external_configuration",
        AccountState::Unknown => "unknown",
    };
    connection.execute(
        "INSERT INTO profile_metadata VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(profile_id) DO UPDATE SET
            label = excluded.label,
            is_default_home = excluded.is_default_home,
            last_checked_at = excluded.last_checked_at,
            account_state = excluded.account_state,
            unknown_reason = excluded.unknown_reason",
        params![
            metadata.profile_id,
            metadata.label,
            metadata.is_default_home,
            metadata.last_checked_at,
            state,
            metadata.unknown_reason,
        ],
    )
}

fn set_active_profile(
    connection: &Connection,
    active: &ActiveProfileRecord,
) -> rusqlite::Result<usize> {
    connection.execute(
        "INSERT INTO active_profiles
         SELECT ?1, id FROM profiles
         WHERE id = ?2 AND (provider_id = ?1 OR (?1 = 'claude' AND provider_id = 'claude-code'))
         ON CONFLICT(provider_id) DO UPDATE SET profile_id = excluded.profile_id",
        params![active.provider_id, active.profile_id],
    )
}

fn read_retained(connection: &Connection) -> rusqlite::Result<RetainedState> {
    let transaction = connection.unchecked_transaction()?;
    let private_display = transaction.query_row(PREFERENCES, [], |row| row.get(0))?;
    let roots = transaction
        .prepare(ROOTS)?
        .query_map([], |row| {
            Ok(ApprovedRoot {
                id: row.get(0)?,
                path: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let profiles = transaction
        .prepare(PROFILES)?
        .query_map([], |row| {
            Ok(Profile {
                id: row.get(0)?,
                provider_id: row.get(1)?,
                root_id: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let anchors = transaction
        .prepare(ANCHORS)?
        .query_map([], |row| {
            Ok(NavigationAnchor {
                view_id: row.get(0)?,
                session_id: row.get(1)?,
                row_key: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    transaction.commit()?;
    Ok(RetainedState {
        preferences: Preferences { private_display },
        roots,
        profiles,
        anchors,
    })
}

fn read_usage_retained(connection: &Connection) -> rusqlite::Result<UsageRetainedState> {
    let transaction = connection.unchecked_transaction()?;
    let preferences = transaction.query_row(USAGE_PREFERENCES, [], |row| {
        Ok(UsagePreferences {
            quota_notifications_enabled: row.get(0)?,
            quota_warning_percent: u8::try_from(row.get::<_, i64>(1)?).unwrap_or(80),
            quota_critical_percent: u8::try_from(row.get::<_, i64>(2)?).unwrap_or(95),
        })
    })?;
    let relay_profiles = transaction
        .prepare(RELAY_PROFILES)?
        .query_map([], |row| {
            let consent = match row.get::<_, String>(1)?.as_str() {
                "declined" => RelayConsent::Declined,
                "enabled" => RelayConsent::Enabled,
                _ => RelayConsent::Unset,
            };
            Ok(RelayProfileRecord {
                profile_id: row.get(0)?,
                consent,
                prior_status_line_json: row.get(2)?,
                managed_command: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let alert_watermarks = transaction
        .prepare(QUOTA_WATERMARKS)?
        .query_map([], |row| {
            Ok(QuotaAlertWatermark {
                alert_scope_key: row.get(0)?,
                resets_at: row.get(1)?,
                highest_threshold: u8::try_from(row.get::<_, i64>(2)?).unwrap_or(0),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    transaction.commit()?;
    Ok(UsageRetainedState {
        preferences,
        relay_profiles,
        alert_watermarks,
    })
}

fn read_shell_retained(connection: &Connection) -> rusqlite::Result<ShellRetainedState> {
    let transaction = connection.unchecked_transaction()?;
    let profile_metadata = transaction
        .prepare(PROFILE_METADATA)?
        .query_map([], |row| {
            let state = match row.get::<_, String>(4)?.as_str() {
                "signed_in" => AccountState::SignedIn,
                "signed_out" => AccountState::SignedOut,
                "external_configuration" => AccountState::ExternalConfiguration,
                _ => AccountState::Unknown,
            };
            Ok(ProfileMetadata {
                profile_id: row.get(0)?,
                label: row.get(1)?,
                is_default_home: row.get(2)?,
                last_checked_at: row.get(3)?,
                account_state: state,
                unknown_reason: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let active_profiles = transaction
        .prepare(ACTIVE_PROFILES)?
        .query_map([], |row| {
            Ok(ActiveProfileRecord {
                provider_id: row.get(0)?,
                profile_id: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let signal_settings = transaction.query_row(SIGNAL_SETTINGS, [], |row| {
        Ok(SignalSettingsRecord {
            loop_threshold: u32::try_from(row.get::<_, i64>(0)?).unwrap_or(3),
            ignore_globs_json: row.get(1)?,
            check_patterns_json: row.get(2)?,
            project_check_patterns_json: row.get(3)?,
            context_high_percent: u8::try_from(row.get::<_, i64>(4)?).unwrap_or(70),
            context_critical_percent: u8::try_from(row.get::<_, i64>(5)?).unwrap_or(90),
            context_alerts_enabled: row.get(6)?,
        })
    })?;
    let context_alert_watermarks = transaction
        .prepare(CONTEXT_WATERMARKS)?
        .query_map([], |row| {
            let highest_level = match row.get::<_, String>(2)?.as_str() {
                "critical" => ContextAlertLevel::Critical,
                _ => ContextAlertLevel::High,
            };
            Ok(ContextAlertWatermark {
                alert_scope_key: row.get(0)?,
                compaction_epoch: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                highest_level,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    transaction.commit()?;
    Ok(ShellRetainedState {
        profile_metadata,
        active_profiles,
        signal_settings,
        context_alert_watermarks,
    })
}

fn read_usage_aggregates(connection: &Connection) -> rusqlite::Result<Vec<UsageAggregateRow>> {
    connection
        .prepare(USAGE_AGGREGATES)?
        .query_map([], |row| {
            Ok(UsageAggregateRow {
                day_key: row.get(0)?,
                provider_id: row.get(1)?,
                profile_id: row.get(2)?,
                project_key: row.get(3)?,
                session_id: row.get(4)?,
                lane_id: row.get(5)?,
                model: row.get(6)?,
                effort: row.get(7)?,
                fresh_input: row.get(8)?,
                cache_read: row.get(9)?,
                cache_write: row.get(10)?,
                output: row.get(11)?,
                reasoning: row.get(12)?,
                total: row.get(13)?,
                partial: row.get(14)?,
            })
        })?
        .collect()
}

fn read_quota_snapshots(connection: &Connection) -> rusqlite::Result<Vec<QuotaSnapshotRow>> {
    connection
        .prepare(QUOTA_SNAPSHOTS)?
        .query_map([], |row| {
            Ok(QuotaSnapshotRow {
                scope_key: row.get(0)?,
                provider_id: row.get(1)?,
                profile_id: row.get(2)?,
                account_generation: row.get(3)?,
                bucket: row.get(4)?,
                window_minutes: row.get(5)?,
                used_percent: row.get(6)?,
                resets_at: row.get(7)?,
                observed_at: row.get(8)?,
                provenance: row.get(9)?,
            })
        })?
        .collect()
}

fn position(connection: &Connection, source_id: &str) -> rusqlite::Result<Option<SourcePosition>> {
    connection
        .query_row(POSITION, [source_id], |row| {
            Ok(SourcePosition {
                generation: row.get(0)?,
                cursor: row.get(1)?,
            })
        })
        .optional()
}

fn read_source(
    connection: &Connection,
    source_id: &str,
) -> rusqlite::Result<Option<CacheSnapshot>> {
    let transaction = connection.unchecked_transaction()?;
    let Some(position) = position(&transaction, source_id)? else {
        return Ok(None);
    };
    let catalog = transaction
        .prepare(CATALOG)?
        .query_map([source_id], |row| {
            Ok(CatalogEntry {
                session_id: row.get(0)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let ledger = transaction
        .prepare(LEDGER)?
        .query_map([source_id], |row| {
            Ok(LedgerEntry {
                session_id: row.get(0)?,
                event_count: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    transaction.commit()?;
    Ok(Some(CacheSnapshot {
        position,
        catalog,
        ledger,
    }))
}

fn write_source(
    connection: &mut Connection,
    source_id: &str,
    expected: Option<&SourcePosition>,
    snapshot: &CacheSnapshot,
    aggregates: &[UsageAggregateRow],
) -> rusqlite::Result<WriteOutcome> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if position(&transaction, source_id)?.as_ref() != expected
        || expected.is_some_and(|prior| {
            prior.generation == snapshot.position.generation
                && prior.cursor >= snapshot.position.cursor
        })
    {
        return Ok(WriteOutcome::StaleSource);
    }

    transaction.execute(
        "DELETE FROM source_positions WHERE source_id = ?1",
        [source_id],
    )?;
    transaction.execute(
        "INSERT INTO source_positions VALUES (?1, ?2, ?3)",
        params![
            source_id,
            snapshot.position.generation,
            snapshot.position.cursor
        ],
    )?;
    {
        let mut catalog = transaction.prepare("INSERT INTO catalog VALUES (?1, ?2)")?;
        for entry in &snapshot.catalog {
            catalog.execute(params![source_id, entry.session_id])?;
        }
        let mut ledger = transaction.prepare("INSERT INTO ledger VALUES (?1, ?2, ?3)")?;
        for entry in &snapshot.ledger {
            ledger.execute(params![source_id, entry.session_id, entry.event_count])?;
        }
        let mut usage = transaction.prepare(
            "INSERT INTO usage_daily_aggregates VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        )?;
        for row in aggregates {
            usage.execute(params![
                source_id,
                row.day_key,
                row.provider_id,
                row.profile_id,
                row.project_key,
                row.session_id,
                row.lane_id,
                row.model,
                row.effort,
                row.fresh_input,
                row.cache_read,
                row.cache_write,
                row.output,
                row.reasoning,
                row.total,
                row.partial,
            ])?;
        }
    }
    transaction.commit()?;
    Ok(WriteOutcome::Committed)
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_ID_BYTES && !value.chars().any(char::is_control)
}

fn valid_label(value: &str) -> bool {
    value.len() <= MAX_ID_BYTES && !value.chars().any(char::is_control)
}

fn valid_profile_metadata(metadata: &ProfileMetadata) -> bool {
    valid_id(&metadata.profile_id)
        && valid_id(&metadata.label)
        && metadata.last_checked_at.is_none_or(|ts| ts >= 0)
        && metadata.unknown_reason.as_deref().is_none_or(valid_label)
}

fn valid_json_field(value: &str) -> bool {
    value.len() <= MAX_JSON_BYTES && !value.contains('\0')
}

fn valid_aggregates(rows: &[UsageAggregateRow]) -> bool {
    rows.len() <= MAX_SOURCE_ROWS
        && rows.iter().all(|row| {
            valid_id(&row.day_key)
                && valid_id(&row.provider_id)
                && valid_id(&row.profile_id)
                && valid_label(&row.project_key)
                && valid_id(&row.session_id)
                && valid_label(&row.lane_id)
                && valid_label(&row.model)
                && valid_label(&row.effort)
                && row.fresh_input >= 0
                && row.cache_read >= 0
                && row.cache_write >= 0
                && row.output >= 0
                && row.reasoning >= 0
                && row.total >= 0
        })
}

fn valid_path(value: &str) -> bool {
    value.len() <= MAX_PATH_BYTES && !value.contains('\0') && Path::new(value).is_absolute()
}

fn valid_position(position: &SourcePosition) -> bool {
    valid_id(&position.generation) && position.cursor >= 0
}

fn valid_source(
    source_id: &str,
    expected: Option<&SourcePosition>,
    snapshot: &CacheSnapshot,
) -> bool {
    valid_id(source_id)
        && expected.is_none_or(valid_position)
        && valid_position(&snapshot.position)
        && snapshot.catalog.len() <= MAX_SOURCE_ROWS
        && snapshot.ledger.len() <= MAX_SOURCE_ROWS
        && snapshot
            .catalog
            .iter()
            .all(|entry| valid_id(&entry.session_id))
        && snapshot
            .ledger
            .iter()
            .all(|entry| valid_id(&entry.session_id) && entry.event_count >= 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RelayConsent, RelayProfileRecord, UsagePreferences, Write, WriteOutcome};

    #[test]
    fn usage_retained_and_cache_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(
            dir.path().join("config"),
            dir.path().join("data"),
            dir.path().join("cache"),
        );
        let mut store = Store::open(paths).unwrap();
        assert_eq!(
            store
                .apply(Write::SaveUsagePreferences(UsagePreferences {
                    quota_notifications_enabled: true,
                    quota_warning_percent: 75,
                    quota_critical_percent: 90,
                }))
                .unwrap(),
            WriteOutcome::Committed
        );
        assert_eq!(
            store
                .apply(Write::SaveRelayProfile(RelayProfileRecord {
                    profile_id: "p1".into(),
                    consent: RelayConsent::Declined,
                    prior_status_line_json: None,
                    managed_command: None,
                    updated_at: 100,
                }))
                .unwrap(),
            WriteOutcome::Committed
        );
        let usage = store.usage_retained().unwrap();
        assert!(usage.preferences.quota_notifications_enabled);
        assert_eq!(usage.preferences.quota_warning_percent, 75);
        assert_eq!(usage.relay_profiles.len(), 1);
        assert_eq!(usage.relay_profiles[0].consent, RelayConsent::Declined);
    }

    #[test]
    fn shell_retained_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(
            dir.path().join("config"),
            dir.path().join("data"),
            dir.path().join("cache"),
        );
        let mut store = Store::open(paths).unwrap();
        let root_path = dir.path().join("home-claude");
        std::fs::create_dir_all(&root_path).unwrap();
        assert_eq!(
            store
                .apply(Write::ApproveRoot(ApprovedRoot {
                    id: "r1".into(),
                    path: root_path.to_string_lossy().into_owned(),
                }))
                .unwrap(),
            WriteOutcome::Committed
        );
        assert_eq!(
            store
                .apply(Write::SaveProfile(Profile {
                    id: "work".into(),
                    provider_id: "claude".into(),
                    root_id: "r1".into(),
                }))
                .unwrap(),
            WriteOutcome::Committed
        );
        assert_eq!(
            store
                .apply(Write::SaveProfileMetadata(ProfileMetadata {
                    profile_id: "work".into(),
                    label: "Work Claude".into(),
                    is_default_home: false,
                    last_checked_at: Some(1_700_000_000),
                    account_state: AccountState::Unknown,
                    unknown_reason: Some("Probe gated in R1E".into()),
                }))
                .unwrap(),
            WriteOutcome::Committed
        );
        assert_eq!(
            store
                .apply(Write::SetActiveProfile(ActiveProfileRecord {
                    provider_id: "claude".into(),
                    profile_id: "work".into(),
                }))
                .unwrap(),
            WriteOutcome::Committed
        );
        assert_eq!(
            store
                .apply(Write::SaveSignalSettings(SignalSettingsRecord {
                    loop_threshold: 4,
                    ignore_globs_json: r#"["**/*.md"]"#.into(),
                    check_patterns_json: Some(r#"["cargo test"]"#.into()),
                    project_check_patterns_json: "{}".into(),
                    context_high_percent: 75,
                    context_critical_percent: 92,
                    context_alerts_enabled: true,
                }))
                .unwrap(),
            WriteOutcome::Committed
        );
        assert_eq!(
            store
                .apply(Write::SaveContextAlertWatermark(ContextAlertWatermark {
                    alert_scope_key: "scope-1".into(),
                    compaction_epoch: 2,
                    highest_level: ContextAlertLevel::Critical,
                }))
                .unwrap(),
            WriteOutcome::Committed
        );
        let shell = store.shell_retained().unwrap();
        assert_eq!(shell.profile_metadata.len(), 1);
        assert_eq!(shell.profile_metadata[0].label, "Work Claude");
        assert_eq!(shell.active_profiles[0].profile_id, "work");
        assert_eq!(shell.signal_settings.loop_threshold, 4);
        assert!(shell.signal_settings.context_alerts_enabled);
        assert_eq!(shell.context_alert_watermarks[0].compaction_epoch, 2);
    }

    #[test]
    fn remove_profile_cleans_up_unused_root_and_updates_active() {
        let dir = tempfile::tempdir().unwrap();
        let paths = StoragePaths::new(
            dir.path().join("config"),
            dir.path().join("data"),
            dir.path().join("cache"),
        );
        let mut store = Store::open(paths).unwrap();
        let home_a = dir.path().join("claude-a");
        let home_b = dir.path().join("claude-b");
        std::fs::create_dir_all(&home_a).unwrap();
        std::fs::create_dir_all(&home_b).unwrap();

        for (id, root_id, path, active) in [
            ("p-a", "r-a", &home_a, true),
            ("p-b", "r-b", &home_b, false),
        ] {
            assert_eq!(
                store
                    .apply(Write::RegisterProfile {
                        root: ApprovedRoot {
                            id: root_id.into(),
                            path: path.to_string_lossy().into_owned(),
                        },
                        profile: Profile {
                            id: id.into(),
                            provider_id: "claude".into(),
                            root_id: root_id.into(),
                        },
                        metadata: ProfileMetadata {
                            profile_id: id.into(),
                            label: id.into(),
                            is_default_home: false,
                            last_checked_at: None,
                            account_state: AccountState::Unknown,
                            unknown_reason: None,
                        },
                        active: active.then(|| ActiveProfileRecord {
                            provider_id: "claude".into(),
                            profile_id: id.into(),
                        }),
                    })
                    .unwrap(),
                WriteOutcome::Committed
            );
        }

        assert_eq!(
            store
                .apply(Write::RemoveProfile {
                    profile_id: "p-a".into(),
                    next_active: Some(ActiveProfileRecord {
                        provider_id: "claude".into(),
                        profile_id: "p-b".into(),
                    }),
                })
                .unwrap(),
            WriteOutcome::Committed
        );
        let retained = store.retained().unwrap();
        let shell = store.shell_retained().unwrap();
        assert_eq!(retained.profiles.len(), 1);
        assert_eq!(retained.profiles[0].id, "p-b");
        assert_eq!(retained.roots.len(), 1);
        assert_eq!(retained.roots[0].id, "r-b");
        assert_eq!(shell.active_profiles[0].profile_id, "p-b");
    }
}
