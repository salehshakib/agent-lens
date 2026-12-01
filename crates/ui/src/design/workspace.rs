use rune::{Color, Current, El, Icon, ScrollSpec, col, el, icon, row, text_input};

use super::Fixture;
use crate::State;
use crate::components::{caption, icon_button, plain_control as control, separator, ui_label};
use crate::icons::{
    CHANGES, FILE, FIND as SEARCH, FOLDER, NEXT, PREVIOUS, SPLIT_DIFF as SPLIT, TERMINAL, TREE,
    UNIFIED_DIFF as UNIFIED,
};
use crate::tokens::Tokens;
use crate::workspace_pane::{
    DiffCell, DiffCellKind, diff_row, diff_stats as stats, file_header_bar, terminal_line,
    workspace_shell, workspace_tab,
};

fn ui(t: Tokens, value: &str, ink: Color) -> El {
    ui_label(t, value, 500.0, ink)
}

const TABS: [(WorkspaceTab, &str, &str, &Icon); 2] = [
    (
        WorkspaceTab::Files,
        "design-workspace-files",
        "Files Changed",
        &CHANGES,
    ),
    (
        WorkspaceTab::Terminal,
        "design-workspace-terminal",
        "Terminal",
        &TERMINAL,
    ),
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum WorkspaceTab {
    #[default]
    Files,
    Terminal,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum WorkspaceFile {
    #[default]
    Retry,
    Transport,
    RetryTest,
}

impl WorkspaceFile {
    const ALL: [Self; 3] = [Self::Retry, Self::Transport, Self::RetryTest];

    fn name(self) -> &'static str {
        match self {
            Self::Retry => "retry.rs",
            Self::Transport => "transport.rs",
            Self::RetryTest => "retry_test.rs",
        }
    }

    fn directory(self) -> &'static str {
        match self {
            Self::Retry | Self::Transport => "src/export",
            Self::RetryTest => "tests",
        }
    }

    fn lines(self) -> &'static [Line] {
        use Line::{Added, Context, Removed};

        match self {
            Self::Retry => &[
                Context("use std::time::Duration;"),
                Context(""),
                Context("use crate::{Client, Error, Request, Response, Result};"),
                Context(""),
                Added("const MAX_ATTEMPTS: u32 = 3;"),
                Added(""),
                Context("pub async fn export("),
                Context("    client: &Client,"),
                Context("    path: &Path,"),
                Context(") -> Result<()> {"),
                Context("    let response = client.send_with_retry().await?;"),
                Removed("    let attachment = response.body;"),
                Added("    let attachment = response.bytes().await?;"),
                Context("    fs::write(path, &attachment).await?;"),
                Context("    Ok(())"),
                Context("}"),
                Context(""),
                Context("async fn send_with_retry(request: Request) -> Result<Response> {"),
                Added("    for attempt in 1..=MAX_ATTEMPTS {"),
                Added("        let response = request.send().await?;"),
                Added("        if response.is_ok() {"),
                Added("            return Ok(response);"),
                Added("        }"),
                Added("        if attempt == MAX_ATTEMPTS {"),
                Added("            return Err(Error::Timeout);"),
                Added("        }"),
                Added("        sleep(Duration::from_millis(200)).await;"),
                Added("    }"),
                Added("    unreachable!()"),
                Context("}"),
            ],
            Self::Transport => &[
                Context("use crate::{Bytes, Response, Result};"),
                Context(""),
                Context("impl Response {"),
                Context("    pub async fn send(self) -> Result<Bytes> {"),
                Removed("        self.body.take().read().await"),
                Added("        self.body.read().await"),
                Context("    }"),
                Context("}"),
            ],
            Self::RetryTest => &[
                Added("use agent_lens::export;"),
                Added(""),
                Added("#[tokio::test]"),
                Added("async fn preserves_response_on_retry() {"),
                Added("    let request = request_failing_once();"),
                Added("    let result = export(request).await.unwrap();"),
                Added(r#"    assert_eq!(result, "report.csv");"#),
                Added("}"),
            ],
        }
    }

    fn totals(self) -> (usize, usize) {
        let lines = self.lines();
        (
            lines
                .iter()
                .filter(|line| matches!(line, Line::Added(_)))
                .count(),
            lines
                .iter()
                .filter(|line| matches!(line, Line::Removed(_)))
                .count(),
        )
    }

    fn neighbor(self, offset: isize) -> Option<Self> {
        let index = Self::ALL.iter().position(|file| *file == self)?;
        Self::ALL.get(index.checked_add_signed(offset)?).copied()
    }
}

