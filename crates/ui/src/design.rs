use std::collections::HashMap;

use rune::{
    Align, Anim, Color, Curve, Cx, Easing, El, ScrollSpec, Side, TextEdit, Titlebar, Transition,
    Tx, col, el, row, text,
};

use crate::State;
use crate::components::{
    AgentState, Notice, agent_row, assistant_row, badge, button, caption, card, code_block,
    diff_block, heading, label, list_row, notice, overlay, popover, state_chip, status_line,
    tool_row, user_row,
};
use crate::tokens::{Theme, Tokens};

mod chrome;
mod composer;
mod workspace;

const PROJECTS: &str = "design-projects-trigger";
const VIEWS: &str = "design-views-trigger";
const VIEWS_MENU: &str = "design-views-popover";
const AGENT_VIEW: &str = "design-views-agents";
const REVIEW_AGENT: &str = "design-review-agent";
const SEARCH: &str = "design-search-trigger";
const CHAT_TITLE: &str = "Preserve exports after retry";
const PROJECT: &str = "agent-lens";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Screen {
    #[default]
    Chat,
    Changes,
    Gallery,
    Projects,
    Agents,
    Usage,
}

impl Screen {
    fn key(self) -> &'static str {
        match self {
            Self::Chat => "design-screen-chat",
            Self::Changes => "design-screen-changes",
            Self::Gallery => "design-screen-gallery",
            Self::Projects => "design-screen-projects",
            Self::Agents => "design-screen-agents",
            Self::Usage => "design-screen-usage",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Layer {
    #[default]
    None,
    Projects,
    Search,
    Views,
    Agents,
}

#[derive(Default)]
pub(super) struct Fixture {
    screen: Screen,
    high_contrast: bool,
    layer: Layer,
    draft: TextEdit,
    commands: bool,
    composer_mode: composer::Mode,
    composer_model: composer::Model,
    composer_effort: composer::Effort,
    composer_picker: Option<composer::Picker>,
    model_thumb: Option<rune::Live<[f32; 4]>>,
    composer_ultracode: bool,
    allow_bypass_permissions: bool,
    expanded: bool,
    edit_folded: bool,
    thought_open: bool,
    tools_open: bool,
    side_hidden: bool,
    chat_counterpart: bool,
    search: TextEdit,
    active_session: usize,
    new_sessions: Vec<chrome::Session>,
    saved_sessions: HashMap<usize, SavedSession>,
    return_from_agents: Option<&'static str>,
    sent: Vec<String>,
    inline: Option<composer::Command>,
    workspace_tab: workspace::WorkspaceTab,
    workspace_file: workspace::WorkspaceFile,
    workspace_tree: Option<bool>,
    workspace_unified: bool,
    workspace_filter: TextEdit,
}

struct SavedSession {
    draft: TextEdit,
    sent: Vec<String>,
    inline: Option<composer::Command>,
    mode: composer::Mode,
    model: composer::Model,
    effort: composer::Effort,
    ultracode: bool,
}

impl SavedSession {
    fn new(agent: chrome::Agent) -> Self {
        Self {
            draft: TextEdit::default(),
            sent: Vec::new(),
            inline: None,
            mode: composer::Mode::default_for(agent),
            model: composer::Model::default_for(agent),
            effort: composer::Effort::default(),
            ultracode: false,
        }
    }
}

impl Fixture {
    fn session(&self) -> &chrome::Session {
        self.session_at(self.active_session)
    }

    fn session_at(&self, index: usize) -> &chrome::Session {
        chrome::SESSIONS
            .get(index)
            .unwrap_or_else(|| &self.new_sessions[index - chrome::SESSIONS.len()])
    }

    fn sessions(&self) -> impl Iterator<Item = (usize, &chrome::Session)> {
        chrome::SESSIONS
            .iter()
            .chain(&self.new_sessions)
            .enumerate()
    }

    fn agent(&self) -> chrome::Agent {
        self.session().agent
    }

    fn has_messages(&self) -> bool {
        self.active_session == 0
            || !self.session().summary.is_empty()
            || !self.sent.is_empty()
            || self.inline.is_some()
    }

    fn open_chat(&mut self, agent: chrome::Agent) {
        let index = chrome::SESSIONS.len() + self.new_sessions.len();
        self.new_sessions
            .push(chrome::Session::new_chat(agent, self.session().project));
        self.switch_session(index);
    }

    fn switch_session(&mut self, index: usize) {
        if self.active_session == index {
            return;
        }
        let saved = SavedSession {
            draft: std::mem::take(&mut self.draft),
            sent: std::mem::take(&mut self.sent),
            inline: self.inline.take(),
            mode: self.composer_mode,
            model: self.composer_model,
            effort: self.composer_effort,
            ultracode: self.composer_ultracode,
        };
        self.saved_sessions.insert(self.active_session, saved);

        let agent = self.session_at(index).agent;
        let restored = self
            .saved_sessions
            .remove(&index)
            .unwrap_or_else(|| SavedSession::new(agent));
        self.active_session = index;
        self.draft = restored.draft;
        self.sent = restored.sent;
        self.inline = restored.inline;
        self.composer_mode = restored.mode;
        self.composer_model = restored.model;
        self.composer_effort = restored.effort;
        self.composer_ultracode = restored.ultracode;
        self.composer_picker = None;
        self.commands = false;
    }

    fn select_model(&mut self, model: composer::Model) {
        let agent = model.agent();
        if agent != self.agent() {
            if self.has_messages() {
                self.open_chat(agent);
            } else {
                let project = self.session().project;
                self.new_sessions[self.active_session - chrome::SESSIONS.len()] =
                    chrome::Session::new_chat(agent, project);
                self.composer_mode = composer::Mode::default_for(agent);
                self.composer_ultracode = false;
            }
            self.screen = Screen::Chat;
            self.layer = Layer::None;
        }
        self.composer_model = model;
    }
}

macro_rules! scenes {
    ($($name:literal => $screen:ident),* $(,)?) => {
        &[
            ("fresh", |_| {}),
            ("slash-card", |s| s.turns.push(crate::Turn::Files)),
            ("reduced-motion", |s| s.reduced_motion = true),
            ("rune-chat-reduced-motion", reduced),
            ("rune-chat-new", |state| new_chat(state, false)),
            ("rune-chat-new-hc", |state| new_chat(state, true)),
            $(
                ($name, |state| start(state, Screen::$screen, false)),
                (concat!($name, "-hc"), |state| start(state, Screen::$screen, true)),
            )*
        ]
    };
}

type Scene = (&'static str, fn(&mut State));

pub(super) const SCENES: &[Scene] = scenes![
    "rune-chat" => Chat,
    "rune-changes" => Changes,
    "rune-gallery" => Gallery,
    "rune-projects" => Projects,
    "rune-agents" => Agents,
    "rune-usage" => Usage,
];

fn start(state: &mut State, screen: Screen, high_contrast: bool) {
    state.design = Some(Fixture {
        screen,
        high_contrast,
        layer: if screen == Screen::Agents {
            Layer::Agents
        } else {
            Layer::None
        },
        ..Fixture::default()
    });
}

fn new_chat(state: &mut State, high_contrast: bool) {
    start(state, Screen::Chat, high_contrast);
    if let Some(fixture) = &mut state.design {
        fixture.open_chat(chrome::Agent::Claude);
    }
}

pub(super) fn reduced(state: &mut State) {
    start(state, Screen::Chat, false);
    state.reduced_motion = true;
}

pub(super) fn view(state: &Fixture, cx: &mut Cx<State>) -> El {
    let narrow = cx
        .window_layout_with("design-root", |[_, _, width, _]| width < 768.0)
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

    let is_review = state.screen == Screen::Changes;
    let show_chat = !is_review || !narrow || state.chat_counterpart;
    let has_sidebar = !narrow && !is_review && !state.side_hidden;

    let mut panes = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(t.pane_gap)
        .px(t.pane_gap)
        .pb(t.pane_gap);
    if has_sidebar {
        panes = panes.child(chrome::sidebar(t, state));
    }
    if show_chat {
        panes = panes.child(chat_pane(t, state, narrow, is_review));
    }
    if is_review && (!narrow || !state.chat_counterpart) {
        panes = panes.child(
            el().key("design-workspace-pane")
                .grow(if narrow { 1.0 } else { 1.75 })
                .h_full()
                .min_w(0.0)
                .child(workspace::view(t, state, narrow)),
        );
    }

    let mut root = el()
        .key("design-root")
        .w_full()
        .h_full()
        .fill(t.canvas)
        .on_mount(move |state: &mut State, tx| {
            let Some(fixture) = &state.design else { return };
            tx.add_font(&include_bytes!("../assets/IBMPlexMono-Regular.ttf")[..]);
            tx.set_font_families("Inter", "IBM Plex Mono");
            let initial = match fixture.layer {
                Layer::Agents => "design-agents-close",
                _ => PROJECTS,
            };
            tx.focus_when_shown(initial, narrow && fixture.layer == Layer::None);
        })
        .child(
            col()
                .key(state.screen.key())
                .w_full()
                .h_full()
                .child(chrome::titlebar(t, state, narrow, cx.chrome_insets()))
                .child(panes),
        );

    match state.layer {
        Layer::Projects => {
            root = root.child(scrim()).child(disclosure(
                t,
                el().key("design-projects-drawer")
                    .role("dialog")
                    .label("Sessions")
                    .w(t.sidebar_width + t.section)
                    .pin(
                        Some(t.pane_gap),
                        Some(t.titlebar_height),
                        None,
                        Some(t.pane_gap),
                    )
                    .fill(t.panel)
                    .clip_rounded(t.pane_radius)
                    .modal_tx(true, close_projects)
                    .child(chrome::drawer(t, state)),
            ));
        }
        Layer::Search => {
            root = root.child(
                popover(
                    t,
                    "design-session-search",
                    "Search sessions",
                    chrome::search(t, state),
                )
                .w(if narrow { 360.0 } else { 400.0 })
                .anchored_fit(SEARCH, Side::Bottom, Align::Start, t.gap)
                .modal_tx(true, |state, tx| close_layer(state, tx, SEARCH)),
            );
        }
        Layer::Views => {
            root = root.child(
                popover(
                    t,
                    VIEWS_MENU,
                    "Session views",
                    col()
                        .gap(t.compact)
                        .child(
                            button(t, AGENT_VIEW, "Agent map")
                                .on_press_tx(|state: &mut State, tx| open_agents(state, tx, VIEWS)),
                        )
                        .child(button(t, "design-views-usage", "Usage").on_press_tx(
                            |state: &mut State, tx| show_screen(state, tx, Screen::Usage),
                        ))
                        .child(
                            button(t, "design-views-projects", "All projects").on_press_tx(
                                |state: &mut State, tx| show_screen(state, tx, Screen::Projects),
                            ),
                        ),
                )
                .w(190.0)
                .anchored_fit(VIEWS, Side::Bottom, Align::Start, t.gap)
                .modal_tx(true, close_views),
            );
        }
        Layer::Agents => {
            root = root.child(
                overlay(t, "design-agent-map", "Agent map", agent_map(t))
                    .w(if narrow { 360.0 } else { 382.0 })
                    .anchored_fit(VIEWS, Side::Bottom, Align::Start, t.gap)
                    .modal_tx(true, close_agents),
            );
        }
        Layer::None => {}
    }
    root
}

fn chat_pane(t: Tokens, state: &Fixture, narrow: bool, is_review: bool) -> El {
    let mut pane = col()
        .key("design-primary-pane")
        .role("main")
        .label("Agent Lens")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(t.panel)
        .clip_rounded(t.pane_radius);
    if state.screen == Screen::Gallery {
        return pane.child(gallery(t, state, narrow));
    }
    if state.screen == Screen::Usage {
        return pane.child(viewport(t, "design-usage-scroll", usage_card(t)));
    }
    if state.screen == Screen::Projects {
        return pane.child(viewport(
            t,
            "design-projects-scroll",
            projects_page(t, state),
        ));
    }

    pane = pane
        .child(chrome::header(t, state, narrow, is_review))
        .child(viewport(
            t,
            "design-transcript",
            transcript(t, state, is_review),
        ))
        .child(
            col()
                .w_full()
                .items_center()
                .px(t.padding)
                .pt(t.compact)
                .child(
                    col()
                        .w_full()
                        .max_w(t.reading_width)
                        .child(composer::view(t, state, false)),
                ),
        )
        .child(chrome::status(t, state, narrow));
    pane
}

fn toggle_review(state: &mut State, tx: &mut Tx, narrow: bool) {
    let Some(fixture) = &mut state.design else {
        return;
    };
    if fixture.screen == Screen::Changes && narrow {
        fixture.chat_counterpart = !fixture.chat_counterpart;
        tx.focus_when_shown(
            if fixture.chat_counterpart {
                "design-split"
            } else {
                "design-review-switch"
            },
            true,
        );
    } else {
        let next = if fixture.screen == Screen::Changes {
            Screen::Chat
        } else {
            Screen::Changes
        };
        show_screen(state, tx, next);
        tx.focus_when_shown(
            if narrow && next == Screen::Changes {
                "design-review-switch"
            } else {
                "design-split"
            },
            true,
        );
    }
}
fn disclosure(t: Tokens, content: El) -> El {
    let motion = if t.disclosure_seconds == 0.0 {
        Anim::INSTANT
    } else {
        Curve::tween(t.disclosure_seconds, Easing::EASE_OUT).into()
    };
    content
        .transition(Transition::opacity())
        .transition_motion(motion, motion)
}

fn show_screen(state: &mut State, tx: &mut Tx, screen: Screen) {
    if let Some(fixture) = &mut state.design {
        fixture.screen = screen;
        fixture.layer = Layer::None;
        tx.focus_when_shown(
            if screen == Screen::Usage {
                "design-return-chat"
            } else {
                "design-chat-tab"
            },
            true,
        );
    }
}

fn close_projects(state: &mut State, tx: &mut Tx) {
    close_layer(state, tx, PROJECTS);
}

fn close_views(state: &mut State, tx: &mut Tx) {
    close_layer(state, tx, VIEWS);
}

fn close_agents(state: &mut State, tx: &mut Tx) {
    let opener = state
        .design
        .as_mut()
        .and_then(|fixture| fixture.return_from_agents.take());
    close_layer(state, tx, opener.unwrap_or(VIEWS));
}

fn open_agents(state: &mut State, tx: &mut Tx, opener: &'static str) {
    if let Some(fixture) = &mut state.design {
        fixture.layer = Layer::Agents;
        fixture.return_from_agents = Some(opener);
        tx.focus_when_shown("design-agents-close", true);
    }
}

fn close_layer(state: &mut State, tx: &mut Tx, key: &str) {
    if let Some(fixture) = &mut state.design {
        fixture.layer = Layer::None;
        tx.focus(key, true);
    }
}

fn scrim() -> El {
    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.45))
}

fn viewport(t: Tokens, key: &'static str, content: El) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .items_center()
        .child(
            col()
                .w_full()
                .max_w(t.reading_width + 2.0 * t.padding)
                .px(t.padding)
                .py(t.section)
                .child(content),
        )
}

fn projects_page(t: Tokens, fixture: &Fixture) -> El {
    let mut page = col().w_full().gap(t.section).child(
        text("All projects")
            .font(t.ui_font(t.title, 600.0))
            .color(t.text)
            .role("heading")
            .level(1),
    );
    for project in [PROJECT, "Field Notes", "Parcel"] {
        page = page.child(
            col()
                .w_full()
                .gap(t.compact)
                .padding(t.padding)
                .radius(t.pane_radius)
                .fill(t.surface)
                .child(heading(t, project))
                .children(
                    fixture
                        .sessions()
                        .filter(|(_, session)| session.project == project)
                        .map(|(index, _)| chrome::session_item(t, fixture, index, false)),
                ),
        );
    }
    page
}

fn transcript(t: Tokens, state: &Fixture, review: bool) -> El {
    let mut messages = col()
        .key("design-messages")
        .role("group")
        .label("Transcript")
        .w_full()
        .gap(t.padding);
    if state.active_session == 0 {
        messages = if review {
            messages
                .child(export_code(t))
                .child(check_results(t))
                .child(assistant_row(t, "The response body now survives the retry. The longer timeout check is still running."))
        } else {
            messages
                .child(user_row(t, "The export downloads an empty file after a retry. Can you trace the response and make sure we keep the attachment?"))
                .child(disclosure_row(t, "design-thought", "Thought for 4s", state.thought_open)
                    .on_press(|state: &mut State| {
                        if let Some(fixture) = &mut state.design {
                            fixture.thought_open = !fixture.thought_open;
                        }
                    }))
                .children(state.thought_open.then(|| caption(t, "Trace the response from the retry handler to the download writer.")))
                .child(assistant_row(t, "I’ll follow the retry path from the request to the file writer and check which response it passes along."))
                .child(disclosure_row(t, "design-tools", "Used 3 tools", state.tools_open)
                    .on_press(|state: &mut State| {
                        if let Some(fixture) = &mut state.design {
                            fixture.tools_open = !fixture.tools_open;
                        }
                    }))
                .children(state.tools_open.then(|| trace_tools(t, state)))
                .child(assistant_row(t, "### What’s happening\nThe first request fails and the retry succeeds. The export reader still holds the **first response**, so it saves an empty file.\n- The retry handler already returns the successful response.\n- The writer needs to read the bytes from that response."))
                .child(assistant_row(t, "### The fix\nRead the attachment from `response.bytes()` as soon as the request succeeds, then write those bytes to the destination."))
                .child(export_code(t))
                .child(check_results(t))
        };
    } else if !state.session().summary.is_empty() {
        messages = messages.child(assistant_row(t, state.session().summary));
    }
    for message in &state.sent {
        messages = messages.child(user_row(t, message));
    }
    if let Some(command) = state.inline {
        messages = messages.child(match command {
            composer::Command::Files => card(
                t,
                "design-files-inline",
                "Files",
                "This conversation",
                label(t, "export/retry.rs  ·  Read and edited"),
            ),
            composer::Command::Usage => usage_summary(t),
        });
    }
    messages
}

fn disclosure_row(t: Tokens, key: &str, title: &str, open: bool) -> El {
    let indicator = if open { "⌄" } else { "›" };
    row()
        .key(key)
        .role("button")
        .label(title)
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .self_start()
        .h(t.control_height)
        .gap(t.gap)
        .center_y()
        .px(t.compact)
        .radius(t.radius)
        .hover_fill(t.surface)
        .child(caption(t, title))
        .child(caption(t, indicator).a11y_hidden())
}

fn export_code(t: Tokens) -> El {
    code_block(
        t,
        r#"async fn export(client: &Client, path: &Path) -> Result<()> {
    let response = client.send_with_retry().await?;
    let attachment = response.bytes().await?;
    fs::write(path, &attachment).await?;
    Ok(())
}"#,
    )
}

