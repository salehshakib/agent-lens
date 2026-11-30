mod command;
mod delegation;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::super::codex::timestamp_order_key;
use super::super::{Kind, Provider, SessionKey, SourceClass, StartupEvidence, ToolDetails};
use super::paths::{path_key, recorded_path};
use super::{EvidenceState, LaneId, ProjectId, Row, RowId, Snapshot, TurnId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AncestryIssue {
    MissingParent,
    MissingSpawn,
    ConflictingSpawn,
    CyclicAncestry,
    ConflictingDepth,
    MissingStartup,
    ConflictingStartup,
    ConflictingTask,
    MissingWorkdir,
    WorkdirMismatch,
    MissingInterval,
    StaleCandidate,
    MissingRollout,
    AmbiguousRollout,
    AmbiguousTurn,
    ClaimedTurn,
    UnverifiedHome,
}

#[derive(Clone, Debug)]
pub struct Parentage {
    pub state: EvidenceState,
    pub parent: Option<LaneId>,
    pub spawn: Option<RowId>,
    pub reason: Option<AncestryIssue>,
}

#[derive(Clone, Debug)]
pub struct PendingChild {
    pub child: Option<LaneId>,
    pub spawn: RowId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaunchRole {
    Fresh,
    Resume,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LaunchEvidence {
    Startup(StartupEvidence),
    ResumeArgument,
}

#[derive(Clone, Debug)]
pub struct Launch {
    pub state: EvidenceState,
    pub target: Option<TurnId>,
    pub task_id: Option<String>,
    pub evidence: Option<LaunchEvidence>,
    pub startup_rows: Vec<RowId>,
    pub role: LaunchRole,
    pub started: Option<(i64, u32)>,
    pub reason: Option<AncestryIssue>,
}

#[derive(Debug, Default)]
pub struct Ancestry {
    pub parents: BTreeMap<LaneId, Parentage>,
    pub pending: Vec<PendingChild>,
    pub launches: BTreeMap<RowId, Launch>,
}

impl Ancestry {
    pub fn launches_for_session<'a>(
        &'a self,
        session: &SessionKey,
    ) -> Vec<(&'a RowId, &'a Launch)> {
        let mut launches: Vec<_> = self
            .launches
            .iter()
            .filter(|(_, launch)| {
                launch
                    .target
                    .as_ref()
                    .is_some_and(|turn| &turn.lane.session == session)
            })
            .collect();
        launches.sort_by_key(|(_, launch)| std::cmp::Reverse(launch.started));
        launches
    }
}

impl Snapshot {
    /// Resolve exact relationships from the current generations, regardless of arrival order.
    pub fn ancestry(&self) -> Ancestry {
        let mut ancestry = Ancestry::default();
        let mut depths = BTreeMap::new();
        claude_children(self, &mut ancestry, &mut depths);
        let codex = codex_threads(self);
        codex_children(self, &codex, &mut ancestry);
        reject_cycles_and_depths(&mut ancestry, &depths);
        ancestry.launches = delegation::resolve(self, &codex, &ancestry.parents);
        ancestry
    }
}

impl Parentage {
    fn unresolved(state: EvidenceState, reason: AncestryIssue) -> Self {
        Self {
            state,
            parent: None,
            spawn: None,
            reason: Some(reason),
        }
    }

    fn resolved(parent: LaneId, spawn: Option<RowId>) -> Self {
        let reason = spawn.is_none().then_some(AncestryIssue::MissingSpawn);
        Self {
            state: EvidenceState::Resolved,
            parent: Some(parent),
            spawn,
            reason,
        }
    }
}

struct ClaudeSpawn<'a> {
    row: &'a Row,
    child: BTreeSet<&'a str>,
    conflicted: bool,
    failed: bool,
}

fn claude_children(
    snapshot: &Snapshot,
    ancestry: &mut Ancestry,
    depths: &mut BTreeMap<LaneId, u64>,
) {
    let mut calls = BTreeMap::<(&SessionKey, &str), Vec<&RowId>>::new();
    let mut claimed_children = BTreeMap::<(&SessionKey, &str), Vec<&RowId>>::new();
    let mut spawns = BTreeMap::new();
    for (id, row) in &snapshot.rows {
        let Kind::ToolCall {
            call_id: Some(call),
            details,
            ..
        } = &row.record.kind
        else {
            continue;
        };
        if id.lane.session.provider != Provider::Claude || row.duplicate_of.is_some() {
            continue;
        }
        calls.entry((&id.lane.session, call)).or_default().push(id);
        if details.status.as_deref() != Some("spawn_requested") {
            continue;
        }
        let mut spawn = ClaudeSpawn {
            row,
            child: BTreeSet::new(),
            conflicted: false,
            failed: false,
        };
        if let Some(tool) = snapshot.tools.get(id) {
            spawn.conflicted = tool.state == EvidenceState::Conflicting;
            for result in tool.results.iter().filter_map(|id| snapshot.rows.get(id)) {
                if let Kind::ToolResult {
                    details, failed, ..
                } = &result.record.kind
                {
                    spawn.child.extend(details.child_id.as_deref());
                    spawn.failed |= *failed == Some(true);
                }
            }
        }
        for child in &spawn.child {
            claimed_children
                .entry((&id.lane.session, child))
                .or_default()
                .push(id);
        }
        spawns.insert(id, spawn);
    }

    let mut accepted = BTreeMap::<RowId, Vec<LaneId>>::new();
    for (child, lane) in &snapshot.lanes {
        let Some(agent) = child.agent.as_deref() else {
            continue;
        };
        if child.session.provider != Provider::Claude {
            continue;
        }
        let mut ids = BTreeSet::new();
        let mut recorded_depths = BTreeSet::new();
        for row in lane.rows.iter().filter_map(|id| snapshot.rows.get(id)) {
            if row.position.source.class == SourceClass::ClaudeChildMetadata
                && let Kind::Lifecycle(lifecycle) = &row.record.kind
            {
                ids.extend(lifecycle.tool_use_id.as_deref());
                recorded_depths.extend(lifecycle.depth);
            }
        }
        if let Some(&depth) = recorded_depths.first() {
            depths.insert(child.clone(), depth);
        }
        let metadata_claims = ids
            .first()
            .and_then(|call| calls.get(&(&child.session, call)));
        let result_claims = claimed_children.get(&(&child.session, agent));
        let relation = if ids.len() > 1
            || metadata_claims.is_some_and(|rows| rows.len() != 1)
            || result_claims.is_some_and(|rows| rows.len() != 1)
            || !ids.is_empty() && result_claims.is_some() && metadata_claims != result_claims
        {
            Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::ConflictingSpawn)
        } else if recorded_depths.len() > 1 {
            Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::ConflictingDepth)
        } else if let Some(spawn) = metadata_claims
            .or_else(|| ids.is_empty().then_some(result_claims).flatten())
            .and_then(|rows| spawns.get(rows[0]))
        {
            if spawn.conflicted
                || spawn.child.len() > 1
                || spawn.child.first().is_some_and(|id| *id != agent)
            {
                Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::ConflictingSpawn)
            } else if !same_project(snapshot, spawn.row, child) {
                Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::WorkdirMismatch)
            } else {
                accepted
                    .entry(spawn.row.id.clone())
                    .or_default()
                    .push(child.clone());
                Parentage::resolved(spawn.row.id.lane.clone(), Some(spawn.row.id.clone()))
            }
        } else {
            Parentage::unresolved(EvidenceState::Unmatched, AncestryIssue::MissingSpawn)
        };
        ancestry.parents.insert(child.clone(), relation);
    }
    for children in accepted.values().filter(|children| children.len() > 1) {
        for child in children {
            ancestry.parents.insert(
                child.clone(),
                Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::ConflictingSpawn),
            );
        }
    }
    for (id, spawn) in spawns {
        if accepted.contains_key(id) || spawn.conflicted || spawn.child.len() > 1 || spawn.failed {
            continue;
        }
        let child = spawn.child.first().map(|child| LaneId {
            session: id.lane.session.clone(),
            agent: Some((*child).to_owned()),
        });
        if child.as_ref().is_some_and(|child| {
            snapshot.lanes.contains_key(child)
                || claimed_children[&(&id.lane.session, child.agent.as_deref().unwrap_or_default())]
                    .len()
                    != 1
        }) {
            continue;
        }
        ancestry.pending.push(PendingChild {
            child,
            spawn: id.clone(),
        });
    }
}

