use rune::{
    ChromeInsets, Current, El, HasPopup, Icon, ScrollSpec, Tx, col, el, icon, row, text, text_input,
};

use crate::State;
use crate::components::{caption, icon_button, label};
use crate::tokens::Tokens;

use super::{CHAT_TITLE, Fixture, Layer, PROJECT, PROJECTS, SEARCH, Screen, VIEWS, VIEWS_MENU};

macro_rules! glyph {
    ($name:ident, $body:literal) => {
        static $name: Icon = Icon {
            name: stringify!($name),
            view: 16.0,
            body: $body,
        };
    };
}

glyph!(
    SIDEBAR,
    r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1" fill="none" stroke="currentColor" stroke-width="1.2"/><path d="M6 2.5v11" stroke="currentColor" stroke-width="1.2"/>"#
);
glyph!(
    SIDEBAR_OPEN,
    r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1" fill="none" stroke="currentColor" stroke-width="1.2"/><path d="M2 3h4v10H2z" fill="currentColor"/>"#
);
glyph!(
    ATTENTION,
    r#"<path d="M8 1.7 14.3 8 8 14.3 1.7 8zM8 5v3.5m0 2v.4" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    LAYERS,
    r#"<path d="M2 6 8 3l6 3-6 3zM2 9l6 3 6-3M2 12l6 3 6-3" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#
);
glyph!(
    HOME,
    r#"<path d="M2 7.5 8 2l6 5.5V14H9.5v-4h-3v4H2z" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#
);
glyph!(
    FIND,
    r#"<circle cx="6.5" cy="6.5" r="4" fill="none" stroke="currentColor"/><path d="m10 10 4 4" stroke="currentColor" stroke-linecap="round"/>"#
);
glyph!(
    NEW,
    r#"<path d="M7 3H3v10h10V9M8 8l5-5 1 1-5 5-2 1z" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    PLUS,
    r#"<path d="M8 2.5v11m-5.5-5.5h11" fill="none" stroke="currentColor" stroke-linecap="round"/>"#
);
glyph!(
    CLOSE,
    r#"<path d="m4 4 8 8m0-8-8 8" fill="none" stroke="currentColor" stroke-linecap="round"/>"#
);
glyph!(
    SPLIT,
    r#"<rect x="2" y="3" width="12" height="10" rx="1" fill="none" stroke="currentColor"/><path d="M9.5 3v10" stroke="currentColor"/>"#
);
glyph!(
    RING,
    r#"<circle cx="8" cy="8" r="5.4" fill="none" stroke="currentColor" opacity=".4" stroke-width="1.6"/><path d="M8 2.6a5.4 5.4 0 0 1 5.1 3.7" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>"#
);
glyph!(
    FOLDER,
    r#"<path d="M2 4h4l2 2h6v6H2z" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#
);
glyph!(
    MORE,
    r#"<circle cx="3" cy="8" r="1" fill="currentColor"/><circle cx="8" cy="8" r="1" fill="currentColor"/><circle cx="13" cy="8" r="1" fill="currentColor"/>"#
);

static LENS: Icon = Icon::svg(
    "agent-lens-mark",
    include_str!("../../../../media/activity.svg"),
);

#[derive(Clone, Copy)]
enum Activity {
    Running,
    Waiting,
    Unread,
    Idle,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Agent {
    #[default]
    Claude,
    Codex,
}

impl Agent {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }
}

pub(super) struct Session {
    pub title: &'static str,
    pub project: &'static str,
    pub agent: Agent,
    pub summary: &'static str,
    activity: Activity,
}

pub(super) static SESSIONS: &[Session] = &[
    Session {
        title: CHAT_TITLE,
        project: PROJECT,
        agent: Agent::Claude,
        summary: "",
        activity: Activity::Running,
    },
    Session {
        title: "Restore saved sessions on launch",
        project: PROJECT,
        agent: Agent::Codex,
        summary: "The saved session list is restored on launch.",
        activity: Activity::Unread,
    },
    Session {
        title: "Review keyboard navigation",
        project: PROJECT,
        agent: Agent::Claude,
        summary: "The keyboard path is ready for a second review.",
        activity: Activity::Waiting,
    },
    Session {
        title: "Index project notes",
        project: "Field Notes",
        agent: Agent::Codex,
        summary: "The notes index now includes titles and tags.",
        activity: Activity::Idle,
    },
    Session {
        title: "Track long-running exports",
        project: "Parcel",
        agent: Agent::Claude,
        summary: "The wait state now tracks larger exports.",
        activity: Activity::Unread,
    },
    Session {
        title: "Normalize CSV headers",
        project: "Parcel",
        agent: Agent::Codex,
        summary: "The export now keeps the configured column order.",
        activity: Activity::Idle,
    },
    Session {
        title: "Resume interrupted requests",
        project: "Parcel",
        agent: Agent::Claude,
        summary: "I am tracing an interrupted request through the retry handler.",
        activity: Activity::Running,
    },
    Session {
        title: "Profile large transcripts",
        project: PROJECT,
        agent: Agent::Codex,
        summary: "The transcript profile covers streaming and scrolling.",
        activity: Activity::Idle,
    },
];

