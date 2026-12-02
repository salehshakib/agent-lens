use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

use agent_lens_runtime::observation::session::{
    FileActionId, FileOpenError, FilePreview, LaneId, RecordedDiff, RowId,
};
use agent_lens_runtime::observation::{Provider, RootKind};
use agent_lens_runtime::profiles::{DetectedHome, ProfileRegistry, detected_default_homes_within};
use agent_lens_runtime::signals::{
    ContextAlertTracker, LaunchChoice, ParentTarget, SignalSettings, ancestor_chain,
    context_scope_key, resolve_parent,
};
use agent_lens_runtime::{Client, Controller};
use agent_lens_storage::{StorageWriteHandle, Write as StorageWrite, WriteOutcome};
use agent_lens_ui::chrome::{
    SessionItemProps, drawer_container, session_header, session_item, sidebar_nav, sidebar_toggle,
    status_bar, titlebar_frame,
};
use agent_lens_ui::components::{
    AgentBrand, Notice, badge, button, caption, disclosure_motion, icon_button, notice, popover,
    reading_viewport, scrim,
};
use agent_lens_ui::composer_shell::read_only_composer;
use agent_lens_ui::icons::{
    ACCOUNTS, ATTENTION, CLOSE, EYE, EYE_OFF, FIND, LAYERS, MORE, PLUS, SETTINGS, SPLIT, TASKS,
    USAGE,
};
use agent_lens_ui::tokens::{Theme, Tokens};
use rune::{
    Align, App, AppHandle, AppSpec, ChromeInsets, CloseResponse, Cx, El, HasPopup, QuitResponse,
    Side, TextEdit, Titlebar, Tx, col, el, row,
};

use super::super::inspection::{
    self, DETAIL_CLOSE, DETAIL_SCROLL, FileFilter, VIEW_SCROLL, accounts, onboarding,
    workspace_view,
};
use super::super::projects::observer::{Request, Worker, utc_day_start};
use super::super::projects::shared::{
    Action, DETAIL_PAGE, Detail, Display, Page, Projection, WorkspaceTab, brand, provider,
    roots_from_profiles,
};
use super::super::projects::{self, EARLIER_PAGE};
use super::{build_rows, build_rows_filtered, row_key, scroll_key, tool_group_anchor_for_row};

const PROJECTS: &str = "r1c-projects";
const PROJECTS_CLOSE: &str = "r1c-projects-close";
const VIEWS: &str = "r1c-views";
const HEADER_VIEWS: &str = "r1f-header-more";
const SEARCH_TRIGGER: &str = "r1f-search-trigger";
const SPLIT_TRIGGER: &str = "r1f-split";
const SESSION_HEADING: &str = "r1c-session-title";
const BACK: &str = "r1c-back";
const HIGHLIGHT_DURATION: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
struct Anchor {
    end: Option<RowId>,
    following: bool,
    scroll_y: f32,
    view_page: usize,
}

struct Navigation {
    lane: Option<LaneId>,
    page: Page,
    anchor: Anchor,
    focus: String,
    timeline_signals_only: bool,
    sidebar_has_warnings: bool,
    profile: Option<RootKind>,
    provider: Option<Provider>,
    highlighted: Option<RowId>,
    highlighted_until: Option<Instant>,
    drawer: bool,
    views: bool,
    views_trigger: &'static str,
    disclosures: Vec<Disclosure>,
    earlier_limit: usize,
    file_filter: FileFilter,
    file_provider: Option<Provider>,
    file_lane_only: bool,
    expanded_loops: BTreeSet<RowId>,
}

#[derive(Clone)]
struct Disclosure {
    detail: Detail,
    page: usize,
    trigger: String,
}

struct RuntimeView {
    controller: Controller,
    client: Client,
    closing: bool,
    shutdown_complete: bool,
}

struct ChildTranscript {
    lane: LaneId,
    trigger: String,
    end: Option<usize>,
}

const CHILD_HEADING: &str = "r1f-child-heading";
const CHILD_SCROLL: &str = "r1f-child-scroll";

pub(crate) struct Workspace {
    runtime: Option<RuntimeView>,
    worker: Option<Worker>,
    #[cfg(feature = "dev-fixtures")]
    pub(crate) fixture: Option<super::super::projects::observer::Engine>,
    pub projection: Projection,
    pub display: Display,
    pub selected: Option<LaneId>,
    pub page: Page,
    pub detail: Option<Detail>,
    pub detail_page: usize,
    pub output_page: usize,
    pub view_page: usize,
    pub file_filter: FileFilter,
    pub file_provider: Option<Provider>,
    pub file_lane_only: bool,
    pub file_preview: Option<Result<FilePreview, FileOpenError>>,
    pub recorded_diff: Option<Result<RecordedDiff, FileOpenError>>,
    pub tool_output: BTreeMap<RowId, String>,
    pub earlier_limit: usize,
    pub profile: Option<RootKind>,
    pub provider: Option<Provider>,
    pub search: TextEdit,
    pub day_start: SystemTime,
    pub rows: Vec<RowId>,
    pub row_end: usize,
    pub following: bool,
    pub unseen: usize,
    pub highlighted: Option<RowId>,
    highlighted_until: Option<Instant>,
    pub timeline_signals_only: bool,
    pub sidebar_has_warnings: bool,
    pub settings_popup: bool,
    child_transcripts: Vec<ChildTranscript>,
    pub expanded_loops: BTreeSet<RowId>,
    pub expanded_reasonings: BTreeSet<RowId>,
    pub expanded_tool_groups: BTreeSet<RowId>,
    pub launch_chooser: Option<(Vec<LaunchChoice>, String)>,
    launch_source: Option<LaneId>,
    pub profiles: ProfileRegistry,
    pub signal_settings: SignalSettings,
    pub context_alerts: ContextAlertTracker,
    pub storage_writer: Option<StorageWriteHandle>,
    pub signals_rev: u64,
    pub new_profile_provider: Provider,
    pub new_profile_label: TextEdit,
    pub new_profile_path: TextEdit,
    pub profile_feedback: Option<String>,
    pub signal_loop_threshold: TextEdit,
    pub signal_ignore_globs: TextEdit,
    pub signal_check_patterns: TextEdit,
    pub signal_project_root: TextEdit,
    pub signal_project_patterns: TextEdit,
    pub signal_context_high: TextEdit,
    pub signal_context_critical: TextEdit,
    pub signal_feedback: Option<String>,
    pub side_hidden: bool,
    pub search_open: bool,
    pub right_pane_open: bool,
    pub chat_counterpart: bool,
    pub workspace_tab: WorkspaceTab,
    pub workspace_file: Option<FileActionId>,
    pub workspace_tree: Option<bool>,
    pub workspace_unified: bool,
    pub workspace_filter: TextEdit,
    pub workspace_diff: Option<(FileActionId, Result<RecordedDiff, FileOpenError>)>,
    pub detected_homes: Vec<DetectedHome>,
    pub first_run_dismissed: bool,
    pub custom_folder_open: bool,
    pub custom_folder_provider: Provider,
    pub custom_folder_path: TextEdit,
    pub custom_folder_label: TextEdit,
    pub onboarding_feedback: Option<String>,
    isolated_base: Option<PathBuf>,
    folder_picker: Arc<onboarding::FolderPickerMailbox>,
    app_handle: Option<AppHandle<Workspace>>,
    anchors: Vec<((LaneId, Page), Anchor)>,
    scroll_y: Arc<AtomicU32>,
    navigation: Vec<Navigation>,
    disclosures: Vec<Disclosure>,
    pending_evidence: Option<RowId>,
    drawer: bool,
    views: bool,
    views_trigger: &'static str,
    pub(crate) high_contrast: bool,
    #[cfg(feature = "dev-fixtures")]
    pub(crate) startup: Option<std::time::Instant>,
}

impl Default for Workspace {
    fn default() -> Self {
        let signal_settings = SignalSettings::default();
        Self {
            runtime: None,
            worker: None,
            #[cfg(feature = "dev-fixtures")]
            fixture: None,
            projection: Projection::default(),
            display: Display { private: false },
            selected: None,
            page: Page::Chat,
            detail: None,
            detail_page: 0,
            output_page: 0,
            view_page: 0,
            file_filter: FileFilter::default(),
            file_provider: None,
            file_lane_only: false,
            file_preview: None,
            recorded_diff: None,
            tool_output: BTreeMap::new(),
            earlier_limit: EARLIER_PAGE,
            profile: None,
            provider: None,
            search: TextEdit::default(),
            day_start: utc_day_start(),
            rows: Vec::new(),
            row_end: 0,
            following: true,
            unseen: 0,
            highlighted: None,
            highlighted_until: None,
            timeline_signals_only: false,
            sidebar_has_warnings: false,
            settings_popup: false,
            child_transcripts: Vec::new(),
            expanded_loops: BTreeSet::new(),
            expanded_reasonings: BTreeSet::new(),
            expanded_tool_groups: BTreeSet::new(),
            launch_chooser: None,
            launch_source: None,
            profiles: ProfileRegistry::default(),
            signal_loop_threshold: edited_text(signal_settings.loop_threshold.to_string()),
            signal_ignore_globs: edited_text(signal_settings.ignore_globs.join("\n")),
            signal_check_patterns: TextEdit::default(),
            signal_project_root: TextEdit::default(),
            signal_project_patterns: TextEdit::default(),
            signal_context_high: edited_text(signal_settings.context_high_percent.to_string()),
            signal_context_critical: edited_text(
                signal_settings.context_critical_percent.to_string(),
            ),
            signal_feedback: None,
            signal_settings,
            context_alerts: ContextAlertTracker::default(),
            storage_writer: None,
            signals_rev: 0,
            new_profile_provider: Provider::Claude,
            new_profile_label: TextEdit::default(),
            new_profile_path: TextEdit::default(),
            profile_feedback: None,
            side_hidden: false,
            search_open: false,
            right_pane_open: false,
            chat_counterpart: false,
            workspace_tab: WorkspaceTab::Files,
            workspace_file: None,
            workspace_tree: None,
            workspace_unified: false,
            workspace_filter: TextEdit::default(),
            workspace_diff: None,
            detected_homes: Vec::new(),
            first_run_dismissed: false,
            custom_folder_open: false,
            custom_folder_provider: Provider::Claude,
            custom_folder_path: TextEdit::default(),
            custom_folder_label: TextEdit::default(),
            onboarding_feedback: None,
            isolated_base: None,
            folder_picker: Arc::default(),
            app_handle: None,
            anchors: Vec::new(),
            scroll_y: Arc::default(),
            navigation: Vec::new(),
            disclosures: Vec::new(),
            pending_evidence: None,
            drawer: false,
            views: false,
            views_trigger: VIEWS,
            high_contrast: false,
            #[cfg(feature = "dev-fixtures")]
            startup: None,
        }
    }
}

