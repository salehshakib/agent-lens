#![forbid(unsafe_code)]

pub mod chrome;
pub mod components;
mod composer;
pub mod composer_shell;
mod design;
pub mod icons;
mod sidebar;
mod style;
pub mod tokens;
mod transcript;
pub mod workspace_pane;

use agent_lens_runtime::{Client, Controller, Projection, Stage};
use rune::{
    Align, App, AppSpec, CloseResponse, Color, Cx, El, HasPopup, LiveRegion, QuitResponse, Side,
    TextEdit, Tx, col, el, row,
};

use style::{ACCENT, BG, BORDER, MUTED, PANEL, SURFACE, TEXT, button, label};

const NARROW_WIDTH: f32 = 680.0;
const PROJECTS_WIDTH: f32 = 232.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Session {
    #[default]
    Fresh,
    Export,
    Search,
}

impl Session {
    fn title(self) -> &'static str {
        match self {
            Self::Fresh => "New chat",
            Self::Export => "Export reliability",
            Self::Search => "Search indexing",
        }
    }

    fn project(self) -> &'static str {
        match self {
            Self::Fresh | Self::Export => "Workbench",
            Self::Search => "Field Notes",
        }
    }

    fn context_tokens(self) -> &'static str {
        match self {
            Self::Fresh => "0",
            Self::Export => "8,420",
            Self::Search => "360",
        }
    }
}

enum Turn {
    Message(String),
    Files,
}

/// Synthetic data and interaction state shared by Rune's window and headless hosts.
#[derive(Default)]
pub struct State {
    session: Session,
    draft: TextEdit,
    turns: Vec<Turn>,
    slash_menu: bool,
    projects_open: bool,
    agents_open: bool,
    agent_stopped: bool,
    reduced_motion: bool,
    design: Option<design::Fixture>,
    runtime: Option<RuntimeView>,
}

struct RuntimeView {
    controller: Controller,
    client: Client,
    projection: Projection,
    closing: bool,
}

impl State {
    pub fn with_runtime(controller: Controller, client: Client) -> Self {
        Self {
            runtime: Some(RuntimeView {
                controller,
                client,
                projection: Projection::default(),
                closing: false,
            }),
            ..Self::default()
        }
    }

    pub fn worker_projection(&self) -> Option<&Projection> {
        self.runtime.as_ref().map(|runtime| &runtime.projection)
    }

    fn poll_runtime(&mut self, _clock: f64, tx: &mut Tx) -> bool {
        let Some(runtime) = &mut self.runtime else {
            return false;
        };
        let Some(projection) = runtime.client.poll() else {
            return false;
        };
        runtime.projection = projection;
        if runtime.closing && runtime.projection.shutdown_complete {
            tx.quit();
        }
        true
    }

    fn defer_runtime_close(&mut self) -> bool {
        let Some(runtime) = &mut self.runtime else {
            return false;
        };
        runtime.controller.request_shutdown();
        if runtime.projection.shutdown_complete {
            return false;
        }
        runtime.closing = true;
        true
    }

    fn navigate(&mut self, session: Session, tx: &mut Tx) {
        if self.session != session || session == Session::Fresh {
            self.session = session;
            self.draft = TextEdit::default();
            self.turns.clear();
        }
        self.projects_open = false;
        self.slash_menu = false;
        tx.scroll_to_bottom_instant("transcript");
        self.focus_composer(tx);
    }

    fn close_projects(&mut self, tx: &mut Tx) {
        self.projects_open = false;
        tx.focus("projects-trigger", true);
    }

    fn submit(&mut self, tx: &mut Tx) {
        if self.slash_menu || self.draft.text.trim() == composer::FILES_COMMAND {
            self.open_card(tx);
        } else if !self.draft.text.trim().is_empty() {
            self.turns
                .push(Turn::Message(std::mem::take(&mut self.draft.text)));
            self.draft = TextEdit::default();
            tx.scroll_to_bottom_instant("transcript");
            self.focus_composer(tx);
        }
    }

    fn show_slash(&mut self) {
        self.slash_menu = true;
    }

    fn open_card(&mut self, tx: &mut Tx) {
        if composer::is_files_query(self.draft.text.trim_start()) {
            self.draft = TextEdit::default();
        }
        self.slash_menu = false;
        self.turns.push(Turn::Files);
        tx.scroll_to_bottom_instant("transcript");
        self.focus_composer(tx);
    }

    fn focus_composer(&self, tx: &mut Tx) {
        tx.focus("composer", true);
    }

    fn close_agents(&mut self, tx: &mut Tx) {
        self.agents_open = false;
        tx.focus("agents-trigger", true);
    }
}

pub fn app() -> AppSpec<State> {
    AppSpec {
        min_size: Some((380.0, 460.0)),
        scenes: design::SCENES,
        ..AppSpec::new("Agent Lens", (1120.0, 760.0), State::default, view)
    }
}

