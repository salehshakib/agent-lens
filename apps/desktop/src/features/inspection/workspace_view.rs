use std::collections::BTreeMap;
use std::path::Path;

use agent_lens_runtime::observation::Kind;
use agent_lens_runtime::observation::session::{
    DiffCompleteness, DiffLineKind, FileAction, FileActionId, FileEntry, FileOperation, FileStatus,
    ProjectId, RowId,
};
use agent_lens_ui::components::{
    Notice, button, caption, code_block, icon_button, notice, plain_control, separator, ui_label,
};
use agent_lens_ui::icons::{
    CHANGES, FILE, FIND, FOLDER, NEXT, PREVIOUS, SPLIT_DIFF, TERMINAL, TREE, UNIFIED_DIFF,
};
use agent_lens_ui::tokens::Tokens;
use agent_lens_ui::workspace_pane::{
    DiffCell, DiffCellKind, diff_row, file_header_bar, terminal_line, workspace_shell,
    workspace_tab,
};
use rune::{Color, Current, El, GrowthSpec, Icon, ScrollSpec, col, el, icon, row, text_input};

use super::super::projects::shared::{Action, DETAIL_PAGE, Page, WorkspaceTab, stable_key};
use super::super::transcript::{Workspace, build_rows, tool_outcome};
use super::{accounts, agents, files};

const PREVIEW_BYTES: usize = 8192;

struct ScopedFile<'a> {
    entry: &'a FileEntry,
    latest: &'a FileAction,
    diff_action: Option<&'a FileAction>,
    display_path: String,
    directory: String,
    name: String,
}

pub(crate) fn scoped_file_ids(state: &Workspace) -> Vec<FileActionId> {
    collect_files(state)
        .into_iter()
        .map(|file| file.latest.id.clone())
        .collect()
}

pub(crate) fn diff_target_for_file(state: &Workspace, id: &FileActionId) -> Option<FileActionId> {
    let files = collect_files(state);
    files
        .get(selected_file_index(&files, Some(id)))
        .and_then(|file| file.diff_action.map(|action| action.id.clone()))
}

pub(crate) fn step_workspace_file(state: &Workspace, offset: isize) -> Option<FileActionId> {
    let files = collect_files(state);
    let current = selected_file_index(&files, state.workspace_file.as_ref());
    let next = current.checked_add_signed(offset)?;
    Some(files.get(next)?.latest.id.clone())
}