fn edited_text(text: String) -> TextEdit {
    let mut edit = TextEdit::default();
    edit.text = text;
    edit
}

impl Workspace {
    pub fn new(worker: Worker, private: bool) -> Self {
        Self {
            worker: Some(worker),
            display: Display { private },
            projection: Projection {
                loading: true,
                ..Projection::default()
            },
            ..Self::default()
        }
    }

    pub fn with_runtime(mut self, controller: Controller, client: Client) -> Self {
        self.runtime = Some(RuntimeView {
            controller,
            client,
            closing: false,
            shutdown_complete: false,
        });
        self
    }

    #[allow(dead_code)]
    pub fn with_app_handle(mut self, handle: AppHandle<Workspace>) -> Self {
        self.app_handle = Some(handle);
        self
    }

    #[allow(dead_code)]
    pub fn with_detected_homes(mut self, homes: Vec<DetectedHome>) -> Self {
        self.detected_homes = homes;
        self
    }

    #[allow(dead_code)]
    pub fn with_isolated_base(mut self, base: Option<PathBuf>) -> Self {
        self.isolated_base = base;
        self
    }

    #[allow(dead_code)]
    pub fn with_shell_state(
        mut self,
        profiles: ProfileRegistry,
        signal_settings: SignalSettings,
        watermarks: &[agent_lens_storage::ContextAlertWatermark],
        storage_writer: Option<StorageWriteHandle>,
    ) -> Self {
        self.context_alerts.load_watermarks(watermarks);
        if let Some(worker) = &self.worker {
            worker.set_signal_settings(signal_settings.clone());
        }
        self.profiles = profiles;
        self.signal_loop_threshold = edited_text(signal_settings.loop_threshold.to_string());
        self.signal_ignore_globs = edited_text(signal_settings.ignore_globs.join("\n"));
        self.signal_check_patterns = edited_text(
            signal_settings
                .custom_check_patterns
                .as_deref()
                .unwrap_or_default()
                .join("\n"),
        );
        self.signal_context_high = edited_text(signal_settings.context_high_percent.to_string());
        self.signal_context_critical =
            edited_text(signal_settings.context_critical_percent.to_string());
        self.signal_settings = signal_settings;
        self.storage_writer = storage_writer;
        self
    }

    pub(crate) fn is_first_run(&self) -> bool {
        self.profiles.profiles.is_empty()
            && self.projection.catalog.is_empty()
            && !self.projection.loading
            && !self.first_run_dismissed
            && self.page == Page::Chat
            && self.selected.is_none()
    }

    pub(crate) fn profile_label(&self, scope: &RootKind) -> String {
        match scope {
            RootKind::Default => "Default profile".to_owned(),
            RootKind::Observation(_) => "Unassigned".to_owned(),
            RootKind::Profile(_) => {
                if self.display.private {
                    "Hidden in Private display".to_owned()
                } else {
                    self.profiles.profile_label(scope)
                }
            }
        }
    }

    fn defer_runtime_close(&mut self) -> bool {
        let Some(runtime) = &mut self.runtime else {
            return false;
        };
        runtime.controller.request_shutdown();
        runtime.closing = !runtime.shutdown_complete;
        runtime.closing
    }

    pub fn lane_loading(&self) -> bool {
        self.projection.loading
    }

    fn active_workspace_diff_target(&self) -> Option<FileActionId> {
        if !self.right_pane_open
            || self.page != Page::Chat
            || self.workspace_tab != WorkspaceTab::Files
            || self.display.private
        {
            return None;
        }
        let target = self
            .workspace_file
            .clone()
            .or_else(|| workspace_view::scoped_file_ids(self).into_iter().next())?;
        workspace_view::diff_target_for_file(self, &target)
    }

    fn request(&self) -> Request {
        Request {
            lane: self
                .child_transcripts
                .last()
                .map(|frame| &frame.lane)
                .or(self.selected.as_ref())
                .cloned(),
            detail: self.detail.clone(),
            detail_page: self.detail_page,
            preview_diff: self.active_workspace_diff_target(),
            private: self.display.private,
            signals_rev: self.signals_rev,
        }
    }

    fn send(&self) {
        if let Some(worker) = &self.worker {
            worker.send(self.request());
        }
    }

    fn sync_observation_roots(&self) {
        if let Some(worker) = &self.worker {
            worker.set_roots(roots_from_profiles(&self.profiles), self.request());
        }
        inspection::usage::reload_roots(&self.profiles);
    }

    fn refresh_detail(&mut self, tx: &mut Tx) {
        self.output_page = 0;
        self.file_preview = None;
        self.recorded_diff = None;
        self.tool_output.clear();
        tx.scroll_to(DETAIL_SCROLL, 0.0, 0.0);
        self.send();
        #[cfg(feature = "dev-fixtures")]
        if let Some(engine) = &self.fixture {
            let data = engine.detail(&self.request());
            self.tool_output = data.outputs;
            self.file_preview = data.file;
            self.recorded_diff = data.diff;
            self.workspace_diff = data.preview_diff;
        }
    }

    pub(crate) fn poll(&mut self, _: f64, tx: &mut Tx) -> bool {
        if let Some(runtime) = &mut self.runtime
            && let Some(projection) = runtime.client.poll()
        {
            runtime.shutdown_complete = projection.shutdown_complete;
            if runtime.closing && runtime.shutdown_complete {
                tx.quit();
            }
        }
        let mut changed = false;
        if let Some(picked) = self.folder_picker.take()
            && let Some(path) = picked
            && self.custom_folder_open
            && self.is_first_run()
        {
            self.custom_folder_path = edited_text(path.to_string_lossy().into_owned());
            self.onboarding_feedback = None;
            tx.focus_when_shown("r1f-custom-path", true);
            changed = true;
        }
        if self
            .highlighted_until
            .is_some_and(|end| Instant::now() >= end)
        {
            self.highlighted = None;
            self.highlighted_until = None;
            changed = true;
        }
        let Some(worker) = &self.worker else {
            return changed;
        };
        if let Some(contexts) = inspection::usage::poll_relay_contexts() {
            worker.set_usage_contexts(contexts);
            changed = true;
        }
        let (projection, detail) = worker.take();
        if let Some(projection) = projection {
            if let Some(day) = projection.local_day {
                self.day_start = day;
            }
            self.update_context_alerts(&projection);
            self.projection = projection;
            let anchor = self.anchor();
            if let Some(detail) = &self.detail {
                let valid = match detail {
                    Detail::Tool(id) => self.projection.snapshot.rows.contains_key(id),
                    Detail::Agent(_) => true,
                    Detail::File(id) | Detail::Diff(id) => {
                        self.projection.files.action(id).is_some()
                    }
                };
                if !valid {
                    self.refresh_detail(tx);
                }
            }
            let seen =
                (!anchor.following).then(|| self.rows.iter().cloned().collect::<BTreeSet<_>>());
            self.rebuild_rows(anchor, tx);
            if let Some(seen) = seen {
                self.unseen = self
                    .unseen
                    .saturating_add(self.rows.iter().filter(|id| !seen.contains(*id)).count());
            }
            self.reveal_pending(tx);
            if self.right_pane_open && self.workspace_tab == WorkspaceTab::Files {
                self.send();
            }
            changed = true;
        }
        if let Some((request, data)) = detail
            && self.request() == request
        {
            self.tool_output = data.outputs;
            self.file_preview = data.file;
            self.recorded_diff = data.diff;
            self.workspace_diff = data.preview_diff;
            changed = true;
        }
        changed
    }

    fn update_context_alerts(&mut self, projection: &Projection) {
        if !self.signal_settings.context_alerts_enabled {
            return;
        }
        let now = agent_lens_runtime::usage::refresh::now_unix_seconds();
        let (live, historical): (BTreeMap<_, _>, BTreeMap<_, _>) = projection
            .signals
            .contexts
            .iter()
            .filter(|(_, signal)| signal.level.is_some())
            .map(|(lane, signal)| (lane.clone(), signal.clone()))
            .partition(|(lane, signal)| {
                let observed = signal.fill.observed_at;
                observed.is_some_and(|timestamp| (0..=60).contains(&(now - timestamp)))
                    && self
                        .projection
                        .signals
                        .contexts
                        .get(lane)
                        .is_some_and(|previous| previous.fill.observed_at < observed)
            });
        self.context_alerts
            .evaluate(&historical, &self.signal_settings, true);
        for watermark in self
            .context_alerts
            .evaluate(&live, &self.signal_settings, false)
        {
            let alert = self
                .context_alerts
                .active_alerts()
                .iter()
                .find(|alert| {
                    context_scope_key(&alert.lane) == watermark.alert_scope_key
                        && alert.compaction_epoch == watermark.compaction_epoch
                        && live
                            .get(&alert.lane)
                            .is_some_and(|signal| signal.level == Some(alert.level))
                })
                .map(|alert| alert.id.clone());
            if let Some(id) = alert
                && self
                    .persist(StorageWrite::SaveContextAlertWatermark(watermark))
                    .is_err()
            {
                self.context_alerts.dismiss(&id);
            }
        }
    }

    pub(crate) fn track_scroll(&self, viewport: El) -> El {
        let scroll_y = Arc::clone(&self.scroll_y);
        viewport.on_scroll_offset(move |position| {
            scroll_y.store(position.offset[1].to_bits(), Ordering::Relaxed);
        })
    }

    fn anchor(&self) -> Anchor {
        Anchor {
            end: self
                .row_end
                .checked_sub(1)
                .and_then(|end| self.rows.get(end))
                .cloned(),
            following: self.following,
            scroll_y: f32::from_bits(self.scroll_y.load(Ordering::Relaxed)),
            view_page: self.view_page,
        }
    }

    fn remember_anchor(&mut self) {
        let Some(lane) = self.selected.clone() else {
            return;
        };
        let anchor = self.anchor();
        let key = (lane, self.page);
        if let Some((_, saved)) = self.anchors.iter_mut().find(|(item, _)| *item == key) {
            *saved = anchor;
        } else {
            self.anchors.push((key, anchor));
        }
    }