impl Session {
    pub(super) fn new_chat(agent: Agent, project: &'static str) -> Self {
        Self {
            title: match agent {
                Agent::Claude => "New Claude chat",
                Agent::Codex => "New Codex chat",
            },
            project,
            agent,
            summary: "",
            activity: Activity::Idle,
        }
    }
}

pub(super) fn titlebar(t: Tokens, fixture: &Fixture, narrow: bool, insets: ChromeInsets) -> El {
    let drawer = narrow || fixture.screen == Screen::Changes;
    let sidebar_open = if drawer {
        fixture.layer == Layer::Projects
    } else {
        !fixture.side_hidden
    };
    let sidebar_label = if sidebar_open {
        "Hide sidebar"
    } else {
        "Show sidebar"
    };
    let sidebar = icon_button(
        t,
        PROJECTS,
        sidebar_label,
        if sidebar_open {
            &SIDEBAR_OPEN
        } else {
            &SIDEBAR
        },
    )
    .size(36.0, 32.0)
    .fill(t.surface)
    .expanded(sidebar_open)
    .help(sidebar_label)
    .on_press_tx(move |state: &mut State, tx| {
        if let Some(fixture) = &mut state.design {
            if drawer {
                fixture.layer = Layer::Projects;
                tx.focus_when_shown("design-projects-close", true);
            } else {
                fixture.side_hidden = !fixture.side_hidden;
            }
        }
    });
    let views = icon_button(t, VIEWS, "Session views", &LAYERS)
        .has_popup(HasPopup::Dialog)
        .controls(VIEWS_MENU)
        .expanded(fixture.layer == Layer::Views)
        .on_press_tx(open_views);

    let mut bar = row()
        .key("design-titlebar")
        .role("toolbar")
        .label("Agent Lens title bar")
        .w_full()
        .h(t.titlebar_height)
        .center_y()
        .pl(t.padding + insets.leading)
        .pr(insets.trailing)
        .gap(t.compact)
        .window_drag()
        .child(sidebar)
        .child(views)
        .child(
            icon_button(t, SEARCH, "Search sessions", &FIND)
                .has_popup(HasPopup::Dialog)
                .expanded(fixture.layer == Layer::Search)
                .on_press_tx(open_search),
        );
    if !narrow {
        bar = bar.child(icon(&LENS, 18.0).color(t.muted).a11y_hidden());
    }
    let mut tabs = row()
        .key("design-session-tabs")
        .role("tablist")
        .label("Open sessions")
        .min_w(0.0)
        .shrink()
        .gap(t.compact)
        .center_y();
    if narrow {
        tabs = tabs
            .grow(1.0)
            .child(session_item(t, fixture, fixture.active_session, true));
    } else {
        for index in 0..5 {
            tabs = tabs.child(session_item(t, fixture, index, true));
        }
        if (5..SESSIONS.len()).contains(&fixture.active_session) {
            tabs = tabs.child(session_item(t, fixture, fixture.active_session, true));
        }
        tabs = tabs.children(
            fixture
                .sessions()
                .skip(SESSIONS.len())
                .map(|(index, _)| session_item(t, fixture, index, true)),
        );
    }
    bar = bar.child(tabs);
    if !narrow {
        bar = bar
            .child(icon_button(t, "design-new-tab", "New session", &PLUS).on_press_tx(new_session))
            .child(el().grow(1.0));
    }
    if fixture.screen == Screen::Changes && narrow {
        bar = bar.child(
            icon_button(t, "design-review-switch", "Switch chat and files", &SPLIT)
                .on_press_tx(|state: &mut State, tx| super::toggle_review(state, tx, true)),
        );
    }
    bar
}

