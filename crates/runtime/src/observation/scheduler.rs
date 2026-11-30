use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::File;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use super::discovery::{
    Candidate, CatalogEntry, Coverage, Layout, Root, RootKind, Scan, SessionKey, SourceKey,
    SourceState, TaskLink,
};
use super::local::{self, Directory, Identity};
use super::tail::{self, Frame, Framed, Overlap, Stamp, Tail};
use super::{
    Decode, Diagnostics, Envelope, Kind, Position, Provider, Record, Role, SessionMetadata,
    SourceClass, claude, codex, valid_id,
};

const HINT_DELAY: Duration = Duration::from_millis(100);
const POLL_INTERVAL: Duration = Duration::from_secs(3);
const IDLE_POLL_INTERVAL: Duration = Duration::from_secs(10);
const WATCH_RETRY: Duration = Duration::from_secs(10);
const CATALOG_PROBES: usize = 64;
const METADATA_LIMIT: usize = 256 * 1024;
const TASK_PREFIX: usize = 64 * 1024;
const READ_BUDGET: usize = tail::MAX_RECORD + tail::CHUNK;
const INDEX_ROWS: usize = 32_768;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WatchMode {
    Native,
    PollOnly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Added { source: SourceKey, generation: u64 },
    Updated { source: SourceKey, generation: u64 },
    Invalidated { source: SourceKey, generation: u64 },
}

#[derive(Debug)]
pub struct Page {
    pub generation: u64,
    /// Last complete record boundary. Repeat this cursor when more bytes remain
    /// within the read budget or an incomplete record has since grown.
    pub next: u64,
    pub more: bool,
    pub records: Vec<Envelope>,
    pub diagnostics: Diagnostics,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObserverError {
    InvalidProfile,
    Source(SourceState),
    StaleGeneration,
    InvalidCursor,
}

impl fmt::Display for ObserverError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProfile => formatter.write_str("invalid observation profile identifier"),
            Self::Source(state) => write!(formatter, "observation source is {state:?}"),
            Self::StaleGeneration => formatter.write_str("observation generation changed"),
            Self::InvalidCursor => formatter.write_str("invalid observation byte cursor"),
        }
    }
}

impl std::error::Error for ObserverError {}

impl From<io::Error> for ObserverError {
    fn from(error: io::Error) -> Self {
        Self::Source(SourceState::from_io(&error))
    }
}

#[derive(Clone, Default)]
struct Facts {
    session: Option<String>,
    meta: SessionMetadata,
    prompt: Option<String>,
    verified: bool,
    foreign: bool,
    through: u64,
    tasks: BTreeSet<TaskLink>,
    background_calls: BTreeSet<String>,
}

#[derive(Default)]
struct Advisory {
    title: Option<String>,
    updated: Option<(i64, u32)>,
}

struct Source {
    key: SourceKey,
    candidate: Candidate,
    generation: u64,
    overlap: Overlap,
    facts: Facts,
    advisory: BTreeMap<String, Advisory>,
    needs_probe: bool,
}

impl Source {
    fn new(key: SourceKey, candidate: Candidate, generation: u64) -> Self {
        Self {
            key,
            candidate,
            generation,
            overlap: Overlap::default(),
            facts: Facts::default(),
            advisory: BTreeMap::new(),
            needs_probe: !matches!(
                key.class,
                SourceClass::CodexWriter | SourceClass::ClaudeTask
            ),
        }
    }

    fn key_for_session(&self, root: &Root) -> Option<SessionKey> {
        let session = self
            .candidate
            .session
            .as_ref()
            .or(self.facts.session.as_ref())?;
        Some(SessionKey {
            provider: root.provider,
            scope: root.scope.clone(),
            id: session.clone(),
        })
    }

    fn generation_changed(&self, stamp: Stamp, file: Option<&mut File>) -> io::Result<bool> {
        let old = self.candidate.stamp;
        if old.identity != stamp.identity || stamp.length < old.length {
            return Ok(true);
        }
        if old != stamp && stamp.length == old.length {
            return Ok(true);
        }
        if (self.key.class.is_single() || self.key.class == SourceClass::ClaudeTask) && old != stamp
        {
            return Ok(true);
        }
        file.map_or(Ok(false), |file| {
            self.overlap.matches(file).map(|equal| !equal)
        })
    }

