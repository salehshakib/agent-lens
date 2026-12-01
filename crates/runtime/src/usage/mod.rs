//! Usage ledger, context fill, quota tracking, Claude `/usage` refresh, and status-line relay.

pub mod ledger;
pub mod quota;
pub mod refresh;
pub mod relay;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use agent_lens_storage::{
    QuotaSnapshotRow, RelayConsent, RelayProfileRecord, StoragePaths, StorageWriter,
    UsagePreferences, Write,
};

use crate::observation::{
    Change, Observer, ObserverError, Provider, Root, RootKind, SourceClass, SourceKey, WatchMode,
};

use self::ledger::{ContextFill, ContextProvenance, UsageLedger};
use self::quota::{
    AlertSettings, QuotaAlert, QuotaSample, QuotaScope, QuotaTracker, QuotaWindowKind,
};
use self::refresh::{RefreshEligibility, check_eligibility, now_unix_seconds, run_refresh_probe};
use self::relay::{RelaySnapshot, default_snapshot_dir, read_profile_snapshots};

const WORKER_PARK: Duration = Duration::from_millis(250);
const BACKFILL_PAGES_PER_TICK: usize = 4;

#[derive(Clone, Debug)]
pub struct ConfiguredClaudeHome {
    pub profile_id: String,
    pub path: PathBuf,
    pub use_default_home: bool,
    pub account_generation: String,
}

#[derive(Clone, Debug)]
pub struct UsageProjection {
    pub ledger: UsageLedgerSnapshot,
    pub session_snapshots: ledger::SessionSnapshots,
    pub session_provenance: BTreeMap<crate::observation::SessionKey, ledger::ModelEffortProvenance>,
    pub contexts: BTreeMap<crate::observation::session::LaneId, ContextFill>,
    pub quota_samples: Vec<QuotaSample>,
    pub alerts: Vec<QuotaAlert>,
    pub alert_settings: AlertSettings,
    pub relay_records: BTreeMap<String, RelayProfileRecord>,
    pub last_refresh_error: BTreeMap<String, String>,
    pub last_refresh_summary: BTreeMap<String, String>,
    pub signed_in_route_verified: bool,
    pub active_profiles: BTreeMap<Provider, String>,
}

#[derive(Clone, Debug, Default)]
pub struct UsageLedgerSnapshot {
    pub entries: Vec<ledger::LedgerEntry>,
    pub backfill: ledger::BackfillProgress,
    pub skipped_unknown: u64,
}

#[derive(Clone, Debug)]
pub enum UsageCommand {
    SetAlertSettings(AlertSettings),
    DismissAlert(String),
    RefreshClaudeLimits {
        profile_id: String,
        executable: Option<PathBuf>,
        neutral_cwd: Option<PathBuf>,
    },
    EnableClaudeRelay {
        profile_id: String,
        helper_exe: PathBuf,
    },
    UninstallClaudeRelay {
        profile_id: String,
    },
    DeclineClaudeRelay {
        profile_id: String,
    },
    SetSignedInRouteVerified(bool),
    Reconcile,
}

#[derive(Default)]
struct Cursor {
    generation: Option<u64>,
    next: u64,
    more: bool,
    done: bool,
}

/// Coordinates bounded historical usage backfill, Codex/Claude quota tracking,
/// opt-in alert deduplication, `/usage` refresh, and status-line relay persistence.
pub struct UsageEngine {
    observer: Observer,
    ledger: UsageLedger,
    quota: QuotaTracker,
    cursors: BTreeMap<SourceKey, Cursor>,
    claude_homes: BTreeMap<String, ConfiguredClaudeHome>,
    active_profiles: BTreeMap<Provider, String>,
    relay_records: BTreeMap<String, RelayProfileRecord>,
    relay_context_by_session: BTreeMap<(String, String), (f64, u64, i64)>,
    last_refresh_error: BTreeMap<String, String>,
    last_refresh_summary: BTreeMap<String, String>,
    snapshot_dir: PathBuf,
    signed_in_route_verified: bool,
    local_offset_seconds: i64,
    storage: Option<StorageWriter>,
    initial_backfill_complete: bool,
    recorded_rate_limits: usize,
}