pub(super) fn header(t: Tokens, fixture: &Fixture, narrow: bool, review: bool) -> El {
    let session = fixture.session();
    let count = token_count(fixture);
    row()
        .key("design-chat-header")
        .role("banner")
        .w_full()
        .h(48.0)
        .px(if narrow { t.padding } else { t.padding + 4.0 })
        .gap(t.gap)
        .center_y()
        .child(agent_badge(t, session.agent))
        .child(caption(t, session.project).nowrap())
        .child(caption(t, "/").a11y_hidden())
        .child(
            text(session.title)
                .font(t.ui_font(t.body, 600.0))
                .color(t.text)
                .min_w(0.0)
                .grow(1.0)
                .truncate(),
        )
        .children((!narrow).then(|| {
            icon_button(t, "design-header-more", "Session views", &MORE).on_press_tx(open_views)
        }))
        .child(
            row()
                .role("status")
                .label(format!("{count} context tokens"))
                .center_y()
                .gap(t.compact)
                .child(icon(&RING, 15.0).color(t.muted).a11y_hidden())
                .child(caption(t, format!("{count} tokens")).nowrap()),
        )
        .child(
            icon_button(
                t,
                "design-split",
                if review && !narrow {
                    "Close Files Changed"
                } else {
                    "Open Files Changed"
                },
                &SPLIT,
            )
            .expanded(review)
            .on_press_tx(move |state: &mut State, tx| super::toggle_review(state, tx, narrow)),
        )
}

pub(super) fn status(t: Tokens, fixture: &Fixture, narrow: bool) -> El {
    let session = fixture.session();
    row()
        .key("design-chat-status")
        .role("status")
        .label("Session status")
        .w_full()
        .h(26.0)
        .gap(t.gap)
        .px(t.padding)
        .center_y()
        .child(icon(&FOLDER, 13.0).color(t.muted).a11y_hidden())
        .child(
            caption(t, format!("~/code/{}", session.project))
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children((!narrow).then(|| caption(t, session.agent.name()).nowrap()))
        .child(el().size(5.0, 5.0).radius(2.5).fill(t.muted).a11y_hidden())
        .child(caption(t, "Local").nowrap())
}

pub(super) fn sidebar(t: Tokens, fixture: &Fixture) -> El {
    col()
        .key("design-sidebar")
        .role("navigation")
        .label("Sessions")
        .w(t.sidebar_width)
        .h_full()
        .min_h(0.0)
        .gap(t.padding)
        .pt(t.compact)
        .child(sidebar_links(t))
        .child(session_list(t, fixture))
}

pub(super) fn drawer(t: Tokens, fixture: &Fixture) -> El {
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(t.padding)
        .gap(t.padding)
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .child(label(t, "Sessions"))
                .child(
                    icon_button(t, "design-projects-close", "Close sidebar", &CLOSE)
                        .on_press_tx(super::close_projects),
                ),
        )
        .child(sidebar_links(t))
        .child(session_list(t, fixture))
}

pub(super) fn search(t: Tokens, fixture: &Fixture) -> El {
    let query = fixture.search.text.trim().to_ascii_lowercase();
    col()
        .w_full()
        .gap(t.gap)
        .child(
            text_input(&fixture.search, t.ui_font(t.body, 400.0))
                .key("design-search-input")
                .label("Search sessions")
                .placeholder("Search by title, project or agent", t.muted)
                .color(t.text)
                .caret(t.focus, t.selected)
                .padding(t.gap)
                .fill(t.surface)
                .radius(t.radius)
                .on_edit(|state: &mut State| {
                    &mut state.design.as_mut().expect("session search").search
                }),
        )
        .children(
            fixture
                .sessions()
                .filter(|(_, session)| {
                    [session.title, session.project, session.agent.name()]
                        .iter()
                        .any(|value| value.to_ascii_lowercase().contains(&query))
                })
                .map(|(index, _)| session_item(t, fixture, index, false)),
        )
}