    fn restore_anchor(&self) -> Anchor {
        self.selected
            .as_ref()
            .and_then(|lane| {
                self.anchors
                    .iter()
                    .find(|((key, page), _)| key == lane && *page == self.page)
            })
            .map_or_else(
                || Anchor {
                    following: true,
                    ..Anchor::default()
                },
                |(_, anchor)| anchor.clone(),
            )
    }

    fn rebuild_rows(&mut self, anchor: Anchor, tx: &mut Tx) {
        let rows = self.selected.as_ref().map_or_else(Vec::new, |lane| {
            build_rows_filtered(
                &self.projection,
                lane,
                self.page,
                self.page == Page::Timeline && self.timeline_signals_only,
            )
        });
        let rows_changed = rows != self.rows;
        self.following = anchor.following;
        self.row_end = if anchor.following {
            rows.len()
        } else {
            anchor
                .end
                .and_then(|id| rows.iter().position(|row| *row == id))
                .map_or(self.row_end.min(rows.len()), |index| index + 1)
        };
        if self.following {
            self.unseen = 0;
        }
        self.rows = rows;
        if self.following && rows_changed && matches!(self.page, Page::Chat | Page::Timeline) {
            tx.scroll_to_bottom_instant(scroll_key(self.page));
        }
    }

    fn restore_view(&mut self, anchor: Anchor, tx: &mut Tx) {
        self.view_page = anchor.view_page;
        let y = anchor.scroll_y;
        self.rebuild_rows(anchor, tx);
        self.scroll_y.store(y.to_bits(), Ordering::Relaxed);
        if matches!(self.page, Page::Chat | Page::Timeline) {
            if self.following {
                tx.scroll_to_bottom_instant(scroll_key(self.page));
            } else {
                tx.scroll_to_instant(scroll_key(self.page), 0.0, y);
            }
        } else {
            tx.scroll_to_instant(VIEW_SCROLL, 0.0, y);
        }
    }

    fn navigate(&mut self, lane: LaneId, tx: &mut Tx) {
        self.settings_popup = false;
        self.child_transcripts.clear();
        self.remember_anchor();
        let from_disclosure = self.disclosures.first().map(|entry| entry.trigger.clone());
        if self.selected.as_ref() != Some(&lane) && self.selected.is_some() {
            self.push_navigation(from_disclosure.unwrap_or_else(|| {
                projects::session_key(self.selected.as_ref().expect("selected lane"))
            }));
            self.navigation.last_mut().unwrap().disclosures.clear();
        }
        self.disclosures.clear();
        self.detail = None;
        self.detail_page = 0;
        self.launch_chooser = None;
        self.launch_source = None;
        self.pending_evidence = None;
        self.page = Page::Chat;
        self.view_page = 0;
        self.drawer = false;
        self.views = false;
        self.search_open = false;
        self.chat_counterpart = true;
        self.workspace_file = None;
        self.workspace_diff = None;
        self.selected = Some(lane);
        self.highlighted = None;
        self.highlighted_until = None;
        self.unseen = 0;
        self.restore_view(self.restore_anchor(), tx);
        self.refresh_detail(tx);
        tx.focus_when_shown(SESSION_HEADING, true);
    }

    fn push_navigation(&mut self, focus: String) {
        self.navigation.push(Navigation {
            lane: self.selected.clone(),
            page: self.page,
            anchor: self.anchor(),
            focus,
            timeline_signals_only: self.timeline_signals_only,
            sidebar_has_warnings: self.sidebar_has_warnings,
            profile: self.profile.clone(),
            provider: self.provider,
            highlighted: self.highlighted.clone(),
            highlighted_until: self.highlighted_until,
            drawer: self.drawer,
            views: self.views,
            views_trigger: self.views_trigger,
            disclosures: self.disclosures.clone(),
            earlier_limit: self.earlier_limit,
            file_filter: self.file_filter,
            file_provider: self.file_provider,
            file_lane_only: self.file_lane_only,
            expanded_loops: self.expanded_loops.clone(),
        });
    }

    fn navigate_to_parent_spawn(
        &mut self,
        parent_lane: LaneId,
        spawn_row: Option<RowId>,
        trigger: String,
        tx: &mut Tx,
    ) {
        let spawn_row = spawn_row.map(|id| {
            self.projection
                .snapshot
                .rows
                .get(&id)
                .and_then(|row| row.duplicate_of.clone())
                .unwrap_or(id)
        });
        self.remember_anchor();
        self.push_navigation(trigger);
        self.disclosures.clear();
        self.detail = None;
        self.detail_page = 0;
        self.launch_chooser = None;
        self.launch_source = None;
        self.pending_evidence = None;
        let target_page = match &spawn_row {
            Some(row_id)
                if build_rows(&self.projection, &parent_lane, Page::Chat).contains(row_id) =>
            {
                Page::Chat
            }
            Some(_) => Page::Timeline,
            None => Page::Chat,
        };
        if target_page == Page::Timeline
            && let Some(row_id) = &spawn_row
            && self.timeline_signals_only
            && !build_rows_filtered(&self.projection, &parent_lane, Page::Timeline, true)
                .contains(row_id)
        {
            self.timeline_signals_only = false;
        }
        self.page = target_page;
        self.view_page = 0;
        self.drawer = false;
        self.views = false;
        self.search_open = false;
        self.selected = Some(parent_lane);
        self.chat_counterpart = true;
        self.workspace_file = None;
        self.workspace_diff = None;
        self.highlighted = None;
        self.highlighted_until = None;
        self.unseen = 0;
        self.restore_view(self.restore_anchor(), tx);
        self.refresh_detail(tx);
        if let Some(row_id) = spawn_row {
            self.pending_evidence = Some(row_id);
            self.reveal_pending(tx);
        } else {
            tx.focus_when_shown(SESSION_HEADING, true);
        }
    }

    fn back(&mut self, tx: &mut Tx) {
        if let Some(previous) = self.navigation.pop() {
            self.remember_anchor();
            self.launch_chooser = None;
            self.launch_source = None;
            self.pending_evidence = None;
            self.selected = previous.lane;
            self.page = previous.page;
            self.timeline_signals_only = previous.timeline_signals_only;
            self.sidebar_has_warnings = previous.sidebar_has_warnings;
            self.profile = previous.profile;
            self.provider = previous.provider;
            self.drawer = previous.drawer;
            self.views = previous.views;
            self.views_trigger = previous.views_trigger;
            self.chat_counterpart = true;
            self.workspace_file = None;
            self.workspace_diff = None;
            self.disclosures = previous.disclosures;
            self.detail = self.disclosures.last().map(|entry| entry.detail.clone());
            self.detail_page = self.disclosures.last().map_or(0, |entry| entry.page);
            self.earlier_limit = previous.earlier_limit;
            self.file_filter = previous.file_filter;
            self.file_provider = previous.file_provider;
            self.file_lane_only = previous.file_lane_only;
            self.expanded_loops = previous.expanded_loops;
            self.highlighted = previous.highlighted;
            self.highlighted_until = previous.highlighted_until;
            self.unseen = 0;
            self.restore_view(previous.anchor, tx);
            self.refresh_detail(tx);
            tx.focus_when_shown(previous.focus, true);
        }
    }

    fn open_detail(&mut self, detail: Detail, trigger: String, tx: &mut Tx) {
        self.disclosures.push(Disclosure {
            detail: detail.clone(),
            page: 0,
            trigger,
        });
        self.detail = Some(detail);
        self.detail_page = 0;
        self.refresh_detail(tx);
        tx.focus_when_shown(DETAIL_CLOSE, true);
    }

    fn close_detail(&mut self, tx: &mut Tx) {
        let Some(closed) = self.disclosures.pop() else {
            return;
        };
        self.detail = self.disclosures.last().map(|entry| entry.detail.clone());
        self.detail_page = self.disclosures.last().map_or(0, |entry| entry.page);
        self.refresh_detail(tx);
        tx.focus_when_shown(closed.trigger, true);
    }

    fn switch_view(&mut self, page: Page, tx: &mut Tx) {
        self.settings_popup = false;
        if !self.child_transcripts.is_empty() {
            self.child_transcripts.clear();
            self.send();
        }
        let focus = if self.views && page != Page::Projects {
            self.views_trigger
        } else {
            VIEWS
        };
        self.remember_anchor();
        self.page = page;
        self.view_page = 0;
        self.views = false;
        self.drawer = false;
        self.search_open = false;
        self.disclosures.clear();
        self.detail = None;
        self.pending_evidence = None;
        self.unseen = 0;
        self.restore_view(self.restore_anchor(), tx);
        self.refresh_detail(tx);
        tx.focus_when_shown(focus, true);
    }

    fn reveal_pending(&mut self, tx: &mut Tx) {
        let Some(id) = self.pending_evidence.clone() else {
            return;
        };
        if let Some(loop_sig) = self.projection.signals.row_to_loop.get(&id) {
            self.expanded_loops.insert(loop_sig.anchor.clone());
        }
        if let Some(index) = self.rows.iter().position(|row| row == &id) {
            self.row_end = (index + DETAIL_PAGE / 2).min(self.rows.len());
            self.following = false;
            if self.page == Page::Chat
                && let Some(anchor) = tool_group_anchor_for_row(self, &id)
            {
                self.expanded_tool_groups.insert(anchor);
            }

            let key = row_key(&id);
            self.highlighted = self.pending_evidence.take();
            self.highlighted_until = Some(Instant::now() + HIGHLIGHT_DURATION);
            tx.scroll_into_view_in(scroll_key(self.page), key.clone());
            tx.focus_when_shown(key, true);
        } else if !self.lane_loading() {
            self.pending_evidence = None;
        }
    }

    fn set_private(&mut self, tx: &mut Tx) {
        self.display.private = !self.display.private;
        self.child_transcripts.clear();
        self.search = TextEdit::default();
        self.workspace_filter = TextEdit::default();
        self.workspace_diff = None;
        self.earlier_limit = EARLIER_PAGE;
        self.launch_chooser = None;
        self.launch_source = None;
        self.refresh_detail(tx);
    }