fn check_results(t: Tokens) -> El {
    let checks = [
        ("Export tests", "12 passed", t.success),
        ("Retry fixture", "Attachment preserved", t.success),
        ("Timeout coverage", "Integration test running", t.working),
    ];
    let mut results = col()
        .key("design-check-results")
        .role("group")
        .label("Checks")
        .w_full()
        .gap(t.gap)
        .padding(t.padding)
        .radius(t.pane_radius)
        .fill(t.surface)
        .child(caption(t, "Checks").role("heading").level(3));
    for (index, (title, value, color)) in checks.into_iter().enumerate() {
        if index != 0 {
            results = results.child(el().w_full().h(1.0).fill(t.border));
        }
        results = results.child(
            col().gap(t.compact).child(caption(t, title)).child(
                row()
                    .gap(t.gap)
                    .center_y()
                    .child(el().size(7.0, 7.0).radius(2.0).fill(color).a11y_hidden())
                    .child(label(t, value)),
            ),
        );
    }
    results
}

fn trace_tools(t: Tokens, state: &Fixture) -> El {
    col()
        .w_full()
        .gap(t.compact)
        .child(
            tool_row(
                t,
                "design-read-tool",
                "Read",
                "export/retry.rs",
                "42 lines",
                state.expanded,
            )
            .on_press(|state: &mut State| {
                if let Some(fixture) = &mut state.design {
                    fixture.expanded = !fixture.expanded;
                }
            }),
        )
        .children(
            state
                .expanded
                .then(|| code_block(t, "let response = client.send_with_retry().await?;")),
        )
        .child(
            agent_row(
                t,
                REVIEW_AGENT,
                "Review export tests",
                "Codex / 00:18",
                AgentState::Working,
            )
            .on_press_tx(|state: &mut State, tx| open_agents(state, tx, REVIEW_AGENT)),
        )
        .child(
            tool_row(
                t,
                "design-edit-tool",
                "Edit",
                "export/retry.rs",
                "+1 / −1",
                !state.edit_folded,
            )
            .on_press(|state: &mut State| {
                if let Some(fixture) = &mut state.design {
                    fixture.edit_folded = !fixture.edit_folded;
                }
            }),
        )
        .children(
            (!state.edit_folded)
                .then(|| diff_block(t, "return response.body;", "return response.bytes().await;")),
        )
}
fn status(t: Tokens, narrow: bool) -> El {
    status_line(t, narrow, "Opus / high", "Context 26%", "5h 62% / 7d 39%")
}