    fn consume(
        &mut self,
        root: &Root,
        bytes: Range<u64>,
        decoded: Decode,
        materialize: bool,
        records: &mut Vec<Envelope>,
        diagnostics: &mut Diagnostics,
    ) {
        let Range { start, end } = bytes;
        let decoded = match decoded {
            Decode::Drop => return,
            Decode::Unknown => {
                diagnostics.unknown = diagnostics.unknown.saturating_add(1);
                return;
            }
            Decode::Malformed => {
                diagnostics.malformed = diagnostics.malformed.saturating_add(1);
                return;
            }
            Decode::Records(decoded) => decoded,
        };
        if self.key.class == SourceClass::CodexIndex {
            self.advisory_record(decoded);
            return;
        }
        let class = self.key.class;
        let expected = self.candidate.session.as_deref();
        let claimed = decoded.session_id.as_deref();
        let session_conflict = expected
            .zip(claimed)
            .is_some_and(|(left, right)| left != right);
        let lane_conflict = decoded
            .lane_id
            .as_ref()
            .is_some_and(|lane| self.candidate.lane.as_ref() != Some(lane));
        let pid_conflict = self.candidate.pid.is_some_and(|pid| {
            !decoded.records.iter().any(|record| {
                matches!(&record.kind,
                Kind::Lifecycle(event) if event.pid == Some(pid))
            })
        });
        if session_conflict || lane_conflict || pid_conflict {
            if class.is_rollout()
                && session_conflict
                && decoded.records.iter().any(is_session_header)
            {
                self.facts.foreign = true;
            }
            diagnostics.identity_mismatch = diagnostics.identity_mismatch.saturating_add(1);
            return;
        }
        if self.facts.foreign {
            return;
        }
        if class == SourceClass::ClaudePresence {
            self.facts.session.clone_from(&decoded.session_id);
        }
        let Some(session) = self.key_for_session(root) else {
            return;
        };
        if claimed.is_some()
            && (class == SourceClass::ClaudeMain || decoded.records.iter().any(is_session_header))
        {
            self.facts.verified = true;
        }
        for (ordinal, mut record) in decoded.records.into_iter().enumerate() {
            if start >= self.facts.through {
                match &record.kind {
                    Kind::Session(meta) => self.facts.merge_metadata(meta),
                    Kind::Message {
                        role: Role::User,
                        text,
                        ..
                    } if self.facts.prompt.is_none() => {
                        self.facts.prompt = Some(display_title(text));
                    }
                    _ => {}
                }
            }
            if let Kind::ToolCall {
                name,
                call_id: Some(call),
                details,
            } = &record.kind
                && name == "Bash"
                && details.background == Some(true)
                && self.facts.background_calls.len() < 4096
                && class.is_claude_transcript()
            {
                self.facts.background_calls.insert(call.clone());
            }
            if let Kind::ToolResult {
                details,
                call_id: Some(call),
                failed,
                ..
            } = &record.kind
                && let Some(task) = details.task_id.as_ref()
                && *failed != Some(true)
                && self.facts.tasks.len() < 1024
                && class.is_claude_transcript()
            {
                self.facts.tasks.insert(TaskLink {
                    session: session.id.clone(),
                    lane: self.candidate.lane.clone(),
                    call: call.clone(),
                    task: task.clone(),
                });
            }
            if materialize {
                if let Some(task) = &self.candidate.task {
                    record.parent_id = Some(task.call.clone());
                }
                records.push(Envelope {
                    session: session.clone(),
                    lane: self.candidate.lane.clone(),
                    position: Position {
                        source: self.key,
                        generation: self.generation,
                        start,
                        end,
                        ordinal,
                    },
                    record,
                });
            }
        }
        self.facts.through = self.facts.through.max(end);
    }

    fn advisory_record(&mut self, decoded: super::Decoded) {
        let Some(session) = decoded.session_id else {
            return;
        };
        if self.advisory.len() >= INDEX_ROWS && !self.advisory.contains_key(&session) {
            return;
        }
        for record in decoded.records {
            let Kind::Index { title } = record.kind else {
                continue;
            };
            let Some(updated) = record
                .timestamp
                .as_deref()
                .and_then(codex::timestamp_order_key)
            else {
                continue;
            };
            let entry = self.advisory.entry(session.clone()).or_default();
            if entry.updated.is_none_or(|last| updated >= last) {
                entry.title = title.as_deref().map(display_title);
                entry.updated = Some(updated);
            }
        }
    }
}

impl Facts {
    fn merge_metadata(&mut self, metadata: &SessionMetadata) {
        for (to, from) in [
            (&mut self.meta.cwd, &metadata.cwd),
            (&mut self.meta.branch, &metadata.branch),
            (&mut self.meta.version, &metadata.version),
            (&mut self.meta.source, &metadata.source),
            (&mut self.meta.title, &metadata.title),
            (&mut self.meta.fallback_title, &metadata.fallback_title),
        ] {
            if from.is_some() {
                to.clone_from(from);
            }
        }
    }
}

fn display_title(text: &str) -> String {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .trim()
        .chars()
        .take(160)
        .collect()
}

fn is_session_header(record: &Record) -> bool {
    matches!(record.kind, Kind::Session(_)) && record.id.is_some()
}

impl SourceClass {
    fn is_single(self) -> bool {
        matches!(self, Self::ClaudeChildMetadata | Self::ClaudePresence)
    }

    fn is_rollout(self) -> bool {
        matches!(self, Self::CodexRollout | Self::CodexArchive)
    }

    fn is_claude_transcript(self) -> bool {
        matches!(self, Self::ClaudeMain | Self::ClaudeChild)
    }
}

#[derive(Default)]
struct Binding {
    identity: Option<Identity>,
    coverage: Vec<Coverage>,
}