impl UsageEngine {
    pub fn new(
        roots: Vec<Root>,
        claude_homes: Vec<ConfiguredClaudeHome>,
        snapshot_dir: PathBuf,
        local_offset_seconds: i64,
        mode: WatchMode,
        storage: Option<StorageWriter>,
    ) -> Result<Self, ObserverError> {
        let observer = Observer::new(roots, mode)?;
        let mut homes_map = BTreeMap::new();
        for home in claude_homes {
            homes_map.insert(home.profile_id.clone(), home);
        }
        let mut engine = Self {
            observer,
            ledger: UsageLedger::new(local_offset_seconds),
            quota: QuotaTracker::default(),
            cursors: BTreeMap::new(),
            claude_homes: homes_map,
            active_profiles: BTreeMap::new(),
            relay_records: BTreeMap::new(),
            relay_context_by_session: BTreeMap::new(),
            last_refresh_error: BTreeMap::new(),
            last_refresh_summary: BTreeMap::new(),
            snapshot_dir,
            signed_in_route_verified: false,
            local_offset_seconds,
            storage,
            initial_backfill_complete: false,
            recorded_rate_limits: 0,
        };
        engine.load_from_storage();
        Ok(engine)
    }

    pub fn load_from_storage(&mut self) {
        let Some(storage) = &self.storage else {
            return;
        };
        if let Ok(rx) = storage.try_usage_retained()
            && let Ok(Ok(retained)) = rx.recv_timeout(Duration::from_secs(2))
        {
            if let Some(settings) = AlertSettings::validated(
                retained.preferences.quota_notifications_enabled,
                retained.preferences.quota_warning_percent,
                retained.preferences.quota_critical_percent,
            ) {
                self.quota.set_settings(settings);
            }
            self.quota.load_watermarks(&retained.alert_watermarks);
            for rec in retained.relay_profiles {
                self.relay_records.insert(rec.profile_id.clone(), rec);
            }
        }
        if let Ok(rx) = storage.try_quota_snapshots()
            && let Ok(Ok(rows)) = rx.recv_timeout(Duration::from_secs(2))
        {
            let now = now_unix_seconds();
            for row in rows {
                let Some(provider) = parse_provider(&row.provider_id) else {
                    continue;
                };
                let provenance = match row.provenance.as_str() {
                    "claude-refresh-structured" => quota::QuotaProvenance::ClaudeRefreshStructured,
                    "claude-refresh-text" => quota::QuotaProvenance::ClaudeRefreshText,
                    "claude-relay" => quota::QuotaProvenance::ClaudeRelay,
                    _ => quota::QuotaProvenance::CodexRollout,
                };
                let window =
                    QuotaWindowKind::from_minutes(u64::try_from(row.window_minutes).unwrap_or(300));
                let _ = self.quota.record_sample(
                    QuotaSample {
                        scope: QuotaScope {
                            provider,
                            profile_id: row.profile_id,
                            account_generation: row.account_generation,
                            bucket: row.bucket,
                            window,
                        },
                        used_percent: row.used_percent,
                        resets_at: row.resets_at,
                        observed_at: row.observed_at,
                        provenance,
                        scope_verified: true,
                    },
                    now,
                    false,
                );
            }
        }
    }

    pub fn set_active_profile(
        &mut self,
        provider: Provider,
        profile_id: impl Into<String>,
        generation: impl Into<String>,
    ) {
        let profile_id = profile_id.into();
        self.active_profiles.insert(provider, profile_id.clone());
        self.quota
            .set_active_profile(provider, profile_id, generation);
    }

    pub fn set_signed_in_route_verified(&mut self, verified: bool) {
        self.signed_in_route_verified = verified;
    }

    pub fn quota_tracker(&self) -> &QuotaTracker {
        &self.quota
    }

    pub fn quota_tracker_mut(&mut self) -> &mut QuotaTracker {
        &mut self.quota
    }

    pub fn ledger(&self) -> &UsageLedger {
        &self.ledger
    }