fn agent_map(t: Tokens) -> El {
    col()
        .w_full()
        .gap(t.gap)
        .child(caption(t, "Preserve exports after retry / agent-lens"))
        .child(agent_row(
            t,
            "design-agent-root",
            "Main session",
            "Claude Code / Local",
            AgentState::Working,
        ))
        .child(
            col()
                .pl(t.padding)
                .gap(t.compact)
                .child(agent_row(
                    t,
                    "design-agent-review",
                    "Review export tests",
                    "Codex / 00:18",
                    AgentState::Working,
                ))
                .child(agent_row(
                    t,
                    "design-agent-search",
                    "Trace retry handler",
                    "Claude Code / 00:06",
                    AgentState::Done,
                )),
        )
        .child(notice(
            t,
            Notice::Unavailable,
            "Agent controls unavailable",
            "These runs are observed. Stop requires an owned agent.",
        ))
        .child(button(t, "design-agents-close", "Close").on_press_tx(close_agents))
}

fn usage_card(t: Tokens) -> El {
    col()
        .w_full()
        .gap(t.padding)
        .child(button(t, "design-return-chat", "Back to chat").on_press_tx(
            |state: &mut State, tx| {
                show_screen(state, tx, Screen::Chat);
            },
        ))
        .child(usage_summary(t))
}

