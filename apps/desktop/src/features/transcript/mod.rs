mod rows;
pub(crate) mod shell;

use agent_lens_runtime::observation::session::RowId;
use agent_lens_ui::components::{Notice, button, caption, notice};
use agent_lens_ui::tokens::Tokens;
use rune::{Cx, El, GrowthSpec, LiveRegion, ScrollSpec, col, row};

use super::projects::shared::{Action, DETAIL_PAGE, Page, stable_key};

pub(crate) use rows::{build_rows, tool_outcome, tool_target};
pub(crate) use shell::Workspace;

pub(crate) fn scroll_key(page: Page) -> &'static str {
    match page {
        Page::Timeline => "r1c-timeline-scroll",
        _ => "r1c-chat-scroll",
    }
}

pub(crate) fn row_key(id: &RowId) -> String {
    stable_key("r1c-row", id)
}

pub(crate) fn view(state: &Workspace, _cx: &mut Cx<Workspace>, t: Tokens) -> El {
    let Some(lane) = &state.selected else {
        return empty(
            t,
            Notice::Empty,
            "Choose a session",
            "Open an observed session from All projects.",
        );
    };
    let end = state.row_end.min(state.rows.len());
    if end == 0 {
        return if state.lane_loading() {
            empty(
                t,
                Notice::Loading,
                "Loading transcript",
                "Reading the approved source.",
            )
        } else if let Some(reason) = state.projection.unavailable.get(&lane.session) {
            empty(t, Notice::Unavailable, "Transcript unavailable", reason)
        } else if !state.projection.snapshot.lanes.contains_key(lane) {
            empty(
                t,
                Notice::Unavailable,
                "Transcript unavailable",
                "The selected lane is missing from the current source.",
            )
        } else {
            empty(
                t,
                Notice::Empty,
                "No transcript events",
                "The selected lane has no displayable events.",
            )
        };
    }

    let start = end.saturating_sub(DETAIL_PAGE);
    let links = rows::agent_links(&state.projection, &state.rows[start..end]);
    let mut content = col()
        .key("r1c-transcript-page")
        .w_full()
        .max_w(t.reading_width)
        .px(t.padding)
        .py(t.section);
    if end - start > 25 {
        content = content
            .growth(GrowthSpec::default())
            .virtualize(t.section * 4.0)
            .virtual_overscan(1.0, 0.5);
    }
    content = content.children(
        state.rows[start..end]
            .iter()
            .filter_map(|id| state.projection.snapshot.rows.get(id))
            .map(|record| rows::view_row(state, t, record, &links).pb(t.padding)),
    );

    let history = col()
        .key(scroll_key(state.page))
        .label(if state.page == Page::Timeline {
            "Timeline events"
        } else {
            "Chat transcript"
        })
        .role("region")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .focusable(true)
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .scroll(if state.following && end == state.rows.len() {
            ScrollSpec::stick_bottom()
        } else {
            ScrollSpec::default()
        })
        .scroll_anchor()
        .scroll_margin(t.padding)
        .on_far_from_bottom_if(0.0, None, |state: &mut Workspace, far| {
            if state.row_end < state.rows.len() || state.following != far {
                return false;
            }
            state.following = !far;
            if state.following {
                state.unseen = 0;
            }
            true
        })
        .child(content);

    let mut view = col().w_full().grow(1.0).min_h(0.0);
    if let Some(reason) = state.projection.unavailable.get(&lane.session) {
        view = view.child(col().w_full().padding(t.gap).child(notice(
            t,
            Notice::Unavailable,
            "Partial transcript",
            reason,
        )));
    }
    view = view.child(state.track_scroll(history));
    if start > 0 || !state.following || end < state.rows.len() {
        let mut nav = row()
            .w_full()
            .px(t.padding)
            .pb(t.gap)
            .gap(t.gap)
            .center_y()
            .flex_wrap();
        if start > 0 {
            nav = nav.child(
                button(t, "r1c-older-transcript", "Load older events")
                    .on_press_tx(|state: &mut Workspace, tx| state.act(Action::OlderRows, tx)),
            );
        }
        if state.unseen > 0 {
            let suffix = if state.unseen == 1 { "event" } else { "events" };
            nav = nav.child(
                caption(t, format!("{} new {suffix}", state.unseen))
                    .role("status")
                    .live_region(LiveRegion::Polite),
            );
        }
        if !state.following || end < state.rows.len() {
            nav = nav.child(
                button(t, "r1c-jump-latest", "Jump to latest")
                    .on_press_tx(|state: &mut Workspace, tx| state.act(Action::JumpLatest, tx)),
            );
        }
        view = view.child(nav);
    }

    view
}

fn empty(t: Tokens, status: Notice, title: &str, detail: &str) -> El {
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(t.padding)
        .items_center()
        .child(
            col()
                .w_full()
                .max_w(t.reading_width)
                .child(notice(t, status, title, detail)),
        )
}