    pub fn advance(&mut self, reconcile: bool) -> bool {
        let changes = if reconcile {
            self.observer.reconcile()
        } else {
            self.observer.tick()
        };
        let mut changed = !changes.is_empty();
        for change in changes {
            self.ledger.apply_change(change);
            match change {
                Change::Invalidated { source, .. } => {
                    self.cursors.remove(&source);
                    self.recorded_rate_limits = 0;
                }
                Change::Added { source, .. } | Change::Updated { source, .. } => {
                    if let Some(cursor) = self.cursors.get_mut(&source) {
                        cursor.done = false;
                    }
                }
            }
        }

        // Collect all eligible transcript/rollout sources in catalog order (recent-first).
        let mut source_projects: BTreeMap<SourceKey, String> = BTreeMap::new();
        let mut eligible_sources: Vec<SourceKey> = Vec::new();
        let mut seen = BTreeSet::new();
        for entry in self.observer.catalog() {
            let proj = entry.cwd.as_deref().unwrap_or("unassigned").to_owned();
            for &key in &entry.sources {
                if is_usage_source(key.class) && seen.insert(key) {
                    source_projects.insert(key, proj.clone());
                    eligible_sources.push(key);
                }
            }
        }

        // Prune removed sources from cursor map.
        self.cursors.retain(|k, _| seen.contains(k));

        // Bounded backfill: read up to BACKFILL_PAGES_PER_TICK pages per tick.
        let mut reads = 0;
        for &key in &eligible_sources {
            if reads >= BACKFILL_PAGES_PER_TICK {
                break;
            }
            let cursor = self.cursors.entry(key).or_default();
            if cursor.done {
                continue;
            }
            let result = match cursor.generation {
                Some(generation) => self.observer.read_generation(&key, generation, cursor.next),
                None => self.observer.read(&key, 0),
            };
            reads += 1;
            changed = true;
            match result {
                Ok(page) => {
                    let project = source_projects.get(&key).map(String::as_str);
                    if self.ledger.ingest_page(key, &page, project) {
                        cursor.generation = Some(page.generation);
                        cursor.next = page.next;
                        cursor.more = page.more;
                        cursor.done = !page.more;
                    } else {
                        cursor.done = true;
                    }
                }
                Err(ObserverError::StaleGeneration) => {
                    cursor.generation = None;
                    cursor.next = 0;
                    cursor.done = false;
                }
                Err(_) => {
                    cursor.done = true;
                }
            }
        }

        let scanned = eligible_sources
            .iter()
            .filter(|k| self.cursors.get(k).is_some_and(|c| c.done))
            .count();
        self.ledger
            .set_backfill_progress(eligible_sources.len(), scanned);
        if self.ledger.backfill_progress().complete {
            self.initial_backfill_complete = true;
        }

        let limits = self.ledger.rate_limits();
        if limits.len() > self.recorded_rate_limits {
            let now = now_unix_seconds();
            let is_live = self.initial_backfill_complete;
            let start = self.recorded_rate_limits;
            let new_items = limits[start..].to_vec();
            self.recorded_rate_limits = limits.len();
            for item in new_items {
                let profile_id = scope_label(&item.session.scope);
                let alerts = self.quota.record_codex_snapshot(
                    &profile_id,
                    "local",
                    item.observed_at,
                    now,
                    &item.snapshot,
                    true,
                    is_live,
                );
                self.persist_alerts_and_samples(&alerts);
            }
        }

        // Poll consented Claude relay snapshots.
        if self.poll_relay_snapshots() {
            changed = true;
        }

        changed
    }

    pub fn poll_relay_snapshots(&mut self) -> bool {
        let now = now_unix_seconds();
        let mut changed = false;
        let profiles: Vec<(String, String)> = self
            .relay_records
            .iter()
            .filter(|(_, rec)| rec.consent == RelayConsent::Enabled)
            .map(|(id, _)| {
                let generation = self
                    .claude_homes
                    .get(id)
                    .map_or_else(|| "local".to_owned(), |h| h.account_generation.clone());
                (id.clone(), generation)
            })
            .collect();
        for (profile_id, generation) in profiles {
            let snapshots =
                read_profile_snapshots(&self.snapshot_dir, &profile_id, Some(&generation));
            for snap in snapshots {
                changed |= self.ingest_relay_snapshot(snap, now, true);
            }
        }
        changed
    }

    pub fn ingest_relay_snapshot(
        &mut self,
        snap: RelaySnapshot,
        now_unix: i64,
        is_live: bool,
    ) -> bool {
        let mut changed = false;
        if let (Some(pct), Some(cap)) = (snap.context_used_percentage, snap.context_window_size)
            && let Some(session_id) = &snap.session_id
        {
            let key = (snap.profile_id.clone(), session_id.clone());
            let should_insert = self
                .relay_context_by_session
                .get(&key)
                .is_none_or(|&(_, _, ts)| snap.captured_at >= ts);
            if should_insert {
                self.relay_context_by_session
                    .insert(key, (pct, cap, snap.captured_at));
                changed = true;
            }
        }
        for sample in snap.into_quota_samples() {
            if let Some(alert) = self.quota.record_sample(sample.clone(), now_unix, is_live) {
                self.persist_alerts_and_samples(&[alert]);
            }
            self.persist_sample(&sample);
            changed = true;
        }
        changed
    }