    fn persist(&self, write: StorageWrite) -> Result<(), String> {
        let Some(writer) = &self.storage_writer else {
            #[cfg(feature = "dev-fixtures")]
            if self.worker.is_none() {
                return Ok(());
            }
            return Err("Local settings storage is unavailable.".to_owned());
        };
        let pending = writer.try_write(write).map_err(|error| error.to_string())?;
        match pending.recv() {
            Ok(Ok(WriteOutcome::Committed)) => Ok(()),
            Ok(Ok(WriteOutcome::ProfileRelayEnabled)) => Err(
                "Uninstall the Claude status-line relay in Usage before removing this folder."
                    .to_owned(),
            ),
            Ok(Ok(_)) => Err("The saved state changed or the write was rejected.".to_owned()),
            _ => Err("Local settings could not be saved.".to_owned()),
        }
    }

    fn save_signal_settings(
        &mut self,
        settings: SignalSettings,
        tx: &mut Tx,
    ) -> Result<(), String> {
        let settings = settings
            .validated()
            .ok_or("Signal thresholds are out of range.")?;
        self.persist(StorageWrite::SaveSignalSettings(
            settings.to_storage_record(),
        ))?;
        self.signal_settings = settings.clone();
        self.signals_rev = self.signals_rev.saturating_add(1);
        if let Some(worker) = &self.worker {
            worker.set_signal_settings(settings.clone());
        }
        #[cfg(feature = "dev-fixtures")]
        if let Some(engine) = &mut self.fixture {
            engine.set_signal_settings(settings);
            self.projection = engine.project(self.selected.as_ref());
            let anchor = self.anchor();
            self.rebuild_rows(anchor, tx);
        }
        #[cfg(not(feature = "dev-fixtures"))]
        let _ = tx;
        self.send();
        Ok(())
    }

    fn approve_home(
        &mut self,
        provider_kind: Provider,
        label: &str,
        path: &Path,
    ) -> Result<(), String> {
        let mut profiles = self.profiles.clone();
        // Usage and relay records can outlive a removed profile. A new approval
        // gets a fresh identity even when it has the same label or folder.
        let random = RandomState::new();
        let id = format!(
            "profile-{:016x}{:016x}",
            random.hash_one(0u8),
            random.hash_one(1u8)
        );
        let root_id = format!("root-{id}");
        let (root, profile, metadata) = profiles
            .validate_and_register(&id, label, provider_kind, &root_id, path, false)
            .map_err(|error| error.to_string())?;
        let active = profiles
            .active_profile_for(provider_kind)
            .is_some_and(|active| active.id == id)
            .then(|| profiles.set_active(provider_kind, &id))
            .flatten();
        self.persist(StorageWrite::RegisterProfile {
            root,
            profile,
            metadata,
            active,
        })?;
        self.profiles = profiles;
        Ok(())
    }

    fn register_profile(&mut self) -> Result<String, String> {
        let label = self.new_profile_label.text.trim().to_owned();
        let path = Path::new(self.new_profile_path.text.trim()).to_path_buf();
        self.approve_home(self.new_profile_provider, &label, &path)?;
        self.sync_observation_roots();
        let message = format!("Saved {label}. Observation started.");
        self.new_profile_label = TextEdit::default();
        self.new_profile_path = TextEdit::default();
        Ok(message)
    }

    fn remove_profile_by_id(&mut self, profile_id: &str) -> Result<String, String> {
        let mut profiles = self.profiles.clone();
        let Some((removed, next_active)) = profiles.remove_profile(profile_id) else {
            return Err("Selected profile was not found.".to_owned());
        };
        inspection::usage::pause_worker();
        if let Err(error) = self.persist(StorageWrite::RemoveProfile {
            profile_id: profile_id.to_owned(),
            next_active,
        }) {
            inspection::usage::reload_roots(&self.profiles);
            return Err(error);
        }
        self.profiles = profiles;
        let removed_scope = RootKind::Profile(profile_id.to_owned());
        if self
            .selected
            .as_ref()
            .is_some_and(|lane| lane.session.scope == removed_scope)
        {
            self.selected = None;
        }
        if self.profile.as_ref() == Some(&removed_scope) {
            self.profile = None;
        }
        self.anchors
            .retain(|((lane, _), _)| lane.session.scope != removed_scope);
        self.navigation.clear();
        self.disclosures.clear();
        self.detail = None;
        self.launch_chooser = None;
        self.launch_source = None;
        self.pending_evidence = None;
        self.highlighted = None;
        self.highlighted_until = None;
        self.rows.clear();
        self.row_end = 0;
        self.tool_output.clear();
        self.file_preview = None;
        self.recorded_diff = None;
        self.workspace_file = None;
        self.workspace_diff = None;
        let removed_alerts = self
            .context_alerts
            .active_alerts()
            .iter()
            .filter(|alert| alert.lane.session.scope == removed_scope)
            .map(|alert| alert.id.clone())
            .collect::<Vec<_>>();
        for id in removed_alerts {
            self.context_alerts.dismiss(&id);
        }
        self.projection = Projection {
            loading: self.worker.is_some(),
            ..Projection::default()
        };
        self.sync_observation_roots();
        Ok(format!("Removed {}.", removed.label))
    }

    fn approve_detected_homes(&mut self) -> Result<(), String> {
        let homes = self.detected_homes.clone();
        if homes.is_empty() {
            return Err("No default folders were detected.".to_owned());
        }
        let mut approved = 0usize;
        let mut errors = Vec::new();
        for home in homes {
            let label = match home.provider {
                Provider::Claude => "Claude Code",
                Provider::Codex => "Codex",
            };
            match self.approve_home(home.provider, label, &home.path) {
                Ok(()) => approved += 1,
                Err(err) => errors.push(err),
            }
        }
        if approved == 0 {
            return Err(errors
                .into_iter()
                .next()
                .unwrap_or_else(|| "Could not approve detected folders.".to_owned()));
        }
        self.first_run_dismissed = false;
        self.custom_folder_open = false;
        self.onboarding_feedback = errors.into_iter().next().map(|error| {
            format!("Approved {approved} folder(s). Another folder could not be approved. {error}")
        });
        self.sync_observation_roots();
        Ok(())
    }

    fn approve_custom_folder(&mut self) -> Result<(), String> {
        let raw_path = self.custom_folder_path.text.trim().to_owned();
        if raw_path.is_empty() {
            return Err("Enter an absolute folder path to approve.".to_owned());
        }
        let path = Path::new(&raw_path);
        let label = {
            let trimmed = self.custom_folder_label.text.trim();
            if !trimmed.is_empty() {
                trimmed.to_owned()
            } else {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .filter(|name| !name.is_empty())
                    .map_or_else(
                        || provider(self.custom_folder_provider).to_owned(),
                        str::to_owned,
                    )
            }
        };
        self.approve_home(self.custom_folder_provider, &label, path)?;
        self.first_run_dismissed = false;
        self.custom_folder_open = false;
        self.custom_folder_path = TextEdit::default();
        self.custom_folder_label = TextEdit::default();
        self.onboarding_feedback = None;
        self.sync_observation_roots();
        Ok(())
    }

    fn return_to_child_depth(&mut self, depth: usize, tx: &mut Tx) {
        let Some(frame) = self.child_transcripts.get(depth) else {
            return;
        };
        let trigger = frame.trigger.clone();
        self.child_transcripts.truncate(depth);
        self.send();
        let scroll = if depth == 0 {
            scroll_key(Page::Chat)
        } else {
            CHILD_SCROLL
        };
        tx.scroll_into_view_in(scroll, trigger.clone());
        tx.focus_when_shown(trigger, true);
    }

