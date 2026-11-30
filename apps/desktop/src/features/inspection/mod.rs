mod agents;
mod details;
mod files;

use std::ops::Range;

use agent_lens_runtime::observation::session::LaneId;
use agent_lens_ui::components::{Notice, button, caption, card, notice, overlay as kit_overlay};
use agent_lens_ui::tokens::Tokens;
use rune::{Cx, El, ScrollSpec, col, row};

use super::projects::shared::{Action, Detail, Page};
use super::transcript::Workspace;

pub(crate) use agents::lane_status;
pub(crate) use files::FileFilter;

pub(crate) const DETAIL_CLOSE: &str = "r1c-detail-close";
pub(crate) const DETAIL_SCROLL: &str = "r1c-detail-scroll";
pub(crate) const VIEW_SCROLL: &str = "r1c-inspection-scroll";

pub(crate) fn view(state: &Workspace, _cx: &mut Cx<Workspace>, t: Tokens) -> El {
    let body = match state.page {
        Page::Files => files::view(state, t),
        Page::Agents => agents::view(state, t),
        Page::Usage => usage(state, t),
        Page::Background => agents::background(state, t),
        _ => unreachable!("inspection views are registered with the desktop shell"),
    };
    let viewport = col()
        .key(VIEW_SCROLL)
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
                .child(body),
        );
    state.track_scroll(viewport)
}

pub(crate) fn overlay(
    state: &Workspace,
    _cx: &mut Cx<Workspace>,
    t: Tokens,
    narrow: bool,
) -> Option<El> {
    let (title, body) = match state.detail.as_ref()? {
        Detail::Tool(id) => details::tool(state, t, id),
        Detail::Agent(id) => agents::detail(state, t, id),
        Detail::File(_) => details::file(state, t),
        Detail::Diff(_) => details::diff(state, t, narrow),
    };
    Some(
        kit_overlay(
            t,
            "r1c-detail",
            &title,
            col()
                .w_full()
                .min_h(0.0)
                .grow(1.0)
                .gap(t.gap)
                .child(action(t, DETAIL_CLOSE, "Close", Action::CloseDetail).self_start())
                .child(
                    col()
                        .key(DETAIL_SCROLL)
                        .w_full()
                        .min_h(0.0)
                        .grow(1.0)
                        .scroll(ScrollSpec::default())
                        .child(body),
                ),
        )
        .w_full()
        .max_w(t.reading_width),
    )
}

fn action(t: Tokens, key: &str, title: &str, action: Action) -> El {
    button(t, key, title)
        .on_press_tx(move |state: &mut Workspace, tx| state.act(action.clone(), tx))
}

fn disabled(t: Tokens, key: &str, title: &str, reason: &str) -> El {
    button(t, key, title).disabled(true).description(reason)
}

fn page_range(total: usize, page: usize, size: usize) -> Range<usize> {
    let start = page.min(total.saturating_sub(1) / size) * size;
    start..start.saturating_add(size).min(total)
}

fn pager(t: Tokens, range: Range<usize>, total: usize, detail: bool) -> El {
    let (prefix, back, forward) = if detail {
        ("r1c-detail", Action::OlderDetail, Action::NewerDetail)
    } else {
        ("r1c-view", Action::PageViewBack, Action::PageViewForward)
    };
    pager_controls(t, range, total, prefix, back, forward)
}

fn pager_controls(
    t: Tokens,
    range: Range<usize>,
    total: usize,
    prefix: &str,
    back: Action,
    forward: Action,
) -> El {
    row()
        .gap(t.compact)
        .flex_wrap()
        .center_y()
        .child(
            action(t, &format!("{prefix}-previous"), "Previous page", back)
                .disabled(range.start == 0),
        )
        .child(caption(
            t,
            format!("{}–{} of {total}", range.start + 1, range.end),
        ))
        .child(
            action(t, &format!("{prefix}-next"), "Next page", forward).disabled(range.end == total),
        )
}

fn usage(state: &Workspace, t: Tokens) -> El {
    let scope = state.selected.as_ref().map_or_else(
        || "All profiles".to_owned(),
        |LaneId { session, .. }| {
            format!(
                "{} / {}",
                super::projects::shared::provider(session.provider),
                state.display.profile(&session.scope)
            )
        },
    );
    card(
        t,
        "r1c-usage",
        "Usage",
        &scope,
        notice(
            t,
            Notice::Unavailable,
            "Usage totals unavailable",
            "The usage ledger and account limits are not connected yet.",
        ),
    )
}