#[derive(Clone, Copy)]
enum Line {
    Context(&'static str),
    Removed(&'static str),
    Added(&'static str),
}

fn file_header(t: Tokens, file: WorkspaceFile) -> El {
    let (status, description, ink) = file_status(t, file);
    let (added, removed) = file.totals();
    file_header_bar(
        t,
        status,
        description,
        ink,
        file.name(),
        file.directory(),
        added,
        removed,
    )
}

fn file_status(t: Tokens, file: WorkspaceFile) -> (&'static str, &'static str, Color) {
    match file {
        WorkspaceFile::RetryTest => ("A", "Added", t.addition),
        _ => ("M", "Modified", t.accent),
    }
}

fn patch(t: Tokens, file: WorkspaceFile, unified: bool) -> El {
    let mut patch = col()
        .key(format!("design-diff-{}", file.name()))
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
        .scroll(ScrollSpec::default());
    let mut lines = file.lines().iter().copied().peekable();
    let (mut old_line, mut new_line) = (0, 0);
    while let Some(line) = lines.next() {
        let (old, new) = match line {
            Line::Context(source) => {
                old_line += 1;
                new_line += 1;
                (
                    Some(DiffCell {
                        line: old_line,
                        kind: DiffCellKind::Context,
                        source,
                    }),
                    Some(DiffCell {
                        line: new_line,
                        kind: DiffCellKind::Context,
                        source,
                    }),
                )
            }
            Line::Removed(source) => {
                old_line += 1;
                let added = if !unified && let Some(Line::Added(added)) = lines.peek().copied() {
                    lines.next();
                    new_line += 1;
                    Some(DiffCell {
                        line: new_line,
                        kind: DiffCellKind::Added,
                        source: added,
                    })
                } else {
                    None
                };
                (
                    Some(DiffCell {
                        line: old_line,
                        kind: DiffCellKind::Removed,
                        source,
                    }),
                    added,
                )
            }
            Line::Added(source) => {
                new_line += 1;
                (
                    None,
                    Some(DiffCell {
                        line: new_line,
                        kind: DiffCellKind::Added,
                        source,
                    }),
                )
            }
        };
        patch = patch.child(diff_row(t, old, new, unified, true));
    }
    patch
}

fn terminal(t: Tokens) -> El {
    let prompt = r"PS D:\Dev\agent-lens> ";
    let command = format!("{prompt}cargo test --workspace --offline");
    col()
        .key("design-terminal-output")
        .role("log")
        .label("Terminal output")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .padding(14.0)
        .child(terminal_line(t, &command, prompt.len(), t.accent))
        .child(terminal_line(
            t,
            "    Finished test profile in 0.42s",
            12,
            t.success,
        ))
        .child(terminal_line(
            t,
            "test result: ok. 14 passed; 0 failed",
            16,
            t.success,
        ))
        .child(terminal_line(t, prompt, prompt.len(), t.accent).mt(16.0))
}

pub(super) fn view(t: Tokens, fixture: &Fixture, narrow: bool) -> El {
    let tabs = row()
        .role("tablist")
        .label("Workspace")
        .focus_group()
        .h(48.0)
        .px(t.padding)
        .gap(t.compact)
        .center_y()
        .children(TABS.map(|(tab, key, title, glyph)| {
            let selected = fixture.workspace_tab == tab;
            workspace_tab(
                t,
                key,
                title,
                glyph,
                (tab == WorkspaceTab::Files).then_some(WorkspaceFile::ALL.len()),
                selected,
                "design-workspace-view",
            )
            .on_press(move |state: &mut State| {
                if let Some(fixture) = &mut state.design {
                    fixture.workspace_tab = tab;
                }
            })
        }));
    let body = match fixture.workspace_tab {
        WorkspaceTab::Files => files(t, fixture, narrow),
        WorkspaceTab::Terminal => terminal(t),
    };
    let labelled_by = if fixture.workspace_tab == WorkspaceTab::Files {
        "design-workspace-files"
    } else {
        "design-workspace-terminal"
    };
    workspace_shell(
        t,
        "design-workspace",
        tabs,
        "design-workspace-view",
        labelled_by,
        body,
    )
}

fn files(t: Tokens, fixture: &Fixture, narrow: bool) -> El {
    let show_tree = fixture.workspace_tree.unwrap_or(!narrow);
    let unified = narrow || fixture.workspace_unified;
    let file = fixture.workspace_file;

    let tree_toggle = icon_button(t, "design-workspace-tree-toggle", "Git changes tree", &TREE)
        .expanded(show_tree)
        .fill(if show_tree {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .on_press_tx(move |state: &mut State, tx| {
            if let Some(fixture) = &mut state.design {
                fixture.workspace_tree = Some(!show_tree);
                tx.focus_when_shown("design-workspace-tree-toggle", true);
            }
        });
    let toolbar = row()
        .h(44.0)
        .w_full()
        .center_y()
        .px(t.gap)
        .gap(t.compact)
        .children((narrow || !show_tree).then(|| tree_toggle.clone()))
        .child(file_arrow(t, file, -1))
        .child(file_arrow(t, file, 1))
        .child(el().grow(1.0))
        .children((!narrow).then(|| {
            row()
                .role("radiogroup")
                .label("Diff layout")
                .focus_group()
                .gap(t.compact)
                .child(mode(
                    t,
                    "design-diff-unified",
                    "Unified diff",
                    &UNIFIED,
                    true,
                    unified,
                ))
                .child(mode(
                    t,
                    "design-diff-split",
                    "Side-by-side diff",
                    &SPLIT,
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
        .child(file_header(t, file))
        .child(patch(t, file, unified));

    let tree = show_tree.then(|| file_tree(t, fixture, narrow, (!narrow).then_some(tree_toggle)));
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

fn file_tree(t: Tokens, fixture: &Fixture, narrow: bool, toggle: Option<El>) -> El {
    let filter = text_input(&fixture.workspace_filter, t.ui_font(t.body, 400.0))
        .single_line()
        .key("design-workspace-filter")
        .label("Filter files")
        .placeholder("Filter files", t.muted)
        .color(t.text)
        .caret(t.focus, t.selected)
        .grow(1.0)
        .min_w(0.0)
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .on_edit(|state: &mut State| {
            &mut state
                .design
                .as_mut()
                .expect("workspace fixture")
                .workspace_filter
        });

    let query = fixture.workspace_filter.text.trim().to_ascii_lowercase();
    let matches =
        |file: WorkspaceFile| format!("{}/{}", file.directory(), file.name()).contains(&query);
    let totals = WorkspaceFile::ALL
        .iter()
        .fold((0, 0), |(adds, removes), file| {
            let (added, removed) = file.totals();
            (adds + added, removes + removed)
        });
    let mut entries = col()
        .w_full()
        .gap(t.compact)
        .role("tree")
        .label("Changed files")
        .focus_group();
    if WorkspaceFile::ALL.into_iter().any(matches) {
        for directory in ["src/export", "tests"] {
            let files = WorkspaceFile::ALL
                .into_iter()
                .filter(|file| file.directory() == directory && matches(*file))
                .collect::<Vec<_>>();
            if files.is_empty() {
                continue;
            }
            entries = entries.child(
                row()
                    .min_h(28.0)
                    .px(t.gap)
                    .gap(t.gap)
                    .center_y()
                    .child(icon(&FOLDER, 14.0).color(t.muted))
                    .child(ui(t, directory, t.muted)),
            );
            entries = entries.children(
                files
                    .into_iter()
                    .map(|file| tree_row(t, file, fixture.workspace_file == file)),
            );
        }
    } else {
        entries = entries.child(caption(t, "No matching files").px(t.gap));
    }
    let tree = col()
        .key("design-workspace-tree")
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
                .child(ui(t, "Git changes", t.text))
                .child(el().grow(1.0))
                .child(stats(t, totals.0, totals.1)),
        )
        .child(
            row()
                .h(28.0)
                .px(t.gap)
                .gap(t.gap)
                .center_y()
                .child(icon(&SEARCH, 14.0).color(t.muted))
                .child(filter),
        )
        .child(entries);
    if narrow {
        tree.w_full()
    } else {
        tree.w(214.0).h_full().scroll(ScrollSpec::default())
    }
}

fn tree_row(t: Tokens, file: WorkspaceFile, selected: bool) -> El {
    let (status, description, color) = file_status(t, file);
    let item = control(t, &format!("design-tree-{}", file.name()), file.name())
        .role("treeitem")
        .description(format!("{description} in {}", file.directory()))
        .focus_selected(selected)
        .w_full()
        .pl(26.0)
        .pr(t.gap)
        .gap(t.gap)
        .child(icon(&FILE, 14.0).color(if selected { t.accent } else { t.muted }))
        .child(ui(t, file.name(), if selected { t.text } else { t.muted }).grow(1.0))
        .child(caption(t, status).color(color))
        .on_press(move |state: &mut State| {
            if let Some(fixture) = &mut state.design {
                fixture.workspace_file = file;
            }
        });
    if selected {
        item.current(Current::True).fill(t.selected)
    } else {
        item
    }
}

fn file_arrow(t: Tokens, file: WorkspaceFile, offset: isize) -> El {
    let (key, title, glyph) = if offset < 0 {
        ("design-diff-previous", "Previous changed file", &PREVIOUS)
    } else {
        ("design-diff-next", "Next changed file", &NEXT)
    };
    let arrow = icon_button(t, key, title, glyph);
    if let Some(next) = file.neighbor(offset) {
        arrow.on_press(move |state: &mut State| {
            if let Some(fixture) = &mut state.design {
                fixture.workspace_file = next;
            }
        })
    } else {
        arrow.disabled(true)
    }
}

fn mode(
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
        .on_press(move |state: &mut State| {
            if let Some(fixture) = &mut state.design {
                fixture.workspace_unified = unified;
            }
        })
}
