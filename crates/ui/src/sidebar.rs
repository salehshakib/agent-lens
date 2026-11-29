use rune::{Current, El, ScrollSpec, col, el, row};

use crate::style::{ACCENT, BORDER, MUTED, PANEL, SURFACE, TEXT, button, label};
use crate::{Session, State};

pub(super) fn sidebar(state: &State, narrow: bool) -> El {
    let heading = label("All projects", 15.0, TEXT).role("heading").level(2);
    let header = if narrow {
        row()
            .w_full()
            .justify_between()
            .center_y()
            .child(heading)
            .child(
                button("close-projects", "Close")
                    .label("Close projects")
                    .on_press_tx(State::close_projects),
            )
    } else {
        label("Agent Lens", 19.0, TEXT)
    };

    let projects = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(15.0)
        .scroll(ScrollSpec::default())
        .child(project(
            "Workbench",
            session_button(
                state,
                Session::Export,
                "session-export",
                "Export reliability",
            ),
        ))
        .child(project(
            "Field Notes",
            session_button(state, Session::Search, "session-search", "Search indexing"),
        ));

    let panel = col()
        .key("project-sidebar")
        .role("navigation")
        .label("All projects")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .padding(16.0)
        .gap(16.0)
        .fill(PANEL)
        .child(header)
        .child(
            button("new-chat", "New chat")
                .w_full()
                .on_press_tx(|state: &mut State, tx| {
                    state.navigate(Session::Fresh, tx);
                }),
        )
        .child(el().w_full().h(1.0).fill(BORDER));

    if narrow {
        panel.child(projects)
    } else {
        panel
            .child(label("All projects", 15.0, TEXT).role("heading").level(2))
            .child(projects)
    }
}

fn project(name: &'static str, session: El) -> El {
    col()
        .w_full()
        .gap(5.0)
        .child(label(name, 12.0, MUTED).role("heading").level(3))
        .child(session)
}

fn session_button(state: &State, session: Session, key: &'static str, title: &'static str) -> El {
    let selected = state.session == session;
    let button = row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, ACCENT)
        .w_full()
        .h(36.0)
        .px(10.0)
        .center_y()
        .radius(6.0)
        .hover_fill(SURFACE)
        .on_press_tx(move |state: &mut State, tx| state.navigate(session, tx))
        .child(label(title, 13.0, TEXT).truncate());
    if selected {
        button
            .fill(SURFACE)
            .border(1.0, ACCENT.alpha(0.45))
            .current(Current::Page)
    } else {
        button
    }
}
