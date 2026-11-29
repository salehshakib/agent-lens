use rune::tok::{Family, TextStyle};
use rune::{El, GrowthSpec, ScrollSpec, col, row, text};

use crate::style::{ACCENT, BORDER, MUTED, PANEL, SURFACE, TEXT, label};
use crate::{Session, State, Turn};

const EXPORT_HISTORY_COUNT: usize = 160;
const EXPORT_OUTPUT: &str = "fn retry_delay(attempt: u32) -> Duration {
    let base = Duration::from_millis(250);
    let backoff = base.saturating_mul(2_u32.saturating_pow(attempt));
    backoff.min(Duration::from_secs(8))
}

checked: immediate success, timeout, bounded retry, cancelled export";

pub(super) fn transcript(state: &State) -> El {
    let viewport = col()
        .key("transcript")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .role("region")
        .label("Chat transcript");

    if state.session == Session::Fresh && state.turns.is_empty() {
        return viewport.center().child(
            col()
                .gap(8.0)
                .items_center()
                .px(20.0)
                .child(
                    label("Start a conversation", 25.0, TEXT)
                        .role("heading")
                        .level(2),
                )
                .child(label("Type / to browse chat commands.", 14.0, MUTED)),
        );
    }

    let history = match state.session {
        Session::Fresh => None,
        Session::Export => Some(export_history()),
        Session::Search => Some(search_history()),
    };
    viewport
        .scroll(ScrollSpec::stick_bottom())
        .scroll_anchor()
        .scroll_margin(12.0)
        .focusable(true)
        .focus_ring(1.0, -2.0, ACCENT)
        .child(
            col()
                .w_full()
                .max_w(736.0)
                .px(20.0)
                .py(16.0)
                .children(history)
                .children(state.turns.iter().enumerate().map(|(index, turn)| {
                    let entry = match turn {
                        Turn::Message(draft) => message("You", draft),
                        Turn::Files => col()
                            .w_full()
                            .child(
                                message("You", crate::composer::FILES_COMMAND).key("slash-command"),
                            )
                            .child(crate::composer::slash_card()),
                    };
                    entry.key(format!("turn-{index}"))
                })),
        )
}

fn export_history() -> El {
    col()
        .key("transcript-rows")
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            EXPORT_HISTORY_COUNT + 3,
            68.0,
            |_: &State, index| match index {
                EXPORT_HISTORY_COUNT => "export-request".into(),
                i if i == EXPORT_HISTORY_COUNT + 1 => "export-tool".into(),
                i if i == EXPORT_HISTORY_COUNT + 2 => "export-summary".into(),
                _ => format!("export-history-{index}").into(),
            },
            |_: &State, index| match index {
                EXPORT_HISTORY_COUNT => {
                    message("You", "Check how the export handles a timeout.")
                }
                i if i == EXPORT_HISTORY_COUNT + 1 => tool_output(),
                i if i == EXPORT_HISTORY_COUNT + 2 => message(
                    "Agent",
                    "The retry delay is capped at eight seconds. A cancelled export exits before the next retry.",
                ),
                i if i % 2 == 0 => message(
                    "You",
                    format!("Check retry behavior for export sample {}.", i / 2 + 1),
                ),
                _ => message("Agent", "The sample completes within the configured retry limit."),
            },
        )
        .virtual_rows_version(0)
        .virtual_overscan(0.75, 0.3)
}

fn search_history() -> El {
    col()
        .key("search-history")
        .w_full()
        .child(message("You", "What happens when the search index rebuilds?"))
        .child(message(
            "Agent",
            "Search reads the previous index until the replacement is ready. The swap keeps results available while indexing continues.",
        ))
}

fn message(speaker: &'static str, body: impl Into<String>) -> El {
    col()
        .w_full()
        .gap(4.0)
        .py(10.0)
        .role("article")
        .child(label(speaker, 12.0, ACCENT))
        .child(
            text(body.into())
                .w_full()
                .min_w(0.0)
                .font(TextStyle::new(14.0, 400.0).lh(22.0))
                .color(TEXT)
                .wrap_anywhere()
                .selectable(true)
                .selection_color(ACCENT.alpha(0.32)),
        )
}

fn tool_output() -> El {
    col().w_full().py(10.0).role("article").child(
        col()
            .w_full()
            .radius(9.0)
            .fill(PANEL)
            .outline(1.0, 0.0, BORDER)
            .child(
                row()
                    .w_full()
                    .center_y()
                    .justify_between()
                    .gap(8.0)
                    .px(12.0)
                    .py(9.0)
                    .child(label("Read export/retry.rs", 12.0, TEXT))
                    .child(label("Complete", 12.0, MUTED)),
            )
            .child(
                col().w_full().padding(12.0).fill(SURFACE).child(
                    text(EXPORT_OUTPUT)
                        .key("tool-output")
                        .w_full()
                        .min_w(0.0)
                        .font(
                            TextStyle::new(12.0, 400.0)
                                .family(Family::SystemMono)
                                .lh(19.0),
                        )
                        .color(TEXT)
                        .wrap_anywhere()
                        .selectable(true)
                        .caret_browsing(true)
                        .focus_ring(1.0, 3.0, ACCENT)
                        .selection_color(ACCENT.alpha(0.32)),
                ),
            ),
    )
}