    pub fn handle_command(&mut self, cmd: UsageCommand, runtime: &tokio::runtime::Handle) {
        match cmd {
            UsageCommand::SetAlertSettings(settings) => {
                self.quota.set_settings(settings.clone());
                if let Some(storage) = &self.storage {
                    let _ = storage.try_write(Write::SaveUsagePreferences(UsagePreferences {
                        quota_notifications_enabled: settings.opt_in,
                        quota_warning_percent: settings.warning_percent,
                        quota_critical_percent: settings.critical_percent,
                    }));
                }
            }
            UsageCommand::DismissAlert(id) => {
                self.quota.dismiss_alert(&id);
            }
            UsageCommand::SetSignedInRouteVerified(v) => {
                self.signed_in_route_verified = v;
            }
            UsageCommand::Reconcile => {
                let _ = self.advance(true);
            }
            UsageCommand::RefreshClaudeLimits {
                profile_id,
                executable,
                neutral_cwd,
            } => {
                self.execute_claude_refresh(
                    &profile_id,
                    executable.as_deref(),
                    neutral_cwd.as_deref(),
                    runtime,
                );
            }
            UsageCommand::EnableClaudeRelay {
                profile_id,
                helper_exe,
            } => {
                let Some(home) = self.claude_homes.get(&profile_id).cloned() else {
                    self.last_refresh_error.insert(
                        profile_id,
                        "No configured Claude home for this profile.".to_owned(),
                    );
                    return;
                };
                let existing = self.relay_records.get(&profile_id);
                let now = now_unix_seconds();
                match relay::install_relay(
                    &home.path,
                    &profile_id,
                    &helper_exe,
                    &self.snapshot_dir,
                    existing,
                    None,
                    now,
                ) {
                    Ok(record) => {
                        self.relay_records
                            .insert(profile_id.clone(), record.clone());
                        self.last_refresh_error.remove(&profile_id);
                        if let Some(storage) = &self.storage {
                            let _ = storage.try_write(Write::SaveRelayProfile(record));
                        }
                    }
                    Err(err) => {
                        self.last_refresh_error.insert(profile_id, err.to_string());
                    }
                }
            }
            UsageCommand::UninstallClaudeRelay { profile_id } => {
                let Some(home) = self.claude_homes.get(&profile_id).cloned() else {
                    self.last_refresh_error.insert(
                        profile_id,
                        "No configured Claude home for this profile.".to_owned(),
                    );
                    return;
                };
                let Some(existing) = self.relay_records.get(&profile_id).cloned() else {
                    return;
                };
                let now = now_unix_seconds();
                match relay::uninstall_relay(&home.path, &self.snapshot_dir, &existing, now) {
                    Ok(record) => {
                        self.relay_records
                            .insert(profile_id.clone(), record.clone());
                        self.last_refresh_error.remove(&profile_id);
                        if let Some(storage) = &self.storage {
                            let _ = storage.try_write(Write::SaveRelayProfile(record));
                        }
                    }
                    Err(err) => {
                        self.last_refresh_error.insert(profile_id, err.to_string());
                    }
                }
            }
            UsageCommand::DeclineClaudeRelay { profile_id } => {
                let record = relay::decline_relay(&profile_id, now_unix_seconds());
                self.relay_records.insert(profile_id, record.clone());
                if let Some(storage) = &self.storage {
                    let _ = storage.try_write(Write::SaveRelayProfile(record));
                }
            }
        }
    }

