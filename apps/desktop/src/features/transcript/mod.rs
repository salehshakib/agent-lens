mod rows;
pub(crate) mod shell;

use std::collections::{BTreeMap, BTreeSet};

use agent_lens_runtime::observation::Kind;
use agent_lens_runtime::observation::session::{LaneId, Row, RowId};
use agent_lens_ui::components::{Notice, button, caption, notice};
use agent_lens_ui::tokens::Tokens;
use rune::{Cx, El, GrowthSpec, LiveRegion, ScrollSpec, col, row};

use super::inspection::accounts;
use super::projects::shared::{Action, DETAIL_PAGE, Page, stable_key};
use super::transcript::rows::{
    build_rows_with_filter, view_chat_tools_group, view_loop_group, view_turn_checks_marker,
};

pub(crate) use rows::{build_rows, tool_outcome, tool_target};
pub(crate) use shell::Workspace;

pub(crate) fn build_rows_filtered(
    projection: &super::projects::shared::Projection,
    selected: &agent_lens_runtime::observation::session::LaneId,
    page: Page,
    signals_only: bool,
) -> Vec<RowId> {
    build_rows_with_filter(projection, selected, page, signals_only)
}

pub(crate) fn scroll_key(page: Page) -> &'static str {
    match page {
        Page::Timeline => "r1c-timeline-scroll",
        _ => "r1c-chat-scroll",
    }
}

pub(crate) fn row_key(id: &RowId) -> String {
    stable_key("r1c-row", id)
}

