use rune::{
    Align, Anim, Color, Curve, Cx, Easing, El, HasPopup, ScrollSpec, Side, TextEdit, Transition,
    Tx, col, el, row, text,
};

use crate::State;
use crate::components::{
    AgentState, Notice, agent_row, assistant_row, badge, button, caption, card, code_block,
    diff_block, frame, header, heading, label, list_row, notice, overlay, popover, state_chip,
    status_line, tabs, tool_row, user_row,
};
use crate::tokens::{Direction, Theme, Tokens};

mod composer;

const PROJECTS: &str = "design-projects-trigger";
const VIEWS: &str = "design-views-trigger";
const VIEWS_MENU: &str = "design-views-popover";
const AGENT_VIEW: &str = "design-views-agents";
const REVIEW_AGENT: &str = "design-review-agent";
const CHAT_TITLE: &str = "Export reliability";
const CHAT_META: &str = "Workbench / Claude Code / Local";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Screen {
    #[default]
    Chat,
    Gallery,
    Projects,
    Agents,
    Usage,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Layer {
    #[default]
    None,
    Projects,
    Views,
    Agents,
}

#[derive(Default)]
pub(super) struct Fixture {
    screen: Screen,
    direction: Direction,
    high_contrast: bool,
    layer: Layer,
    draft: TextEdit,
    commands: bool,
    expanded: bool,
    edit_folded: bool,
    return_from_agents: Option<&'static str>,
    sent: Vec<String>,
    inline: Option<composer::Command>,
}

macro_rules! scenes {
    ($($name:literal => $screen:ident),* $(,)?) => {
        &[
            ("fresh", |_| {}),
            ("slash-card", |s| s.turns.push(crate::Turn::Files)),
            ("reduced-motion", |s| s.reduced_motion = true),
            ("design-chat-reduced-motion", reduced),
            $(
                ($name, |state| start(state, Screen::$screen, Direction::Workbench, false)),
                (concat!($name, "-hc"), |state| start(state, Screen::$screen, Direction::Workbench, true)),
                (concat!("thread-", $name), |state| start(state, Screen::$screen, Direction::Thread, false)),
                (concat!("thread-", $name, "-hc"), |state| start(state, Screen::$screen, Direction::Thread, true)),
            )*
        ]
    };
}

type Scene = (&'static str, fn(&mut State));

pub(super) const SCENES: &[Scene] = scenes![
    "design-chat" => Chat,
    "design-gallery" => Gallery,
    "design-projects" => Projects,
    "design-agents" => Agents,
    "design-usage" => Usage,
];

fn start(state: &mut State, screen: Screen, direction: Direction, high_contrast: bool) {
    let layer = match screen {
        Screen::Projects => Layer::Projects,
        Screen::Agents => Layer::Agents,
        _ => Layer::None,
    };
    state.design = Some(Fixture {
        screen,
        direction,
        high_contrast,
        layer,
        ..Fixture::default()
    });
}

pub(super) fn reduced(state: &mut State) {
    start(state, Screen::Chat, Direction::Workbench, false);
    state.reduced_motion = true;
}

pub(super) fn view(state: &Fixture, cx: &mut Cx<State>) -> El {
    let narrow = cx
        .window_layout_with("design-root", |[_, _, width, _]| width < 680.0)
        .unwrap_or(false);
    let theme = if state.high_contrast || cx.system_increased_contrast() {
        Theme::HighContrast
    } else if cx.system_dark() {
        Theme::Dark
    } else {
        Theme::Light
    };
    let t = Tokens::new(state.direction, theme, cx.is_reduced_motion());
    cx.focus_ring(t.focus_width, -t.focus_width, t.focus);

    let sidebar = (!narrow).then(|| projects_sidebar(t, false));
    let projects = narrow.then(|| {
        button(t, PROJECTS, "Projects")
            .has_popup(HasPopup::Dialog)
            .expanded(state.layer == Layer::Projects)
            .controls("design-projects-drawer")
            .on_press_tx(|state: &mut State, tx| {
                if let Some(fixture) = &mut state.design {
                    fixture.layer = Layer::Projects;
                    tx.focus_when_shown("design-projects-close", true);
                }
            })
    });
    let views = button(t, VIEWS, "Views")
        .has_popup(HasPopup::Dialog)
        .expanded(state.layer == Layer::Views)
        .controls(VIEWS_MENU)
        .on_press_tx(|state: &mut State, tx| {
            if let Some(fixture) = &mut state.design {
                fixture.layer = Layer::Views;
                tx.focus_when_shown(AGENT_VIEW, true);
            }
        });
    let selected_tab = button(t, "design-chat-tab", CHAT_TITLE)
        .on_press_tx(|state: &mut State, tx| show_screen(state, tx, Screen::Chat));
    let other_tab = button(t, "design-search-tab", "Search indexing")
        .disabled(true)
        .description("This conversation is a static fixture.");
    let navigation = tabs(t, selected_tab, other_tab, false);
    let chat = col()
        .key(match state.screen {
            Screen::Chat => "design-screen-chat",
            Screen::Gallery => "design-screen-gallery",
            Screen::Projects => "design-screen-projects",
            Screen::Agents => "design-screen-agents",
            Screen::Usage => "design-screen-usage",
        })
        .role("main")
        .label("Conversation")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(header(t, CHAT_TITLE, CHAT_META, projects, views))
        .child(navigation)
        .child(match state.screen {
            Screen::Gallery => gallery(t, state, narrow),
            Screen::Usage => viewport(t, "design-usage-scroll", usage_card(t)),
            _ => viewport(t, "design-transcript", transcript(t, state)),
        })
        .children(
            (state.screen != Screen::Gallery && state.screen != Screen::Usage).then(|| {
                col()
                    .w_full()
                    .items_center()
                    .px(t.padding)
                    .pb(t.padding)
                    .child(
                        col()
                            .w_full()
                            .max_w(t.reading_width)
                            .gap(t.compact)
                            .child(composer::view(t, state, false))
                            .child(status(t, narrow)),
                    )
            }),
        );
    let mut root = el()
        .key("design-root")
        .w_full()
        .h_full()
        .fill(t.canvas)
        .on_mount(move |state: &mut State, tx| {
            let Some(fixture) = &state.design else { return };
            let initial = match fixture.layer {
                Layer::Agents => "design-agents-close",
                Layer::Projects if narrow => "design-projects-close",
                Layer::Projects => "design-project-live",
                _ if narrow => PROJECTS,
                _ => VIEWS,
            };
            tx.focus_when_shown(initial, true);
        })
        .child(frame(t, sidebar, chat));

    match state.layer {
        Layer::Projects if narrow => {
            root = root.child(scrim()).child(disclosure(
                t,
                el().key("design-projects-drawer")
                    .role("dialog")
                    .label("All projects")
                    .absolute(0.0, 0.0)
                    .w(t.sidebar_width + t.section)
                    .h_full()
                    .fill(t.panel)
                    .border(1.0, t.border)
                    .modal_tx(true, close_projects)
                    .child(projects_sidebar(t, true)),
            ));
        }
        Layer::Views => {
            root = root.child(
                popover(
                    t,
                    VIEWS_MENU,
                    "Conversation views",
                    col()
                        .gap(t.compact)
                        .child(
                            button(t, AGENT_VIEW, "Agent map")
                                .on_press_tx(|state: &mut State, tx| open_agents(state, tx, VIEWS)),
                        )
                        .child(button(t, "design-views-usage", "Usage").on_press_tx(
                            |state: &mut State, tx| {
                                show_screen(state, tx, Screen::Usage);
                            },
                        )),
                )
                .w(210.0)
                .anchored_fit(VIEWS, Side::Bottom, Align::End, t.gap)
                .modal_tx(true, close_views),
            );
        }
        Layer::Agents => {
            root = root.child(
                overlay(t, "design-agent-map", "Agent map", agent_map(t))
                    .w(if narrow { 360.0 } else { 396.0 })
                    .anchored_fit(VIEWS, Side::Bottom, Align::End, t.gap)
                    .modal_tx(true, close_agents),
            );
        }
        _ => {}
    }
    root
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

fn projects_sidebar(t: Tokens, drawer: bool) -> El {
    let mut top = row()
        .w_full()
        .center_y()
        .justify_between()
        .child(heading(t, "All projects"));
    if drawer {
        top = top.child(button(t, "design-projects-close", "Close").on_press_tx(close_projects));
    }
    let activity = [
        (
            "Live",
            "design-project-live",
            CHAT_TITLE,
            "Workbench / Claude Code",
            true,
        ),
        (
            "Today",
            "design-project-today",
            "Search indexing",
            "Field Notes / Codex",
            false,
        ),
        (
            "Earlier",
            "design-project-earlier",
            "CSV formatting",
            "Workbench / Claude Code",
            false,
        ),
    ];
    let mut projects = col()
        .key("design-projects-list")
        .role("navigation")
        .label("All projects")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(t.padding)
        .gap(t.section)
        .fill(t.panel)
        .child(top);
    for (group, key, title, detail, selected) in activity {
        let session = list_row(t, key, title, detail, selected);
        let session = if selected {
            session.on_press_tx(|state: &mut State, tx| show_screen(state, tx, Screen::Chat))
        } else {
            session
                .disabled(true)
                .description("This conversation is a static fixture.")
        };
        projects = projects.child(
            col()
                .gap(t.compact)
                .child(caption(t, group).role("heading").level(3))
                .child(session),
        );
    }
    projects
}

fn transcript(t: Tokens, state: &Fixture) -> El {
    let mut messages = col()
        .key("design-messages")
        .role("group")
        .label("Transcript")
        .w_full()
        .gap(t.padding)
        .child(user_row(t, "Fix the export flow and check the error path."))
        .child(assistant_row(t, "The response handler drops the attachment on retry. I’ll check the **response branch** and ask an agent to review the tests."))
        .child(
            col().w_full().gap(t.compact)
                .child(
                    tool_row(t, "design-read-tool", "Read", "export/retry.rs", "42 lines", state.expanded)
                        .on_press(|state: &mut State| {
                            if let Some(fixture) = &mut state.design {
                                fixture.expanded = !fixture.expanded;
                            }
                        }),
                )
                .children(state.expanded.then(|| code_block(t, "let response = request.send().await?;\nreturn response.bytes().await;")))
                .child(agent_row(t, REVIEW_AGENT, "Review export tests", "Codex / 00:18", AgentState::Working)
                    .on_press_tx(|state: &mut State, tx| open_agents(state, tx, REVIEW_AGENT)))
                .child(tool_row(t, "design-edit-tool", "Edit", "export/retry.rs", "+1 / −1", !state.edit_folded)
                    .on_press(|state: &mut State| {
                        if let Some(fixture) = &mut state.design {
                            fixture.edit_folded = !fixture.edit_folded;
                        }
                    }))
                .children((!state.edit_folded).then(|| diff_block(t, "return response.body;", "return response.bytes().await;"))),
        )
        .child(assistant_row(t, "The export now reads the response bytes after a retry. The reviewer is checking timeout coverage."));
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

fn status(t: Tokens, narrow: bool) -> El {
    status_line(t, narrow, "Opus / high", "Context 26%", "5h 62% / 7d 39%")
}

fn agent_map(t: Tokens) -> El {
    col()
        .w_full()
        .gap(t.gap)
        .child(caption(t, "Export reliability / Workbench"))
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
                .child(label(t, "Run cargo test for Workbench?"))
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
