use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agent_lens_runtime::observation::session::{
    ApprovedProjects, EvidenceState, FileActionId, FileOpenError, FilePreview, LaneId, OutputRef,
    RecordedDiff, RowId, SessionModel,
};
use agent_lens_runtime::observation::{
    CatalogEntry, Change, Kind, Observer, ObserverError, Root, SessionKey, SourceClass, SourceKey,
    SourceState, WatchMode,
};
use agent_lens_runtime::signals::{RunStatsLedger, SignalSettings, derive_signals};
use agent_lens_runtime::usage::ledger::ContextFill;

use super::shared::{Detail, Projection, transcript_source};

const BATCH: Duration = Duration::from_millis(100);
const RECENT_SESSIONS: usize = 8;
const SOURCE_LIMIT: u64 = 64 * 1024 * 1024;

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Request {
    pub lane: Option<LaneId>,
    pub detail: Option<Detail>,
    pub detail_page: usize,
    pub preview_diff: Option<FileActionId>,
    pub private: bool,
    pub signals_rev: u64,
}

#[derive(Default)]
pub(crate) struct DetailData {
    pub outputs: BTreeMap<RowId, String>,
    pub file: Option<Result<FilePreview, FileOpenError>>,
    pub diff: Option<Result<RecordedDiff, FileOpenError>>,
    pub preview_diff: Option<(FileActionId, Result<RecordedDiff, FileOpenError>)>,
}

#[derive(Default)]
struct Mailbox {
    request: Request,
    new_roots: Option<Vec<Root>>,
    roots_revision: u64,
    signal_settings: Option<SignalSettings>,
    usage_contexts: Option<BTreeMap<LaneId, ContextFill>>,
    quit: bool,
    change: Option<Projection>,
    detail: Option<(Request, DetailData)>,
}

pub(crate) struct Worker {
    mailbox: Arc<Mutex<Mailbox>>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(
        roots: Vec<Root>,
        projects: Vec<PathBuf>,
        wake: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let mailbox = Arc::new(Mutex::new(Mailbox {
            new_roots: Some(roots),
            ..Mailbox::default()
        }));
        let shared = Arc::clone(&mailbox);
        let thread = thread::Builder::new()
            .name("agent-lens-observation".into())
            .spawn(move || {
                let mut engine = None;
                let mut signal_settings = SignalSettings::default();
                let mut last_request = Request::default();
                let mut last_detail = None;
                let mut first = true;
                let mut day = None;
                let mut next_day_check = SystemTime::now();
                loop {
                    let (request, roots_revision, new_roots, new_settings, new_contexts) = {
                        let mut mailbox = shared.lock().expect("observation mailbox");
                        if mailbox.quit {
                            break;
                        }
                        (
                            mailbox.request.clone(),
                            mailbox.roots_revision,
                            mailbox.new_roots.take(),
                            mailbox.signal_settings.take(),
                            mailbox.usage_contexts.take(),
                        )
                    };
                    let mut config_changed = new_settings.is_some();
                    if let Some(settings) = new_settings {
                        signal_settings = settings;
                    }
                    if let Some(roots) = new_roots {
                        // Drop the old observer before opening any newly configured sources.
                        drop(engine.take());
                        engine = Engine::new(roots, projects.clone(), WatchMode::Native).ok();
                        if engine.is_none() {
                            let published = {
                                let mut mailbox = shared.lock().expect("observation mailbox");
                                if mailbox.roots_revision == roots_revision {
                                    mailbox.change = Some(Projection {
                                        startup_error: Some(
                                            "The configured observation profiles are invalid.",
                                        ),
                                        ..Projection::default()
                                    });
                                    true
                                } else {
                                    false
                                }
                            };
                            if published {
                                wake();
                            }
                        }
                        last_detail = None;
                        first = true;
                        config_changed = true;
                    }
                    let Some(engine) = &mut engine else {
                        thread::park_timeout(BATCH);
                        continue;
                    };
                    if config_changed {
                        engine.set_signal_settings(signal_settings.clone());
                    }
                    if let Some(contexts) = new_contexts {
                        config_changed |= engine.set_usage_contexts(contexts);
                    }
                    let now = SystemTime::now();
                    let day_changed = if !first && now >= next_day_check {
                        let latest = local_day_start();
                        next_day_check = now + Duration::from_secs(60);
                        let changed = latest != day;
                        day = latest;
                        changed
                    } else {
                        false
                    };
                    let changed = engine.advance(request.lane.as_ref(), false);
                    let projection = (changed
                        || config_changed
                        || first
                        || day_changed
                        || request.lane != last_request.lane
                        || request.signals_rev != last_request.signals_rev)
                        .then(|| {
                            let mut projection = engine.project(request.lane.as_ref());
                            projection.local_day = day;
                            projection
                        });
                    let wants_detail = request.detail.is_some() || request.preview_diff.is_some();
                    let detail =
                        if wants_detail && (changed || last_detail.as_ref() != Some(&request)) {
                            let data = engine.detail(&request);
                            last_detail = Some(request.clone());
                            Some((request.clone(), data))
                        } else {
                            if !wants_detail {
                                last_detail = None;
                            }
                            None
                        };
                    if projection.is_some() || detail.is_some() {
                        let published = {
                            let mut mailbox = shared.lock().expect("observation mailbox");
                            if mailbox.roots_revision == roots_revision {
                                if let Some(projection) = projection {
                                    mailbox.change = Some(projection);
                                }
                                if let Some(detail) = detail {
                                    mailbox.detail = Some(detail);
                                }
                                true
                            } else {
                                false
                            }
                        };
                        if published {
                            wake();
                        }
                    }
                    first = false;
                    last_request = request;
                    thread::park_timeout(BATCH);
                }
            })?;
        Ok(Self {
            mailbox,
            thread: Some(thread),
        })
    }