    fn execute_claude_refresh(
        &mut self,
        profile_id: &str,
        executable: Option<&Path>,
        neutral_cwd: Option<&Path>,
        runtime: &tokio::runtime::Handle,
    ) {
        let Some(home) = self.claude_homes.get(profile_id).cloned() else {
            self.last_refresh_error.insert(
                profile_id.to_owned(),
                "Claude home is not configured for this profile.".to_owned(),
            );
            return;
        };
        let eligibility = check_eligibility(
            Some(&home.path),
            home.use_default_home,
            executable,
            neutral_cwd,
            self.signed_in_route_verified,
        );
        if let RefreshEligibility::Gated { reason } = eligibility {
            self.last_refresh_error
                .insert(profile_id.to_owned(), reason.to_owned());
            return;
        }
        let now = now_unix_seconds();
        let result = runtime.block_on(run_refresh_probe(
            eligibility,
            profile_id,
            &home.account_generation,
            now,
            self.local_offset_seconds,
        ));
        match result {
            Ok(outcome) => {
                self.last_refresh_error.remove(profile_id);
                self.last_refresh_summary
                    .insert(profile_id.to_owned(), outcome.redacted_summary);
                for sample in outcome.samples {
                    if let Some(alert) = self.quota.record_sample(sample.clone(), now, true) {
                        self.persist_alerts_and_samples(&[alert]);
                    }
                    self.persist_sample(&sample);
                }
            }
            Err(err) => {
                // Failed refresh never displaces a prior eligible sample.
                self.last_refresh_error
                    .insert(profile_id.to_owned(), err.to_string());
            }
        }
    }

    fn persist_alerts_and_samples(&self, alerts: &[QuotaAlert]) {
        let Some(storage) = &self.storage else {
            return;
        };
        if !alerts.is_empty() {
            for wm in self.quota.watermarks() {
                let _ = storage.try_write(Write::SaveQuotaWatermark(wm));
            }
        }
    }

    fn persist_sample(&self, sample: &QuotaSample) {
        let Some(storage) = &self.storage else {
            return;
        };
        let provenance = match sample.provenance {
            quota::QuotaProvenance::CodexRollout => "codex-rollout",
            quota::QuotaProvenance::ClaudeRefreshStructured => "claude-refresh-structured",
            quota::QuotaProvenance::ClaudeRefreshText => "claude-refresh-text",
            quota::QuotaProvenance::ClaudeRelay => "claude-relay",
        };
        let row = QuotaSnapshotRow {
            scope_key: sample.scope.alert_scope_key(),
            provider_id: match sample.scope.provider {
                Provider::Claude => "claude".to_owned(),
                Provider::Codex => "codex".to_owned(),
            },
            profile_id: sample.scope.profile_id.clone(),
            account_generation: sample.scope.account_generation.clone(),
            bucket: sample.scope.bucket.clone(),
            window_minutes: i64::try_from(sample.scope.window.minutes()).unwrap_or(300),
            used_percent: sample.used_percent,
            resets_at: sample.resets_at,
            observed_at: sample.observed_at,
            provenance: provenance.to_owned(),
        };
        let _ = storage.try_write(Write::SaveQuotaSnapshot(row));
    }

    pub fn projection(&self) -> UsageProjection {
        let mut contexts = BTreeMap::new();
        for entry in self.ledger.entries() {
            if let Some(fill) = self.ledger.context_for_lane(&entry.lane) {
                contexts.insert(entry.lane.clone(), fill.clone());
            }
        }
        // Prefer fresh Claude relay context fill when scoped to the reporting main session.
        for fill in contexts.values_mut() {
            if fill.lane.session.provider == Provider::Claude && fill.lane.agent.is_none() {
                let prof = scope_label(&fill.lane.session.scope);
                if let Some(&(pct, cap, ts)) = self
                    .relay_context_by_session
                    .get(&(prof, fill.lane.session.id.clone()))
                {
                    let used_tokens = ((pct / 100.0) * (cap as f64)).round() as u64;
                    fill.input_tokens = Some(used_tokens);
                    fill.capacity = Some(cap);
                    fill.used_percent = Some(pct);
                    fill.approximate = false;
                    fill.provenance = ContextProvenance::ClaudeRelay;
                    fill.observed_at = Some(ts);
                    fill.unavailable_reason = None;
                }
            }
        }
        UsageProjection {
            ledger: UsageLedgerSnapshot {
                entries: self.ledger.entries().to_vec(),
                backfill: self.ledger.backfill_progress(),
                skipped_unknown: self
                    .ledger
                    .query(&ledger::LedgerFilter::default())
                    .skipped_unknown,
            },
            session_snapshots: self.ledger.session_snapshots().clone(),
            session_provenance: self.ledger.session_provenance().clone(),
            contexts,
            quota_samples: self.quota.all_samples().cloned().collect(),
            alerts: self.quota.alerts().to_vec(),
            alert_settings: self.quota.settings().clone(),
            relay_records: self.relay_records.clone(),
            last_refresh_error: self.last_refresh_error.clone(),
            last_refresh_summary: self.last_refresh_summary.clone(),
            signed_in_route_verified: self.signed_in_route_verified,
            active_profiles: self.active_profiles.clone(),
        }
    }
}

