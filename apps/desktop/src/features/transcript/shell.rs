use agent_lens_runtime::{Client, Controller};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use agent_lens_runtime::observation::session::{
    FileOpenError, FilePreview, LaneId, RecordedDiff, RowId,
};
use agent_lens_runtime::observation::{Provider, RootKind};
use agent_lens_ui::components::{Notice, button, heading, notice, popover, status_line};
use agent_lens_ui::tokens::{Theme, Tokens};
use rune::{
    Align, App, AppSpec, CloseResponse, Cx, El, QuitResponse, Side, TextEdit, Titlebar, Tx, col,
    el, row,
};

use super::super::inspection::{self, DETAIL_CLOSE, DETAIL_SCROLL, FileFilter, VIEW_SCROLL};
use super::super::projects::observer::{Request, Worker, utc_day_start};
use super::super::projects::shared::{Action, DETAIL_PAGE, Detail, Display, Page, Projection};
use super::super::projects::{self, EARLIER_PAGE};
use super::{build_rows, row_key, scroll_key};

const PROJECTS: &str = "r1c-projects";
const PROJECTS_CLOSE: &str = "r1c-projects-close";
const VIEWS: &str = "r1c-views";
const SESSION_HEADING: &str = "r1c-session-title";
const BACK: &str = "r1c-back";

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
}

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
        let Some(worker) = &self.worker else {
            return false;
        };
        let (projection, detail) = worker.take();
        let mut changed = false;
        if let Some(projection) = projection {
            if let Some(day) = projection.local_day {
                self.day_start = day;
            }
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
            build_rows(&self.projection, lane, self.page)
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
            self.navigation.push(Navigation {
                lane: self.selected.clone(),
                page: self.page,
                anchor: self.anchor(),
                focus: from_disclosure.unwrap_or_else(|| {
                    projects::session_key(self.selected.as_ref().expect("selected lane"))
                }),
            });
        }
        self.disclosures.clear();
        self.detail = None;
        self.detail_page = 0;
        self.page = Page::Chat;
        self.view_page = 0;
        self.drawer = false;
        self.views = false;
        self.selected = Some(lane);
        self.highlighted = None;
        self.unseen = 0;
        self.restore_view(self.restore_anchor(), tx);
        self.refresh_detail(tx);
        tx.focus_when_shown(SESSION_HEADING, true);
    }

    fn back(&mut self, tx: &mut Tx) {
        if let Some(previous) = self.navigation.pop() {
            self.remember_anchor();
            self.selected = previous.lane;
            self.page = previous.page;
            self.view_page = 0;
            self.highlighted = None;
            self.unseen = 0;
            self.restore_view(previous.anchor, tx);
            self.send();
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
        self.unseen = 0;
        self.restore_view(self.restore_anchor(), tx);
        tx.focus_when_shown(VIEWS, true);
    }

    fn reveal_pending(&mut self, tx: &mut Tx) {
        let Some(id) = &self.pending_evidence else {
            return;
        };
        if let Some(index) = self.rows.iter().position(|row| row == id) {
            self.row_end = (index + DETAIL_PAGE / 2).min(self.rows.len());
            self.following = false;

            let key = row_key(id);
            self.highlighted = self.pending_evidence.take();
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
        self.refresh_detail(tx);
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
                self.pending_evidence = Some(id);
                self.reveal_pending(tx);
            }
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
                    tx.focus_when_shown(row_key(last), true);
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
            Action::NextProvider => {
                self.provider = next_provider(self.provider);
                self.earlier_limit = EARLIER_PAGE;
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
        ] {
            entries = entries.child(button(t, key, title).on_press_tx(
                move |state: &mut Workspace, tx| {
                    state.act(Action::OpenView(page), tx);
                },
            ));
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
        .gap(t.gap)
        .padding(t.padding)
        .child(
            heading(t, title)
                .key(SESSION_HEADING)
                .focusable(true)
                .grow(1.0),
        );
    if !state.navigation.is_empty() {
        header = header.child(button(t, BACK, "Back").on_press_tx(Workspace::back));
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
    let content = if let Some(reason) = state.projection.startup_error {
        notice(t, Notice::Error, "Observation unavailable", reason)
    } else if matches!(state.page, Page::Chat | Page::Timeline) {
        super::view(state, cx, t)
    } else {
        inspection::view(state, cx, t)
    };
    let live = projects::live_count(&state.projection);
    let profile = selected.map_or("All profiles", |lane| {
        state.display.profile(&lane.session.scope)
    });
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
        .child(header)
        .child(el().h(1.0).w_full().fill(t.border))
        .child(el().grow(1.0).min_h(0.0).w_full().child(content))
        .child(
            row()
                .padding(t.gap)
                .gap(t.gap)
                .items_center()
                .child(
                    status_line(t, narrow, &format!("{live} live"), &lane_label, profile).grow(1.0),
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