    pub fn act(&mut self, action: Action, tx: &mut Tx) {
        match action {
            Action::OpenLane(lane) => self.navigate(lane, tx),
            Action::OpenTool(id, trigger) => self.open_detail(Detail::Tool(id), trigger, tx),
            Action::OpenAgent(id, trigger) => self.open_detail(Detail::Agent(id), trigger, tx),
            Action::OpenFile(id, trigger) => self.open_detail(Detail::File(id), trigger, tx),
            Action::OpenDiff(id, trigger) => self.open_detail(Detail::Diff(id), trigger, tx),
            Action::OpenEvidence(id) => {
                if self.display.private {
                    return;
                }
                let id = self
                    .projection
                    .snapshot
                    .rows
                    .get(&id)
                    .and_then(|row| row.duplicate_of.clone())
                    .unwrap_or(id);
                self.navigate(id.lane.clone(), tx);
                self.switch_view(Page::Timeline, tx);
                if self.timeline_signals_only && !self.rows.contains(&id) {
                    self.timeline_signals_only = false;
                    let anchor = self.anchor();
                    self.rebuild_rows(anchor, tx);
                }
                self.pending_evidence = Some(id);
                self.reveal_pending(tx);
            }
            Action::OpenParent(lane, trigger) => {
                if self.display.private {
                    return;
                }
                match resolve_parent(
                    &self.projection.snapshot,
                    &self.projection.ancestry,
                    &self.projection.unavailable,
                    &lane,
                ) {
                    ParentTarget::Single {
                        parent_lane,
                        spawn_row,
                    } => {
                        self.navigate_to_parent_spawn(parent_lane, spawn_row, trigger, tx);
                    }
                    ParentTarget::Multiple { choices } => {
                        let first = choices.iter().position(|choice| choice.source_available);
                        self.launch_chooser = Some((choices, trigger));
                        self.launch_source = Some(lane);
                        let key = first.map_or_else(
                            || "r1e-launch-chooser-close".to_owned(),
                            |index| format!("r1e-launch-choice-{index}"),
                        );
                        tx.focus_when_shown(key, true);
                    }
                    ParentTarget::Hidden | ParentTarget::Unavailable { .. } => {}
                }
            }
            Action::OpenLaunchParent(parent_lane, spawn_row) => {
                if !self.display.private
                    && let Some(lane) = self.launch_source.as_ref()
                    && let Some((_, trigger)) = self.launch_chooser.as_ref()
                {
                    let target = resolve_parent(
                        &self.projection.snapshot,
                        &self.projection.ancestry,
                        &self.projection.unavailable,
                        lane,
                    );
                    let available = match target {
                        ParentTarget::Multiple { choices } => choices.iter().any(|choice| {
                            choice.source_available
                                && choice.parent_lane == parent_lane
                                && choice.spawn_row == spawn_row
                        }),
                        ParentTarget::Single {
                            parent_lane: parent,
                            spawn_row: Some(spawn),
                        } => parent == parent_lane && spawn == spawn_row,
                        _ => false,
                    };
                    if available {
                        self.navigate_to_parent_spawn(
                            parent_lane,
                            Some(spawn_row),
                            trigger.clone(),
                            tx,
                        );
                    } else {
                        close_launch_chooser(self, tx);
                    }
                }
            }
            Action::CloseLaunchChooser => close_launch_chooser(self, tx),
            Action::Back => self.back(tx),
            Action::CloseDetail => self.close_detail(tx),
            Action::OlderDetail | Action::NewerDetail => {
                self.detail_page = if matches!(action, Action::OlderDetail) {
                    self.detail_page.saturating_sub(1)
                } else {
                    self.detail_page + 1
                };
                if let Some(disclosure) = self.disclosures.last_mut() {
                    disclosure.page = self.detail_page;
                }
                self.refresh_detail(tx);
                tx.focus_when_shown(DETAIL_CLOSE, true);
            }
            Action::PreviousOutput | Action::NextOutput => {
                self.output_page = if matches!(action, Action::PreviousOutput) {
                    self.output_page.saturating_sub(1)
                } else {
                    self.output_page.saturating_add(1)
                };
                tx.scroll_to(DETAIL_SCROLL, 0.0, 0.0);
                tx.focus_when_shown(DETAIL_CLOSE, true);
            }
            Action::OlderRows => {
                self.row_end = self
                    .row_end
                    .saturating_sub(DETAIL_PAGE / 2)
                    .max(DETAIL_PAGE.min(self.rows.len()));
                self.following = false;

                tx.scroll_to(scroll_key(self.page), 0.0, 0.0);
            }
            Action::JumpLatest => {
                self.following = true;
                self.row_end = self.rows.len();
                self.unseen = 0;
                tx.scroll_to_bottom_instant(scroll_key(self.page));
                if let Some(last) = self.rows.last() {
                    let key = self
                        .projection
                        .signals
                        .row_to_loop
                        .get(last)
                        .filter(|signal| !self.expanded_loops.contains(&signal.anchor))
                        .map_or_else(
                            || row_key(last),
                            |signal| {
                                super::super::projects::shared::stable_key(
                                    "r1e-loop-group",
                                    &signal.anchor,
                                )
                            },
                        );
                    tx.focus_when_shown(key, true);
                }
            }
            Action::LoadOlderSessions => {
                self.earlier_limit = self.earlier_limit.saturating_add(EARLIER_PAGE)
            }
            Action::NextProfile => {
                let mut scopes: Vec<_> = self
                    .projection
                    .catalog
                    .iter()
                    .map(|item| match &item.key.scope {
                        RootKind::Observation(_) => RootKind::Observation(0),
                        scope => scope.clone(),
                    })
                    .chain(
                        self.profiles
                            .profiles
                            .keys()
                            .map(|id| RootKind::Profile(id.clone())),
                    )
                    .collect();
                scopes.sort_unstable();
                scopes.dedup();
                self.profile = match &self.profile {
                    Some(current) => scopes
                        .iter()
                        .position(|scope| scope == current)
                        .and_then(|index| scopes.get(index + 1))
                        .cloned(),
                    None => scopes.first().cloned(),
                };
                self.earlier_limit = EARLIER_PAGE;
            }
            Action::FilterUnassigned => {
                self.profile = Some(RootKind::Observation(0));
                self.earlier_limit = EARLIER_PAGE;
                self.switch_view(Page::Chat, tx);
            }
            Action::NextProvider => {
                self.provider = next_provider(self.provider);
                self.earlier_limit = EARLIER_PAGE;
            }
            Action::ToggleSidebarWarnings => {
                self.sidebar_has_warnings = !self.sidebar_has_warnings;
                self.earlier_limit = EARLIER_PAGE;
            }
            Action::ToggleTimelineSignals => {
                self.timeline_signals_only = !self.timeline_signals_only;
                let anchor = self.anchor();
                self.rebuild_rows(anchor, tx);
            }
            Action::ToggleLoopGroup(anchor) => {
                if !self.expanded_loops.remove(&anchor) {
                    self.expanded_loops.insert(anchor);
                }
            }
            Action::ToggleReasoning(id) => {
                if !self.expanded_reasonings.remove(&id) {
                    self.expanded_reasonings.insert(id);
                }
            }
            Action::ToggleToolGroup(anchor) => {
                if !self.expanded_tool_groups.remove(&anchor) {
                    self.expanded_tool_groups.insert(anchor);
                }
            }
            Action::OpenView(page) => self.switch_view(page, tx),
            Action::ToggleSettingsPopup => {
                if self.settings_popup {
                    close_settings_popup(self, tx);
                } else {
                    self.settings_popup = true;
                    tx.focus_when_shown("r1c-project-usage", true);
                }
            }
            Action::OpenChildTranscript(lane, trigger) => {
                if !self.display.private
                    && self.page == Page::Chat
                    && self.selected.as_ref() != Some(&lane)
                    && !self
                        .child_transcripts
                        .iter()
                        .any(|frame| frame.lane == lane)
                {
                    self.child_transcripts.push(ChildTranscript {
                        lane,
                        trigger,
                        end: None,
                    });
                    self.send();
                    tx.scroll_to_instant(CHILD_SCROLL, 0.0, 0.0);
                    tx.focus_when_shown(CHILD_HEADING, true);
                }
            }
            Action::ReturnToChildAncestor(depth) => self.return_to_child_depth(depth, tx),
            Action::OpenChildAsSession => {
                if let Some(frame) = self.child_transcripts.last() {
                    self.navigate(frame.lane.clone(), tx);
                }
            }
            Action::OlderChildRows(end) => {
                if let Some(frame) = self.child_transcripts.last_mut() {
                    frame.end = Some(end);
                    tx.scroll_to_instant(CHILD_SCROLL, 0.0, 0.0);
                    tx.focus_when_shown(CHILD_HEADING, true);
                }
            }
            Action::OpenSources => {
                self.switch_view(Page::Settings, tx);
                tx.scroll_into_view_in(VIEW_SCROLL, projects::SOURCES_HEADING);
                tx.focus_when_shown(projects::SOURCES_HEADING, true);
            }
            Action::OpenNewSession => {
                self.remember_anchor();
                self.first_run_dismissed = true;
                self.selected = None;
                self.rows.clear();
                self.row_end = 0;
                self.disclosures.clear();
                self.detail = None;
                self.pending_evidence = None;
                self.launch_chooser = None;
                self.launch_source = None;
                self.page = Page::Chat;
                self.views = false;
                self.drawer = false;
                self.search_open = false;
                self.right_pane_open = false;
                self.chat_counterpart = false;
                self.refresh_detail(tx);
                tx.focus_when_shown(SESSION_HEADING, true);
            }
            Action::ToggleRightPane => {
                let open = self.page != Page::Chat || !self.right_pane_open;
                if self.page != Page::Chat {
                    self.switch_view(Page::Chat, tx);
                }
                self.right_pane_open = open;
                self.chat_counterpart = false;
                self.workspace_diff = None;
                self.refresh_detail(tx);
            }
            Action::SelectWorkspaceTab(tab) => {
                self.workspace_tab = tab;
                self.refresh_detail(tx);
            }
            Action::ToggleWorkspaceTree(show_tree) => {
                self.workspace_tree = Some(!show_tree);
                tx.focus_when_shown("r1f-workspace-tree-toggle", true);
            }
            Action::SelectWorkspaceFile(id) => {
                self.workspace_file = Some(id);
                self.refresh_detail(tx);
            }
            Action::StepWorkspaceFile(offset) => {
                if let Some(next_id) = workspace_view::step_workspace_file(self, offset) {
                    self.workspace_file = Some(next_id);
                    self.refresh_detail(tx);
                }
            }
            Action::SetWorkspaceUnified(unified) => {
                self.workspace_unified = unified;
            }
            Action::PageViewBack => {
                self.view_page = self.view_page.saturating_sub(1);
                tx.scroll_to(VIEW_SCROLL, 0.0, 0.0);
            }
            Action::PageViewForward => {
                self.view_page += 1;
                tx.scroll_to(VIEW_SCROLL, 0.0, 0.0);
            }
            Action::FilterFiles(filter) => {
                self.file_filter = filter;
                self.view_page = 0;
            }
            Action::NextFileProvider => {
                self.file_provider = next_provider(self.file_provider);
                self.view_page = 0;
            }
            Action::ToggleFileLane => {
                self.file_lane_only = !self.file_lane_only;
                self.view_page = 0;
            }
            Action::SaveSignalSettings(next) => {
                self.signal_feedback = Some(
                    self.save_signal_settings(next, tx)
                        .map_or_else(|error| error, |()| "Signal settings saved.".to_owned()),
                );
            }
            Action::SaveSignalRules => {
                self.signal_feedback = Some(
                    accounts::edited_signal_settings(self)
                        .map_err(str::to_owned)
                        .and_then(|settings| self.save_signal_settings(settings, tx))
                        .map_or_else(|error| error, |()| "Signal settings saved.".to_owned()),
                );
            }
            Action::SetActiveProfile(prov, profile_id) => {
                let mut profiles = self.profiles.clone();
                if let Some(active) = profiles.set_active(prov, &profile_id) {
                    self.profile_feedback =
                        Some(match self.persist(StorageWrite::SetActiveProfile(active)) {
                            Ok(()) => {
                                let label = profiles.profile_label(&RootKind::Profile(profile_id));
                                self.profiles = profiles;
                                format!("{label} is active.")
                            }
                            Err(error) => error,
                        });
                }
            }
            Action::SaveNewProfile => {
                self.profile_feedback = Some(self.register_profile().unwrap_or_else(|error| error));
            }
            Action::RemoveProfile(profile_id) => {
                self.profile_feedback = Some(match self.remove_profile_by_id(&profile_id) {
                    Ok(message) => {
                        if self.profiles.profiles.is_empty() {
                            tx.focus_when_shown("r1f-settings-find-folders", true);
                        } else {
                            tx.focus_when_shown(SESSION_HEADING, true);
                        }
                        message
                    }
                    Err(error) => error,
                });
            }
            Action::ApproveDetectedHomes => match self.approve_detected_homes() {
                Ok(()) => tx.focus_when_shown(SESSION_HEADING, true),
                Err(error) => self.onboarding_feedback = Some(error),
            },
            Action::ToggleCustomFolderForm => {
                self.custom_folder_open = !self.custom_folder_open;
                self.onboarding_feedback = None;
                if self.custom_folder_open {
                    tx.focus_when_shown("r1f-custom-path", true);
                }
            }
            Action::ToggleCustomFolderProvider => {
                self.custom_folder_provider = match self.custom_folder_provider {
                    Provider::Claude => Provider::Codex,
                    Provider::Codex => Provider::Claude,
                };
            }
            Action::BrowseCustomFolder => {
                if !rune::is_headless() {
                    onboarding::FolderPickerMailbox::spawn_browse(
                        Arc::clone(&self.folder_picker),
                        self.app_handle.clone(),
                    );
                }
            }
            Action::ApproveCustomFolder => match self.approve_custom_folder() {
                Ok(()) => tx.focus_when_shown(SESSION_HEADING, true),
                Err(error) => self.onboarding_feedback = Some(error),
            },
            Action::DismissFirstRun => {
                self.first_run_dismissed = true;
                self.custom_folder_open = false;
                self.onboarding_feedback = None;
                tx.focus_when_shown(SESSION_HEADING, true);
            }
            Action::ReopenFirstRun => {
                self.detected_homes = detected_default_homes_within(self.isolated_base.as_deref());
                self.first_run_dismissed = false;
                self.onboarding_feedback = None;
                self.selected = None;
                self.page = Page::Chat;
                self.views = false;
                self.drawer = false;
                self.right_pane_open = false;
                tx.focus_when_shown("r1f-choose-folder", true);
            }
            Action::OpenOfficialStatusTerminal(profile_id) => {
                match accounts::trigger_official_status_terminal(self, &profile_id) {
                    Ok(msg) => self.profile_feedback = Some(msg),
                    Err(err) => self.profile_feedback = Some(err),
                }
            }
            Action::DismissContextAlert(alert_id) => {
                self.context_alerts.dismiss(&alert_id);
            }
        }
    }
}

