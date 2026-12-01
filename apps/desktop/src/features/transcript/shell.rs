use agent_lens_runtime::{Client, Controller};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

use agent_lens_runtime::observation::session::{
    FileOpenError, FilePreview, LaneId, RecordedDiff, RowId,
};
use agent_lens_runtime::observation::{Provider, RootKind};
use agent_lens_runtime::profiles::ProfileRegistry;
use agent_lens_runtime::signals::{
    ContextAlertTracker, LaunchChoice, ParentTarget, SignalSettings, ancestor_chain,
    context_scope_key, resolve_parent,
};
use agent_lens_storage::{StorageWriteHandle, Write as StorageWrite, WriteOutcome};
use agent_lens_ui::components::{
    Notice, badge, button, caption, heading, notice, popover, status_line,
};
use agent_lens_ui::tokens::{Theme, Tokens};
use rune::{
    Align, App, AppSpec, CloseResponse, Cx, El, QuitResponse, Side, TextEdit, Titlebar, Tx, col,
    el, row,
};

use super::super::inspection::{
    self, DETAIL_CLOSE, DETAIL_SCROLL, FileFilter, VIEW_SCROLL, accounts,
};
use super::super::projects::observer::{Request, Worker, utc_day_start};
use super::super::projects::shared::{Action, DETAIL_PAGE, Detail, Display, Page, Projection};
use super::super::projects::{self, EARLIER_PAGE};
use super::{build_rows, build_rows_filtered, row_key, scroll_key};