    pub fn send(&self, request: Request) {
        self.mailbox.lock().expect("observation mailbox").request = request;
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }

    pub fn set_roots(&self, roots: Vec<Root>, request: Request) {
        {
            let mut mailbox = self.mailbox.lock().expect("observation mailbox");
            mailbox.roots_revision = mailbox.roots_revision.wrapping_add(1);
            mailbox.new_roots = Some(roots);
            mailbox.request = request;
            mailbox.change = None;
            mailbox.detail = None;
            mailbox.usage_contexts = None;
        }
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }

    pub fn set_signal_settings(&self, settings: SignalSettings) {
        self.mailbox
            .lock()
            .expect("observation mailbox")
            .signal_settings = Some(settings);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }

    pub fn set_usage_contexts(&self, contexts: BTreeMap<LaneId, ContextFill>) {
        self.mailbox
            .lock()
            .expect("observation mailbox")
            .usage_contexts = Some(contexts);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }

    pub fn take(&self) -> (Option<Projection>, Option<(Request, DetailData)>) {
        let mut mailbox = self.mailbox.lock().expect("observation mailbox");
        (mailbox.change.take(), mailbox.detail.take())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.mailbox.lock().expect("observation mailbox").quit = true;
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[derive(Default)]
struct Cursor {
    generation: Option<u64>,
    next: u64,
    pending: bool,
    refresh: bool,
    error: Option<&'static str>,
}

pub(crate) struct Engine {
    observer: Observer,
    model: SessionModel,
    approved: ApprovedProjects,
    cursors: BTreeMap<SourceKey, Cursor>,
    catalog: Vec<CatalogEntry>,
    selected: Option<SessionKey>,
    retained: BTreeSet<SessionKey>,
    prefetched: BTreeSet<SessionKey>,
    ready: bool,
    signal_settings: SignalSettings,
    usage_contexts: BTreeMap<LaneId, ContextFill>,
    stats_ledger: std::cell::RefCell<RunStatsLedger>,
}

impl Engine {
    pub fn new(
        roots: Vec<Root>,
        projects: Vec<PathBuf>,
        mode: WatchMode,
    ) -> Result<Self, ObserverError> {
        let mut approved = ApprovedProjects::default();
        for path in projects {
            let _ = approved.approve(&path);
        }
        Ok(Self {
            observer: Observer::new(roots, mode)?,
            model: SessionModel::default(),
            approved,
            cursors: BTreeMap::new(),
            catalog: Vec::new(),
            selected: None,
            retained: BTreeSet::new(),
            prefetched: BTreeSet::new(),
            ready: false,
            signal_settings: SignalSettings::default(),
            usage_contexts: BTreeMap::new(),
            stats_ledger: std::cell::RefCell::new(RunStatsLedger::default()),
        })
    }

    pub fn set_signal_settings(&mut self, settings: SignalSettings) {
        self.signal_settings = settings;
    }

    pub fn set_usage_contexts(&mut self, contexts: BTreeMap<LaneId, ContextFill>) -> bool {
        if self.usage_contexts == contexts {
            return false;
        }
        self.usage_contexts = contexts;
        true
    }

    pub fn advance(&mut self, lane: Option<&LaneId>, reconcile: bool) -> bool {
        let old_coverage = self.observer.coverage().to_vec();
        let changes = if reconcile {
            self.observer.reconcile()
        } else {
            self.observer.tick()
        };
        let selected = lane.map(|lane| &lane.session);
        let different = self.selected.as_ref() != selected;
        self.selected = selected.cloned();
        let refresh = !self.ready
            || !changes.is_empty()
            || self.observer.coverage() != old_coverage
            || self.catalog != self.observer.catalog();
        let mut changed = refresh || different;
        self.ready = true;
        if refresh {
            self.catalog = self.observer.catalog().to_vec();
            self.model.replace_catalog(&self.catalog);
        }

        for change in changes {
            self.model.apply_change(change);
            match change {
                Change::Invalidated { source, .. } => {
                    self.cursors.remove(&source);
                    self.stats_ledger.borrow_mut().invalidate_source(source);
                }
                Change::Added { source, .. } | Change::Updated { source, .. } => {
                    if let Some(cursor) = self.cursors.get_mut(&source) {
                        if source.class == SourceClass::ClaudeTask {
                            cursor.next = 0;
                        }
                        cursor.pending = true;
                        cursor.refresh = true;
                        cursor.error = None;
                    }
                }
            }
        }

        // The catalog is published before any transcript reads. Retain a small
        // working set of recently selected sessions and recent active candidates.
        if let Some(session) = selected {
            self.retained.insert(session.clone());
        }
        if self.retained.len() > RECENT_SESSIONS {
            self.retained.clear();
            self.retained.extend(selected.cloned());
            self.model = SessionModel::default();
            self.model.replace_catalog(self.observer.catalog());
            self.cursors.clear();
            self.prefetched.clear();
        }

        let mut recent: Vec<_> = self
            .observer
            .catalog()
            .iter()
            .filter(|entry| entry.external && !self.retained.contains(&entry.key))
            .collect();
        recent.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.updated));
        recent.truncate(RECENT_SESSIONS);
        self.prefetched
            .extend(recent.iter().map(|entry| entry.key.clone()));
        if self.prefetched.len() > 2 * RECENT_SESSIONS {
            self.prefetched = recent.iter().map(|entry| entry.key.clone()).collect();
            self.model = SessionModel::default();
            self.model.replace_catalog(&self.catalog);
            self.cursors.clear();
            changed = true;
        }
        let selected_sources: Vec<_> = self
            .observer
            .catalog()
            .iter()
            .filter(|entry| Some(&entry.key) == selected)
            .flat_map(|entry| entry.sources.iter().copied())
            .filter(|key| readable(key.class))
            .collect();
        let retained_sources: Vec<_> = self
            .observer
            .catalog()
            .iter()
            .filter(|entry| Some(&entry.key) != selected && self.retained.contains(&entry.key))
            .flat_map(|entry| entry.sources.iter().copied())
            .filter(|key| readable(key.class))
            .collect();
        let recent_sources: Vec<_> = recent
            .into_iter()
            .flat_map(|entry| entry.sources.iter().copied())
            .filter(|key| {
                matches!(
                    key.class,
                    SourceClass::ClaudeMain
                        | SourceClass::CodexRollout
                        | SourceClass::ClaudePresence
                )
            })
            .collect();
        let next = selected_sources
            .into_iter()
            .chain(retained_sources)
            .find(|key| self.cursors.get(key).is_none_or(|cursor| cursor.pending))
            .or_else(|| {
                recent_sources
                    .into_iter()
                    .find(|key| self.cursors.get(key).is_none_or(|cursor| cursor.refresh))
            });
        if !refresh && let Some(key) = next {
            self.read(key);
            changed = true;
        }
        changed
    }