struct Pending {
    key: SourceKey,
    generation: u64,
    tail: Tail,
}

type Locator = (usize, PathBuf);

/// A pull-based runtime scheduler. Drive `tick` and historical reads from a
/// background/blocking worker. Filesystem callbacks enqueue bounded hints.
pub struct Observer {
    roots: Vec<Root>,
    bindings: Vec<Binding>,
    sources: BTreeMap<SourceKey, Source>,
    locations: BTreeMap<Locator, SourceKey>,
    catalog: Vec<CatalogEntry>,
    coverage: Vec<Coverage>,
    watch: Option<NativeWatch>,
    pending: Option<Pending>,
    changes: Vec<Change>,
    next_id: u64,
    next_poll: Instant,
    idle: bool,
    denied: Option<PathBuf>,
}

impl Observer {
    pub fn new(roots: Vec<Root>, mode: WatchMode) -> Result<Self, ObserverError> {
        if roots
            .iter()
            .any(|root| matches!(&root.scope, RootKind::Profile(id) if !valid_id(id)))
        {
            return Err(ObserverError::InvalidProfile);
        }
        let bindings = (0..roots.len()).map(|_| Binding::default()).collect();
        let watch = (mode == WatchMode::Native).then(NativeWatch::new);
        Ok(Self {
            roots,
            bindings,
            sources: BTreeMap::new(),
            locations: BTreeMap::new(),
            catalog: Vec::new(),
            coverage: Vec::new(),
            watch,
            pending: None,
            changes: Vec::new(),
            next_id: 0,
            next_poll: Instant::now(),
            idle: false,
            denied: None,
        })
    }

    pub fn catalog(&self) -> &[CatalogEntry] {
        &self.catalog
    }

    pub fn coverage(&self) -> &[Coverage] {
        &self.coverage
    }

    pub fn watching(&self) -> bool {
        self.watch
            .as_ref()
            .is_some_and(|watch| !watch.watched.is_empty())
    }

    pub fn set_idle(&mut self, idle: bool) {
        if self.idle && !idle {
            self.next_poll = Instant::now();
        }
        self.idle = idle;
    }

    #[cfg(feature = "dev-fixtures")]
    pub fn deny_directory_for_fixture(&mut self, path: Option<PathBuf>) {
        self.denied = path.as_deref().map(local::path_key);
    }

    /// Force a poll, independent of the native watch backend.
    pub fn reconcile(&mut self) -> Vec<Change> {
        let now = Instant::now();
        self.next_poll = now
            + if self.idle {
                IDLE_POLL_INTERVAL
            } else {
                POLL_INTERVAL
            };
        self.scan(None, now);
        std::mem::take(&mut self.changes)
    }

    /// Process ready native hints and the independent reconciliation deadline.
    pub fn tick(&mut self) -> Vec<Change> {
        let now = Instant::now();
        let due = self
            .watch
            .as_mut()
            .and_then(|watch| watch.due(now, &self.roots));
        if now >= self.next_poll {
            return self.reconcile();
        }
        if let Some(scope) = due {
            self.scan(scope.as_ref(), now);
        }
        std::mem::take(&mut self.changes)
    }

    fn scan(&mut self, scope: Option<&BTreeSet<usize>>, now: Instant) {
        let eligible = eligible_roots(&self.roots);
        if let Some(watch) = &mut self.watch {
            watch.start(now);
        }
        let mut covered = BTreeSet::new();
        for (index, result) in eligible {
            let root = &self.roots[index];
            let scoped = scope.is_none_or(|scope| scope.contains(&index));
            let identity = result.as_ref().ok().map(|directory| directory.identity);
            if !scoped && self.bindings[index].identity == identity {
                continue;
            }
            covered.insert(index);
            let mut watch = self.watch.take();
            let (candidates, coverage) = match result {
                Ok(directory) => {
                    let tasks = if root.layout == Layout::Tasks {
                        self.scoped_tasks(&root.scope)
                    } else {
                        BTreeSet::new()
                    };
                    let scan = Scan::run(
                        &directory,
                        root,
                        |directory| {
                            if let Some(watch) = &mut watch {
                                watch.register(index, directory, now);
                            }
                        },
                        self.denied.as_deref(),
                        &tasks,
                    );
                    (scan.sources, scan.coverage)
                }
                Err(state) => (
                    Vec::new(),
                    vec![Coverage {
                        provider: root.provider,
                        scope: root.scope.clone(),
                        class: None,
                        state,
                    }],
                ),
            };
            self.watch = watch;
            self.bindings[index] = Binding { identity, coverage };
            self.sync_sources(index, candidates);
        }
        if let Some(watch) = &mut self.watch {
            watch.finish(&covered);
        }
        self.probe();
        self.coverage = self
            .bindings
            .iter()
            .flat_map(|binding| binding.coverage.clone())
            .collect();
        self.rebuild_catalog();
    }