fn selected_file_index(files: &[ScopedFile<'_>], id: Option<&FileActionId>) -> usize {
    // The latest action can change while a file remains selected in a live session.
    id.and_then(|id| {
        files
            .iter()
            .position(|file| file.entry.actions.contains(id))
    })
    .unwrap_or(0)
}

pub(crate) fn view(state: &Workspace, t: Tokens, narrow: bool) -> El {
    let files_in_scope = collect_files(state);
    let count = files_in_scope.len();

    let tabs = row()
        .role("tablist")
        .label("Workspace")
        .focus_group()
        .h(48.0)
        .px(t.padding)
        .gap(t.compact)
        .center_y()
        .children(
            [
                (
                    WorkspaceTab::Files,
                    "r1f-workspace-files",
                    "Files Changed",
                    &CHANGES,
                    Some(count),
                ),
                (
                    WorkspaceTab::Terminal,
                    "r1f-workspace-terminal",
                    "Terminal",
                    &TERMINAL,
                    None,
                ),
            ]
            .into_iter()
            .map(|(tab, key, title, glyph, badge_count)| {
                let selected = state.workspace_tab == tab;
                workspace_tab(
                    t,
                    key,
                    title,
                    glyph,
                    badge_count,
                    selected,
                    "r1f-workspace-view",
                )
                .on_press_tx(move |state: &mut Workspace, tx| {
                    state.act(Action::SelectWorkspaceTab(tab), tx);
                })
            }),
        );

    let body = match state.workspace_tab {
        WorkspaceTab::Files => files_pane(state, t, narrow, &files_in_scope),
        WorkspaceTab::Terminal => terminal_pane(state, t),
    };
    let labelled_by = if state.workspace_tab == WorkspaceTab::Files {
        "r1f-workspace-files"
    } else {
        "r1f-workspace-terminal"
    };
    workspace_shell(
        t,
        "r1f-workspace",
        tabs,
        "r1f-workspace-view",
        labelled_by,
        body,
    )
}

fn collect_files(state: &Workspace) -> Vec<ScopedFile<'_>> {
    let Some(selected) = &state.selected else {
        return Vec::new();
    };
    if state.display.private {
        return Vec::new();
    }
    let lanes = agents::scope(state, selected);
    let mut scoped = Vec::new();
    for entry in state.projection.files.entries() {
        let mut actions = entry
            .actions
            .iter()
            .filter_map(|id| state.projection.files.action(id))
            .filter(|action| {
                lanes.contains(&action.lane)
                    && matches!(
                        action.operation,
                        FileOperation::Add
                            | FileOperation::Delete
                            | FileOperation::Move
                            | FileOperation::Edit
                            | FileOperation::Checkpoint
                    )
            })
            .collect::<Vec<_>>();
        if actions.is_empty() {
            continue;
        }
        actions.sort_by_key(|a| a.at);
        let latest = actions.last().expect("nonempty scoped file actions");
        let diff_action = actions
            .iter()
            .rev()
            .copied()
            .find(|action| action.completeness != DiffCompleteness::Unavailable);
        let path = match &entry.project {
            ProjectId::Local(root) | ProjectId::Recorded(root) => {
                entry.path.strip_prefix(root).unwrap_or(&entry.path)
            }
            ProjectId::Unresolved(_) => &entry.path,
        };
        let display_path = if path.is_absolute() {
            accounts::compact_home_path(&path.to_string_lossy())
        } else {
            path.display().to_string()
        }
        .replace('\\', "/");
        let path_ref = Path::new(&display_path);
        let name = path_ref
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&display_path)
            .to_owned();
        let directory = path_ref
            .parent()
            .and_then(|p| p.to_str())
            .filter(|p| !p.is_empty())
            .unwrap_or(".")
            .to_owned();
        scoped.push(ScopedFile {
            entry,
            latest,
            diff_action,
            display_path,
            directory,
            name,
        });
    }
    scoped
}