    fn read(&mut self, key: SourceKey) {
        let cursor = self.cursors.entry(key).or_default();
        let result = match cursor.generation {
            Some(generation) => self.observer.read_generation(&key, generation, cursor.next),
            None => self.observer.read(&key, 0),
        };
        cursor.pending = false;
        cursor.refresh = false;
        match result {
            Ok(page) => {
                cursor.next = page.next;
                cursor.generation = Some(page.generation);
                cursor.pending = page.more && page.next < SOURCE_LIMIT;
                cursor.error = (page.more && !cursor.pending)
                    .then_some("The source reached the transcript read limit.");
                if !self.model.ingest_page(key, page) {
                    cursor.error = Some("The source changed while the transcript was being read.");
                }
            }
            Err(error) => {
                cursor.error = Some(error_reason(error));
            }
        }
    }

    pub fn project(&self, lane: Option<&LaneId>) -> Projection {
        let snapshot = self.model.snapshot(&self.approved);
        let ancestry = snapshot.ancestry();
        let files = snapshot.files();
        let signals = derive_signals(
            &snapshot,
            &ancestry,
            &files,
            &self.usage_contexts,
            &self.signal_settings,
            &mut self.stats_ledger.borrow_mut(),
            |output_ref| self.model.output(output_ref),
        );
        let catalog = self.catalog.clone();
        let mut unavailable = BTreeMap::new();
        for entry in &catalog {
            let mut sources = entry
                .sources
                .iter()
                .filter(|key| transcript_source(key.class))
                .peekable();
            if sources.peek().is_none() {
                unavailable.insert(
                    entry.key.clone(),
                    "This catalog entry has no readable transcript source.",
                );
            } else if let Some(reason) = sources
                .filter_map(|key| self.cursors.get(key).and_then(|cursor| cursor.error))
                .next()
            {
                unavailable.insert(entry.key.clone(), reason);
            }
        }
        let loading = self.loading(lane);
        Projection {
            catalog,
            coverage: self.observer.coverage().to_vec(),
            snapshot,
            ancestry,
            files,
            signals,
            unavailable,
            loading,
            ..Projection::default()
        }
    }