pub fn scope_label(scope: &RootKind) -> String {
    match scope {
        RootKind::Default => "default".to_owned(),
        RootKind::Profile(id) => id.clone(),
        RootKind::Observation(_) => "unassigned".to_owned(),
    }
}

fn parse_provider(id: &str) -> Option<Provider> {
    match id {
        "claude" | "claude-code" => Some(Provider::Claude),
        "codex" => Some(Provider::Codex),
        _ => None,
    }
}

fn is_usage_source(class: SourceClass) -> bool {
    matches!(
        class,
        SourceClass::ClaudeMain
            | SourceClass::ClaudeChild
            | SourceClass::ClaudeChildMetadata
            | SourceClass::CodexRollout
            | SourceClass::CodexArchive
    )
}

#[derive(Default)]
struct SharedMailbox {
    commands: Vec<UsageCommand>,
    projection: Option<UsageProjection>,
    quit: bool,
}

/// Dedicated background worker for R1D usage backfill, quota tracking, and `/usage` refresh.
pub struct UsageWorker {
    mailbox: Arc<Mutex<SharedMailbox>>,
    thread: Option<JoinHandle<()>>,
}

impl UsageWorker {
    pub fn start(
        roots: Vec<Root>,
        claude_homes: Vec<ConfiguredClaudeHome>,
        storage_paths: Option<StoragePaths>,
        local_offset_seconds: i64,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let mailbox = Arc::new(Mutex::new(SharedMailbox::default()));
        let shared = Arc::clone(&mailbox);
        let snapshot_dir = storage_paths
            .as_ref()
            .map_or_else(std::env::temp_dir, |p| default_snapshot_dir(p.config_dir()));
        let thread = thread::Builder::new()
            .name("agent-lens-usage".into())
            .spawn(move || {
                let storage =
                    storage_paths.and_then(|paths| StorageWriter::start(paths, |_| {}).ok());
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(_) => return,
                };
                let mut engine = match UsageEngine::new(
                    roots,
                    claude_homes,
                    snapshot_dir,
                    local_offset_seconds,
                    WatchMode::Native,
                    storage,
                ) {
                    Ok(engine) => engine,
                    Err(_) => return,
                };
                for home in engine.claude_homes.keys().cloned().collect::<Vec<_>>() {
                    let generation = engine.claude_homes[&home].account_generation.clone();
                    engine.set_active_profile(Provider::Claude, home, generation);
                }
                engine.set_active_profile(Provider::Codex, "default", "local");
                let mut first = true;
                loop {
                    let cmds = {
                        let mut box_ = shared.lock().expect("usage mailbox");
                        if box_.quit {
                            break;
                        }
                        std::mem::take(&mut box_.commands)
                    };
                    let mut changed = first;
                    for cmd in cmds {
                        engine.handle_command(cmd, runtime.handle());
                        changed = true;
                    }
                    if engine.advance(first) {
                        changed = true;
                    }
                    if changed {
                        let proj = engine.projection();
                        shared.lock().expect("usage mailbox").projection = Some(proj);
                        wake();
                    }
                    first = false;
                    thread::park_timeout(WORKER_PARK);
                }
                if let Some(storage) = engine.storage.take() {
                    let _ = storage.finish();
                }
            })?;
        Ok(Self {
            mailbox,
            thread: Some(thread),
        })
    }

    pub fn send(&self, command: UsageCommand) {
        self.mailbox
            .lock()
            .expect("usage mailbox")
            .commands
            .push(command);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }

    pub fn take_projection(&self) -> Option<UsageProjection> {
        self.mailbox
            .lock()
            .expect("usage mailbox")
            .projection
            .take()
    }
}