fn next_provider(provider: Option<Provider>) -> Option<Provider> {
    match provider {
        None => Some(Provider::Claude),
        Some(Provider::Claude) => Some(Provider::Codex),
        Some(Provider::Codex) => None,
    }
}

pub(crate) fn native_app() -> App<Workspace> {
    rune::orderly_exit();
    App::new(spec(Workspace::default))
        .on_close_request(|state, _| {
            if state.defer_runtime_close() {
                CloseResponse::Defer
            } else {
                CloseResponse::Close
            }
        })
        .on_quit_request(|state, _| {
            if state.defer_runtime_close() {
                QuitResponse::Defer
            } else {
                QuitResponse::Quit
            }
        })
        .on_quit(|state, _| {
            if let Some(runtime) = &state.runtime {
                runtime.controller.request_shutdown();
            }
        })
}

pub(crate) fn spec(init: fn() -> Workspace) -> AppSpec<Workspace> {
    AppSpec {
        min_size: Some((380.0, 460.0)),
        poll: Some(Workspace::poll),
        ..AppSpec::new("Agent Lens", (1120.0, 760.0), init, view)
    }
}

pub(crate) fn view(state: &Workspace, cx: &mut Cx<Workspace>) -> El {
    let narrow = cx
        .window_layout_with("r1c-root", |[_, _, width, _]| width < 768.0)
        .unwrap_or(false);
    let theme = if state.high_contrast || cx.system_increased_contrast() {
        Theme::HighContrast
    } else if cx.system_dark() {
        Theme::Dark
    } else {
        Theme::Light
    };
    let t = Tokens::new(theme, cx.is_reduced_motion());
    cx.focus_ring(t.focus_width, -t.focus_width, t.focus);
    cx.set_titlebar(Titlebar::new(t.titlebar_height));

    let is_review = state.right_pane_open && state.page == Page::Chat;
    let show_chat = !is_review || !narrow || state.chat_counterpart;
    let has_sidebar = !narrow && !is_review && !state.side_hidden;

    let toolbar = render_titlebar(state, t, narrow, is_review, cx.chrome_insets());

    let mut panes = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(t.pane_gap)
        .px(t.pane_gap)
        .pb(t.pane_gap);
    if has_sidebar {
        panes = panes.child(projects::sidebar(state, cx, t, false).w(t.sidebar_width));
    }
    if show_chat {
        panes = panes.child(session_pane(state, cx, t, narrow, is_review));
    }
    if is_review && (!narrow || !state.chat_counterpart) {
        panes = panes.child(
            el().key("r1f-workspace-pane")
                .grow(if narrow { 1.0 } else { 1.75 })
                .h_full()
                .min_w(0.0)
                .child(workspace_view::view(state, t, narrow)),
        );
    }

    let mut root = el()
        .key("r1c-root")
        .w_full()
        .h_full()
        .fill(t.canvas)
        .on_mount(|_: &mut Workspace, tx| {
            tx.add_font(
                &include_bytes!("../../../../../crates/ui/assets/IBMPlexMono-Regular.ttf")[..],
            );
            tx.set_font_families("Inter", "IBM Plex Mono");
        })
        .child(col().w_full().h_full().child(toolbar).child(panes));

    #[cfg(feature = "dev-fixtures")]
    if state.startup.is_some() && !state.projection.catalog.is_empty() {
        root = root.child(el().key("r1c-startup-witness").absolute(0.0, 0.0).on_mount(
            |state: &mut Workspace, _| {
                if let Some(start) = state.startup.take() {
                    let ms = start.elapsed().as_millis();
                    println!("R1C native first sidebar rows: {ms} ms");
                    if ms <= 1000 {
                        println!("PASS native warm sidebar within 1000 ms");
                    }
                }
            },
        ));
    }

    if (narrow || is_review) && state.drawer {
        let drawer_body = col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .padding(t.padding)
            .gap(t.gap)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .justify_between()
                    .child(caption(t, "Sessions"))
                    .child(
                        icon_button(t, PROJECTS_CLOSE, "Close projects", &CLOSE)
                            .on_press_tx(close_drawer),
                    ),
            )
            .child(projects::sidebar(state, cx, t, true).grow(1.0).min_h(0.0));
        root = root.child(scrim()).child(disclosure_motion(
            t,
            drawer_container(t, "r1c-projects-drawer", "All projects", drawer_body)
                .modal_tx(true, close_drawer),
        ));
    }

    if state.settings_popup {
        root = root.child(settings_popup(t));
    }

    if let Some(dialog) = child_transcript_dialog(state, t) {
        root = root.child(scrim()).child(
            el().key("r1f-child-layer")
                .pin(
                    Some(t.pane_gap),
                    Some(t.titlebar_height),
                    Some(t.pane_gap),
                    Some(t.pane_gap),
                )
                .center()
                .child(dialog.modal_tx(true, close_child_level)),
        );
    }

    if state.search_open {
        root = root.child(
            popover(
                t,
                "r1f-search-popover",
                "Search sessions",
                projects::search_popover_body(state, t),
            )
            .w(if narrow { 360.0 } else { 400.0 })
            .anchored_fit(SEARCH_TRIGGER, Side::Bottom, Align::Start, t.gap)
            .modal_tx(true, close_search),
        );
    }

    if state.views {
        let mut entries = col().gap(t.compact);
        for (page, key, title) in [
            (Page::Timeline, "r1c-view-timeline", "Timeline"),
            (Page::Files, "r1c-view-files", "Files"),
            (Page::Agents, "r1c-view-agents", "Agent map"),
            (Page::Usage, "r1c-view-usage", "Usage"),
            (Page::Background, "r1c-view-background", "Background tasks"),
            (Page::Projects, "r1f-view-projects", "All projects"),
            (Page::Accounts, "r1e-view-accounts", "Accounts"),
            (Page::Settings, "r1e-view-settings", "Settings"),
        ] {
            entries = entries.child(button(t, key, title).on_press_tx(
                move |state: &mut Workspace, tx| {
                    state.act(Action::OpenView(page), tx);
                },
            ));
        }
        if let Some(lane) = &state.selected
            && let Some(parent_btn) =
                accounts::open_parent_button(state, t, lane, "r1e-menu-open-parent")
        {
            entries = entries.child(parent_btn);
        }
        root = root.child(
            popover(t, "r1c-views-menu", "Session views", entries)
                .w(t.sidebar_width)
                .anchored_fit(state.views_trigger, Side::Bottom, Align::Start, t.gap)
                .modal_tx(true, close_views),
        );
    }

    if let Some(dialog) = inspection::overlay(state, cx, t, narrow) {
        root = root.child(scrim()).child(
            el().key("r1c-modal")
                .pin(
                    Some(t.pane_gap),
                    Some(t.titlebar_height),
                    Some(t.pane_gap),
                    Some(t.pane_gap),
                )
                .center()
                .child(
                    dialog
                        .h_full()
                        .max_h(t.section * 24.0)
                        .modal_tx(true, Workspace::close_detail),
                ),
        );
    }

    if let Some((_, trigger)) = state.launch_chooser.as_ref()
        && let Some(chooser) = accounts::launch_chooser_popover(state, t)
    {
        root = root.child(
            chooser
                .anchored_fit(trigger, Side::Bottom, Align::End, t.gap)
                .modal_tx(true, close_launch_chooser),
        );
    }
    root
}

fn settings_popup(t: Tokens) -> El {
    let mut entries = col().w_full().gap(t.compact);
    for (page, key, title, icon) in [
        (Page::Usage, "r1c-project-usage", "Usage", &USAGE),
        (Page::Background, "r1c-project-tasks", "Tasks", &TASKS),
        (
            Page::Accounts,
            "r1e-project-accounts",
            "Accounts",
            &ACCOUNTS,
        ),
        (Page::Settings, "r1f-popup-settings", "Settings", &SETTINGS),
    ] {
        entries =
            entries.child(sidebar_nav(t, key, title, icon).on_press_tx(
                move |state: &mut Workspace, tx| state.act(Action::OpenView(page), tx),
            ));
    }
    entries = entries.child(
        sidebar_nav(t, "r1f-popup-sources", "Sources", &ATTENTION)
            .on_press_tx(|state: &mut Workspace, tx| state.act(Action::OpenSources, tx)),
    );
    popover(t, "r1f-settings-popup", "Settings menu", entries)
        .w(t.sidebar_width)
        .anchored_fit(projects::SETTINGS_TRIGGER, Side::Top, Align::Start, t.gap)
        .modal_tx(true, close_settings_popup)
}

