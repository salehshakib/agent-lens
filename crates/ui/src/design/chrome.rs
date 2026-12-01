use rune::{ChromeInsets, El, HasPopup, ScrollSpec, Tx, col, row, text_input};

use crate::State;
use crate::chrome::{
    SessionItemProps, session_header, session_item as shared_session_item, sidebar_nav,
    sidebar_section_heading, sidebar_toggle, status_bar, titlebar_frame,
};
use crate::components::{AgentBrand, SessionActivity, icon_button, label};
use crate::icons::{CLOSE, FIND, HOME, LAYERS, MORE, NEW, PLUS, SPLIT};
use crate::tokens::Tokens;

use super::{CHAT_TITLE, Fixture, Layer, PROJECT, PROJECTS, SEARCH, Screen, VIEWS, VIEWS_MENU};

pub(super) type Agent = AgentBrand;
pub(super) use crate::components::agent_badge;

pub(super) struct Session {
    pub title: &'static str,
    pub project: &'static str,
    pub agent: Agent,
    pub summary: &'static str,
    activity: SessionActivity,
}

pub(super) static SESSIONS: &[Session] = &[
    Session {
        title: CHAT_TITLE,
        project: PROJECT,
        agent: Agent::Claude,
        summary: "",
        activity: SessionActivity::Running,
    },
    Session {
        title: "Restore saved sessions on launch",
        project: PROJECT,
        agent: Agent::Codex,
        summary: "The saved session list is restored on launch.",
        activity: SessionActivity::Unread,
    },
    Session {
        title: "Review keyboard navigation",
        project: PROJECT,
        agent: Agent::Claude,
        summary: "The keyboard path is ready for a second review.",
        activity: SessionActivity::Waiting,
    },
    Session {
        title: "Index project notes",
        project: "Field Notes",
        agent: Agent::Codex,
        summary: "The notes index now includes titles and tags.",
        activity: SessionActivity::Idle,
    },
    Session {
        title: "Track long-running exports",
        project: "Parcel",
        agent: Agent::Claude,
        summary: "The wait state now tracks larger exports.",
        activity: SessionActivity::Unread,
    },
    Session {
        title: "Normalize CSV headers",
        project: "Parcel",
        agent: Agent::Codex,
        summary: "The export now keeps the configured column order.",
        activity: SessionActivity::Idle,
    },
    Session {
        title: "Resume interrupted requests",
        project: "Parcel",
        agent: Agent::Claude,
        summary: "I am tracing an interrupted request through the retry handler.",
        activity: SessionActivity::Running,
    },
    Session {
        title: "Profile large transcripts",
        project: PROJECT,
        agent: Agent::Codex,
        summary: "The transcript profile covers streaming and scrolling.",
        activity: SessionActivity::Idle,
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
            activity: SessionActivity::Idle,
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
    let sidebar =
        sidebar_toggle(t, PROJECTS, sidebar_open).on_press_tx(move |state: &mut State, tx| {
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
    let search = icon_button(t, SEARCH, "Search sessions", &FIND)
        .has_popup(HasPopup::Dialog)
        .expanded(fixture.layer == Layer::Search)
        .on_press_tx(open_search);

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
    let new_tab = (!narrow)
        .then(|| icon_button(t, "design-new-tab", "New session", &PLUS).on_press_tx(new_session));
    let trailing = (fixture.screen == Screen::Changes && narrow)
        .then(|| {
            icon_button(t, "design-review-switch", "Switch chat and files", &SPLIT)
                .on_press_tx(|state: &mut State, tx| super::toggle_review(state, tx, true))
        })
        .into_iter()
        .collect();

    titlebar_frame(
        t,
        "design-titlebar",
        narrow,
        insets,
        sidebar,
        views,
        search,
        tabs,
        new_tab,
        trailing,
    )
}

pub(super) fn header(t: Tokens, fixture: &Fixture, narrow: bool, review: bool) -> El {
    let session = fixture.session();
    let count = token_count(fixture);
    let extra = (!narrow)
        .then(|| {
            icon_button(t, "design-header-more", "Session views", &MORE).on_press_tx(open_views)
        })
        .into_iter()
        .collect();
    let split = icon_button(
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
    .on_press_tx(move |state: &mut State, tx| super::toggle_review(state, tx, narrow));
    session_header(
        t,
        narrow,
        "design-chat-header",
        Some(session.agent),
        session.project,
        session.title,
        None,
        count,
        extra,
        Some(split),
    )
}

pub(super) fn status(t: Tokens, fixture: &Fixture, narrow: bool) -> El {
    let session = fixture.session();
    status_bar(
        t,
        narrow,
        "design-chat-status",
        &format!("~/code/{}", session.project),
        session.agent.name(),
        "Local",
        Vec::new(),
    )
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
    let selected = index == fixture.active_session;
    let key = if tab && selected {
        "design-chat-tab".to_owned()
    } else {
        format!(
            "design-{}-{index}",
            if tab { "session-tab" } else { "session-row" }
        )
    };
    let description = format!(
        "{} / {} / {}",
        session.project,
        session.agent.name(),
        session.activity.label()
    );
    shared_session_item(
        t,
        SessionItemProps {
            key: &key,
            title: session.title,
            description: &description,
            brand: session.agent,
            activity: session.activity,
            selected,
            tab,
        },
    )
    .on_press_tx(move |state: &mut State, tx| select_session(state, tx, index))
}

fn sidebar_links(t: Tokens) -> El {
    col()
        .w_full()
        .gap(t.compact)
        .child(
            sidebar_nav(t, "design-home", "Home", &HOME).on_press_tx(|state: &mut State, tx| {
                super::show_screen(state, tx, Screen::Projects)
            }),
        )
        .child(
            sidebar_nav(t, "design-sidebar-search", "Search sessions", &FIND)
                .on_press_tx(open_search),
        )
        .child(sidebar_nav(t, "design-new-session", "New session", &NEW).on_press_tx(new_session))
}

fn session_list(t: Tokens, fixture: &Fixture) -> El {
    col()
        .key("design-sidebar-sessions")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .gap(3.0)
        .child(sidebar_section_heading(t, "SESSIONS"))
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