fn usage_summary(t: Tokens) -> El {
    card(
        t,
        "design-usage-card",
        "Usage",
        "Claude Code / Local profile",
        col()
            .w_full()
            .gap(t.padding)
            .child(heading(t, "8,420 tokens"))
            .child(caption(t, "Today / 6,120 input · 2,300 output"))
            .child(usage_meter(
                t,
                "Conversation context",
                "26% · 8,420 / 32,000 tokens",
                0.26,
                "Provider-reported capacity",
            ))
            .child(usage_meter(
                t,
                "5-hour limit",
                "62% used",
                0.62,
                "Resets 18:20 · sampled 2 min ago",
            ))
            .child(usage_meter(
                t,
                "Weekly limit",
                "39% used",
                0.39,
                "Resets Friday 09:00 · sampled 2 min ago",
            ))
            .child(caption(t, "Limit source: Claude Code status sample")),
    )
}

fn usage_meter(t: Tokens, title: &str, value: &str, fill: f32, detail: &str) -> El {
    col()
        .w_full()
        .gap(t.compact)
        .child(label(t, title))
        .child(
            row()
                .key(title)
                .role("progressbar")
                .label(title)
                .description(value)
                .w_full()
                .h(7.0)
                .fill(t.selected)
                .radius(t.radius)
                .child(el().grow(fill).h_full().fill(t.accent).radius(t.radius))
                .child(el().grow(1.0 - fill)),
        )
        .child(caption(t, value))
        .child(caption(t, detail))
}