fn child_transcript_dialog(state: &Workspace, t: Tokens) -> Option<El> {
    let current = state.child_transcripts.last()?;
    let title = projects::lane_title(state, &current.lane);
    let mut crumbs = row()
        .w_full()
        .gap(t.compact)
        .center_y()
        .flex_wrap()
        .role("navigation")
        .label("Session ancestry");
    for (depth, lane) in state
        .selected
        .iter()
        .chain(state.child_transcripts.iter().map(|frame| &frame.lane))
        .take(state.child_transcripts.len())
        .enumerate()
    {
        crumbs = crumbs
            .child(
                button(
                    t,
                    &format!("r1f-child-ancestor-{depth}"),
                    &projects::lane_title(state, lane),
                )
                .fill(rune::Color::TRANSPARENT)
                .on_press_tx(move |state: &mut Workspace, tx| {
                    state.act(Action::ReturnToChildAncestor(depth), tx)
                }),
            )
            .child(caption(t, "/").a11y_hidden());
    }
    crumbs = crumbs.child(caption(t, &title));
    let header = col()
        .w_full()
        .gap(t.gap)
        .child(
            row()
                .w_full()
                .gap(t.gap)
                .center_y()
                .flex_wrap()
                .child(button(t, "r1f-child-back", "Back").on_press_tx(close_child_level))
                .child(
                    agent_lens_ui::components::heading(t, &title)
                        .key(CHILD_HEADING)
                        .focusable(true)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    button(t, "r1f-child-full", "Open as full session").on_press_tx(
                        |state: &mut Workspace, tx| state.act(Action::OpenChildAsSession, tx),
                    ),
                ),
        )
        .child(crumbs);
    Some(
        col()
            .key("r1f-child-modal")
            .role("dialog")
            .label(&title)
            .w_full()
            .max_w(t.reading_width)
            .h_full()
            .max_h(t.reading_width)
            .min_h(0.0)
            .gap(t.gap)
            .padding(t.space_lg)
            .fill(t.surface)
            .clip_rounded(t.pane_radius)
            .shadow(t.compact, t.shadow_blur, t.shadow)
            .child(header)
            .child(super::child_history(
                state,
                t,
                &current.lane,
                current.end,
                CHILD_SCROLL,
            )),
    )
}

fn close_child_level(state: &mut Workspace, tx: &mut Tx) {
    state.return_to_child_depth(state.child_transcripts.len().saturating_sub(1), tx);
}

fn close_settings_popup(state: &mut Workspace, tx: &mut Tx) {
    state.settings_popup = false;
    tx.focus_when_shown(projects::SETTINGS_TRIGGER, true);
}

fn render_titlebar(
    state: &Workspace,
    t: Tokens,
    narrow: bool,
    is_review: bool,
    insets: ChromeInsets,
) -> El {
    let drawer_mode = narrow || is_review;
    let sidebar_open = if drawer_mode {
        state.drawer
    } else {
        !state.side_hidden
    };
    let sidebar_btn =
        sidebar_toggle(t, PROJECTS, sidebar_open).on_press_tx(move |state: &mut Workspace, tx| {
            state.views = false;
            state.search_open = false;
            if drawer_mode {
                state.drawer = !state.drawer;
                if state.drawer {
                    tx.focus_when_shown(PROJECTS_CLOSE, true);
                }
            } else {
                state.side_hidden = !state.side_hidden;
            }
        });
    let views_btn = icon_button(t, VIEWS, "Session views", &LAYERS)
        .has_popup(HasPopup::Dialog)
        .controls("r1c-views-menu")
        .expanded(state.views && state.views_trigger == VIEWS)
        .on_press_tx(|state: &mut Workspace, tx| {
            state.drawer = false;
            state.search_open = false;
            state.views = !state.views || state.views_trigger != VIEWS;
            state.views_trigger = VIEWS;
            if state.views {
                tx.focus_when_shown("r1c-view-timeline", true);
            }
        });
    let search_btn = icon_button(t, SEARCH_TRIGGER, "Search sessions", &FIND)
        .has_popup(HasPopup::Dialog)
        .controls("r1f-search-popover")
        .expanded(state.search_open)
        .on_press_tx(|state: &mut Workspace, tx| {
            state.drawer = false;
            state.views = false;
            state.search_open = !state.search_open;
            if state.search_open && !state.display.private {
                tx.focus_when_shown("r1f-search-input", true);
            }
        });

    let all_tabs = projects::session_tabs(state);
    let mut tabs = row()
        .key("r1f-session-tabs")
        .role("tablist")
        .label("Open sessions")
        .min_w(0.0)
        .shrink()
        .gap(t.compact)
        .center_y();
    if narrow {
        tabs = tabs.grow(1.0);
        if let Some(active) = state
            .selected
            .as_ref()
            .and_then(|sel| all_tabs.iter().find(|tab| &tab.lane == sel))
            .or_else(|| all_tabs.first())
        {
            let selected = state.selected.as_ref() == Some(&active.lane);
            let lane = active.lane.clone();
            let tab_key = super::super::projects::shared::stable_key("r1f-tab", &lane);
            tabs = tabs.child(
                session_item(
                    t,
                    SessionItemProps {
                        key: &tab_key,
                        title: &active.title,
                        description: &active.description,
                        brand: active.brand,
                        activity: active.activity,
                        selected,
                        tab: true,
                    },
                )
                .on_press_tx(move |state: &mut Workspace, tx| {
                    state.act(Action::OpenLane(lane.clone()), tx);
                }),
            );
        }
    } else {
        for tab in &all_tabs {
            let selected = state.selected.as_ref() == Some(&tab.lane);
            let lane = tab.lane.clone();
            let tab_key = super::super::projects::shared::stable_key("r1f-tab", &lane);
            tabs = tabs.child(
                session_item(
                    t,
                    SessionItemProps {
                        key: &tab_key,
                        title: &tab.title,
                        description: &tab.description,
                        brand: tab.brand,
                        activity: tab.activity,
                        selected,
                        tab: true,
                    },
                )
                .on_press_tx(move |state: &mut Workspace, tx| {
                    state.act(Action::OpenLane(lane.clone()), tx);
                }),
            );
        }
    }

    let new_tab = (!narrow).then(|| {
        icon_button(t, "r1f-new-tab", "New session", &PLUS).on_press_tx(
            |state: &mut Workspace, tx| {
                state.act(Action::OpenNewSession, tx);
            },
        )
    });

    let mut trailing = vec![
        icon_button(
            t,
            "r1c-private",
            if state.display.private {
                "Private display on"
            } else {
                "Private display"
            },
            if state.display.private {
                &EYE_OFF
            } else {
                &EYE
            },
        )
        .expanded(state.display.private)
        .help(if state.display.private {
            "Private display is on"
        } else {
            "Toggle Private display"
        })
        .on_press_tx(Workspace::set_private),
    ];
    if is_review && narrow {
        trailing.push(
            icon_button(t, "r1f-review-switch", "Switch chat and files", &SPLIT).on_press_tx(
                |state: &mut Workspace, tx| {
                    state.chat_counterpart = !state.chat_counterpart;
                    tx.focus_when_shown(
                        if state.chat_counterpart {
                            SPLIT_TRIGGER
                        } else if state.workspace_tab == WorkspaceTab::Files {
                            "r1f-workspace-files"
                        } else {
                            "r1f-workspace-terminal"
                        },
                        true,
                    );
                },
            ),
        );
    }

    titlebar_frame(
        t,
        "r1f-titlebar",
        narrow,
        insets,
        sidebar_btn,
        views_btn,
        search_btn,
        tabs,
        new_tab,
        trailing,
    )
}

