//! File provenance and read-only lookup actions over live session evidence.

mod diff;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use super::super::{FileEvidence, Kind, codex::timestamp_order_key, local, privacy};
use super::paths::{path_key, recorded_path};
use super::{
    ApprovedProjects, EvidenceState, LaneId, ProjectId, Row, RowId, SessionModel, Snapshot, TurnId,
};

pub use diff::{DiffCompleteness, DiffHunk, DiffLine, DiffLineKind, DiffSides, RecordedDiff};

const MAX_FILE_PREVIEW: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FileOperation {
    Read,
    Edit,
    Add,
    Delete,
    Move,
    Mention,
    Checkpoint,
}

impl FileOperation {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "read" => Self::Read,
            "edit" | "write" => Self::Edit,
            "add" => Self::Add,
            "delete" => Self::Delete,
            "move" => Self::Move,
            "mention" => Self::Mention,
            "checkpoint" => Self::Checkpoint,
            _ => return None,
        })
    }

    fn change(self) -> bool {
        matches!(self, Self::Edit | Self::Add | Self::Delete | Self::Move)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileStatus {
    Requested,
    Read,
    Applied,
    Failed,
    Inferred,
    Recorded,
    Conflicting,
}

/// Opaque, generation-scoped reference returned by the Files index.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FileActionId {
    anchor: RowId,
    path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct FileAction {
    pub id: FileActionId,
    pub project: ProjectId,
    pub lane: LaneId,
    pub turn: Option<TurnId>,
    pub tool: Option<RowId>,
    pub evidence: Vec<RowId>,
    pub path: PathBuf,
    pub moved_to: Option<PathBuf>,
    pub operation: FileOperation,
    pub status: FileStatus,
    pub completeness: DiffCompleteness,
    pub at: Option<(i64, u32)>,
    diff: Option<RecordedDiff>,
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub project: ProjectId,
    pub path: PathBuf,
    pub actions: Vec<FileActionId>,
    pub lanes: BTreeSet<LaneId>,
    pub first_seen: Option<(i64, u32)>,
    pub last_seen: Option<(i64, u32)>,
    pub reads: usize,
    pub proposed: usize,
    pub applied: usize,
    pub mentioned: usize,
    pub inferred: usize,
}

#[derive(Debug, Default)]
pub struct FileIndex {
    actions: BTreeMap<FileActionId, FileAction>,
    entries: BTreeMap<(ProjectId, PathBuf), FileEntry>,
}

impl FileIndex {
    pub fn entries(&self) -> impl Iterator<Item = &FileEntry> {
        self.entries.values()
    }

    pub fn actions(&self) -> impl Iterator<Item = &FileAction> {
        self.actions.values()
    }

    pub fn action(&self, id: &FileActionId) -> Option<&FileAction> {
        self.actions.get(id)
    }

    fn insert(&mut self, mut next: FileAction) {
        let Some(existing) = self.actions.get_mut(&next.id) else {
            self.actions.insert(next.id.clone(), next);
            return;
        };
        let newer_outcome = (existing.status == FileStatus::Requested
            && next.status != FileStatus::Requested)
            || (existing.operation == FileOperation::Mention
                && next.operation != FileOperation::Mention);
        let older_outcome = (next.status == FileStatus::Requested
            && existing.status != FileStatus::Requested)
            || (next.operation == FileOperation::Mention
                && existing.operation != FileOperation::Mention);
        let diff_conflict = existing
            .diff
            .as_ref()
            .zip(next.diff.as_ref())
            .is_some_and(|(left, right)| left.patch != right.patch || left.sides != right.sides);
        let inconsistent = existing.operation != next.operation
            || existing.moved_to.as_deref().map(path_key) != next.moved_to.as_deref().map(path_key)
            || existing.status != next.status
            || diff_conflict;
        if newer_outcome && !older_outcome {
            existing.operation = next.operation;
            existing.moved_to = next.moved_to.take();
            existing.status = next.status;
            existing.diff = next.diff.take();
            existing.completeness = next.completeness;
        } else if (!older_outcome || newer_outcome) && inconsistent {
            existing.status = FileStatus::Conflicting;
            existing.diff = None;
            existing.completeness = DiffCompleteness::Unavailable;
        } else if !older_outcome && existing.diff.is_none() {
            existing.diff = next.diff.take();
            existing.completeness = next.completeness;
        }
        existing.evidence.append(&mut next.evidence);
        existing.evidence.sort();
        existing.evidence.dedup();
        existing.at = existing.at.max(next.at);
    }

    fn group(&mut self) {
        for action in self.actions.values() {
            let project = &action.project;
            let path = &action.id.path;
            let group = self
                .entries
                .entry((project.clone(), path.clone()))
                .or_insert_with(|| FileEntry {
                    project: project.clone(),
                    path: action.path.clone(),
                    actions: Vec::new(),
                    lanes: BTreeSet::new(),
                    first_seen: None,
                    last_seen: None,
                    reads: 0,
                    proposed: 0,
                    applied: 0,
                    mentioned: 0,
                    inferred: 0,
                });
            group.actions.push(action.id.clone());
            group.lanes.insert(action.lane.clone());
            if let Some(at) = action.at {
                group.first_seen = Some(group.first_seen.map_or(at, |old| old.min(at)));
                group.last_seen = Some(group.last_seen.map_or(at, |old| old.max(at)));
            }
            group.reads += usize::from(action.status == FileStatus::Read);
            group.proposed +=
                usize::from(action.operation.change() && action.status == FileStatus::Requested);
            group.applied += usize::from(action.status == FileStatus::Applied);
            group.mentioned += usize::from(action.operation == FileOperation::Mention);
            group.inferred += usize::from(action.status == FileStatus::Inferred);
        }
        for group in self.entries.values_mut() {
            group.actions.sort_by_key(|id| self.actions[id].at);
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilePreview {
    pub path: PathBuf,
    pub text: String,
    pub truncated: bool,
}

impl FilePreview {
    pub fn lines(&self) -> impl Iterator<Item = (usize, &str)> {
        self.text
            .lines()
            .enumerate()
            .map(|(index, line)| (index + 1, line))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileOpenError {
    StaleEvidence,
    PathOutsideApproval,
    FileUnavailable(io::ErrorKind),
    UnsupportedContent,
    DiffUnavailable,
}

impl std::fmt::Display for FileOpenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::StaleEvidence => "file evidence is no longer available",
            Self::PathOutsideApproval => "file path is outside the approved project",
            Self::FileUnavailable(_) => "the current file is unavailable",
            Self::UnsupportedContent => "the current file cannot be previewed as text",
            Self::DiffUnavailable => "no recorded diff is available",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for FileOpenError {}

impl SessionModel {
    pub fn open_file(
        &self,
        approved: &ApprovedProjects,
        id: &FileActionId,
    ) -> Result<FilePreview, FileOpenError> {
        let action = self.current_file_action(approved, id)?;
        let path = if action.status == FileStatus::Applied {
            action.moved_to.unwrap_or(action.path)
        } else {
            action.path
        };
        require_approval(approved, &action.project, &path)?;
        let stream = approved
            .open_file(&path)
            .map_err(|err| FileOpenError::FileUnavailable(err.kind()))?;
        let mut bytes = Vec::new();
        stream
            .take(MAX_FILE_PREVIEW as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|err| FileOpenError::FileUnavailable(err.kind()))?;
        let truncated = bytes.len() > MAX_FILE_PREVIEW;
        if truncated {
            let end = bytes[..MAX_FILE_PREVIEW]
                .iter()
                .rposition(|&byte| byte == b'\n');
            bytes.truncate(end.map_or(0, |end| end + 1));
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| FileOpenError::UnsupportedContent)?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        if text.contains('\0') {
            return Err(FileOpenError::UnsupportedContent);
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let visible = if normalized.chars().all(|ch| matches!(ch, ' ' | '\t' | '\n')) {
            normalized
        } else {
            let visible = privacy::text(&normalized).ok_or(FileOpenError::UnsupportedContent)?;
            if visible.lines().count() != normalized.lines().count() {
                return Err(FileOpenError::UnsupportedContent);
            }
            visible
        };
        Ok(FilePreview {
            path,
            text: visible,
            truncated,
        })
    }

    pub fn open_recorded_diff(
        &self,
        approved: &ApprovedProjects,
        id: &FileActionId,
    ) -> Result<RecordedDiff, FileOpenError> {
        let action = self.current_file_action(approved, id)?;
        require_approval(approved, &action.project, &action.path)?;
        if let Some(destination) = &action.moved_to {
            require_approval(approved, &action.project, destination)?;
        }
        action.diff.ok_or(FileOpenError::DiffUnavailable)
    }

    fn current_file_action(
        &self,
        approved: &ApprovedProjects,
        id: &FileActionId,
    ) -> Result<FileAction, FileOpenError> {
        if !self.has_row(&id.anchor) {
            return Err(FileOpenError::StaleEvidence);
        }
        self.snapshot(approved)
            .files()
            .actions
            .remove(id)
            .ok_or(FileOpenError::StaleEvidence)
    }
}

fn require_approval(
    approved: &ApprovedProjects,
    project: &ProjectId,
    path: &Path,
) -> Result<(), FileOpenError> {
    let in_project = match project {
        ProjectId::Local(root) | ProjectId::Recorded(root) => {
            path_key(path).starts_with(path_key(root))
        }
        ProjectId::Unresolved(_) => false,
    };
    if !path.is_absolute() || !in_project || !approved.allows(path) {
        return Err(FileOpenError::PathOutsideApproval);
    }
    Ok(())
}

impl Snapshot {
    pub fn files(&self) -> FileIndex {
        let mut index = FileIndex::default();
        let mut native_calls = BTreeMap::new();
        let mut result_owners = BTreeMap::new();
        for row in self.rows.values() {
            if matches!(row.record.kind, Kind::ToolCall { .. }) {
                let canonical = row.duplicate_of.as_ref().unwrap_or(&row.id);
                native_calls
                    .entry((row.id.source, row.id.generation, row.id.start))
                    .and_modify(|prior: &mut Option<&RowId>| {
                        if *prior != Some(canonical) {
                            *prior = None;
                        }
                    })
                    .or_insert(Some(canonical));
            }
        }
        for run in self
            .tools
            .values()
            .filter(|run| run.state == EvidenceState::Resolved)
        {
            for result in &run.results {
                result_owners.insert(result, &run.call);
            }
        }
        let mut matched_results = BTreeSet::new();
        for row in self.rows.values() {
            let Kind::ToolCall { name, details, .. } = &row.record.kind else {
                continue;
            };
            if row.duplicate_of.is_some() {
                continue;
            }
            let run = self.tools.get(&row.id);
            let results: Vec<_> = run
                .into_iter()
                .flat_map(|run| &run.results)
                .filter(|result| result_owners.get(result) == Some(&&row.id))
                .filter_map(|result| self.rows.get(result))
                .collect();
            let is_conflicting = run.is_some_and(|run| run.state == EvidenceState::Conflicting);
            if let Some(file) = &details.file {
                let (evidence, status, provenance) = self.call_file(
                    row,
                    name,
                    file,
                    &results,
                    is_conflicting,
                    &mut matched_results,
                );
                if let Some(action) =
                    self.file_action(row, Some(row), evidence, status, &provenance)
                {
                    index.insert(action);
                }
            }
            let success = !is_conflicting && outcome(&results) == Some(FileStatus::Applied);
            for file in infer_command(name, details.command.as_deref(), success) {
                let status = explicit_status(&file);
                let provenance = if status == FileStatus::Inferred {
                    results.as_slice()
                } else {
                    &[]
                };
                if let Some(action) = self.file_action(row, Some(row), &file, status, provenance) {
                    index.insert(action);
                }
            }
        }
        let mut checkpoints = BTreeMap::new();
        for row in self.rows.values() {
            let (file, tool, status) = match &row.record.kind {
                Kind::File(file) => {
                    let tool = native_calls
                        .get(&(row.id.source, row.id.generation, row.id.start))
                        .and_then(|call| call.and_then(|call| self.rows.get(call)));
                    let mut status = explicit_status(file);
                    if let Some(run) = tool.and_then(|tool| self.tools.get(&tool.id)) {
                        if run.state == EvidenceState::Conflicting {
                            status = FileStatus::Conflicting;
                        } else if status == FileStatus::Requested
                            && run.results.iter().any(|id| {
                                self.rows.get(id).is_some_and(|row| {
                                    matches!(
                                        row.record.kind,
                                        Kind::ToolResult {
                                            failed: Some(true),
                                            ..
                                        }
                                    )
                                })
                            })
                        {
                            status = FileStatus::Failed;
                        }
                    }
                    (file, tool, status)
                }
                Kind::ToolResult { details, .. } if !matched_results.contains(&row.id) => {
                    let Some(file) = &details.file else { continue };
                    let tool = result_owners.get(&row.id).and_then(|id| self.rows.get(*id));
                    let status = if tool.is_some()
                        || self.result_states.get(&row.id) == Some(&EvidenceState::Conflicting)
                    {
                        FileStatus::Conflicting
                    } else {
                        FileStatus::Recorded
                    };
                    (file, tool, status)
                }
                _ => continue,
            };
            if let Some(mut action) = self.file_action(row, tool, file, status, &[]) {
                if action.operation == FileOperation::Checkpoint
                    && let Some(parent) = &row.record.parent_id
                {
                    let key = (&row.id.lane, parent, action.id.path.clone());
                    action.id.anchor = checkpoints
                        .entry(key)
                        .or_insert_with(|| row.id.clone())
                        .clone();
                }
                index.insert(action);
            }
        }
        index.group();
        index
    }

    fn call_file<'a>(
        &self,
        row: &Row,
        name: &str,
        file: &'a FileEvidence,
        results: &[&'a Row],
        is_conflicting: bool,
        matched_results: &mut BTreeSet<RowId>,
    ) -> (&'a FileEvidence, FileStatus, Vec<&'a Row>) {
        if !matches!(name, "Read" | "Edit" | "Write") {
            return (file, explicit_status(file), Vec::new());
        }
        let cwd = self.cwd(row, tool_cwd(row));
        let requested_path = indexed_path(&file.path, cwd.as_deref()).map(|path| path_key(&path));
        let mut selected = file;
        let mut observations = Vec::new();
        let mut conflict = is_conflicting;
        for result in results {
            let Kind::ToolResult { details, .. } = &result.record.kind else {
                continue;
            };
            if let Some(recorded) = &details.file {
                let result_path =
                    indexed_path(&recorded.path, cwd.as_deref()).map(|path| path_key(&path));
                if requested_path.is_none() || requested_path != result_path {
                    conflict = true;
                    continue;
                }
                matched_results.insert(result.id.clone());
                if name != "Read" {
                    if !std::ptr::eq(selected, file) && selected != recorded {
                        conflict = true;
                    }
                    selected = recorded;
                }
            }
            observations.push(*result);
        }
        let state = if conflict {
            FileStatus::Conflicting
        } else {
            match outcome(&observations) {
                Some(FileStatus::Applied) if name == "Read" => FileStatus::Read,
                Some(state) => state,
                None => FileStatus::Requested,
            }
        };
        (selected, state, observations)
    }

    fn cwd(&self, row: &Row, tool: Option<&str>) -> Option<PathBuf> {
        let lane = self.lanes.get(&row.id.lane);
        let session = self.sessions.get(&row.id.lane.session)?;
        let fallback = row
            .turn
            .as_ref()
            .and_then(|turn| self.turns.get(turn))
            .and_then(|turn| turn.cwd.as_deref())
            .or(lane.and_then(|lane| lane.cwd.as_deref()))
            .or(session.cwd.as_deref());
        let base = fallback.and_then(|path| recorded_path(path, None));
        tool.map_or(base.clone(), |tool| recorded_path(tool, base.as_deref()))
    }

    fn file_action(
        &self,
        row: &Row,
        tool: Option<&Row>,
        file: &FileEvidence,
        status: FileStatus,
        provenance: &[&Row],
    ) -> Option<FileAction> {
        let context = tool.unwrap_or(row);
        let anchor = if matches!(row.record.kind, Kind::ToolResult { .. }) {
            row
        } else {
            context
        };
        let operation = FileOperation::parse(file.operation.as_deref()?)?;
        let cwd = self.cwd(context, tool.and_then(tool_cwd));
        let path = indexed_path(&file.path, cwd.as_deref())?;
        let moved_to = match file.moved_to.as_deref() {
            Some(to) => Some(indexed_path(to, cwd.as_deref())?),
            None => None,
        };
        let diff = (operation.change() && status != FileStatus::Conflicting)
            .then(|| diff::recorded(&path, moved_to.as_deref(), operation, file))
            .flatten();
        let mut evidence: Vec<_> = std::iter::once(row)
            .chain(tool)
            .chain(provenance.iter().copied())
            .map(|row| row.id.clone())
            .collect();
        evidence.sort();
        evidence.dedup();
        let at = std::iter::once(row)
            .chain(provenance.iter().copied())
            .filter_map(|row| timestamp_order_key(row.record.timestamp.as_deref()?))
            .max();
        Some(FileAction {
            id: FileActionId {
                anchor: anchor.id.clone(),
                path: path_key(&path),
            },
            project: self.sessions.get(&row.id.lane.session)?.project.clone(),
            lane: context.id.lane.clone(),
            turn: context.turn.clone(),
            tool: tool.map(|tool| tool.id.clone()),
            evidence,
            path,
            moved_to,
            operation,
            status,
            completeness: diff
                .as_ref()
                .map_or(DiffCompleteness::Unavailable, |diff| diff.completeness),
            at,
            diff,
        })
    }
}

fn tool_cwd(row: &Row) -> Option<&str> {
    match &row.record.kind {
        Kind::ToolCall { details, .. } => details.cwd.as_deref(),
        _ => None,
    }
}

fn explicit_status(file: &FileEvidence) -> FileStatus {
    match file.status.as_deref() {
        Some("pending") if file.operation.as_deref() != Some("mention") => FileStatus::Requested,
        Some("applied") => FileStatus::Applied,
        Some("failed") => FileStatus::Failed,
        Some("inferred") => FileStatus::Inferred,
        _ => FileStatus::Recorded,
    }
}

fn outcome(results: &[&Row]) -> Option<FileStatus> {
    let mut current = None;
    for row in results {
        let Kind::ToolResult {
            failed, details, ..
        } = &row.record.kind
        else {
            continue;
        };
        let next = match (failed, details.status.as_deref()) {
            (Some(true), _) => FileStatus::Failed,
            (Some(false), Some("scheduled")) | (None, _) => continue,
            (Some(false), _) => FileStatus::Applied,
        };
        if current.is_some_and(|old| old != next) {
            return Some(FileStatus::Conflicting);
        }
        current = Some(next);
    }
    current
}

fn indexed_path(path: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    privacy::path(path)?;
    let resolved = recorded_path(path, cwd).or_else(|| {
        if cwd.is_some() || path.contains(['\\', ':']) || path.starts_with('~') {
            return None;
        }
        let relative: PathBuf = Path::new(path)
            .components()
            .map(|component| match component {
                Component::Normal(name) if local::segment(name) => Some(name),
                _ => None,
            })
            .collect::<Option<PathBuf>>()?;
        (!relative.as_os_str().is_empty()).then_some(relative)
    })?;
    let display = resolved.to_str()?;
    privacy::path(display)?;
    let protected = resolved.components().any(|component| {
        let Component::Normal(segment) = component else {
            return false;
        };
        let name = segment.to_string_lossy().to_ascii_lowercase();
        matches!(name.as_str(), ".git" | ".claude" | ".codex")
            || (name.contains(".sqlite")
                && ["state_", "logs_", "thread_history_"]
                    .iter()
                    .any(|prefix| name.starts_with(prefix)))
    });
    (!protected).then_some(resolved)
}

fn infer_command(name: &str, command: Option<&str>, succeeded: bool) -> Vec<FileEvidence> {
    // The normalized `Command` string joins argv without quoting. Use only its
    // structured file evidence. Genuine Bash and response calls preserve syntax.
    if !matches!(name, "Bash" | "exec_command" | "shell" | "shell_command") {
        return Vec::new();
    }
    let Some(words) = command.and_then(static_words) else {
        return Vec::new();
    };
    let inferred = match words.as_slice() {
        [tool, path] if succeeded && tool == "cat" => Some((path, "read")),
        [tool, path] if succeeded && tool == "touch" => Some((path, "edit")),
        [tool, flag, path]
            if succeeded
                && tool.eq_ignore_ascii_case("get-content")
                && flag.eq_ignore_ascii_case("-literalpath") =>
        {
            Some((path, "read"))
        }
        _ => None,
    };
    let create = |path: &String, operation: &str, inferred: bool| {
        (!path.starts_with(['-', '~']) && !path.contains("://") && privacy::path(path).is_some())
            .then(|| FileEvidence {
                path: path.clone(),
                operation: Some(operation.to_owned()),
                status: inferred.then(|| "inferred".to_owned()),
                ..FileEvidence::default()
            })
    };
    if let Some((path, op)) = inferred {
        return create(path, op, true).into_iter().collect();
    }
    words
        .iter()
        .skip(1)
        .filter(|word| {
            word.contains(['/', '\\'])
                || word.rsplit_once('.').is_some_and(|(_, ext)| {
                    !ext.is_empty()
                        && ext.len() <= 16
                        && ext
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                })
        })
        .filter_map(|word| create(word, "mention", false))
        .collect()
}

fn static_words(command: &str) -> Option<Vec<String>> {
    if command.len() > 16 * 1024
        || command.contains([
            '\r', '\n', '`', '$', '<', '>', '|', ';', '&', '*', '?', '(', ')', '[', ']', '{', '}',
            '!', '\\',
        ])
    {
        return None;
    }
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut started = false;
    for ch in command.chars() {
        if let Some(delimiter) = quote {
            if ch == delimiter {
                quote = None;
            } else {
                word.push(ch);
            }
        } else if matches!(ch, '\'' | '"') {
            started = true;
            quote = Some(ch);
        } else if matches!(ch, ' ' | '\t') {
            if started {
                words.push(std::mem::take(&mut word));
                started = false;
            }
        } else if ch.is_control() || ch == '#' && !started {
            return None;
        } else {
            started = true;
            word.push(ch);
        }
    }
    if quote.is_some() {
        return None;
    }
    if started {
        words.push(word);
    }
    Some(words)
}
