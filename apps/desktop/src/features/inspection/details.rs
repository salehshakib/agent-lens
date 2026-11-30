use std::ops::Range;

use agent_lens_runtime::observation::session::{
    DiffCompleteness, DiffLineKind, EvidenceState, RowId,
};
use agent_lens_runtime::observation::{Kind, Role, ToolDetails};
use agent_lens_ui::components::{
    Notice, assistant_row, caption, code_block, diff_block, heading, notice, user_row,
};
use agent_lens_ui::tokens::Tokens;
use rune::{El, col, row};

use super::super::projects::shared::{Action, DETAIL_PAGE};
use super::super::transcript::{Workspace, tool_outcome, tool_target};
use super::{files, page_range, pager, pager_controls};

const TEXT_PAGE: usize = 8192;
const OUTPUT_LIMIT: usize = 256 * 1024;

pub(super) fn tool(state: &Workspace, t: Tokens, id: &RowId) -> (String, El) {
    let snapshot = &state.projection.snapshot;
    let Some(event) = snapshot.rows.get(id) else {
        return (
            "Recorded evidence".to_owned(),
            notice(
                t,
                Notice::Unavailable,
                "Evidence unavailable",
                "The selected source generation is no longer available.",
            ),
        );
    };

    let display = state.display;
    let title = match &event.record.kind {
        Kind::ToolCall { name, .. } => display.content(name),
        Kind::ToolResult { .. } => "Tool result",
        Kind::Reasoning { .. } => "Reasoning summary",
        Kind::Message {
            role: Role::User, ..
        } => "User message",
        Kind::Message {
            role: Role::Assistant,
            ..
        } => "Assistant message",
        Kind::Message {
            role: Role::Agent, ..
        } => "Agent message",
        _ => "Recorded evidence",
    };
    if display.private {
        return (
            title.to_owned(),
            hidden(t, "Private display hides the selected evidence."),
        );
    }

    let mut body = col().w_full().gap(t.gap).child(
        files::evidence_button(t, "r1c-tool-evidence", "Jump to event", Some(id), false)
            .self_start(),
    );
    body = match &event.record.kind {
        Kind::ToolCall { details, .. } => {
            let mut body = body.child(caption(t, tool_outcome(snapshot, id)));
            let target = tool_target(details);
            if !target.is_empty() {
                body = body.child(code_block(t, target));
            }
            if let Some(duration) = details.duration_ms {
                body = body.child(caption(t, format!("{duration} ms")));
            }
            let result = snapshot.tools.get(id);
            body.child(match result {
                Some(run) if run.state == EvidenceState::Conflicting => notice(
                    t,
                    Notice::Unavailable,
                    "Conflicting tool evidence",
                    "The result could not be attributed to this call.",
                ),
                Some(run) if !run.results.is_empty() => {
                    let range = page_range(run.results.len(), state.detail_page, 1);
                    let mut result = col().w_full().gap(t.gap).child(result_body(
                        state,
                        t,
                        &run.results[range.start],
                    ));
                    if run.results.len() > 1 {
                        result = result.child(pager(t, range, run.results.len(), true));
                    }
                    result
                }
                _ => notice(
                    t,
                    Notice::Unavailable,
                    "Result unavailable",
                    "No paired tool result has been observed.",
                ),
            })
        }
        Kind::ToolResult { .. } => body.child(result_body(state, t, id)),
        Kind::Reasoning {
            summary,
            duration_ms,
        } => {
            if let Some(duration) = duration_ms {
                body = body.child(caption(t, format!("{duration} ms")));
            }
            body.child(match summary {
                Some(summary) => text_pages(state, t, summary, |text| assistant_row(t, text)),
                None => notice(
                    t,
                    Notice::Unavailable,
                    "Summary unavailable",
                    "The source has no eligible reasoning summary.",
                ),
            })
        }
        Kind::Message { role, text, .. } => {
            body.child(text_pages(state, t, text, |text| match role {
                Role::User => user_row(t, text),
                Role::Assistant | Role::Agent => assistant_row(t, text),
            }))
        }
        _ => body.child(notice(
            t,
            Notice::Unavailable,
            "Details unavailable",
            "The selected event has no expandable evidence.",
        )),
    };
    (title.to_owned(), body)
}