    fn scoped_tasks(&self, scope: &RootKind) -> BTreeSet<TaskLink> {
        self.sources
            .values()
            .filter(|source| {
                let root = &self.roots[source.key.root];
                root.provider == Provider::Claude
                    && &root.scope == scope
                    && source.key.class.is_claude_transcript()
            })
            .flat_map(|source| verified_tasks(&source.facts).cloned())
            .take(1024)
            .collect()
    }

    fn sync_sources(&mut self, index: usize, candidates: Vec<Candidate>) {
        let mut retained = BTreeSet::new();
        for candidate in candidates {
            let location = (index, local::path_key(&candidate.relative));
            if let Some(&key) = self.locations.get(&location) {
                retained.insert(key);
                self.refresh(key, candidate);
            } else {
                let serial = self.serial();
                let key = SourceKey {
                    class: candidate.class,
                    root: index,
                    serial,
                };
                self.locations.insert(location, key);
                self.sources
                    .insert(key, Source::new(key, candidate, serial));
                self.changes.push(Change::Added {
                    source: key,
                    generation: serial,
                });
                retained.insert(key);
            }
        }
        self.locations.retain(|(root, _), key| {
            if *root != index || retained.contains(key) {
                return true;
            }
            if let Some(source) = self.sources.remove(key) {
                self.changes.push(Change::Invalidated {
                    source: *key,
                    generation: source.generation,
                });
            }
            false
        });
    }

