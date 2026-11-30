use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use agent_lens_runtime::observation::session::{
    Ancestry, FileActionId, FileIndex, LaneId, RowId, Snapshot,
};
use agent_lens_runtime::observation::{
    CatalogEntry, Coverage, Provider, RootKind, SessionKey, SourceClass,
};

pub(crate) const DETAIL_PAGE: usize = 100;

#[derive(Default)]
pub(crate) struct Projection {
    pub catalog: Vec<CatalogEntry>,
    pub coverage: Vec<Coverage>,
    pub snapshot: Snapshot,
    pub ancestry: Ancestry,
    pub files: FileIndex,
    pub unavailable: BTreeMap<SessionKey, &'static str>,
    pub loading: bool,
    pub startup_error: Option<&'static str>,
    pub local_day: Option<std::time::SystemTime>,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(crate) enum Page {
    #[default]
    Chat,
    Timeline,
    Files,
    Agents,
    Usage,
    Background,
}

#[derive(Clone)]
pub(crate) enum Action {
    OpenLane(LaneId),
    OpenTool(RowId, String),
    OpenAgent(LaneId, String),
    OpenFile(FileActionId, String),
    OpenDiff(FileActionId, String),
    OpenEvidence(RowId),
    CloseDetail,
    OlderDetail,
    NewerDetail,
    PreviousOutput,
    NextOutput,
    OlderRows,
    JumpLatest,
    LoadOlderSessions,
    NextProfile,
    NextProvider,
    OpenView(Page),
    PageViewBack,
    PageViewForward,
    FilterFiles(super::super::inspection::FileFilter),
    NextFileProvider,
    ToggleFileLane,
}

#[derive(Clone, Eq, PartialEq)]
pub(crate) enum Detail {
    Tool(RowId),
    Agent(LaneId),
    File(FileActionId),
    Diff(FileActionId),
}

#[derive(Clone, Copy)]
pub(crate) struct Display {
    pub private: bool,
}

impl Display {
    pub fn content(self, value: &str) -> &str {
        if self.private {
            "Hidden in Private display"
        } else {
            value
        }
    }

    pub fn profile(self, scope: &RootKind) -> &str {
        match scope {
            RootKind::Default => "Default profile",
            RootKind::Profile(id) => self.content(id),
            RootKind::Observation(_) => "Unassigned",
        }
    }

    pub fn lane(self, lane: &LaneId) -> String {
        lane.agent.as_deref().map_or_else(
            || format!("{} main", provider(lane.session.provider)),
            |id| self.content(id).to_owned(),
        )
    }
}

pub(crate) fn provider(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::Codex => "Codex",
    }
}

pub(crate) fn stable_key(prefix: &str, identity: &impl Hash) -> String {
    let mut hash = DefaultHasher::new();
    identity.hash(&mut hash);
    format!("{prefix}-{:016x}", hash.finish())
}

pub(crate) fn transcript_source(class: SourceClass) -> bool {
    matches!(
        class,
        SourceClass::ClaudeMain
            | SourceClass::ClaudeChild
            | SourceClass::CodexRollout
            | SourceClass::CodexArchive
    )
}