fn same_project(snapshot: &Snapshot, parent: &Row, child: &LaneId) -> bool {
    let parent_cwd = match &parent.record.kind {
        Kind::ToolCall { details, .. } => details.cwd.as_deref(),
        _ => None,
    }
    .or(parent.cwd.as_deref())
    .or_else(|| snapshot.lanes.get(&parent.id.lane)?.cwd.as_deref());
    let child_cwd = snapshot
        .lanes
        .get(child)
        .and_then(|lane| lane.cwd.as_deref());
    let (Some(parent_cwd), Some(child_cwd)) = (parent_cwd, child_cwd) else {
        return true;
    };
    let (Some(parent_cwd), Some(child_cwd)) = (
        recorded_path(parent_cwd, None),
        recorded_path(child_cwd, None),
    ) else {
        return false;
    };
    let parent_cwd = path_key(&parent_cwd);
    let child_cwd = path_key(&child_cwd);
    parent_cwd == child_cwd
        || matches!(
            snapshot.sessions.get(&parent.id.lane.session).map(|session| &session.project),
            Some(ProjectId::Local(root)) if parent_cwd.starts_with(path_key(root)) && child_cwd.starts_with(path_key(root))
        )
}

#[derive(Default)]
struct CodexThread<'a> {
    headers: Vec<&'a Row>,
    inbound: Vec<&'a Row>,
}