    pub fn loading(&self, lane: Option<&LaneId>) -> bool {
        lane.is_some_and(|lane| {
            self.catalog
                .iter()
                .find(|entry| entry.key == lane.session)
                .is_some_and(|entry| {
                    entry
                        .sources
                        .iter()
                        .filter(|key| transcript_source(key.class))
                        .any(|key| self.cursors.get(key).is_none_or(|cursor| cursor.pending))
                })
        })
    }

    pub fn detail(&self, request: &Request) -> DetailData {
        let mut data = DetailData::default();
        if request.private {
            return data;
        }
        match &request.detail {
            Some(Detail::Tool(id)) => {
                let snapshot = self.model.snapshot(&self.approved);
                if let Some(run) = snapshot.tools.get(id)
                    && run.state != EvidenceState::Conflicting
                    && let Some(result) = run.results.get(request.detail_page)
                    && let Some(reference) = run.output.iter().find(|entry| &entry.row == result)
                    && let Some(output) = self.model.output(reference)
                {
                    data.outputs
                        .insert(reference.row.clone(), output.to_owned());
                } else if request.detail_page == 0
                    && snapshot.result_states.get(id) == Some(&EvidenceState::Unmatched)
                    && let Some(row) = snapshot.rows.get(id)
                    && matches!(row.record.kind, Kind::ToolResult { .. })
                {
                    let reference = OutputRef {
                        row: id.clone(),
                        end: row.position.end,
                    };
                    if let Some(output) = self.model.output(&reference) {
                        data.outputs.insert(id.clone(), output.to_owned());
                    }
                }
            }
            Some(Detail::File(id)) => data.file = Some(self.model.open_file(&self.approved, id)),
            Some(Detail::Diff(id)) => {
                data.diff = Some(self.model.open_recorded_diff(&self.approved, id))
            }
            _ => {}
        }
        if let Some(id) = &request.preview_diff {
            data.preview_diff = Some((
                id.clone(),
                self.model.open_recorded_diff(&self.approved, id),
            ));
        }
        data
    }
}

fn readable(class: SourceClass) -> bool {
    !matches!(class, SourceClass::CodexIndex | SourceClass::CodexWriter)
}

fn error_reason(error: ObserverError) -> &'static str {
    match error {
        ObserverError::Source(SourceState::Missing) => {
            "The transcript source was removed or moved."
        }
        ObserverError::Source(SourceState::Denied) => "Access to the transcript source is denied.",
        ObserverError::Source(SourceState::Rejected) => {
            "The transcript source failed its identity or path check."
        }
        ObserverError::Source(_) => "The transcript source is temporarily unavailable.",
        ObserverError::StaleGeneration => "The transcript was replaced or rewritten.",
        ObserverError::InvalidCursor => "The recorded transcript position is no longer readable.",
        ObserverError::InvalidProfile => "The observation profile is invalid.",
    }
}

pub(crate) fn utc_day_start() -> SystemTime {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86_400;
    UNIX_EPOCH + Duration::from_secs(days * 86_400)
}

fn local_day_start() -> Option<SystemTime> {
    #[cfg(windows)]
    let output = {
        use std::os::windows::process::CommandExt;
        let shell = PathBuf::from(std::env::var_os("SystemRoot")?)
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        std::process::Command::new(shell)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[DateTimeOffset]::new([DateTime]::Today).ToUnixTimeSeconds()",
            ])
            .output()
    };
    #[cfg(target_os = "macos")]
    let output = std::process::Command::new("/bin/date")
        .args(["-v0H", "-v0M", "-v0S", "+%s"])
        .output();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let output = std::process::Command::new("/bin/date")
        .args(["-d", "today 00:00:00", "+%s"])
        .output();
    let output = output.ok()?;
    if !output.status.success() {
        return None;
    }
    let seconds = std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}