const PROJECTS: &str = "r1c-projects";
const PROJECTS_CLOSE: &str = "r1c-projects-close";
const VIEWS: &str = "r1c-views";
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
    pub expanded_loops: BTreeSet<RowId>,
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
    anchors: Vec<((LaneId, Page), Anchor)>,
    scroll_y: Arc<AtomicU32>,
    navigation: Vec<Navigation>,
    disclosures: Vec<Disclosure>,
    pending_evidence: Option<RowId>,
    drawer: bool,
    views: bool,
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
            expanded_loops: BTreeSet::new(),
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
            anchors: Vec::new(),
            scroll_y: Arc::default(),
            navigation: Vec::new(),
            disclosures: Vec::new(),
            pending_evidence: None,
            drawer: false,
            views: false,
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

    fn request(&self) -> Request {
        Request {
            lane: self.selected.clone(),
            detail: self.detail.clone(),
            detail_page: self.detail_page,
            private: self.display.private,
            signals_rev: self.signals_rev,
        }
    }

    fn send(&self) {
        if let Some(worker) = &self.worker {
            worker.send(self.request());
        }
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
            changed = true;
        }
        if let Some((request, data)) = detail
            && self.request() == request
        {
            self.tool_output = data.outputs;
            self.file_preview = data.file;
            self.recorded_diff = data.diff;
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
        self.selected = Some(parent_lane);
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
        self.remember_anchor();
        self.page = page;
        self.view_page = 0;
        self.views = false;
        self.drawer = false;
        self.disclosures.clear();
        self.detail = None;
        self.pending_evidence = None;
        self.unseen = 0;
        self.restore_view(self.restore_anchor(), tx);
        self.refresh_detail(tx);
        tx.focus_when_shown(VIEWS, true);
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
        self.search = TextEdit::default();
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

    fn register_profile(&mut self) -> Result<String, String> {
        let label = self.new_profile_label.text.trim();
        let slug = label
            .chars()
            .take(64)
            .map(|ch| {
                if ch.is_ascii_alphanumeric() {
                    ch.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>();
        let slug = slug.trim_matches('-');
        let mut profiles = self.profiles.clone();
        let prefix = if slug.is_empty() { "profile" } else { slug };
        let id = (1..)
            .map(|suffix| {
                if suffix == 1 {
                    prefix.to_owned()
                } else {
                    format!("{prefix}-{suffix}")
                }
            })
            .find(|id| !profiles.profiles.contains_key(id))
            .expect("available profile ID");
        let root_id = format!("root-{id}");
        let provider = self.new_profile_provider;
        let path = std::path::Path::new(self.new_profile_path.text.trim());
        let (root, profile, metadata) = profiles
            .validate_and_register(&id, label, provider, &root_id, path, false)
            .map_err(|error| error.to_string())?;
        let active = profiles
            .active_profile_for(provider)
            .is_some_and(|active| active.id == id)
            .then(|| profiles.set_active(provider, &id))
            .flatten();
        self.persist(StorageWrite::RegisterProfile {
            root,
            profile,
            metadata,
            active,
        })?;
        self.profiles = profiles;
        let message =
            format!("Saved {label}. Session discovery will include this profile after restart.");
        self.new_profile_label = TextEdit::default();
        self.new_profile_path = TextEdit::default();
        Ok(message)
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
            Action::OpenView(page) => self.switch_view(page, tx),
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

    let mut toolbar = row()
        .h(t.titlebar_height)
        .pr(cx.chrome_insets().trailing + t.gap)
        .pl(cx.chrome_insets().leading + t.gap)
        .gap(t.gap)
        .items_center()
        .child(heading(t, "Agent Lens").grow(1.0));
    if narrow {
        toolbar = toolbar.child(button(t, PROJECTS, "All projects").on_press_tx(
            |state: &mut Workspace, tx| {
                state.views = false;
                state.drawer = true;
                tx.focus_when_shown(PROJECTS_CLOSE, true);
            },
        ));
    }
    let toolbar = toolbar.child(
        button(
            t,
            "r1c-private",
            if state.display.private {
                "Private display on"
            } else {
                "Private display"
            },
        )
        .on_press_tx(Workspace::set_private),
    );
    let mut panes = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(t.pane_gap)
        .px(t.pane_gap)
        .pb(t.pane_gap);
    if !narrow {
        panes = panes.child(projects::sidebar(state, cx, t, false).w(t.sidebar_width));
    }
    panes = panes.child(session_pane(state, cx, t, narrow));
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
    if narrow && state.drawer {
        root = root.child(
            el().key("r1c-projects-drawer")
                .role("dialog")
                .label("All projects")
                .pin(
                    Some(t.pane_gap),
                    Some(t.titlebar_height),
                    Some(t.pane_gap),
                    Some(t.pane_gap),
                )
                .fill(t.panel)
                .clip_rounded(t.pane_radius)
                .modal_tx(true, close_drawer)
                .child(
                    col()
                        .w_full()
                        .min_w(0.0)
                        .h_full()
                        .min_h(0.0)
                        .padding(t.gap)
                        .child(
                            button(t, PROJECTS_CLOSE, "Close projects").on_press_tx(close_drawer),
                        )
                        .child(projects::sidebar(state, cx, t, true).grow(1.0).min_h(0.0)),
                ),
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
                .anchored_fit(VIEWS, Side::Bottom, Align::End, t.gap)
                .modal_tx(true, close_views),
        );
    }
    if let Some(dialog) = inspection::overlay(state, cx, t, narrow) {
        root = root.child(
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

fn session_pane(state: &Workspace, cx: &mut Cx<Workspace>, t: Tokens, narrow: bool) -> El {
    let selected = state.selected.as_ref();
    let title = selected
        .and_then(|lane| state.projection.snapshot.sessions.get(&lane.session))
        .and_then(|s| s.title.as_deref())
        .map_or("Observed sessions", |title| state.display.content(title));
    let mut header = row()
        .w_full()
        .items_center()
        .flex_wrap()
        .gap(t.gap)
        .padding(t.padding)
        .child(
            heading(t, title)
                .key(SESSION_HEADING)
                .focusable(true)
                .truncate()
                .grow(1.0),
        );
    if !state.navigation.is_empty() {
        header = header.child(
            button(t, BACK, "Back")
                .on_press_tx(|state: &mut Workspace, tx| state.act(Action::Back, tx)),
        );
    }
    if let Some(lane) = selected
        && let Some(parent_btn) =
            accounts::open_parent_button(state, t, lane, "r1e-header-open-parent")
    {
        header = header.child(parent_btn);
    }
    if state.page != Page::Chat {
        header = header.child(button(t, "r1c-chat", "Back to chat").on_press_tx(
            |state: &mut Workspace, tx| {
                state.act(Action::OpenView(Page::Chat), tx);
            },
        ));
    }
    header = header.child(
        button(t, VIEWS, "Views").on_press_tx(|state: &mut Workspace, tx| {
            state.drawer = false;
            state.views = true;
            tx.focus_when_shown("r1c-view-timeline", true);
        }),
    );

    let mut header_block = col().w_full().child(header);
    if let Some(lane) = selected {
        // Breadcrumb chain from root to selected lane.
        let chain = ancestor_chain(
            &state.projection.snapshot,
            &state.projection.ancestry,
            &state.projection.unavailable,
            lane,
        );
        if chain.len() > 1 {
            let mut crumbs = row()
                .key("r1e-header-breadcrumbs")
                .w_full()
                .px(t.padding)
                .pb(t.compact)
                .gap(t.compact)
                .flex_wrap()
                .center_y();
            for (idx, seg) in chain.iter().enumerate() {
                if idx > 0 {
                    crumbs = crumbs.child(caption(t, "›"));
                }
                let seg_label = state.display.content(&seg.label);
                if idx + 1 == chain.len() {
                    crumbs = crumbs.child(caption(t, seg_label));
                } else {
                    let target_lane = seg.lane.clone();
                    let seg_key = format!("r1e-crumb-{idx}");
                    crumbs = crumbs.child(button(t, &seg_key, seg_label).on_press_tx(
                        move |state: &mut Workspace, tx| {
                            state.act(Action::OpenLane(target_lane.clone()), tx);
                        },
                    ));
                }
            }
            header_block = header_block.child(crumbs);
        }

        // Session header run signals & observed model/effort provenance.
        let mut signals_row = row()
            .key("r1e-header-signals")
            .w_full()
            .px(t.padding)
            .pb(t.gap)
            .gap(t.compact)
            .flex_wrap()
            .center_y();
        let obs = state
            .projection
            .signals
            .model_effort_by_lane
            .get(lane)
            .cloned()
            .unwrap_or_default();
        let model_badge = match obs.model {
            Some(ref m) => format!(
                "{} ({})",
                state.display.content(m),
                accounts::provenance_label(obs.model_provenance)
            ),
            None => "Model unrecorded (missing)".to_owned(),
        };
        let effort_badge = match obs.effort {
            Some(ref e) => format!(
                "Effort {} ({})",
                state.display.content(e),
                accounts::provenance_label(obs.effort_provenance)
            ),
            None => "Effort unrecorded (missing)".to_owned(),
        };
        signals_row = signals_row
            .child(badge(t, &model_badge, t.muted))
            .child(badge(t, &effort_badge, t.muted));

        let live_loops = state
            .projection
            .signals
            .live_loop_count_for_session(&lane.session);
        if live_loops > 0 {
            let noun = if live_loops == 1 { "loop" } else { "loops" };
            signals_row =
                signals_row.child(badge(t, &format!("! {live_loops} live {noun}"), t.warning));
        }
        if let Some(context) = state.projection.signals.contexts.get(lane)
            && let Some(indicator) = super::super::projects::shared::context_indicator(t, context)
        {
            signals_row = signals_row.child(indicator);
        }
        if let Some(chk) = state
            .projection
            .signals
            .session_latest_checks
            .get(&lane.session)
        {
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
    let live = projects::live_count(&state.projection);
    let profile = selected.map_or_else(
        || "All profiles".to_owned(),
        |lane| state.profile_label(&lane.session.scope),
    );
    let lane_label = selected.map_or_else(
        || "Local observation".to_owned(),
        |lane| state.display.lane(lane),
    );
    col()
        .role("main")
        .label("Session")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .clip_rounded(t.pane_radius)
        .fill(t.panel)
        .child(header_block)
        .child(el().h(1.0).w_full().fill(t.border))
        .child(el().grow(1.0).min_h(0.0).w_full().child(content))
        .child(
            row()
                .padding(t.gap)
                .gap(t.gap)
                .items_center()
                .child(
                    status_line(t, narrow, &format!("{live} live"), &lane_label, &profile)
                        .grow(1.0),
                )
                .child(button(t, "r1c-status-usage", "Usage").on_press_tx(
                    |state: &mut Workspace, tx| {
                        state.act(Action::OpenView(Page::Usage), tx);
                    },
                )),
        )
}

fn close_drawer(state: &mut Workspace, tx: &mut Tx) {
    state.drawer = false;
    tx.focus_when_shown(PROJECTS, true);
}

fn close_views(state: &mut Workspace, tx: &mut Tx) {
    state.views = false;
    tx.focus_when_shown(VIEWS, true);
}

fn close_launch_chooser(state: &mut Workspace, tx: &mut Tx) {
    state.launch_source = None;
    if let Some((_, trigger)) = state.launch_chooser.take() {
        tx.focus_when_shown(trigger, true);
    }
}