fn codex_threads(snapshot: &Snapshot) -> BTreeMap<SessionKey, CodexThread<'_>> {
    let mut threads = BTreeMap::<SessionKey, CodexThread<'_>>::new();
    for (id, row) in &snapshot.rows {
        if id.lane.session.provider != Provider::Codex
            || !matches!(
                id.source.class,
                SourceClass::CodexRollout | SourceClass::CodexArchive
            )
            || row.duplicate_of.is_some()
        {
            continue;
        }
        match &row.record.kind {
            Kind::Session(_) if row.record.id.as_deref() == Some(&id.lane.session.id) => {
                threads
                    .entry(id.lane.session.clone())
                    .or_default()
                    .headers
                    .push(row);
            }
            Kind::Agent { id: child, status } if status.as_deref() == Some("started") => {
                let child = SessionKey {
                    id: child.clone(),
                    ..id.lane.session.clone()
                };
                threads.entry(child).or_default().inbound.push(row);
            }
            _ => {}
        }
    }
    threads
}

fn codex_children(
    snapshot: &Snapshot,
    threads: &BTreeMap<SessionKey, CodexThread<'_>>,
    ancestry: &mut Ancestry,
) {
    for (session, thread) in threads {
        let child = LaneId::root(session.clone());
        let mut parents: BTreeSet<_> = thread
            .inbound
            .iter()
            .map(|row| row.id.lane.session.clone())
            .collect();
        let mut conflict = false;
        for row in &thread.headers {
            let Kind::Session(metadata) = &row.record.kind else {
                continue;
            };
            conflict |= metadata.parent_conflict;
            if let Some(parent) = &metadata.parent_thread {
                parents.insert(SessionKey {
                    id: parent.clone(),
                    ..session.clone()
                });
            }
        }
        if parents.len() > 1 || conflict {
            ancestry.parents.insert(
                child,
                Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::ConflictingSpawn),
            );
            continue;
        }
        let Some(parent) = parents.pop_first().map(LaneId::root) else {
            continue;
        };
        if parent == child {
            ancestry.parents.insert(
                child,
                Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::CyclicAncestry),
            );
            continue;
        }
        let spawn = match thread.inbound.as_slice() {
            [] => None,
            [row] => Some(*row),
            _ => {
                ancestry.parents.insert(
                    child,
                    Parentage::unresolved(
                        EvidenceState::Conflicting,
                        AncestryIssue::ConflictingSpawn,
                    ),
                );
                continue;
            }
        };
        if spawn.is_some_and(|row| !same_project(snapshot, row, &child)) {
            ancestry.parents.insert(
                child,
                Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::WorkdirMismatch),
            );
            continue;
        }
        if spawn.is_some_and(|row| stale_child(snapshot, row, thread)) {
            ancestry.parents.insert(
                child,
                Parentage::unresolved(EvidenceState::Conflicting, AncestryIssue::StaleCandidate),
            );
            continue;
        }
        let child_has_rollout = snapshot.lanes.get(&child).is_some_and(|lane| {
            lane.rows.iter().any(|id| {
                matches!(
                    id.source.class,
                    SourceClass::CodexRollout | SourceClass::CodexArchive
                )
            })
        });
        if let Some(spawn) = spawn.filter(|_| !child_has_rollout) {
            ancestry.pending.push(PendingChild {
                child: Some(child),
                spawn: spawn.id.clone(),
            });
        } else if snapshot.lanes.contains_key(&parent) {
            ancestry.parents.insert(
                child,
                Parentage::resolved(parent, spawn.map(|row| row.id.clone())),
            );
        } else {
            ancestry.parents.insert(
                child,
                Parentage::unresolved(EvidenceState::Unmatched, AncestryIssue::MissingParent),
            );
        }
    }
}