pub fn native_app() -> App<State> {
    // Return to the desktop entrypoint so it can join the runtime on every normal quit.
    rune::orderly_exit();
    App::new(AppSpec {
        poll: Some(State::poll_runtime),
        ..app()
    })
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

fn view(state: &State, cx: &mut Cx<State>) -> El {
    if state.reduced_motion {
        cx.reduced_motion(true);
    }
    if let Some(fixture) = &state.design {
        return design::view(fixture, cx);
    }
    cx.focus_ring(2.0, -2.0, ACCENT);
    let narrow = cx
        .window_layout_with("lens", |[_, _, width, _]| width < NARROW_WIDTH)
        .unwrap_or(false);
    let mut layout = row().w_full().h_full();
    if !narrow {
        layout = layout
            .child(
                el().w(PROJECTS_WIDTH)
                    .h_full()
                    .child(sidebar::sidebar(state, false)),
            )
            .child(el().w(1.0).h_full().fill(BORDER));
    }

    let chat = col()
        .key("chat")
        .role("main")
        .label("Chat")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(chat_header(state, narrow))
        .child(el().w_full().h(1.0).fill(BORDER))
        .child(transcript::transcript(state))
        .child(
            col().w_full().px(20.0).pb(16.0).items_center().child(
                col()
                    .w_full()
                    .max_w(696.0)
                    .gap(8.0)
                    .child(composer::composer(state))
                    .child(
                        label(
                            format!(
                                "Context  {} / 32,000 tokens",
                                state.session.context_tokens()
                            ),
                            12.0,
                            MUTED,
                        )
                        .key("context-status"),
                    ),
            ),
        );

    let mut shell = el()
        .key("lens")
        .w_full()
        .h_full()
        .fill(BG)
        .on_mount(|state: &mut State, tx| state.focus_composer(tx))
        .child(layout.child(chat));

    if narrow && state.projects_open {
        shell = shell
            .child(
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .fill(Color::BLACK.alpha(0.52)),
            )
            .child(
                el().key("projects-drawer")
                    .role("dialog")
                    .label("All projects")
                    .absolute(0.0, 0.0)
                    .w(PROJECTS_WIDTH + 16.0)
                    .h_full()
                    .fill(PANEL)
                    .border(1.0, BORDER)
                    .modal_tx(true, State::close_projects)
                    .child(sidebar::sidebar(state, true)),
            );
    }
    if state.agents_open {
        shell = shell.child(agent_map(state));
    }
    shell
}

fn chat_header(state: &State, narrow: bool) -> El {
    let mut leading = row().gap(12.0).center_y().grow(1.0).min_w(0.0);
    if narrow {
        leading = leading.child(
            button("projects-trigger", "Projects")
                .has_popup(HasPopup::Dialog)
                .expanded(state.projects_open)
                .controls("projects-drawer")
                .on_press_tx(|state: &mut State, tx| {
                    state.slash_menu = false;
                    state.projects_open = true;
                    tx.focus_when_shown("close-projects", true);
                }),
        );
    }
    let mut header = row()
        .key("chat-header")
        .w_full()
        .h(68.0)
        .px(if narrow { 12.0 } else { 24.0 })
        .gap(8.0)
        .center_y()
        .child(
            leading.child(
                col()
                    .gap(3.0)
                    .min_w(0.0)
                    .shrink()
                    .child(
                        label(state.session.title(), 16.0, TEXT)
                            .role("heading")
                            .level(1)
                            .truncate(),
                    )
                    .child(label(state.session.project(), 12.0, MUTED).truncate()),
            ),
        );
    if let Some(status) =
        state
            .runtime
            .as_ref()
            .and_then(|runtime| match runtime.projection.stage {
                Stage::Idle => None,
                Stage::Starting => Some("Worker starting"),
                Stage::Running => Some("Worker running"),
                Stage::Draining => Some("Worker draining"),
                Stage::Exited => Some("Worker exited"),
                Stage::Failed => Some("Worker failed"),
            })
    {
        header = header.child(
            label(status, 12.0, MUTED)
                .key("worker-status")
                .role("status")
                .live_region(LiveRegion::Polite),
        );
    }
    header.child(
        button("agents-trigger", "Agent map")
            .has_popup(HasPopup::Dialog)
            .expanded(state.agents_open)
            .controls("agent-map")
            .on_press(|state: &mut State| {
                state.slash_menu = false;
                state.agents_open = true;
            }),
    )
}

fn agent_map(state: &State) -> El {
    let status = if state.agent_stopped {
        "Stopped"
    } else {
        "Running"
    };
    let stop = button("stop-agent", "Stop agent");
    let stop = if state.agent_stopped {
        stop.disabled(true)
            .opacity(0.6)
            .description("This agent is already stopped.")
    } else {
        stop.on_press_tx(|state: &mut State, tx| {
            state.agent_stopped = true;
            tx.focus("close-agent-map", true);
        })
    };
    col()
        .key("agent-map")
        .role("dialog")
        .label("Agent map")
        .w(300.0)
        .padding(14.0)
        .gap(12.0)
        .radius(10.0)
        .fill(PANEL)
        .border(1.0, BORDER)
        .shadow(8.0, 30.0, Color::BLACK.alpha(0.5))
        .anchored_fit("agents-trigger", Side::Bottom, Align::End, 8.0)
        .modal_tx(true, State::close_agents)
        .child(
            row()
                .justify_between()
                .center_y()
                .child(label("Agent map", 16.0, TEXT).role("heading").level(2))
                .child(
                    button("close-agent-map", "Close")
                        .label("Close Agent map")
                        .autofocus()
                        .on_press_tx(State::close_agents),
                ),
        )
        .child(
            col()
                .gap(8.0)
                .child(label("Main session", 13.0, TEXT))
                .child(
                    row()
                        .gap(9.0)
                        .child(el().w(1.0).h_full().fill(ACCENT.alpha(0.4)))
                        .child(
                            col()
                                .grow(1.0)
                                .padding(10.0)
                                .gap(5.0)
                                .radius(6.0)
                                .fill(SURFACE)
                                .child(label("Export review", 13.0, TEXT))
                                .child(
                                    label(
                                        format!("{status} · 820 tokens"),
                                        12.0,
                                        if state.agent_stopped { MUTED } else { ACCENT },
                                    )
                                    .role("status")
                                    .live_region(LiveRegion::Polite),
                                ),
                        ),
                ),
        )
        .child(stop)
}