fn gallery(t: Tokens, state: &Fixture, narrow: bool) -> El {
    let conversation = col()
        .w_full()
        .gap(t.gap)
        .child(heading(t, "Conversation"))
        .child(user_row(t, "Check export retries."))
        .child(assistant_row(
            t,
            "The **retry handler** now preserves the response.",
        ))
        .child(
            tool_row(t, "gallery-tool", "Read", "retry.rs", "42 lines", false)
                .disabled(true)
                .description("Static example of a folded tool."),
        )
        .child(agent_row(
            t,
            "gallery-agent",
            "Review tests",
            "Codex / 00:18",
            AgentState::Working,
        ))
        .child(code_block(t, "response.bytes().await"))
        .child(diff_block(
            t,
            "return response.body;",
            "return response.bytes().await;",
        ))
        .child(composer::view(t, state, true))
        .child(status(t, true));
    let inspection = col()
        .w_full()
        .gap(t.gap)
        .child(heading(t, "Inspection"))
        .child(card(
            t,
            "gallery-files",
            "Files",
            "This conversation",
            list_row(
                t,
                "gallery-file",
                "export/retry.rs",
                "Read and edited",
                true,
            )
            .disabled(true)
            .description("Static file row."),
        ))
        .child(popover(
            t,
            "gallery-popover",
            "Views",
            label(t, "Agent map · Usage"),
        ))
        .child(overlay(
            t,
            "gallery-overlay",
            "Approval",
            col()
                .w_full()
                .gap(t.gap)
                .child(label(t, "Run cargo test for agent-lens?"))
                .child(
                    row()
                        .gap(t.gap)
                        .child(
                            button(t, "gallery-deny", "Deny")
                                .disabled(true)
                                .description("Static approval example."),
                        )
                        .child(
                            button(t, "gallery-allow", "Allow")
                                .disabled(true)
                                .description("Static approval example."),
                        ),
                ),
        ))
        .child(
            row()
                .gap(t.compact)
                .child(badge(t, "Local", t.tool))
                .child(state_chip(t, AgentState::Done))
                .child(state_chip(t, AgentState::Waiting))
                .child(state_chip(t, AgentState::Stopped)),
        )
        .child(notice(
            t,
            Notice::Empty,
            "No files",
            "Tool activity will appear here.",
        ))
        .child(notice(
            t,
            Notice::Loading,
            "Loading sessions",
            "Reading the project catalog.",
        ))
        .child(notice(
            t,
            Notice::Error,
            "Unable to load",
            "The source could not be read.",
        ))
        .child(notice(
            t,
            Notice::Unavailable,
            "Diff unavailable",
            "No recorded patch was found.",
        ));
    let layout = if narrow {
        col().gap(t.section).child(conversation).child(inspection)
    } else {
        row()
            .gap(t.section)
            .child(el().grow(1.0).min_w(0.0).child(conversation))
            .child(el().grow(1.0).min_w(0.0).child(inspection))
    };
    viewport(
        t,
        "design-gallery-scroll",
        col()
            .gap(t.padding)
            .child(
                text("Component gallery")
                    .font(t.ui_font(t.title, 600.0))
                    .color(t.text)
                    .role("heading")
                    .level(1),
            )
            .child(layout),
    )
}