fn result_body(state: &Workspace, t: Tokens, id: &RowId) -> El {
    let snapshot = &state.projection.snapshot;
    let Some(result) = snapshot.rows.get(id) else {
        return notice(
            t,
            Notice::Unavailable,
            "Result unavailable",
            "The tool result is no longer in the observed generation.",
        );
    };
    let Kind::ToolResult {
        failed, details, ..
    } = &result.record.kind
    else {
        return notice(
            t,
            Notice::Unavailable,
            "Result unavailable",
            "The result did not match the selected call.",
        );
    };
    if snapshot.result_states.get(id) == Some(&EvidenceState::Conflicting) {
        return notice(
            t,
            Notice::Unavailable,
            "Conflicting tool evidence",
            "The recorded result has conflicting attribution.",
        );
    }

    let mut body = col().w_full().gap(t.gap).child(heading(t, "Tool result"));
    body = body.child(caption(t, result_status(*failed, details)));
    if let Some(duration) = details.duration_ms {
        body = body.child(caption(t, format!("{duration} ms")));
    }
    if let Some(output) = state.tool_output.get(id) {
        body = body.child(paged_text(
            t,
            output,
            |text| code_block(t, text),
            state.output_page,
            |range, pages| {
                pager_controls(
                    t,
                    range,
                    pages,
                    "r1c-output",
                    Action::PreviousOutput,
                    Action::NextOutput,
                )
            },
        ));
        if output.len() >= OUTPUT_LIMIT - 3 {
            body = body.child(caption(t, "Output reached the preview limit."));
        }
    } else {
        body = body.child(notice(
            t,
            Notice::Unavailable,
            "Output unavailable",
            "No eligible output is available in the observed result.",
        ));
    }
    body
}

fn result_status(failed: Option<bool>, details: &ToolDetails) -> String {
    match (details.exit_code, failed, details.status.as_deref()) {
        (Some(code), _, _) => format!("Exit code {code}"),
        (_, Some(true), _) => "Failed".into(),
        (_, _, Some("scheduled")) => "Scheduled".into(),
        (_, Some(false), _) => "Completed".into(),
        _ => "Outcome unknown".into(),
    }
}

fn text_pages(state: &Workspace, t: Tokens, text: &str, render: impl FnOnce(&str) -> El) -> El {
    paged_text(t, text, render, state.detail_page, |range, pages| {
        pager(t, range, pages, true)
    })
}

fn paged_text(
    t: Tokens,
    text: &str,
    render: impl FnOnce(&str) -> El,
    page: usize,
    controls: impl FnOnce(Range<usize>, usize) -> El,
) -> El {
    let mut boundaries = (0..text.len())
        .step_by(TEXT_PAGE)
        .map(|byte| text.floor_char_boundary(byte))
        .collect::<Vec<_>>();
    boundaries.push(text.len());
    let pages = boundaries.len().saturating_sub(1);
    if pages == 0 {
        return render("");
    }
    let range = page_range(pages, page, 1);
    let mut body = col().w_full().gap(t.gap).child(render(
        &text[boundaries[range.start]..boundaries[range.end]],
    ));
    if pages > 1 {
        body = body.child(controls(range, pages));
    }
    body
}

pub(super) fn file(state: &Workspace, t: Tokens) -> (String, El) {
    let title = "Current file";
    let body = if state.display.private {
        hidden(t, "Private display hides current file contents.")
    } else {
        match &state.file_preview {
            None => notice(
                t,
                Notice::Loading,
                "Opening current file",
                "Checking the approved project path.",
            ),
            Some(Err(error)) => notice(
                t,
                Notice::Unavailable,
                "File unavailable",
                &error.to_string(),
            ),
            Some(Ok(preview)) => {
                let path = preview.path.to_string_lossy();
                let total = preview.text.lines().count();
                let range = page_range(total, state.detail_page, DETAIL_PAGE);
                let text = preview
                    .lines()
                    .skip(range.start)
                    .take(range.len())
                    .map(|(line, text)| format!("{line:>4}  {}", bounded_line(text)))
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut body = col()
                    .w_full()
                    .gap(t.gap)
                    .child(caption(t, path))
                    .child(caption(t, "Read-only current file"));
                if text.is_empty() {
                    body = body.child(caption(t, "No text to display."));
                } else {
                    body = body.child(code_block(t, &text));
                }
                if preview.truncated {
                    body = body.child(caption(t, "The current file preview is truncated."));
                }
                page_element(body, t, range, total)
            }
        }
    };
    (title.into(), body)
}

