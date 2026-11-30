//! Generation-scoped reducers over sanitized observer evidence.

mod ancestry;
mod files;
mod paths;
mod reduce;

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::{Position, Record, SessionKey, SourceKey};

pub use ancestry::*;
pub use files::*;
pub use paths::ApprovedProjects;
pub use reduce::SessionModel;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ProjectId {
    Local(PathBuf),
    Recorded(PathBuf),
    Unresolved(SessionKey),
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LaneId {
    pub session: SessionKey,
    pub agent: Option<String>,
}

impl LaneId {
    pub fn root(session: SessionKey) -> Self {
        Self {
            session,
            agent: None,
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TurnId {
    pub lane: LaneId,
    pub key: TurnKey,
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum TurnKey {
    Native(String),
    Prompt(RowId),
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RowId {
    pub lane: LaneId,
    pub source: SourceKey,
    pub generation: u64,
    pub start: u64,
    pub ordinal: usize,
}

impl RowId {
    fn at(lane: LaneId, position: &Position) -> Self {
        Self {
            lane,
            source: position.source,
            generation: position.generation,
            start: position.start,
            ordinal: position.ordinal,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceState {
    Resolved,
    Unmatched,
    Conflicting,
}

/// Position of a bounded, sanitized result within a particular source generation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OutputRef {
    pub row: RowId,
    pub end: u64,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub id: RowId,
    pub position: Position,
    pub record: Record,
    pub cwd: Option<String>,
    pub turn: Option<TurnId>,
    pub turn_state: EvidenceState,
    pub current_branch: Option<bool>,
    /// Set for proven duplicate representations that remain available as evidence.
    pub duplicate_of: Option<RowId>,
}

#[derive(Clone, Debug)]
pub struct ToolRun {
    pub call: RowId,
    pub results: Vec<RowId>,
    pub output: Vec<OutputRef>,
    pub state: EvidenceState,
}

#[derive(Clone, Debug)]
pub struct Turn {
    pub id: TurnId,
    pub parent: Option<TurnId>,
    pub parent_state: EvidenceState,
    pub rows: Vec<RowId>,
    pub cwd: Option<String>,
    pub started: Option<(i64, u32)>,
    pub ended: Option<(i64, u32)>,
}

#[derive(Clone, Debug)]
pub struct Lane {
    pub id: LaneId,
    pub cwd: Option<String>,
    pub rows: Vec<RowId>,
    pub turns: Vec<TurnId>,
    pub current_turn: Option<TurnId>,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: SessionKey,
    pub project: ProjectId,
    pub cwd: Option<String>,
    pub title: Option<String>,
    pub lanes: Vec<LaneId>,
}

#[derive(Debug, Default)]
pub struct Snapshot {
    pub sessions: BTreeMap<SessionKey, Session>,
    pub lanes: BTreeMap<LaneId, Lane>,
    pub turns: BTreeMap<TurnId, Turn>,
    pub rows: BTreeMap<RowId, Row>,
    pub tools: BTreeMap<RowId, ToolRun>,
    pub result_states: BTreeMap<RowId, EvidenceState>,
}