fn files_pane(state: &Workspace, t: Tokens, narrow: bool, files_in_scope: &[ScopedFile<'_>]) -> El {
    if state.display.private {
        return col().w_full().grow(1.0).padding(t.padding).child(notice(
            t,
            Notice::Unavailable,
            "Private display is on",
            "Private display hides recorded file paths and diffs.",
        ));
    }
    if state.selected.is_none() {
        return col().w_full().grow(1.0).padding(t.padding).child(notice(
            t,
            Notice::Empty,
            "No session selected",
            "Select a session to inspect changed files.",
        ));
    }
    if files_in_scope.is_empty() {
        return col().w_full().grow(1.0).padding(t.padding).child(notice(
            t,
            Notice::Empty,
            "No recorded file changes",
            "Edits observed in this session will appear here. See Files for reads and mentions.",
        ));
    }

    let selected_index = selected_file_index(files_in_scope, state.workspace_file.as_ref());
    let current = &files_in_scope[selected_index];

    let show_tree = state.workspace_tree.unwrap_or(!narrow);
    let unified = narrow || state.workspace_unified;

    let tree_toggle = icon_button(t, "r1f-workspace-tree-toggle", "Git changes tree", &TREE)
        .expanded(show_tree)
        .fill(if show_tree {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .on_press_tx(move |state: &mut Workspace, tx| {
            state.act(Action::ToggleWorkspaceTree(show_tree), tx);
        });

    let prev_arrow = {
        let btn = icon_button(t, "r1f-diff-previous", "Previous changed file", &PREVIOUS);
        if selected_index > 0 {
            btn.on_press_tx(|state: &mut Workspace, tx| {
                state.act(Action::StepWorkspaceFile(-1), tx);
            })
        } else {
            btn.disabled(true)
        }
    };
    let next_arrow = {
        let btn = icon_button(t, "r1f-diff-next", "Next changed file", &NEXT);
        if selected_index + 1 < files_in_scope.len() {
            btn.on_press_tx(|state: &mut Workspace, tx| {
                state.act(Action::StepWorkspaceFile(1), tx);
            })
        } else {
            btn.disabled(true)
        }
    };

    let toolbar = row()
        .h(44.0)
        .w_full()
        .center_y()
        .px(t.gap)
        .gap(t.compact)
        .children((narrow || !show_tree).then(|| tree_toggle.clone()))
        .child(prev_arrow)
        .child(next_arrow)
        .child(el().grow(1.0))
        .children((!narrow).then(|| {
            row()
                .role("radiogroup")
                .label("Diff layout")
                .focus_group()
                .gap(t.compact)
                .child(diff_mode(
                    t,
                    "r1f-diff-unified",
                    "Unified diff",
                    &UNIFIED_DIFF,
                    true,
                    unified,
                ))
                .child(diff_mode(
                    t,
                    "r1f-diff-split",
                    "Side-by-side diff",
                    &SPLIT_DIFF,
                    false,
                    unified,
                ))
        }));

    let review = col()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(toolbar)
        .child(separator(t))
        .child(render_file_review(state, t, current, unified));

    let tree = show_tree.then(|| {
        file_tree(
            state,
            t,
            files_in_scope,
            current.latest,
            narrow,
            (!narrow).then_some(tree_toggle),
        )
    });
    if narrow {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .children(tree)
            .children(show_tree.then(|| separator(t)))
            .child(review)
    } else {
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .children(tree)
            .children(show_tree.then(|| el().w(1.0).h_full().fill(t.border)))
            .child(review)
    }
}

fn diff_mode(
    t: Tokens,
    key: &str,
    label: &str,
    glyph: &'static Icon,
    unified: bool,
    active: bool,
) -> El {
    let selected = unified == active;
    icon_button(t, key, label, glyph)
        .role("radio")
        .checked(selected)
        .focus_selected(selected)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .on_press_tx(move |state: &mut Workspace, tx| {
            state.act(Action::SetWorkspaceUnified(unified), tx);
        })
}

fn file_tree(
    state: &Workspace,
    t: Tokens,
    files_in_scope: &[ScopedFile<'_>],
    selected_action: &FileAction,
    narrow: bool,
    toggle: Option<El>,
) -> El {
    let filter = text_input(&state.workspace_filter, t.ui_font(t.body, 400.0))
        .single_line()
        .key("r1f-workspace-filter")
        .label("Filter files")
        .placeholder("Filter files", t.muted)
        .color(t.text)
        .caret(t.focus, t.selected)
        .grow(1.0)
        .min_w(0.0)
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .on_edit(|state: &mut Workspace| &mut state.workspace_filter);

    let query = state.workspace_filter.text.trim().to_ascii_lowercase();
    let mut by_dir = BTreeMap::<&str, Vec<&ScopedFile<'_>>>::new();
    for file in files_in_scope {
        if query.is_empty() || file.display_path.to_ascii_lowercase().contains(&query) {
            by_dir.entry(&file.directory).or_default().push(file);
        }
    }

    let mut entries = col()
        .key("r1f-workspace-tree-scroll")
        .w_full()
        .min_h(0.0)
        .gap(t.compact)
        .role("tree")
        .label("Changed files")
        .focus_group();
    if files_in_scope.len() > DETAIL_PAGE {
        entries = entries
            .growth(GrowthSpec::default())
            .virtualize(t.control_height)
            .virtual_overscan(1.0, 0.5);
    }
    if by_dir.is_empty() {
        entries = entries.child(caption(t, "No matching files").px(t.gap));
    } else {
        for (directory, dir_files) in by_dir {
            entries = entries.child(
                row()
                    .min_h(28.0)
                    .px(t.gap)
                    .gap(t.gap)
                    .center_y()
                    .child(icon(&FOLDER, 14.0).color(t.muted))
                    .child(ui_label(t, directory, 500.0, t.muted)),
            );
            for file in dir_files {
                let selected = file.latest.id == selected_action.id;
                let (code, desc, color) = file_status_badge(t, file.latest);
                let action_id = file.latest.id.clone();
                let key = stable_key("r1f-tree-file", &file.latest.id);
                let mut item = plain_control(t, &key, &file.name)
                    .role("treeitem")
                    .description(format!("{desc} in {}", file.directory))
                    .focus_selected(selected)
                    .w_full()
                    .pl(26.0)
                    .pr(t.gap)
                    .gap(t.gap)
                    .child(icon(&FILE, 14.0).color(if selected { t.accent } else { t.muted }))
                    .child(
                        ui_label(
                            t,
                            &file.name,
                            500.0,
                            if selected { t.text } else { t.muted },
                        )
                        .grow(1.0),
                    )
                    .child(caption(t, code).color(color))
                    .on_press_tx(move |state: &mut Workspace, tx| {
                        state.act(Action::SelectWorkspaceFile(action_id.clone()), tx);
                    });
                if selected {
                    item = item.current(Current::True).fill(t.selected);
                }
                entries = entries.child(item);
            }
        }
    }

    let tree = col()
        .key("r1f-workspace-tree")
        .role("navigation")
        .label("Git changes")
        .gap(t.compact)
        .padding(t.gap)
        .min_w(0.0)
        .min_h(0.0)
        .child(
            row()
                .h(32.0)
                .center_y()
                .gap(t.gap)
                .children(toggle)
                .child(ui_label(t, "Git changes", 500.0, t.text))
                .child(el().grow(1.0))
                .child(caption(t, format!("{} files", files_in_scope.len()))),
        )
        .child(
            row()
                .h(28.0)
                .px(t.gap)
                .gap(t.gap)
                .center_y()
                .child(icon(&FIND, 14.0).color(t.muted))
                .child(filter),
        )
        .child(
            col()
                .min_h(0.0)
                .w_full()
                .grow(1.0)
                .scroll(ScrollSpec::default())
                .child(entries),
        );
    if narrow {
        tree.w_full().h(152.0)
    } else {
        tree.w(214.0).h_full()
    }
}

fn render_file_review(state: &Workspace, t: Tokens, file: &ScopedFile<'_>, unified: bool) -> El {
    let (status_code, status_desc, status_color) = file_status_badge(t, file.latest);
    let diff_result = file.diff_action.and_then(|diff_act| {
        state
            .workspace_diff
            .as_ref()
            .filter(|(id, _)| id == &diff_act.id)
            .map(|(_, res)| res)
    });

    let (added, removed) = match diff_result {
        Some(Ok(diff)) => diff.hunks.iter().fold((0, 0), |(a, r), hunk| {
            let ha = hunk
                .lines
                .iter()
                .filter(|line| line.kind == DiffLineKind::Added)
                .count();
            let hr = hunk
                .lines
                .iter()
                .filter(|line| line.kind == DiffLineKind::Removed)
                .count();
            (a + ha, r + hr)
        }),
        _ => (0, 0),
    };

    let header = file_header_bar(
        t,
        status_code,
        status_desc,
        status_color,
        &file.name,
        &file.directory,
        added,
        removed,
    );

    let is_rust = file.name.ends_with(".rs");
    let patch_body = match (file.diff_action, diff_result) {
        (None, _) => empty_diff_notice(
            t,
            Notice::Empty,
            "No recorded diff",
            "This file only has read or path-only activity in this session.",
            file.latest,
        ),
        (Some(_), None) => empty_diff_notice(
            t,
            Notice::Loading,
            "Loading recorded diff",
            "Checking the selected file evidence.",
            file.latest,
        ),
        (Some(_), Some(Err(error))) => empty_diff_notice(
            t,
            Notice::Unavailable,
            "Diff unavailable",
            &error.to_string(),
            file.latest,
        ),
        (Some(_), Some(Ok(diff))) if diff.hunks.is_empty() && diff.patch.is_empty() => {
            empty_diff_notice(
                t,
                Notice::Empty,
                "No diff hunks recorded",
                "Recorded metadata did not include line changes.",
                file.latest,
            )
        }
        (Some(diff_action), Some(Ok(diff))) => {
            let mut patch = col()
                .key(stable_key("r1f-diff", &file.entry.path))
                .role("group")
                .label(if unified {
                    "Unified diff"
                } else {
                    "Side-by-side diff"
                })
                .fill(t.panel)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    caption(
                        t,
                        match diff.completeness {
                            DiffCompleteness::Complete => "Complete recorded sides",
                            DiffCompleteness::Hunks => "Recorded hunks",
                            DiffCompleteness::Partial => "Partial historical evidence",
                            DiffCompleteness::Unavailable => "No historical changes were recorded",
                        },
                    )
                    .px(t.padding)
                    .py(t.compact),
                );
            let key = stable_key("r1f-open-recorded-diff", &diff_action.id);
            let diff_id = diff_action.id.clone();
            let open = button(t, &key, "Open recorded diff")
                .self_start()
                .on_press_tx(move |state: &mut Workspace, tx| {
                    state.act(Action::OpenDiff(diff_id.clone(), key.clone()), tx);
                });
            if diff.hunks.is_empty() {
                let end = diff
                    .patch
                    .floor_char_boundary(diff.patch.len().min(PREVIEW_BYTES));
                return col()
                    .w_full()
                    .grow(1.0)
                    .min_w(0.0)
                    .min_h(0.0)
                    .child(header)
                    .child(patch.child(code_block(t, &diff.patch[..end])).child(open));
            }

            let mut remaining = DETAIL_PAGE;
            for hunk in &diff.hunks {
                if remaining == 0 {
                    break;
                }
                patch = patch.child(
                    caption(
                        t,
                        format!(
                            "@@ -{},{} +{},{} @@",
                            hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
                        ),
                    )
                    .px(t.padding)
                    .py(t.compact),
                );
                let mut lines = hunk.lines.iter().peekable();
                while remaining > 0
                    && let Some(line) = lines.next()
                {
                    remaining -= 1;
                    let end = line
                        .text
                        .floor_char_boundary(line.text.len().min(PREVIEW_BYTES));
                    let source = &line.text[..end];
                    let (old, new) = match line.kind {
                        DiffLineKind::Context => (
                            Some(DiffCell {
                                line: line.old_line.unwrap_or(0) as usize,
                                kind: DiffCellKind::Context,
                                source,
                            }),
                            Some(DiffCell {
                                line: line.new_line.unwrap_or(0) as usize,
                                kind: DiffCellKind::Context,
                                source,
                            }),
                        ),
                        DiffLineKind::Removed => {
                            let paired_added = if !unified
                                && remaining > 0
                                && lines
                                    .peek()
                                    .is_some_and(|next| next.kind == DiffLineKind::Added)
                            {
                                let added = lines.next().expect("peeked added line");
                                remaining -= 1;
                                let end = added
                                    .text
                                    .floor_char_boundary(added.text.len().min(PREVIEW_BYTES));
                                Some(DiffCell {
                                    line: added.new_line.unwrap_or(0) as usize,
                                    kind: DiffCellKind::Added,
                                    source: &added.text[..end],
                                })
                            } else {
                                None
                            };
                            (
                                Some(DiffCell {
                                    line: line.old_line.unwrap_or(0) as usize,
                                    kind: DiffCellKind::Removed,
                                    source,
                                }),
                                paired_added,
                            )
                        }
                        DiffLineKind::Added => (
                            None,
                            Some(DiffCell {
                                line: line.new_line.unwrap_or(0) as usize,
                                kind: DiffCellKind::Added,
                                source,
                            }),
                        ),
                    };
                    patch = patch.child(diff_row(t, old, new, unified, is_rust));
                }
            }
            patch.child(open)
        }
    };

    col()
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .child(header)
        .child(patch_body)
}

fn empty_diff_notice(
    t: Tokens,
    kind: Notice,
    title: &str,
    detail: &str,
    latest: &FileAction,
) -> El {
    let evidence_id: Option<&RowId> = latest.tool.as_ref().or_else(|| latest.evidence.last());
    let open_btn = match &latest.project {
        ProjectId::Local(_) => {
            let id = latest.id.clone();
            let key = stable_key("r1f-workspace-open-file", &id);
            let trigger = key.clone();
            Some(button(t, &key, "Open current file").on_press_tx(
                move |state: &mut Workspace, tx| {
                    state.act(Action::OpenFile(id.clone(), trigger.clone()), tx);
                },
            ))
        }
        _ => None,
    };
    col()
        .w_full()
        .grow(1.0)
        .padding(t.padding)
        .gap(t.gap)
        .child(notice(t, kind, title, detail))
        .child(
            row()
                .gap(t.compact)
                .flex_wrap()
                .children(open_btn)
                .child(files::evidence_button(
                    t,
                    "r1f-workspace-jump-event",
                    "Jump to event",
                    evidence_id,
                    false,
                )),
        )
}

fn file_status_badge(t: Tokens, action: &FileAction) -> (&'static str, &'static str, Color) {
    if action.status == FileStatus::Failed {
        return ("!", "Failed", t.error);
    }
    match action.operation {
        FileOperation::Add => ("A", "Added", t.addition),
        FileOperation::Delete => ("D", "Deleted", t.removal),
        FileOperation::Move => ("R", "Renamed", t.accent),
        FileOperation::Read => ("R", "Read", t.muted),
        FileOperation::Mention => ("•", "Mentioned", t.muted),
        FileOperation::Edit | FileOperation::Checkpoint => ("M", "Modified", t.accent),
    }
}

fn terminal_pane(state: &Workspace, t: Tokens) -> El {
    if state.display.private {
        return col().w_full().grow(1.0).padding(t.padding).child(notice(
            t,
            Notice::Unavailable,
            "Private display is on",
            "Private display hides command history and terminal output.",
        ));
    }
    let Some(selected) = &state.selected else {
        return col().w_full().grow(1.0).padding(t.padding).child(notice(
            t,
            Notice::Empty,
            "No session selected",
            "Select a session to inspect terminal commands.",
        ));
    };

    let snapshot = &state.projection.snapshot;
    let rows = build_rows(&state.projection, selected, Page::Timeline);
    let commands = rows
        .iter()
        .filter_map(|id| {
            let Kind::ToolCall { details, .. } = &snapshot.rows.get(id)?.record.kind else {
                return None;
            };
            Some((id, details.command.as_deref()?))
        })
        .collect::<Vec<_>>();

    if commands.is_empty() {
        return col().w_full().grow(1.0).padding(t.padding).child(notice(
            t,
            Notice::Empty,
            "No terminal commands",
            "Shell and command tool calls in this session will appear here.",
        ));
    }

    let mut log = col()
        .key("r1f-terminal-output")
        .role("log")
        .label("Terminal output")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .padding(14.0)
        .gap(t.gap);
    if commands.len() > DETAIL_PAGE {
        log = log.child(caption(t, "See Timeline for earlier commands."));
    }
    let start = commands.len().saturating_sub(DETAIL_PAGE);
    for &(row_id, command) in &commands[start..] {
        let prompt = "$ ";
        let end = command.floor_char_boundary(command.len().min(PREVIEW_BYTES));
        let line = format!("{prompt}{}", &command[..end]);
        let outcome = tool_outcome(snapshot, row_id);
        let outcome_color = if outcome.starts_with("Exit 0") || outcome.starts_with("Completed") {
            t.success
        } else if outcome.starts_with("Exit ") || outcome.starts_with("Failed") {
            t.error
        } else if outcome.starts_with("Running") {
            t.working
        } else {
            t.muted
        };
        let key = stable_key("r1f-term-cmd", row_id);
        let id = row_id.clone();
        let trigger = key.clone();
        log = log.child(
            col()
                .w_full()
                .gap(2.0)
                .child(terminal_line(t, &line, prompt.len(), t.accent))
                .child(
                    row()
                        .w_full()
                        .gap(t.gap)
                        .center_y()
                        .child(caption(t, &outcome).color(outcome_color))
                        .child(button(t, &key, "View output").on_press_tx(
                            move |state: &mut Workspace, tx| {
                                state.act(Action::OpenTool(id.clone(), trigger.clone()), tx);
                            },
                        )),
                ),
        );
    }
    log
}