pub(super) fn session_item(t: Tokens, fixture: &Fixture, index: usize, tab: bool) -> El {
    let session = fixture.session_at(index);
    let status = match session.activity {
        Activity::Running => "Running",
        Activity::Waiting => "Needs attention",
        Activity::Unread => "Finished, unread",
        Activity::Idle => "Idle",
    };
    let selected = index == fixture.active_session;
    let key = if tab && selected {
        "design-chat-tab".to_owned()
    } else {
        format!(
            "design-{}-{index}",
            if tab { "session-tab" } else { "session-row" }
        )
    };
    let item = row()
        .key(key)
        .role(if tab { "tab" } else { "button" })
        .label(session.title)
        .description(format!(
            "{} / {} / {status}",
            session.project,
            session.agent.name()
        ))
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .center_y()
        .gap(t.gap)
        .px(t.gap)
        .py(t.compact)
        .min_w(0.0)
        .radius(t.radius)
        .hover_fill(t.selected)
        .fill(if selected {
            t.surface
        } else {
            rune::Color::TRANSPARENT
        })
        .child(agent_badge(t, session.agent))
        .child(
            text(session.title)
                .font(t.ui_font(t.body, if selected { 600.0 } else { 450.0 }))
                .color(if selected { t.text } else { t.muted })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(activity_icon(t, session.activity))
        .children((selected && !tab).then(|| {
            el().key("selected-session-marker")
                .pin(Some(0.0), Some(8.0), None, Some(8.0))
                .w(2.0)
                .radius(1.0)
                .fill(t.focus)
                .a11y_hidden()
        }))
        .on_press_tx(move |state: &mut State, tx| select_session(state, tx, index));
    let item = if selected {
        item.current(Current::Page)
    } else {
        item
    };
    if tab {
        item.w(164.0).min_h(t.control_height).shrink()
    } else {
        item.w_full().h(38.0).px(t.padding).radius(9.0)
    }
}

pub(super) fn agent_badge(t: Tokens, agent: Agent) -> El {
    let claude = agent == Agent::Claude;
    el().size(19.0, 19.0)
        .center()
        .radius(5.0)
        .fill(if claude {
            t.claude_badge
        } else {
            t.codex_badge
        })
        .child(
            text(if claude { "C" } else { "X" })
                .font(t.ui_font(11.0, 700.0))
                .color(rune::Color::WHITE)
                .a11y_hidden(),
        )
}

fn activity_icon(t: Tokens, status: Activity) -> El {
    let indicator = match status {
        Activity::Running => Some(icon(&RING, 15.0).color(t.working)),
        Activity::Waiting => Some(icon(&ATTENTION, 14.0).color(t.warning)),
        Activity::Unread => Some(el().size(6.0, 6.0).radius(3.0).fill(t.text)),
        Activity::Idle => None,
    };
    el().key("session-activity")
        .size(18.0, 18.0)
        .center()
        .a11y_hidden()
        .children(indicator)
}

fn sidebar_links(t: Tokens) -> El {
    col()
        .w_full()
        .gap(t.compact)
        .child(
            nav(t, "design-home", "Home", &HOME).on_press_tx(|state: &mut State, tx| {
                super::show_screen(state, tx, Screen::Projects)
            }),
        )
        .child(nav(t, "design-sidebar-search", "Search sessions", &FIND).on_press_tx(open_search))
        .child(nav(t, "design-new-session", "New session", &NEW).on_press_tx(new_session))
}

fn nav(t: Tokens, key: &str, title: &str, glyph: &'static Icon) -> El {
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .w_full()
        .h(t.control_height)
        .px(t.gap)
        .gap(t.gap)
        .center_y()
        .radius(t.radius)
        .hover_fill(t.selected)
        .child(icon(glyph, 15.0).color(t.muted).a11y_hidden())
        .child(text(title).font(t.ui_font(13.0, 450.0)).color(t.muted))
}

fn session_list(t: Tokens, fixture: &Fixture) -> El {
    col()
        .key("design-sidebar-sessions")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .gap(3.0)
        .child(
            text("SESSIONS")
                .font(t.ui_font(11.0, 550.0).tracking(0.7))
                .color(t.muted)
                .px(t.padding)
                .pb(t.compact)
                .role("heading")
                .level(2),
        )
        .children(
            fixture
                .sessions()
                .map(|(index, _)| session_item(t, fixture, index, false)),
        )
}

fn new_session(state: &mut State, tx: &mut Tx) {
    if let Some(fixture) = &mut state.design {
        fixture.open_chat(fixture.agent());
    }
    show_session(state, tx);
    tx.focus_when_shown("design-composer", true);
}

fn select_session(state: &mut State, tx: &mut Tx, index: usize) {
    if let Some(fixture) = &mut state.design {
        fixture.switch_session(index);
    }
    show_session(state, tx);
}

fn show_session(state: &mut State, tx: &mut Tx) {
    super::show_screen(state, tx, Screen::Chat);
    tx.scroll_to_instant("design-transcript", 0.0, 0.0);
}

fn open_views(state: &mut State, tx: &mut Tx) {
    if let Some(fixture) = &mut state.design {
        fixture.layer = Layer::Views;
        tx.focus_when_shown(super::AGENT_VIEW, true);
    }
}

fn open_search(state: &mut State, tx: &mut Tx) {
    if let Some(fixture) = &mut state.design {
        fixture.layer = Layer::Search;
        tx.focus_when_shown("design-search-input", true);
    }
}

fn token_count(fixture: &Fixture) -> &'static str {
    match fixture.active_session {
        0 => "8.4k",
        index if index >= SESSIONS.len() => "0",
        _ => "360",
    }
}