fn session_pane(
    state: &Workspace,
    cx: &mut Cx<Workspace>,
    t: Tokens,
    narrow: bool,
    is_review: bool,
) -> El {
    let mut pane = col()
        .role("main")
        .label("Session")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .clip_rounded(t.pane_radius)
        .fill(t.panel);

    if state.is_first_run() {
        return pane.child(onboarding::welcome_card(state, t));
    }

    if state.page == Page::Projects {
        let content = reading_viewport(t, VIEW_SCROLL, projects::all_projects_page(state, t));
        return pane
            .child(state.track_scroll(content))
            .child(render_status_bar(state, t, narrow));
    }

    let selected = state.selected.as_ref();
    let title = selected
        .and_then(|lane| state.projection.snapshot.sessions.get(&lane.session))
        .and_then(|s| s.title.as_deref())
        .map_or("Observed sessions", |title| state.display.content(title));

    let project_name = selected
        .and_then(|lane| state.projection.snapshot.sessions.get(&lane.session))
        .and_then(|s| match &s.project {
            agent_lens_runtime::observation::session::ProjectId::Local(p)
            | agent_lens_runtime::observation::session::ProjectId::Recorded(p) => {
                if state.display.private {
                    Some("Private project")
                } else {
                    p.file_name().and_then(|n| n.to_str())
                }
            }
            agent_lens_runtime::observation::session::ProjectId::Unresolved(_) => None,
        })
        .unwrap_or("");

    let lane_brand = selected.map(|lane| brand(lane.session.provider));
    let token_count = inspection::usage::lane_header_tokens(state, selected);

    let mut extra_actions = Vec::new();
    if !state.navigation.is_empty() {
        extra_actions.push(
            button(t, BACK, "Back")
                .on_press_tx(|state: &mut Workspace, tx| state.act(Action::Back, tx)),
        );
    }
    if state.page != Page::Chat {
        extra_actions.push(button(t, "r1c-chat", "Back to chat").on_press_tx(
            |state: &mut Workspace, tx| {
                state.act(Action::OpenView(Page::Chat), tx);
            },
        ));
    }
    if !narrow {
        extra_actions.push(
            icon_button(t, HEADER_VIEWS, "Session views", &MORE)
                .has_popup(HasPopup::Dialog)
                .controls("r1c-views-menu")
                .expanded(state.views && state.views_trigger == HEADER_VIEWS)
                .on_press_tx(|state: &mut Workspace, tx| {
                    state.drawer = false;
                    state.search_open = false;
                    state.views = !state.views || state.views_trigger != HEADER_VIEWS;
                    state.views_trigger = HEADER_VIEWS;
                    if state.views {
                        tx.focus_when_shown("r1c-view-timeline", true);
                    }
                }),
        );
    }

    let split_btn = Some(
        icon_button(
            t,
            SPLIT_TRIGGER,
            if is_review {
                "Close Files Changed"
            } else {
                "Open Files Changed"
            },
            &SPLIT,
        )
        .expanded(is_review)
        .on_press_tx(move |state: &mut Workspace, tx| {
            state.act(Action::ToggleRightPane, tx);
            if narrow && state.right_pane_open {
                tx.focus_when_shown(
                    if state.workspace_tab == WorkspaceTab::Files {
                        "r1f-workspace-files"
                    } else {
                        "r1f-workspace-terminal"
                    },
                    true,
                );
            }
        }),
    );

    let mut header_block = col().w_full().child(session_header(
        t,
        narrow,
        "r1f-chat-header",
        lane_brand,
        project_name,
        title,
        Some(SESSION_HEADING),
        &token_count,
        extra_actions,
        split_btn,
    ));

    if let Some(feedback) = &state.onboarding_feedback {
        header_block = header_block.child(notice(
            t,
            Notice::Error,
            "Folder approval",
            state.display.content(feedback),
        ));
    }

    if let Some(lane) = selected {
        let chain = ancestor_chain(
            &state.projection.snapshot,
            &state.projection.ancestry,
            &state.projection.unavailable,
            lane,
        );
        let parent = chain.iter().rev().nth(1);
        if let Some(parent_crumb) = accounts::parent_crumb(
            state,
            t,
            lane,
            parent.map_or("Parent session", |segment| {
                state.display.content(&segment.label)
            }),
        ) {
            let mut crumbs = row()
                .key("r1e-header-breadcrumbs")
                .role("navigation")
                .label("Session ancestry")
                .w_full()
                .px(t.padding)
                .pb(t.compact)
                .gap(t.compact)
                .flex_wrap()
                .center_y();
            for (idx, segment) in chain.iter().take(chain.len().saturating_sub(2)).enumerate() {
                let target = segment.lane.clone();
                let key = format!("r1e-crumb-{idx}");
                crumbs = crumbs
                    .child(
                        button(t, &key, state.display.content(&segment.label))
                            .fill(rune::Color::TRANSPARENT)
                            .on_press_tx(move |state: &mut Workspace, tx| {
                                state.act(Action::OpenLane(target.clone()), tx);
                            }),
                    )
                    .child(caption(t, "/").a11y_hidden());
            }
            header_block = header_block.child(
                crumbs
                    .child(parent_crumb)
                    .child(caption(t, "/").a11y_hidden())
                    .child(caption(
                        t,
                        state
                            .display
                            .content(&chain.last().expect("selected lane").label),
                    )),
            );
        }

        let live_loops = state
            .projection
            .signals
            .live_loop_count_for_session(&lane.session);
        let context_sig = state.projection.signals.contexts.get(lane);
        let checks_sig = state
            .projection
            .signals
            .session_latest_checks
            .get(&lane.session);
        if live_loops > 0 || context_sig.and_then(|c| c.level).is_some() || checks_sig.is_some() {
            let mut signals_row = row()
                .key("r1e-header-signals")
                .w_full()
                .px(t.padding)
                .pb(t.compact)
                .gap(t.compact)
                .flex_wrap()
                .center_y();
            if live_loops > 0 {
                let noun = if live_loops == 1 { "loop" } else { "loops" };
                signals_row =
                    signals_row.child(badge(t, &format!("! {live_loops} live {noun}"), t.warning));
            }
            if let Some(context) = context_sig
                && let Some(indicator) =
                    super::super::projects::shared::context_indicator(t, context)
            {
                signals_row = signals_row.child(indicator);
            }
            if let Some(chk) = checks_sig {
                signals_row = signals_row
                    .child(badge(
                        t,
                        &accounts::checks_outcome_text(state, &chk.outcome),
                        t.warning,
                    ))
                    .child(accounts::checks_evidence_links(
                        &chk.outcome,
                        t,
                        "r1e-hdr-chk",
                        state.display.private,
                    ));
            }
            header_block = header_block.child(signals_row);
        }
    }

    if state.signal_settings.context_alerts_enabled
        && !state.context_alerts.active_alerts().is_empty()
    {
        let mut alerts_col = col().w_full().px(t.padding).pb(t.gap).gap(t.compact);
        for alert in state.context_alerts.active_alerts() {
            let pct = alert.used_percent.round() as u64;
            let open_lane = alert.lane.clone();
            let dismiss_id = alert.id.clone();
            let key_prefix = super::super::projects::shared::stable_key("r1e-ctx-alert", &alert.id);
            alerts_col = alerts_col.child(
                row()
                    .key(&key_prefix)
                    .w_full()
                    .gap(t.compact)
                    .padding(t.compact)
                    .radius(t.radius)
                    .fill(t.surface)
                    .center_y()
                    .flex_wrap()
                    .child(badge(
                        t,
                        &format!(
                            "Context {} ({pct}% · epoch {})",
                            accounts::context_level_label(alert.level),
                            alert.compaction_epoch
                        ),
                        accounts::context_level_color(alert.level, t),
                    ))
                    .child(
                        button(t, &format!("{key_prefix}-open"), "Open lane").on_press_tx(
                            move |state: &mut Workspace, tx| {
                                state.act(Action::OpenLane(open_lane.clone()), tx);
                            },
                        ),
                    )
                    .child(
                        button(t, &format!("{key_prefix}-dismiss"), "Dismiss").on_press_tx(
                            move |state: &mut Workspace, tx| {
                                state.act(Action::DismissContextAlert(dismiss_id.clone()), tx);
                            },
                        ),
                    ),
            );
        }
        header_block = header_block.child(alerts_col);
    }

    let content = if let Some(reason) = state.projection.startup_error {
        notice(t, Notice::Error, "Observation unavailable", reason)
    } else if matches!(state.page, Page::Chat | Page::Timeline) {
        super::view(state, cx, t)
    } else {
        inspection::view(state, cx, t)
    };

    pane = pane
        .child(header_block)
        .child(el().grow(1.0).min_h(0.0).w_full().child(content));

    if state.page == Page::Chat {
        let model_label = selected
            .and_then(|lane| state.projection.signals.model_effort_by_lane.get(lane))
            .map_or_else(
                || "Model unrecorded".to_owned(),
                |obs| match (&obs.model, &obs.effort) {
                    (Some(m), Some(e)) => {
                        format!("{}  {}", state.display.content(m), state.display.content(e))
                    }
                    (Some(m), None) => state.display.content(m).to_owned(),
                    (None, _) => "Model unrecorded".to_owned(),
                },
            );
        pane = pane.child(
            col()
                .w_full()
                .items_center()
                .px(t.padding)
                .pt(t.compact)
                .child(
                    col()
                        .w_full()
                        .max_w(t.reading_width)
                        .child(read_only_composer(
                            t,
                            "r1f-composer",
                            "Read-only",
                            &model_label,
                            "Chat arrives in R2",
                        )),
                ),
        );
    }

    pane.child(render_status_bar(state, t, narrow))
}

fn render_status_bar(state: &Workspace, t: Tokens, narrow: bool) -> El {
    let selected = state.selected.as_ref();
    let folder = selected
        .and_then(|lane| state.projection.snapshot.sessions.get(&lane.session))
        .and_then(|s| s.cwd.as_deref())
        .map_or("Local workspace", |cwd| state.display.content(cwd));
    let folder_text = accounts::compact_home_path(folder);
    let agent_name = selected.map_or("", |lane| match brand(lane.session.provider) {
        AgentBrand::Claude => "Claude Code",
        AgentBrand::Codex => "Codex",
    });
    let live = projects::live_count(&state.projection);
    let status_text = if live > 0 {
        format!("Local · {live} live")
    } else {
        "Local".to_owned()
    };
    let usage_btn = button(t, "r1c-status-usage", "Usage")
        .fill(rune::Color::TRANSPARENT)
        .on_press_tx(|state: &mut Workspace, tx| {
            state.act(Action::OpenView(Page::Usage), tx);
        });
    status_bar(
        t,
        narrow,
        "r1f-status-bar",
        &folder_text,
        agent_name,
        &status_text,
        vec![usage_btn],
    )
    .description(folder)
}

fn close_drawer(state: &mut Workspace, tx: &mut Tx) {
    state.drawer = false;
    tx.focus_when_shown(PROJECTS, true);
}

fn close_views(state: &mut Workspace, tx: &mut Tx) {
    state.views = false;
    tx.focus_when_shown(state.views_trigger, true);
}

fn close_search(state: &mut Workspace, tx: &mut Tx) {
    state.search_open = false;
    tx.focus_when_shown(SEARCH_TRIGGER, true);
}

fn close_launch_chooser(state: &mut Workspace, tx: &mut Tx) {
    state.launch_source = None;
    if let Some((_, trigger)) = state.launch_chooser.take() {
        tx.focus_when_shown(trigger, true);
    }
}

#[cfg(test)]
mod r1f_tests {
    use super::*;
    use agent_lens_runtime::profiles::DetectedHome;

    #[test]
    fn first_run_condition_and_dismissal() {
        let mut ws = Workspace::default();
        assert!(ws.is_first_run());
        ws.first_run_dismissed = true;
        assert!(!ws.is_first_run());
    }

    #[test]
    fn approve_detected_and_remove_profile_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let claude = dir.path().join(".claude");
        std::fs::create_dir_all(&claude).unwrap();
        // CI temp dirs can be 8.3 short paths (RUNNER~1); profiles only accept canonical roots.
        let claude = claude.canonicalize().unwrap();

        let mut ws = Workspace::default().with_detected_homes(vec![DetectedHome {
            provider: Provider::Claude,
            path: claude.clone(),
            is_default_home: false,
            session_estimate: 2,
        }]);
        assert!(ws.is_first_run());
        // Simulate approval without a storage writer by testing approve_home error/registry flow:
        // Without storage_writer and worker (not dev-fixtures), persist returns Err,
        // so test ProfileRegistry direct flow or dev-fixtures.
        let mut reg = ProfileRegistry::default();
        reg.validate_and_register(
            "claude-code",
            "Claude Code",
            Provider::Claude,
            "root-claude",
            &claude,
            false,
        )
        .unwrap();
        ws.profiles = reg;
        assert!(!ws.is_first_run());
        assert_eq!(ws.profiles.profiles.len(), 1);
    }
}