pub(crate) fn tool_group_anchor_for_row(state: &Workspace, target: &RowId) -> Option<RowId> {
    let end = state.row_end.min(state.rows.len());
    let start = end.saturating_sub(DETAIL_PAGE);
    let visible = &state.rows[start..end];
    let links = rows::agent_links(&state.projection, visible);
    let mut i = 0;
    while i < visible.len() {
        let id = &visible[i];
        let Some(record) = state.projection.snapshot.rows.get(id) else {
            i += 1;
            continue;
        };
        if chat_tool_in_group(state, &links, record) {
            let mut j = i + 1;
            while j < visible.len() {
                let next_id = &visible[j];
                if state
                    .projection
                    .snapshot
                    .rows
                    .get(next_id)
                    .is_some_and(|next| chat_tool_in_group(state, &links, next))
                {
                    j += 1;
                } else {
                    break;
                }
            }
            if j - i >= 2 && visible[i..j].iter().any(|item| item == target) {
                return Some(id.clone());
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

pub(crate) fn view(state: &Workspace, _cx: &mut Cx<Workspace>, t: Tokens) -> El {
    let Some(lane) = &state.selected else {
        return empty(
            t,
            Notice::Empty,
            "New conversation",
            "Select an observed session from the sidebar, or wait for R2 to start new chats.",
        );
    };
    let end = state.row_end.min(state.rows.len());
    let lane_header = (state.page == Page::Timeline).then(|| {
        let mut hdr = row()
            .key("r1e-timeline-lane-header")
            .role("group")
            .label("Timeline lane header")
            .w_full()
            .px(t.padding)
            .py(t.gap)
            .gap(t.gap)
            .center_y()
            .flex_wrap()
            .child(caption(t, state.display.lane(lane)))
            .child(
                button(
                    t,
                    "r1e-timeline-signals",
                    if state.timeline_signals_only {
                        "Signals: On"
                    } else {
                        "Signals"
                    },
                )
                .description("Show only rows with run signals")
                .on_press_tx(|state: &mut Workspace, tx| {
                    state.act(Action::ToggleTimelineSignals, tx);
                }),
            );
        if let Some(parent_btn) =
            accounts::open_parent_button(state, t, lane, "r1e-timeline-open-parent")
        {
            hdr = hdr.child(parent_btn);
        }
        hdr
    });
    if end == 0 {
        let fallback = if state.page == Page::Timeline && state.timeline_signals_only {
            empty(
                t,
                Notice::Empty,
                "No signal rows in this timeline",
                "Turn off the Signals filter to view all timeline events.",
            )
        } else if state.lane_loading() {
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
        return if let Some(hdr) = lane_header {
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(hdr)
                .child(fallback)
        } else {
            fallback
        };
    }

    let start = end.saturating_sub(DETAIL_PAGE);
    let visible_slice = &state.rows[start..end];
    let rendered_rows = render_history(state, t, visible_slice);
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
    content = content.children(rendered_rows);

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
    if let Some(hdr) = lane_header {
        view = view.child(hdr);
    }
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

fn chat_tool_in_group(state: &Workspace, links: &rows::AgentLinks<'_>, record: &Row) -> bool {
    matches!(record.record.kind, Kind::ToolCall { .. })
        && !state
            .projection
            .signals
            .row_to_loop
            .contains_key(&record.id)
        && !links.at_spawn(&record.id)
}

pub(super) fn child_history(
    state: &Workspace,
    t: Tokens,
    lane: &LaneId,
    end: Option<usize>,
    key: &str,
) -> El {
    let rows = build_rows(&state.projection, lane, Page::Chat);
    let end = end.unwrap_or(rows.len()).min(rows.len());
    let start = end.saturating_sub(DETAIL_PAGE);
    let mut content = col().w_full().gap(t.gap).px(t.gap);
    if let Some(reason) = state.projection.unavailable.get(&lane.session) {
        content = content.child(notice(
            t,
            Notice::Unavailable,
            "Transcript unavailable",
            reason,
        ));
    } else if end == 0 {
        content = content.child(if state.lane_loading() {
            notice(
                t,
                Notice::Loading,
                "Loading transcript",
                "Reading the approved source.",
            )
        } else {
            notice(
                t,
                Notice::Empty,
                "No transcript events",
                "No events are available for this child session.",
            )
        });
    }
    if start > 0 {
        content = content.child(
            button(t, "r1f-child-older", "Load older events").on_press_tx(
                move |state: &mut Workspace, tx| state.act(Action::OlderChildRows(start), tx),
            ),
        );
    }
    if end < rows.len() {
        let latest = rows.len();
        content = content.child(button(t, "r1f-child-latest", "Jump to latest").on_press_tx(
            move |state: &mut Workspace, tx| state.act(Action::OlderChildRows(latest), tx),
        ));
    }
    col()
        .key(key)
        .role("region")
        .label("Child transcript")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_anchor()
        .child(content.children(render_history(state, t, &rows[start..end])))
}

fn render_history(state: &Workspace, t: Tokens, visible_slice: &[RowId]) -> Vec<El> {
    let links = rows::agent_links(&state.projection, visible_slice);
    let mut groups: BTreeMap<&RowId, Vec<&RowId>> = BTreeMap::new();
    for id in visible_slice {
        if let Some(signal) = state.projection.signals.row_to_loop.get(id)
            && !(state.page == Page::Chat && links.at_spawn(id))
        {
            groups.entry(&signal.anchor).or_default().push(id);
        }
    }
    let mut rendered_groups = BTreeSet::new();
    let mut rendered_rows = Vec::new();
    let mut i = 0;
    while i < visible_slice.len() {
        let id = &visible_slice[i];
        let Some(record) = state.projection.snapshot.rows.get(id) else {
            i += 1;
            continue;
        };
        if let Some(loop_sig) = state.projection.signals.row_to_loop.get(id)
            && groups.contains_key(&loop_sig.anchor)
            && !(state.page == Page::Chat && links.at_spawn(id))
        {
            if rendered_groups.insert(&loop_sig.anchor) {
                rendered_rows.push(
                    view_loop_group(state, t, loop_sig, &groups[&loop_sig.anchor], &links)
                        .pb(t.padding),
                );
            }
            if let Some(turn_id) = &record.turn
                && let Some(checks_sig) = state.projection.signals.checks_by_turn.get(turn_id)
                && rows::turn_marker_row(&state.projection.snapshot, turn_id, state.page)
                    == Some(id)
            {
                rendered_rows.push(view_turn_checks_marker(state, t, checks_sig).pb(t.padding));
            }
            i += 1;
        } else if state.page == Page::Chat && chat_tool_in_group(state, &links, record) {
            let mut batch = vec![record];
            let mut j = i + 1;
            while j < visible_slice.len() {
                let next_id = &visible_slice[j];
                if let Some(next_rec) = state.projection.snapshot.rows.get(next_id)
                    && chat_tool_in_group(state, &links, next_rec)
                {
                    batch.push(next_rec);
                    j += 1;
                } else {
                    break;
                }
            }
            if batch.len() >= 2 {
                rendered_rows.push(view_chat_tools_group(state, t, &batch, &links).pb(t.padding));
            } else {
                rendered_rows.push(rows::view_row(state, t, record, &links).pb(t.padding));
            }
            for item in batch {
                if let Some(turn_id) = &item.turn
                    && let Some(checks_sig) = state.projection.signals.checks_by_turn.get(turn_id)
                    && rows::turn_marker_row(&state.projection.snapshot, turn_id, state.page)
                        == Some(&item.id)
                {
                    rendered_rows.push(view_turn_checks_marker(state, t, checks_sig).pb(t.padding));
                }
            }
            i = j;
        } else {
            rendered_rows.push(rows::view_row(state, t, record, &links).pb(t.padding));
            if let Some(turn_id) = &record.turn
                && let Some(checks_sig) = state.projection.signals.checks_by_turn.get(turn_id)
                && rows::turn_marker_row(&state.projection.snapshot, turn_id, state.page)
                    == Some(id)
            {
                rendered_rows.push(view_turn_checks_marker(state, t, checks_sig).pb(t.padding));
            }
            i += 1;
        }
    }
    rendered_rows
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
