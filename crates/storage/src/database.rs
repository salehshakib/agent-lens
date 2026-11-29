use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use directories::ProjectDirs;
use rusqlite::{
    Connection, Error, ErrorCode, OpenFlags, OptionalExtension, TransactionBehavior, params,
};

use crate::{
    ApprovedRoot, CACHE_SCHEMA_VERSION, CacheSnapshot, CatalogEntry, Database, LedgerEntry,
    NavigationAnchor, Preferences, Profile, RETAINED_SCHEMA_VERSION, RecoveryState, RetainedState,
    SourcePosition, Write, WriteOutcome,
};

const BUSY_TIMEOUT: Duration = Duration::from_millis(250);
const MAX_ID_BYTES: usize = 256;
const MAX_PATH_BYTES: usize = 32 * 1024;
const MAX_SOURCE_ROWS: usize = 4096;
const CACHE_FILENAME: &str = "derived.sqlite3";

const RETAINED_MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("schema/retained-v1.sql")),
    (2, include_str!("schema/retained-v2.sql")),
];
const CACHE_MIGRATIONS: &[(i64, &str)] = &[(1, include_str!("schema/cache-v1.sql"))];

const PREFERENCES: &str = "SELECT private_display FROM settings WHERE singleton = 1";
const ROOTS: &str = "SELECT id, path FROM approved_roots ORDER BY id";
const PROFILES: &str = "SELECT id, provider_id, root_id FROM profiles ORDER BY id";
const ANCHORS: &str =
    "SELECT view_id, session_id, row_key FROM navigation_anchors ORDER BY view_id";
const POSITION: &str = "SELECT generation, cursor FROM source_positions WHERE source_id = ?1";
const CATALOG: &str = "SELECT session_id FROM catalog WHERE source_id = ?1 ORDER BY session_id";
const LEDGER: &str =
    "SELECT session_id, event_count FROM ledger WHERE source_id = ?1 ORDER BY session_id";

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

    pub fn source(&mut self, source_id: &str) -> Result<Option<CacheSnapshot>, RecoveryState> {
        self.reopen_unavailable_cache();
        let cache = self.cache.as_ref().map_err(|state| *state)?;
        let result = read_source(&cache.connection, source_id)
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
                self.replace_source(&source_id, expected.as_ref(), &snapshot)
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
    ) -> Result<WriteOutcome, RecoveryState> {
        self.reopen_unavailable_cache();
        let cache = self.cache.as_mut().map_err(|state| *state)?;
        let result = write_source(&mut cache.connection, source_id, expected, snapshot);
        self.remember_cache_damage(write_result(Database::Cache, result))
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
            &[PREFERENCES, ROOTS, PROFILES, ANCHORS][..],
        ),
        Database::Cache => (
            CACHE_SCHEMA_VERSION,
            CACHE_MIGRATIONS,
            &[POSITION, CATALOG, LEDGER][..],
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
    }
    transaction.commit()?;
    Ok(WriteOutcome::Committed)
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_ID_BYTES && !value.chars().any(char::is_control)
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