    fn serial(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn refresh(&mut self, key: SourceKey, candidate: Candidate) {
        let old = &self.sources[&key];
        if candidate.stamp == old.candidate.stamp && candidate.task == old.candidate.task {
            return;
        }
        let mut file = if candidate.stamp.length > old.candidate.stamp.length
            && key.class != SourceClass::CodexWriter
        {
            self.open(key.root, &candidate.relative, true)
                .ok()
                .map(|(file, _)| file)
        } else {
            None
        };
        let replaced = old
            .generation_changed(candidate.stamp, file.as_mut())
            .unwrap_or(true)
            || old.candidate.task != candidate.task;
        if replaced {
            let generation = self.serial();
            let old = self
                .sources
                .insert(key, Source::new(key, candidate, generation))
                .expect("existing source");
            self.changes.extend([
                Change::Invalidated {
                    source: key,
                    generation: old.generation,
                },
                Change::Added {
                    source: key,
                    generation,
                },
            ]);
        } else {
            let source = self.sources.get_mut(&key).expect("existing source");
            source.candidate = candidate;
            source.needs_probe = !matches!(
                key.class,
                SourceClass::CodexWriter | SourceClass::ClaudeTask
            );
            self.changes.push(Change::Updated {
                source: key,
                generation: source.generation,
            });
        }
    }

    fn open(
        &self,
        index: usize,
        relative: &Path,
        bytes: bool,
    ) -> Result<(File, Stamp), ObserverError> {
        let root = Directory::root(&self.roots[index].path)?;
        if self.bindings[index].identity != Some(root.identity) {
            return Err(ObserverError::Source(SourceState::Unavailable));
        }
        if self
            .denied
            .as_ref()
            .is_some_and(|denied| local::path_key(&root.path.join(relative)).starts_with(denied))
        {
            return Err(ObserverError::Source(SourceState::Denied));
        }
        let dir = root.descendant(relative.parent().unwrap_or_else(|| Path::new("")))?;
        let name = relative
            .file_name()
            .ok_or(ObserverError::Source(SourceState::Rejected))?;
        let (file, identity, _) = dir.open(name, false, bytes)?;
        let stamp = Stamp::new(&file, identity)?;
        Ok((file, stamp))
    }

    fn probe(&mut self) {
        let mut candidates: Vec<_> = self
            .sources
            .values()
            .filter(|source| source.needs_probe)
            .map(|source| {
                (
                    probe_priority(source.key.class),
                    source.candidate.stamp.modified,
                    source.key,
                )
            })
            .collect();
        candidates.sort_unstable_by(|left, right| right.cmp(left));
        for (_, _, key) in candidates.into_iter().take(CATALOG_PROBES) {
            let source = &self.sources[&key];
            let result = self.open(key.root, &source.candidate.relative, true);
            let Ok((mut file, stamp)) = result else {
                continue;
            };
            if stamp != source.candidate.stamp {
                continue;
            }
            let source = self.sources.get_mut(&key).expect("catalog source");
            let root = &self.roots[key.root];
            let previous = source.facts.clone();
            let advisory = std::mem::take(&mut source.advisory);
            let result = probe_content(&mut file, stamp.length, source, root)
                .and_then(|()| stable_overlap(&mut file, stamp));
            if let Ok(overlap) = result {
                source.overlap = overlap;
                source.needs_probe = false;
            } else {
                source.facts = previous;
                source.advisory = advisory;
            }
        }
    }

    pub fn read(&mut self, key: &SourceKey, start: u64) -> Result<Page, ObserverError> {
        self.read_inner(*key, None, start)
    }

    /// Use the previous page's generation with a saved byte cursor.
    pub fn read_generation(
        &mut self,
        key: &SourceKey,
        generation: u64,
        start: u64,
    ) -> Result<Page, ObserverError> {
        self.read_inner(*key, Some(generation), start)
    }

    fn read_inner(
        &mut self,
        key: SourceKey,
        expected: Option<u64>,
        start: u64,
    ) -> Result<Page, ObserverError> {
        let source = self
            .sources
            .get(&key)
            .ok_or(ObserverError::Source(SourceState::Missing))?;
        if matches!(
            key.class,
            SourceClass::CodexWriter | SourceClass::CodexIndex
        ) {
            return Err(ObserverError::Source(SourceState::Rejected));
        }
        if let Some(task) = &source.candidate.task {
            self.check_task(key.root, task)?;
        }
        let (mut file, stamp) = self.open(key.root, &source.candidate.relative, true)?;
        if source.generation_changed(stamp, Some(&mut file))? {
            let generation = self.serial();
            let source = self.sources.get_mut(&key).expect("validated source");
            self.changes.extend([
                Change::Invalidated {
                    source: key,
                    generation: source.generation,
                },
                Change::Added {
                    source: key,
                    generation,
                },
            ]);
            source.generation = generation;
            source.candidate.stamp = stamp;
            source.facts = Facts::default();
            source.overlap = Overlap::default();
            source.needs_probe = true;
            self.rebuild_catalog();
            if start != 0 {
                return Err(ObserverError::StaleGeneration);
            }
        }
        let source = self.sources.get_mut(&key).expect("validated source");
        if expected.is_some_and(|generation| generation != source.generation) {
            return Err(ObserverError::StaleGeneration);
        }
        let root = &self.roots[key.root];
        if source.facts.foreign {
            return Err(ObserverError::Source(SourceState::Rejected));
        }
        let mut page = Page {
            generation: source.generation,
            next: start,
            more: false,
            records: Vec::new(),
            diagnostics: Diagnostics::default(),
        };
        let overlap = if key.class.is_single() || key.class == SourceClass::ClaudeTask {
            if start == 0 {
                let (end, outcome) =
                    single(&mut file, stamp.length, key.class, &mut page.diagnostics)?;
                let overlap = stable_overlap(&mut file, stamp)?;
                page.next = end;
                source.consume(
                    root,
                    0..end,
                    outcome,
                    true,
                    &mut page.records,
                    &mut page.diagnostics,
                );
                overlap
            } else {
                stable_overlap(&mut file, stamp)?
            }
        } else {
            let mut tail = self
                .pending
                .take()
                .filter(|pending| {
                    pending.key == key
                        && pending.generation == source.generation
                        && pending.tail.position() == start
                })
                .map_or_else(|| Tail::from_offset(start), |pending| pending.tail);
            let limit = tail.physical().saturating_add(READ_BUDGET as u64);
            let frames = loop {
                let budget = limit
                    .saturating_sub(tail.physical())
                    .min((tail::CHUNK * 16) as u64);
                let frames = tail
                    .read(&mut file, stamp.length, budget as usize)
                    .map_err(|error| {
                        if error.kind() == io::ErrorKind::InvalidInput {
                            ObserverError::InvalidCursor
                        } else {
                            error.into()
                        }
                    })?;
                if !frames.is_empty() || tail.physical() >= stamp.length.min(limit) {
                    break frames;
                }
            };
            let overlap = stable_overlap(&mut file, stamp)?;
            page.next = tail.position();
            page.more = tail.physical() < stamp.length;
            if tail.physical() != tail.position() {
                self.pending = Some(Pending {
                    key,
                    generation: source.generation,
                    tail,
                });
            }
            for frame in frames {
                consume_frame(
                    source,
                    root,
                    frame,
                    true,
                    &mut page.records,
                    &mut page.diagnostics,
                );
            }
            if source.facts.foreign {
                page.records.clear();
            }
            overlap
        };
        if source.candidate.stamp != stamp {
            self.changes.push(Change::Updated {
                source: key,
                generation: source.generation,
            });
            source.candidate.stamp = stamp;
        }
        source.overlap = overlap;
        self.rebuild_catalog();
        Ok(page)
    }

    fn check_task(&self, root: usize, task: &TaskLink) -> Result<(), ObserverError> {
        let scope = &self.roots[root].scope;
        let mut matches = self.sources.values().filter(|source| {
            &self.roots[source.key.root].scope == scope
                && source.facts.tasks.contains(task)
                && source.facts.background_calls.contains(&task.call)
        });
        let source = matches
            .next()
            .ok_or(ObserverError::Source(SourceState::Rejected))?;
        if matches.next().is_some() {
            return Err(ObserverError::Source(SourceState::Rejected));
        }
        let (mut file, stamp) = self.open(source.key.root, &source.candidate.relative, true)?;
        if source.generation_changed(stamp, Some(&mut file))? {
            return Err(ObserverError::StaleGeneration);
        }
        Ok(())
    }

    fn rebuild_catalog(&mut self) {
        let mut sessions = BTreeMap::<SessionKey, Vec<&Source>>::new();
        let mut indexes = BTreeMap::new();
        for source in self.sources.values().filter(|source| !source.facts.foreign) {
            let root = &self.roots[source.key.root];
            if source.key.class == SourceClass::CodexIndex {
                indexes.insert(&root.scope, &source.advisory);
            } else if let Some(session) = source.key_for_session(root) {
                sessions.entry(session).or_default().push(source);
            }
        }
        self.catalog = sessions
            .into_iter()
            .filter_map(|(key, mut sources)| {
                let is_history = |source: &&Source| {
                    !matches!(
                        source.key.class,
                        SourceClass::CodexWriter | SourceClass::ClaudeTask
                    )
                };
                if !sources.iter().any(is_history) {
                    return None;
                }
                sources.sort_unstable_by(|a, b| {
                    catalog_priority(a.key.class)
                        .cmp(&catalog_priority(b.key.class))
                        .then_with(|| b.candidate.stamp.modified.cmp(&a.candidate.stamp.modified))
                        .then_with(|| a.candidate.relative.cmp(&b.candidate.relative))
                });
                let advisory = (key.provider == Provider::Codex)
                    .then(|| indexes.get(&key.scope))
                    .flatten()
                    .and_then(|index| index.get(&key.id));
                let main = sources.iter().copied().filter(is_history);
                let title = advisory
                    .and_then(|entry| entry.title.clone())
                    .or_else(|| {
                        main.clone().find_map(|source| {
                            source.facts.meta.title.as_deref().map(display_title)
                        })
                    })
                    .or_else(|| main.clone().find_map(|source| source.facts.prompt.clone()))
                    .or_else(|| {
                        main.clone().find_map(|source| {
                            source
                                .facts
                                .meta
                                .fallback_title
                                .as_deref()
                                .map(display_title)
                        })
                    });
                let updated = main
                    .clone()
                    .filter_map(|source| source.candidate.stamp.modified)
                    .chain(
                        advisory
                            .and_then(|entry| entry.updated)
                            .and_then(system_time),
                    )
                    .max();
                let cwd = main
                    .clone()
                    .find_map(|source| source.facts.meta.cwd.clone());
                let branch = main
                    .clone()
                    .find_map(|source| source.facts.meta.branch.clone());
                let version = main
                    .clone()
                    .find_map(|source| source.facts.meta.version.clone());
                let provenance = main
                    .clone()
                    .find_map(|source| source.facts.meta.source.clone());
                let external = main.clone().any(|source| source.facts.verified);
                let writer_marker = sources
                    .iter()
                    .any(|source| source.key.class == SourceClass::CodexWriter)
                    && sources
                        .iter()
                        .any(|source| source.key.class == SourceClass::CodexRollout);
                let mut seen = BTreeSet::new();
                let sources = sources
                    .into_iter()
                    .filter(|source| {
                        let class = source.key.class;
                        match class {
                            SourceClass::CodexWriter => writer_marker,
                            SourceClass::CodexRollout | SourceClass::CodexArchive => {
                                seen.insert((SourceClass::CodexRollout, None))
                            }
                            SourceClass::ClaudePresence | SourceClass::ClaudeTask => true,
                            _ => seen.insert((class, source.candidate.lane.clone())),
                        }
                    })
                    .map(|source| source.key)
                    .collect();
                Some(CatalogEntry {
                    key,
                    title,
                    cwd,
                    branch,
                    version,
                    source: provenance,
                    updated,
                    writer_marker,
                    external,
                    sources,
                })
            })
            .collect();
        self.catalog.sort_unstable_by(|left, right| {
            right
                .updated
                .cmp(&left.updated)
                .then_with(|| left.key.cmp(&right.key))
        });
    }
}

fn verified_tasks(facts: &Facts) -> impl Iterator<Item = &TaskLink> {
    facts
        .tasks
        .iter()
        .filter(|link| facts.background_calls.contains(&link.call))
}

fn eligible_roots(roots: &[Root]) -> Vec<(usize, Result<Arc<Directory>, SourceState>)> {
    let mut results =
        Vec::<(usize, Result<Arc<Directory>, SourceState>)>::with_capacity(roots.len());
    let mut claimed = Vec::<(usize, PathBuf)>::new();
    for layout in [
        Layout::Home,
        Layout::History,
        Layout::Archive,
        Layout::Tasks,
    ] {
        for (index, root) in roots
            .iter()
            .enumerate()
            .filter(|(_, root)| root.layout == layout)
        {
            let path = local::path_key(&root.path);
            let same_profile =
                |other: &Root| root.provider == other.provider && root.scope == other.scope;
            let home = claimed.iter().find_map(|(other, home_path)| {
                (roots[*other].layout == Layout::Home
                    && same_profile(&roots[*other])
                    && (layout == Layout::Tasks || path == *home_path))
                    .then_some(*other)
            });
            let duplicate = claimed.iter().any(|(other, sibling)| {
                (roots[*other].layout == layout && same_profile(&roots[*other]))
                    || (!(layout == Layout::Archive && home == Some(*other))
                        && (path.starts_with(sibling) || sibling.starts_with(&path)))
            });
            let auxiliary = matches!(layout, Layout::Archive | Layout::Tasks);
            if !local::absolute(&root.path) || duplicate || (auxiliary && home.is_none()) {
                results.push((index, Err(SourceState::Rejected)));
                continue;
            }
            // Keep the scope reserved through inaccessible and missing roots.
            claimed.push((index, path));
            let home_binding = home
                .and_then(|home| results.iter().find(|(index, _)| *index == home))
                .and_then(|(_, result)| result.as_ref().ok());
            let result = if auxiliary && home_binding.is_none() {
                Err(SourceState::Unavailable)
            } else {
                Directory::root(&root.path)
                    .map_err(|error| SourceState::from_io(&error))
                    .and_then(|dir| {
                        let collision = results.iter().any(|(other, candidate)| {
                            !(layout == Layout::Archive && home == Some(*other))
                                && candidate
                                    .as_ref()
                                    .is_ok_and(|sibling| dir.identity == sibling.identity)
                        });
                        if collision
                            || (layout == Layout::Archive
                                && home_binding.is_some_and(|home| home.identity != dir.identity))
                        {
                            Err(SourceState::Rejected)
                        } else {
                            Ok(dir)
                        }
                    })
            };
            results.push((index, result));
        }
    }
    results
}

fn catalog_priority(class: SourceClass) -> u8 {
    match class {
        SourceClass::ClaudeMain | SourceClass::CodexRollout => 0,
        SourceClass::CodexArchive | SourceClass::ClaudePresence => 1,
        SourceClass::ClaudeChildMetadata => 2,
        _ => 3,
    }
}

fn probe_priority(class: SourceClass) -> u8 {
    match class {
        SourceClass::CodexIndex => 3,
        SourceClass::ClaudePresence => 2,
        SourceClass::ClaudeMain | SourceClass::CodexRollout | SourceClass::CodexArchive => 1,
        _ => 0,
    }
}

fn system_time((seconds, nanos): (i64, u32)) -> Option<SystemTime> {
    if seconds < 0 {
        UNIX_EPOCH
            .checked_sub(Duration::from_secs(seconds.unsigned_abs()))?
            .checked_add(Duration::from_nanos(u64::from(nanos)))
    } else {
        UNIX_EPOCH.checked_add(Duration::new(seconds as u64, nanos))
    }
}

fn decode(class: SourceClass, bytes: &[u8]) -> Decode {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Decode::Malformed;
    };
    if text.trim().is_empty() {
        return Decode::Drop;
    }
    let Ok(value) = serde_json::from_str(text) else {
        return Decode::Malformed;
    };
    match class {
        SourceClass::CodexRollout | SourceClass::CodexArchive | SourceClass::CodexIndex => {
            codex::decode(class, value)
        }
        _ => claude::decode(class, value),
    }
}

