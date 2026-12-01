use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use agent_lens_runtime::observation::session::{
    Ancestry, FileActionId, FileIndex, LaneId, RowId, Snapshot,
};
use agent_lens_runtime::observation::{
    CatalogEntry, Coverage, Provider, RootKind, SessionKey, SourceClass,
};
use agent_lens_runtime::signals::{ContextSignal, SignalSettings, SignalsProjection};
use agent_lens_runtime::usage::ledger::{ContextLevel, format_tokens};
use agent_lens_ui::components::{badge, caption};
use agent_lens_ui::tokens::Tokens;
use rune::El;

pub(crate) const DETAIL_PAGE: usize = 100;

#[derive(Default)]
pub(crate) struct Projection {
    pub catalog: Vec<CatalogEntry>,
    pub coverage: Vec<Coverage>,
    pub snapshot: Snapshot,
    pub ancestry: Ancestry,
    pub files: FileIndex,
    pub signals: SignalsProjection,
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
    Accounts,
    Settings,
}

#[derive(Clone)]
pub(crate) enum Action {
    OpenLane(LaneId),
    OpenTool(RowId, String),
    OpenAgent(LaneId, String),
    OpenFile(FileActionId, String),
    OpenDiff(FileActionId, String),
    OpenEvidence(RowId),
    OpenParent(LaneId, String),
    OpenLaunchParent(LaneId, RowId),
    CloseLaunchChooser,
    Back,
    CloseDetail,
    OlderDetail,
    NewerDetail,
    PreviousOutput,
    NextOutput,
    OlderRows,
    JumpLatest,
    LoadOlderSessions,
    NextProfile,
    FilterUnassigned,
    NextProvider,
    ToggleSidebarWarnings,
    ToggleTimelineSignals,
    ToggleLoopGroup(RowId),
    OpenView(Page),
    PageViewBack,
    PageViewForward,
    FilterFiles(super::super::inspection::FileFilter),
    NextFileProvider,
    ToggleFileLane,
    SaveSignalSettings(SignalSettings),
    SaveSignalRules,
    SetActiveProfile(Provider, String),
    SaveNewProfile,
    OpenOfficialStatusTerminal(String),
    DismissContextAlert(String),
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

pub(crate) fn context_indicator(t: Tokens, signal: &ContextSignal) -> Option<El> {
    if let Some(percent) = signal.fill.used_percent {
        let approximate = if signal.fill.approximate { "~" } else { "" };
        let text = format!("Context {approximate}{percent:.0}%");
        return Some(match signal.level {
            Some(ContextLevel::High) => badge(t, &format!("{text} · High"), t.warning),
            Some(ContextLevel::Critical) => badge(t, &format!("{text} · Critical"), t.error),
            None => caption(t, text),
        });
    }
    signal
        .fill
        .input_tokens
        .map(|input| caption(t, format!("{} context input tokens", format_tokens(input))))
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