pub(super) fn diff(state: &Workspace, t: Tokens, narrow: bool) -> (String, El) {
    let title = "Recorded diff";
    let body = if state.display.private {
        hidden(t, "Private display hides recorded changes.")
    } else {
        match &state.recorded_diff {
            None => notice(
                t,
                Notice::Loading,
                "Opening recorded diff",
                "Checking the selected file evidence.",
            ),
            Some(Err(error)) => notice(
                t,
                Notice::Unavailable,
                "Diff unavailable",
                &error.to_string(),
            ),
            Some(Ok(diff)) => {
                let completeness = match diff.completeness {
                    DiffCompleteness::Complete => "Complete recorded sides",
                    DiffCompleteness::Hunks => "Recorded hunks",
                    DiffCompleteness::Partial => {
                        "Partial evidence. The complete historical file sides are unavailable."
                    }
                    DiffCompleteness::Unavailable => "No historical changes were recorded.",
                };
                let mut body = col()
                    .w_full()
                    .gap(t.gap)
                    .child(caption(t, diff.path.to_string_lossy()))
                    .child(caption(
                        t,
                        format!("Historical file evidence · {completeness}"),
                    ));
                if let Some(path) = &diff.moved_to {
                    body = body.child(caption(t, format!("Moved to {}", path.display())));
                }

                if let Some(sides) = diff.sides.as_ref().filter(|_| !narrow) {
                    let total = sides
                        .before
                        .lines()
                        .count()
                        .max(sides.after.lines().count());
                    let range = page_range(total, state.detail_page, DETAIL_PAGE);
                    let before = side(t, "Before", &sides.before, range.clone());
                    let after = side(t, "After", &sides.after, range.clone());
                    page_element(
                        body.child(row().w_full().gap(t.gap).child(before).child(after)),
                        t,
                        range,
                        total,
                    )
                } else if !diff.hunks.is_empty() {
                    let total = diff.hunks.iter().map(|hunk| hunk.lines.len() + 1).sum();
                    let range = page_range(total, state.detail_page, DETAIL_PAGE);
                    let lines = diff.hunks.iter().flat_map(|hunk| {
                        std::iter::once((hunk, None))
                            .chain(hunk.lines.iter().map(move |line| (hunk, Some(line))))
                    });
                    body = body.child(caption(t, "Old line · New line · Change"));
                    for (hunk, line) in lines.skip(range.start).take(range.len()) {
                        let item = if let Some(line) = line {
                            let old = line.old_line.map_or_else(String::new, |n| n.to_string());
                            let new = line.new_line.map_or_else(String::new, |n| n.to_string());
                            let text = bounded_line(&line.text);
                            let ending = if line.no_newline {
                                " [No newline at end of file]"
                            } else {
                                ""
                            };
                            let text = format!("{old:>4} {new:>4}  {text}{ending}");
                            match line.kind {
                                DiffLineKind::Added => diff_block(t, "", &text).label("Added line"),
                                DiffLineKind::Removed => {
                                    diff_block(t, &text, "").label("Removed line")
                                }
                                DiffLineKind::Context => code_block(t, &text).label("Context line"),
                            }
                        } else {
                            caption(
                                t,
                                format!(
                                    "@@ -{},{} +{},{} @@",
                                    hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
                                ),
                            )
                        };
                        body = body.child(item);
                    }
                    page_element(body, t, range, total)
                } else {
                    body.child(text_pages(state, t, &diff.patch, |text| {
                        code_block(t, text)
                    }))
                }
            }
        }
    };
    (title.into(), body)
}

fn side(t: Tokens, name: &str, source: &str, range: Range<usize>) -> El {
    let text = source
        .lines()
        .enumerate()
        .skip(range.start)
        .take(range.len())
        .map(|(line, text)| format!("{:>4}  {}", line + 1, bounded_line(text)))
        .collect::<Vec<_>>()
        .join("\n");
    col()
        .grow(1.0)
        .min_w(0.0)
        .gap(t.compact)
        .child(heading(t, name))
        .child(if text.is_empty() {
            caption(t, "No lines on this side.")
        } else {
            code_block(t, &text)
        })
}

fn page_element(body: El, t: Tokens, range: Range<usize>, total: usize) -> El {
    if total > DETAIL_PAGE {
        body.child(pager(t, range, total, true))
    } else {
        body
    }
}

fn bounded_line(line: &str) -> String {
    if line.len() > TEXT_PAGE {
        format!(
            "{}… [line truncated]",
            &line[..line.floor_char_boundary(TEXT_PAGE)]
        )
    } else {
        line.to_owned()
    }
}

fn hidden(t: Tokens, detail: &str) -> El {
    notice(t, Notice::Unavailable, "Hidden in Private display", detail)
}