fn single(
    file: &mut File,
    length: u64,
    class: SourceClass,
    diagnostics: &mut Diagnostics,
) -> io::Result<(u64, Decode)> {
    if class == SourceClass::ClaudeTask {
        let body = tail::prefix(file, TASK_PREFIX)?;
        return Ok((body.len() as u64, claude::startup(&body)));
    }
    if length > METADATA_LIMIT as u64 {
        diagnostics.oversized = diagnostics.oversized.saturating_add(1);
        return Ok((length, Decode::Drop));
    }
    let body = tail::prefix(file, length as usize)?;
    let value = body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&body);
    Ok((body.len() as u64, decode(class, value)))
}

fn consume_frame(
    source: &mut Source,
    root: &Root,
    Framed { start, end, frame }: Framed,
    materialize: bool,
    records: &mut Vec<Envelope>,
    diagnostics: &mut Diagnostics,
) {
    let decoded = match frame {
        Frame::Line(line) => decode(source.key.class, &line),
        Frame::Oversized => {
            diagnostics.oversized = diagnostics.oversized.saturating_add(1);
            return;
        }
    };
    source.consume(root, start..end, decoded, materialize, records, diagnostics);
}

fn probe_content(file: &mut File, length: u64, source: &mut Source, root: &Root) -> io::Result<()> {
    let mut diagnostics = Diagnostics::default();
    let class = source.key.class;
    if class.is_single() {
        let (end, outcome) = single(file, length, class, &mut diagnostics)?;
        source.consume(
            root,
            0..end,
            outcome,
            false,
            &mut Vec::new(),
            &mut diagnostics,
        );
    } else if class == SourceClass::CodexIndex {
        let start = tail::recent_start(file, length, 4 * 1024 * 1024)?;
        probe_range(file, source, root, start..length)?;
    } else if class != SourceClass::ClaudeTask {
        let window = tail::CHUNK as u64;
        let end = window.min(length);
        if source.facts.through < end {
            probe_range(file, source, root, 0..end)?;
        }
        if length > end {
            let start = tail::recent_start(file, length, window)?;
            probe_range(file, source, root, start..length)?;
        }
    }
    Ok(())
}