impl Drop for UsageWorker {
    fn drop(&mut self) {
        self.mailbox.lock().expect("usage mailbox").quit = true;
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

pub fn local_timezone_offset_seconds() -> i64 {
    #[cfg(windows)]
    {
        // Query local UTC offset once off the UI thread.
        if let Some(shell) = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .map(|r| r.join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        {
            use std::os::windows::process::CommandExt;
            if let Ok(output) = std::process::Command::new(shell)
                .creation_flags(0x0800_0000)
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "[int][TimeZoneInfo]::Local.GetUtcOffset([DateTime]::UtcNow).TotalSeconds",
                ])
                .output()
                && output.status.success()
                && let Ok(text) = std::str::from_utf8(&output.stdout)
                && let Ok(secs) = text.trim().parse::<i64>()
            {
                return secs;
            }
        }
        0
    }
    #[cfg(not(windows))]
    {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::ledger::{DayKey, LedgerFilter, UsageLedger};
    use super::quota::{
        AlertLevel, AlertSettings, DEFAULT_STALE_SECONDS, QuotaProvenance, QuotaSample, QuotaScope,
        QuotaTracker, QuotaWindowKind, QuotaWindowStatus,
    };
    use super::refresh::{RefreshError, check_eligibility, decode_usage_probe_output};
    use super::relay::{
        RelayError, decline_relay, install_relay, parse_relay_stdin, uninstall_relay,
    };
    use crate::observation::{
        Envelope, Kind, Observer, Position, Provider, Record, Root, RootKind, SessionKey, Usage,
        WatchMode,
    };

    #[test]
    fn claude_dedup_and_timezone_rollover() {
        let dir = std::env::temp_dir().join(format!(
            "agent-lens-r1d-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let claude_home = dir.join("claude");
        std::fs::create_dir_all(claude_home.join("projects/p")).unwrap();
        // CI temp dirs can be 8.3 short paths (RUNNER~1); the observer only accepts canonical roots.
        let claude_home = claude_home.canonicalize().unwrap();
        std::fs::write(
            claude_home.join("projects/p/10000000-0000-4000-8000-000000000001.jsonl"),
            "{\"type\":\"user\",\"uuid\":\"u1\",\"sessionId\":\"10000000-0000-4000-8000-000000000001\",\"timestamp\":\"2026-01-03T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n",
        )
        .unwrap();
        let mut obs = Observer::new(
            vec![Root::profile(Provider::Claude, "p1", &claude_home)],
            WatchMode::PollOnly,
        )
        .unwrap();
        obs.reconcile();
        let source = obs.catalog()[0].sources[0];

        let mut ledger = UsageLedger::new(6 * 3600);
        let session = SessionKey {
            provider: Provider::Claude,
            scope: RootKind::Profile("p1".into()),
            id: "10000000-0000-4000-8000-000000000001".into(),
        };
        let make = |start: u64, lane: Option<&str>, ts: &str, resp: &str, thinking: Option<u64>| {
            Envelope {
                session: session.clone(),
                lane: lane.map(str::to_owned),
                position: Position {
                    source,
                    generation: 1,
                    start,
                    end: start + 1,
                    ordinal: 0,
                },
                record: Record {
                    timestamp: Some(ts.to_owned()),
                    response_id: Some(resp.to_owned()),
                    kind: Kind::Usage(Usage {
                        scope: Some("response".into()),
                        response_id: Some(resp.to_owned()),
                        input: Some(10),
                        cached_input: Some(3),
                        cache_write_input: Some(2),
                        output: Some(5),
                        reasoning_output: thinking,
                        ..Usage::default()
                    }),
                    ..Record::default()
                },
            }
        };
        ledger.ingest_envelopes(
            vec![
                make(1, None, "2026-01-03T20:00:00Z", "r1", Some(2)),
                make(2, None, "2026-01-03T20:00:01Z", "r1", None),
                make(3, Some("child"), "2026-01-03T20:00:02Z", "r1", None),
            ],
            "proj",
        );
        let sum = ledger.query(&LedgerFilter::default());
        assert_eq!(sum.combined.total, 20);
        assert_eq!(sum.combined.reasoning, 2);
        let jan4 = DayKey::Date {
            year: 2026,
            month: 1,
            day: 4,
        };
        assert_eq!(sum.daily[&jan4][&Provider::Claude].total, 20);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quota_alert_jump_stale_and_reset() {
        let mut tracker = QuotaTracker::new(AlertSettings::validated(true, 80, 95).unwrap());
        tracker.set_active_profile(Provider::Claude, "work", "g1");
        let now = 2_000_000_000_i64;
        let scope = QuotaScope {
            provider: Provider::Claude,
            profile_id: "work".into(),
            account_generation: "g1".into(),
            bucket: "claude-default".into(),
            window: QuotaWindowKind::FiveHour,
        };
        // Stale suppressed
        assert!(
            tracker
                .record_sample(
                    QuotaSample {
                        scope: scope.clone(),
                        used_percent: 90.0,
                        resets_at: now + 3600,
                        observed_at: now - DEFAULT_STALE_SECONDS - 1,
                        provenance: QuotaProvenance::ClaudeRelay,
                        scope_verified: true,
                    },
                    now,
                    true,
                )
                .is_none()
        );
        // Jump across 80 and 95 -> single Critical alert
        let alert = tracker
            .record_sample(
                QuotaSample {
                    scope: scope.clone(),
                    used_percent: 96.0,
                    resets_at: now + 3600,
                    observed_at: now,
                    provenance: QuotaProvenance::ClaudeRefreshStructured,
                    scope_verified: true,
                },
                now,
                true,
            )
            .unwrap();
        assert_eq!(alert.level, AlertLevel::Critical);
        assert_eq!(tracker.alerts().len(), 1);
        // New reset -> eligible again
        let alert2 = tracker
            .record_sample(
                QuotaSample {
                    scope,
                    used_percent: 81.0,
                    resets_at: now + 21_600,
                    observed_at: now + 3610,
                    provenance: QuotaProvenance::ClaudeRefreshStructured,
                    scope_verified: true,
                },
                now + 3610,
                true,
            )
            .unwrap();
        assert_eq!(alert2.level, AlertLevel::Warning);
    }

    #[test]
    fn refresh_decoder_and_relay_roundtrip() {
        let now = 1_767_434_400_i64;
        let frame = "{\"usage_report\":{\"rate_limits\":{\"limits\":[{\"kind\":\"session\",\"percent\":55,\"resets_at\":\"2026-01-03T15:00:00Z\"}]}}}\n{\"num_turns\":0}";
        let out = decode_usage_probe_output(frame, "work", "g1", now, 0).unwrap();
        assert_eq!(out.samples.len(), 1);
        assert_eq!(
            decode_usage_probe_output("{\"num_turns\":1}", "work", "g1", now, 0),
            Err(RefreshError::UnexpectedModelTurn(1))
        );
        let dir = std::env::temp_dir().join(format!(
            "agent-lens-r1d-relay-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(matches!(
            check_eligibility(Some(&dir), false, None, Some(&dir), false),
            super::refresh::RefreshEligibility::Gated { .. }
        ));
        std::fs::write(dir.join("settings.json"), "{\"theme\":\"light\"}").unwrap();
        let helper = std::env::current_exe().unwrap();
        let snap_dir = dir.join("snaps");
        let rec = install_relay(&dir, "work", &helper, &snap_dir, None, None, now).unwrap();
        let snap = parse_relay_stdin(
            b"{\"session_id\":\"s1\",\"context_window\":{\"used_percentage\":40,\"context_window_size\":1000},\"rate_limits\":{\"five_hour\":{\"used_percentage\":30,\"resets_at\":4102400000}}}",
            "work",
            "g1",
            now,
        )
        .unwrap();
        assert_eq!(snap.context_used_percentage, Some(40.0));
        // Precedence conflict via settings.local.json
        std::fs::write(
            dir.join("settings.local.json"),
            "{\"statusLine\":\"echo override\"}",
        )
        .unwrap();
        assert!(matches!(
            install_relay(&dir, "other", &helper, &snap_dir, None, None, now),
            Err(RelayError::PrecedenceConflict(_))
        ));
        let _ = std::fs::remove_file(dir.join("settings.local.json"));
        let un = uninstall_relay(&dir, &snap_dir, &rec, now).unwrap();
        assert_eq!(un.consent, agent_lens_storage::RelayConsent::Unset);
        let restored = std::fs::read_to_string(dir.join("settings.json")).unwrap();
        assert!(!restored.contains("statusLine"));
        assert!(restored.contains("light"));
        let declined = decline_relay("work", now);
        assert_eq!(declined.consent, agent_lens_storage::RelayConsent::Declined);
        let _ = QuotaWindowStatus::Unavailable {
            reason: "",
            last_observed_at: None,
        };
        let _ = std::fs::remove_dir_all(&dir);
    }
}
