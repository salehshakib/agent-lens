use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use super::local::{self, Directory};
use super::tail::Stamp;
use super::{Provider, SourceClass, uuid, valid_id};

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum RootKind {
    Default,
    Profile(String),
    Observation(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Layout {
    Home,
    History,
    Archive,
    Tasks,
}

/// A caller-approved provider home or independently approved observation location.
pub struct Root {
    pub(super) provider: Provider,
    pub(super) scope: RootKind,
    pub(super) path: PathBuf,
    pub(super) layout: Layout,
}

impl Root {
    /// Resolve the default home without opening it. The caller supplies its own
    /// OS home and optional runtime-visible provider override.
    pub fn default_home(provider: Provider, os_home: &Path, override_home: Option<&Path>) -> Self {
        let name = match provider {
            Provider::Claude => ".claude",
            Provider::Codex => ".codex",
        };
        Self {
            provider,
            scope: RootKind::Default,
            path: override_home
                .filter(|path| !path.as_os_str().is_empty())
                .map_or_else(|| os_home.join(name), Path::to_path_buf),
            layout: Layout::Home,
        }
    }

    /// Resolve the OS home and CLI override from process environment variables.
    /// This does not open or enumerate any directory.
    pub fn environment_default(provider: Provider) -> Option<Self> {
        let variable = match provider {
            Provider::Claude => "CLAUDE_CONFIG_DIR",
            Provider::Codex => "CODEX_HOME",
        };
        let override_home = std::env::var_os(variable).filter(|value| !value.is_empty());
        let home = std::env::home_dir();
        if home.is_none() && override_home.is_none() {
            return None;
        }
        Some(Self::default_home(
            provider,
            home.as_deref().unwrap_or_else(|| Path::new("")),
            override_home.as_deref().map(Path::new),
        ))
    }

    pub fn profile(
        provider: Provider,
        profile: impl Into<String>,
        path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            provider,
            scope: RootKind::Profile(profile.into()),
            path: path.into(),
            layout: Layout::Home,
        }
    }

    /// Approve a projects or sessions tree directly, without profile metadata.
    pub fn observation(provider: Provider, path: impl Into<PathBuf>) -> Self {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let path = path.into();
        let mut hasher = DefaultHasher::new();
        local::path_key(&path).hash(&mut hasher);
        Self {
            provider,
            scope: RootKind::Observation(hasher.finish()),
            path,
            layout: Layout::History,
        }
    }

    pub fn archive(profile: impl Into<String>, home: impl Into<PathBuf>) -> Self {
        Self {
            provider: Provider::Codex,
            scope: RootKind::Profile(profile.into()),
            path: home.into(),
            layout: Layout::Archive,
        }
    }

    pub fn default_archive(home: impl Into<PathBuf>) -> Self {
        Self {
            provider: Provider::Codex,
            scope: RootKind::Default,
            path: home.into(),
            layout: Layout::Archive,
        }
    }

    pub fn claude_tasks(profile: impl Into<String>, root: impl Into<PathBuf>) -> Self {
        Self {
            provider: Provider::Claude,
            scope: RootKind::Profile(profile.into()),
            path: root.into(),
            layout: Layout::Tasks,
        }
    }

    pub fn default_claude_tasks(root: impl Into<PathBuf>) -> Self {
        Self {
            provider: Provider::Claude,
            scope: RootKind::Default,
            path: root.into(),
            layout: Layout::Tasks,
        }
    }

    pub fn provider(&self) -> Provider {
        self.provider
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Estimate distinct sessions using names and file attributes only.
    pub fn estimate_sessions(&self) -> usize {
        let Ok(base) = Directory::root(&self.path) else {
            return 0;
        };
        let mut scan = Scan::new(&base, self, |_| {}, None);
        match self.provider {
            Provider::Claude => {
                if let Some(projects) = scan.directory(&base, "projects", SourceClass::ClaudeMain) {
                    scan.claude_projects(&projects, false);
                }
            }
            Provider::Codex => {
                if let Some(sessions) = scan.directory(&base, "sessions", SourceClass::CodexRollout)
                {
                    scan.codex_rollouts(&sessions);
                }
                if let Some(archive) =
                    scan.directory(&base, "archived_sessions", SourceClass::CodexArchive)
                {
                    scan.rollout_leaves(&archive, SourceClass::CodexArchive);
                }
            }
        }
        scan.sources
            .into_iter()
            .filter_map(|candidate| candidate.session)
            .collect::<BTreeSet<_>>()
            .len()
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SessionKey {
    pub provider: Provider,
    pub scope: RootKind,
    pub id: String,
}

/// Opaque reference to an approved file class. It carries no filesystem path.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SourceKey {
    pub class: SourceClass,
    pub(super) root: usize,
    pub(super) serial: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceState {
    Ready,
    Missing,
    Denied,
    Rejected,
    Unavailable,
}

impl SourceState {
    pub(super) fn from_io(error: &io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::Missing,
            io::ErrorKind::PermissionDenied => Self::Denied,
            io::ErrorKind::InvalidInput | io::ErrorKind::NotADirectory => Self::Rejected,
            _ => Self::Unavailable,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Coverage {
    pub provider: Provider,
    pub scope: RootKind,
    pub class: Option<SourceClass>,
    pub state: SourceState,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatalogEntry {
    pub key: SessionKey,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub branch: Option<String>,
    pub version: Option<String>,
    pub source: Option<String>,
    pub updated: Option<SystemTime>,
    pub writer_marker: bool,
    pub external: bool,
    pub sources: Vec<SourceKey>,
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct TaskLink {
    pub session: String,
    pub lane: Option<String>,
    pub task: String,
    pub call: String,
}

pub(super) struct Candidate {
    pub relative: PathBuf,
    pub class: SourceClass,
    pub stamp: Stamp,
    pub session: Option<String>,
    pub lane: Option<String>,
    pub pid: Option<u32>,
    pub task: Option<TaskLink>,
}

pub(super) struct Scan<'a, F> {
    base: &'a Arc<Directory>,
    root: &'a Root,
    watch: F,
    denied: Option<&'a Path>,
    pub sources: Vec<Candidate>,
    pub coverage: Vec<Coverage>,
}

impl<'a, F: FnMut(&Directory)> Scan<'a, F> {
    fn new(base: &'a Arc<Directory>, root: &'a Root, watch: F, denied: Option<&'a Path>) -> Self {
        Self {
            base,
            root,
            watch,
            denied,
            sources: Vec::new(),
            coverage: Vec::new(),
        }
    }

    pub fn run(
        base: &'a Arc<Directory>,
        root: &'a Root,
        watch: F,
        denied: Option<&'a Path>,
        tasks: &BTreeSet<TaskLink>,
    ) -> Self {
        let mut scan = Self::new(base, root, watch, denied);
        if scan.denied_directory(base) {
            scan.report(None, SourceState::Denied);
            return scan;
        }
        (scan.watch)(base);
        scan.report(None, SourceState::Ready);
        match (root.provider, root.layout) {
            (Provider::Claude, Layout::Home) => {
                if let Some(projects) = scan.directory(base, "projects", SourceClass::ClaudeMain) {
                    scan.claude_projects(&projects, true);
                }
                if let Some(markers) = scan.directory(base, "sessions", SourceClass::ClaudePresence)
                {
                    scan.claude_presence(&markers);
                }
            }
            (Provider::Claude, Layout::History) => scan.claude_projects(base, true),
            (Provider::Claude, Layout::Tasks) => scan.claude_tasks(base, tasks),
            (Provider::Codex, Layout::Home) => {
                if let Some(sessions) = scan.directory(base, "sessions", SourceClass::CodexRollout)
                {
                    scan.codex_rollouts(&sessions);
                }
                if let Some(markers) =
                    scan.directory(base, "thread-writer-locks", SourceClass::CodexWriter)
                {
                    scan.codex_markers(&markers);
                }
                scan.file(
                    base,
                    OsStr::new("session_index.jsonl"),
                    SourceClass::CodexIndex,
                    None,
                    None,
                );
            }
            (Provider::Codex, Layout::History) => scan.codex_rollouts(base),
            (Provider::Codex, Layout::Archive) => {
                if let Some(archive) =
                    scan.directory(base, "archived_sessions", SourceClass::CodexArchive)
                {
                    scan.rollout_leaves(&archive, SourceClass::CodexArchive);
                }
            }
            _ => unreachable!("root layouts are chosen by constructors"),
        }
        scan
    }

    fn report(&mut self, class: Option<SourceClass>, state: SourceState) {
        let coverage = Coverage {
            provider: self.root.provider,
            scope: self.root.scope.clone(),
            class,
            state,
        };
        if !self.coverage.contains(&coverage) {
            self.coverage.push(coverage);
        }
    }

    fn denied_directory(&self, directory: &Directory) -> bool {
        self.denied
            .is_some_and(|path| local::path_key(&directory.path) == path)
    }

    fn directory(
        &mut self,
        parent: &Arc<Directory>,
        name: impl AsRef<OsStr>,
        class: SourceClass,
    ) -> Option<Arc<Directory>> {
        match parent.child(name.as_ref()) {
            Ok(directory) if !self.denied_directory(&directory) => Some(directory),
            Ok(_) => {
                self.report(Some(class), SourceState::Denied);
                None
            }
            Err(error) => {
                self.report(Some(class), SourceState::from_io(&error));
                None
            }
        }
    }

    fn names(&mut self, dir: &Directory, class: SourceClass) -> Vec<String> {
        (self.watch)(dir);
        match dir.entries() {
            Ok(names) => {
                self.report(Some(class), SourceState::Ready);
                names
                    .into_iter()
                    .filter(|name| local::segment(name))
                    .filter_map(|name| name.into_string().ok())
                    .collect()
            }
            Err(error) => {
                self.report(Some(class), SourceState::from_io(&error));
                Vec::new()
            }
        }
    }

    fn file(
        &mut self,
        dir: &Directory,
        name: &OsStr,
        class: SourceClass,
        session: Option<String>,
        lane: Option<String>,
    ) -> Option<&mut Candidate> {
        let result = dir
            .open(name, false, false)
            .and_then(|(file, identity, path)| {
                let relative = path
                    .strip_prefix(&self.base.path)
                    .map_err(|_| local::rejected())?;
                let stamp = Stamp::new(&file, identity)?;
                Ok(Candidate {
                    relative: relative.to_owned(),
                    class,
                    stamp,
                    session,
                    lane,
                    pid: None,
                    task: None,
                })
            });
        match result {
            Ok(candidate) => {
                self.report(Some(class), SourceState::Ready);
                self.sources.push(candidate);
                self.sources.last_mut()
            }
            Err(error) => {
                self.report(Some(class), SourceState::from_io(&error));
                None
            }
        }
    }

    fn claude_projects(&mut self, projects: &Arc<Directory>, include_children: bool) {
        for name in self
            .names(projects, SourceClass::ClaudeMain)
            .into_iter()
            .filter(|name| slug(name))
        {
            let Some(bucket) = self.directory(projects, name, SourceClass::ClaudeMain) else {
                continue;
            };
            for name in self.names(&bucket, SourceClass::ClaudeMain) {
                if let Some(session) = suffix_uuid(&name, ".jsonl") {
                    self.file(
                        &bucket,
                        OsStr::new(&name),
                        SourceClass::ClaudeMain,
                        Some(session),
                        None,
                    );
                } else if include_children && let Some(session) = uuid(&name) {
                    self.claude_children(&bucket, &name, &session);
                }
            }
        }
    }

    fn claude_children(&mut self, bucket: &Arc<Directory>, folder: &str, session: &str) {
        let class = SourceClass::ClaudeChild;
        let Some(session_dir) = self.directory(bucket, folder, class) else {
            return;
        };
        (self.watch)(&session_dir);
        let Some(children) = self.directory(&session_dir, "subagents", class) else {
            return;
        };
        for name in self.names(&children, class) {
            let Some(stem) = name.strip_prefix("agent-") else {
                continue;
            };
            let (lane, class) = if let Some(lane) = stem.strip_suffix(".meta.json") {
                (lane, SourceClass::ClaudeChildMetadata)
            } else if let Some(lane) = stem.strip_suffix(".jsonl") {
                (lane, SourceClass::ClaudeChild)
            } else {
                continue;
            };
            if task_token(lane) {
                self.file(
                    &children,
                    OsStr::new(&name),
                    class,
                    Some(session.to_owned()),
                    Some(lane.to_owned()),
                );
            }
        }
    }

    fn claude_presence(&mut self, dir: &Directory) {
        let class = SourceClass::ClaudePresence;
        for name in self.names(dir, class) {
            let Some(pid) = name.strip_suffix(".json").and_then(|stem| {
                (!stem.starts_with('0') && stem.bytes().all(|byte| byte.is_ascii_digit()))
                    .then(|| stem.parse::<u32>().ok())
                    .flatten()
            }) else {
                continue;
            };
            if let Some(candidate) = self.file(dir, OsStr::new(&name), class, None, None) {
                candidate.pid = Some(pid);
            }
        }
    }

    fn claude_tasks(&mut self, dir: &Arc<Directory>, links: &BTreeSet<TaskLink>) {
        let class = SourceClass::ClaudeTask;
        let mut by_task = BTreeMap::<(&str, &str), Vec<&TaskLink>>::new();
        for link in links.iter().filter(|link| task_token(&link.task)) {
            by_task
                .entry((&link.session, &link.task))
                .or_default()
                .push(link);
        }
        if by_task.is_empty() {
            return;
        }
        let names = self.names(dir, class);
        if names.len() > 4096 {
            self.report(Some(class), SourceState::Unavailable);
            return;
        }
        let mut found = BTreeMap::<(&str, &str), Vec<Candidate>>::new();
        for name in names.into_iter().filter(|name| slug(name)) {
            let Some(bucket) = self.directory(dir, name, class) else {
                continue;
            };
            for ((session, task), links) in &by_task {
                if links.len() != 1 {
                    continue;
                }
                let link = links[0];
                // Probe only the attributed session and task within the explicitly approved temp tree.
                let Ok(session_dir) = bucket.child(OsStr::new(session)) else {
                    continue;
                };
                let Some(tasks) = self.directory(&session_dir, "tasks", class) else {
                    continue;
                };
                (self.watch)(&tasks);
                let name = format!("{task}.output");
                if let Some(candidate) = self.file(
                    &tasks,
                    OsStr::new(&name),
                    class,
                    Some(link.session.clone()),
                    link.lane.clone(),
                ) {
                    candidate.task = Some(link.clone());
                    let candidate = self.sources.pop().expect("just inserted task");
                    found.entry((session, task)).or_default().push(candidate);
                }
            }
        }
        for mut matches in found.into_values() {
            if matches.len() == 1 {
                self.sources.append(&mut matches);
            } else {
                self.report(Some(class), SourceState::Rejected);
            }
        }
    }

    fn codex_rollouts(&mut self, sessions: &Arc<Directory>) {
        let class = SourceClass::CodexRollout;
        for name in self.names(sessions, class) {
            if let Some(thread) = rollout_uuid(&name) {
                self.file(sessions, OsStr::new(&name), class, Some(thread), None);
                continue;
            }
            if !date_part(&name, 4, 1, 9999) {
                continue;
            }
            let Some(year) = self.directory(sessions, name, class) else {
                continue;
            };
            for name in self
                .names(&year, class)
                .into_iter()
                .filter(|name| date_part(name, 2, 1, 12))
            {
                let Some(month) = self.directory(&year, name, class) else {
                    continue;
                };
                for name in self
                    .names(&month, class)
                    .into_iter()
                    .filter(|name| date_part(name, 2, 1, 31))
                {
                    if let Some(day) = self.directory(&month, name, class) {
                        self.rollout_leaves(&day, class);
                    }
                }
            }
        }
    }

    fn rollout_leaves(&mut self, dir: &Directory, class: SourceClass) {
        for name in self.names(dir, class) {
            if let Some(thread) = rollout_uuid(&name) {
                self.file(dir, OsStr::new(&name), class, Some(thread), None);
            }
        }
    }

    fn codex_markers(&mut self, dir: &Directory) {
        let class = SourceClass::CodexWriter;
        for name in self.names(dir, class) {
            if let Some(thread) = suffix_uuid(&name, ".lock") {
                self.file(dir, OsStr::new(&name), class, Some(thread), None);
            }
        }
    }
}

fn slug(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 255
        && name
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_'))
}

fn task_token(name: &str) -> bool {
    valid_id(name)
        && name
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"_-".contains(&ch))
}

fn date_part(name: &str, digits: usize, min: u16, max: u16) -> bool {
    name.len() == digits
        && name.bytes().all(|byte| byte.is_ascii_digit())
        && name
            .parse::<u16>()
            .is_ok_and(|part| (min..=max).contains(&part))
}

fn suffix_uuid(name: &str, suffix: &str) -> Option<String> {
    uuid(name.strip_suffix(suffix)?)
}

fn rollout_uuid(name: &str) -> Option<String> {
    let stem = name.strip_prefix("rollout-")?.strip_suffix(".jsonl")?;
    let index = stem.len().checked_sub(37)?;
    let (date, suffix) = stem.split_at_checked(index)?;
    if date.is_empty()
        || date.len() > 45
        || !date
            .bytes()
            .all(|byte| byte.is_ascii_digit() || b"T_-".contains(&byte))
    {
        return None;
    }
    uuid(suffix.strip_prefix('-')?)
}