fn probe_range(
    file: &mut File,
    source: &mut Source,
    root: &Root,
    range: Range<u64>,
) -> io::Result<()> {
    let mut tail = Tail::from_offset(range.start);
    let mut diagnostics = Diagnostics::default();
    while tail.physical() < range.end {
        for frame in tail.read(file, range.end, tail::CHUNK)? {
            consume_frame(
                source,
                root,
                frame,
                false,
                &mut Vec::new(),
                &mut diagnostics,
            );
        }
    }
    Ok(())
}

fn stable_overlap(file: &mut File, stamp: Stamp) -> io::Result<Overlap> {
    let mut overlap = Overlap::default();
    overlap.record(file, stamp.length)?;
    if Stamp::new(file, stamp.identity)? != stamp {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    Ok(overlap)
}

struct Hints {
    tx: SyncSender<Option<Vec<PathBuf>>>,
    rx: Receiver<Option<Vec<PathBuf>>>,
    overflow: Arc<AtomicBool>,
}

struct Registration {
    identity: Identity,
    root: usize,
    seen: bool,
}

struct NativeWatch {
    backend: Option<RecommendedWatcher>,
    hints: Hints,
    watched: BTreeMap<PathBuf, Registration>,
    retry: Instant,
    failed: BTreeMap<PathBuf, Instant>,
    dirty: BTreeSet<usize>,
    rescan: bool,
    reconcile_at: Option<Instant>,
}

impl NativeWatch {
    fn new() -> Self {
        let (tx, rx) = sync_channel(128);
        Self {
            backend: None,
            hints: Hints {
                tx,
                rx,
                overflow: Arc::default(),
            },
            watched: BTreeMap::new(),
            retry: Instant::now(),
            failed: BTreeMap::new(),
            dirty: BTreeSet::new(),
            rescan: false,
            reconcile_at: None,
        }
    }

    fn start(&mut self, now: Instant) {
        if self.backend.is_none() && now >= self.retry {
            let tx = self.hints.tx.clone();
            let overflow = Arc::clone(&self.hints.overflow);
            self.backend = notify::recommended_watcher(move |result: notify::Result<Event>| {
                let hint = match result {
                    Ok(event) if matches!(event.kind, EventKind::Access(_)) => return,
                    Ok(event)
                        if !event.need_rescan()
                            && !event.paths.is_empty()
                            && event.paths.len() <= 32 =>
                    {
                        Some(event.paths)
                    }
                    _ => None,
                };
                if tx.try_send(hint).is_err() {
                    overflow.store(true, Ordering::Release);
                }
            })
            .ok();
            self.retry = now + WATCH_RETRY;
        }
        for registration in self.watched.values_mut() {
            registration.seen = false;
        }
    }

    fn register(&mut self, root: usize, directory: &Directory, now: Instant) {
        let Some(backend) = &mut self.backend else {
            return;
        };
        let path = &directory.path;
        if let Some(registration) = self.watched.get_mut(path) {
            if registration.identity == directory.identity {
                registration.seen = true;
                return;
            }
            let _ = backend.unwatch(path);
            self.watched.remove(path);
        }
        if self.failed.get(path).is_some_and(|retry| now < *retry) {
            return;
        }
        if backend.watch(path, RecursiveMode::NonRecursive).is_ok() {
            self.failed.remove(path);
            self.watched.insert(
                path.clone(),
                Registration {
                    identity: directory.identity,
                    root,
                    seen: true,
                },
            );
        } else {
            self.failed.insert(path.clone(), now + WATCH_RETRY);
        }
    }

    fn finish(&mut self, covered: &BTreeSet<usize>) {
        if let Some(backend) = &mut self.backend {
            self.watched.retain(|path, registration| {
                let retain = registration.seen || !covered.contains(&registration.root);
                if !retain {
                    let _ = backend.unwatch(path);
                }
                retain
            });
        }
    }

    fn due(&mut self, now: Instant, roots: &[Root]) -> Option<Option<BTreeSet<usize>>> {
        if self.hints.overflow.swap(false, Ordering::AcqRel) {
            self.rescan = true;
        }
        for hint in self.hints.rx.try_iter().take(128) {
            match hint {
                Some(paths) => {
                    for path in paths {
                        let path = local::path_key(&path);
                        self.dirty
                            .extend(roots.iter().enumerate().filter_map(|(index, root)| {
                                path.starts_with(local::path_key(&root.path))
                                    .then_some(index)
                            }));
                    }
                }
                None => {
                    self.rescan = true;
                    self.backend = None;
                    self.watched.clear();
                    self.retry = now + WATCH_RETRY;
                }
            }
        }
        if self.rescan || !self.dirty.is_empty() {
            self.reconcile_at.get_or_insert(now + HINT_DELAY);
        }
        if self.reconcile_at.is_some_and(|deadline| now >= deadline) {
            self.reconcile_at = None;
            let dirty = std::mem::take(&mut self.dirty);
            return Some((!std::mem::take(&mut self.rescan)).then_some(dirty));
        }
        None
    }
}
