use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use agent_lens_runtime::observation::session::{
    Ancestry, FileActionId, FileIndex, LaneId, RowId, Snapshot,
};
use agent_lens_runtime::observation::{
    CatalogEntry, Coverage, Provider, Root, RootKind, SessionKey, SourceClass,
};
use agent_lens_runtime::profiles::ProfileRegistry;
use agent_lens_runtime::signals::{ContextSignal, SignalSettings, SignalsProjection};
use agent_lens_runtime::usage::ConfiguredClaudeHome;
use agent_lens_runtime::usage::ledger::{ContextLevel, format_tokens};
use agent_lens_ui::components::{AgentBrand, badge, caption};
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
    Projects,
    Timeline,
    Files,
    Agents,
    Usage,
    Background,
    Accounts,
    Settings,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(crate) enum WorkspaceTab {
    #[default]
    Files,
    Terminal,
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
    ToggleReasoning(RowId),
    ToggleToolGroup(RowId),
    OpenView(Page),
    OpenSources,
    ToggleSettingsPopup,
    OpenChildTranscript(LaneId, String),
    ReturnToChildAncestor(usize),
    OpenChildAsSession,
    OlderChildRows(usize),
    OpenNewSession,
    ToggleRightPane,
    SelectWorkspaceTab(WorkspaceTab),
    ToggleWorkspaceTree(bool),
    SelectWorkspaceFile(FileActionId),
    StepWorkspaceFile(isize),
    SetWorkspaceUnified(bool),
    PageViewBack,
    PageViewForward,
    FilterFiles(super::super::inspection::FileFilter),
    NextFileProvider,
    ToggleFileLane,
    SaveSignalSettings(SignalSettings),
    SaveSignalRules,
    SetActiveProfile(Provider, String),
    SaveNewProfile,
    RemoveProfile(String),
    ApproveDetectedHomes,
    ToggleCustomFolderForm,
    ToggleCustomFolderProvider,
    BrowseCustomFolder,
    ApproveCustomFolder,
    DismissFirstRun,
    ReopenFirstRun,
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

pub(crate) fn brand(provider: Provider) -> AgentBrand {
    match provider {
        Provider::Claude => AgentBrand::Claude,
        Provider::Codex => AgentBrand::Codex,
    }
}

pub(crate) fn roots_from_profiles(profiles: &ProfileRegistry) -> Vec<Root> {
    let mut roots = Vec::new();
    for profile in profiles.profiles.values() {
        roots.push(Root::profile(
            profile.provider,
            &profile.id,
            &profile.home_path,
        ));
        if profile.provider == Provider::Codex {
            roots.push(Root::archive(&profile.id, &profile.home_path));
        }
    }
    roots
}

pub(crate) fn claude_homes_from_profiles(profiles: &ProfileRegistry) -> Vec<ConfiguredClaudeHome> {
    profiles
        .profiles
        .values()
        .filter(|profile| profile.provider == Provider::Claude)
        .map(|profile| ConfiguredClaudeHome {
            profile_id: profile.id.clone(),
            path: profile.home_path.clone(),
            use_default_home: false,
            account_generation: "local".to_owned(),
        })
        .collect()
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