fn stale_child(snapshot: &Snapshot, spawn: &Row, child: &CodexThread<'_>) -> bool {
    let Some((first_header, _)) = child.headers.iter().filter_map(|row| time(row)).min() else {
        return false;
    };
    let Some(parent_turn) = spawn.turn.as_ref().and_then(|id| snapshot.turns.get(id)) else {
        return false;
    };
    parent_turn.rows.iter().filter_map(|id| snapshot.rows.get(id)).any(|row| {
        row.id.source == spawn.id.source && row.record.turn_id.is_some()
            && matches!(&row.record.kind, Kind::Lifecycle(lifecycle) if lifecycle.status.as_deref() == Some("running"))
            && parent_turn.started.is_some_and(|(parent_started, _)| parent_started > first_header)
    })
}

#[derive(Clone, Copy)]
enum Chain {
    Depth(u64),
    Unresolved,
    Cycle,
}

fn reject_cycles_and_depths(ancestry: &mut Ancestry, depths: &BTreeMap<LaneId, u64>) {
    let mut known = BTreeMap::new();
    let children: Vec<_> = ancestry.parents.keys().cloned().collect();
    for child in children {
        let mut chain = Vec::new();
        let mut visited = BTreeSet::new();
        let mut cursor = child;
        let mut state = loop {
            if let Some(&state) = known.get(&cursor) {
                break state;
            }
            if !visited.insert(cursor.clone()) {
                break Chain::Cycle;
            }
            match ancestry.parents.get(&cursor) {
                Some(Parentage {
                    parent: Some(parent),
                    ..
                }) => {
                    chain.push(cursor);
                    cursor = parent.clone();
                }
                Some(relation) if relation.reason == Some(AncestryIssue::CyclicAncestry) => {
                    break Chain::Cycle;
                }
                Some(_) => break Chain::Unresolved,
                None => break Chain::Depth(0),
            }
        };
        for child in chain.into_iter().rev() {
            state = match state {
                Chain::Depth(depth) => Chain::Depth(depth + 1),
                state => state,
            };
            let issue = match state {
                Chain::Cycle => Some(AncestryIssue::CyclicAncestry),
                Chain::Depth(depth)
                    if depths
                        .get(&child)
                        .is_some_and(|expected| *expected != depth) =>
                {
                    state = Chain::Unresolved;
                    Some(AncestryIssue::ConflictingDepth)
                }
                _ => None,
            };
            if let Some(issue) = issue {
                ancestry.parents.insert(
                    child.clone(),
                    Parentage::unresolved(EvidenceState::Conflicting, issue),
                );
            }
            known.insert(child, state);
        }
    }
}

fn time(row: &Row) -> Option<(i64, u32)> {
    row.record
        .timestamp
        .as_deref()
        .and_then(timestamp_order_key)
}

fn same_cwd(expected: &Path, recorded: Option<&str>) -> bool {
    recorded
        .and_then(|cwd| recorded_path(cwd, None))
        .is_some_and(|path| path_key(&path) == path_key(expected))
}

fn result_details(row: &Row) -> Option<&ToolDetails> {
    match &row.record.kind {
        Kind::ToolResult { details, .. } => Some(details),
        _ => None,
    }
}
