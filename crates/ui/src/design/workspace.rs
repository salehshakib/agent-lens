use rune::{Color, Current, El, Icon, ScrollSpec, Span, col, el, icon, row, text, text_input};

use super::Fixture;
use crate::State;
use crate::components::{caption, icon_button, rust_spans};
use crate::tokens::Tokens;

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

#[derive(Clone, Copy)]
enum Change {
    Context,
    Removed,
    Added,
}

type DiffCell = (usize, Change, &'static str);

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
            control(t, key, title)
                .role("tab")
                .controls("design-workspace-view")
                .focus_selected(selected)
                .fill(if selected {
                    t.selected
                } else {
                    Color::TRANSPARENT
                })
                .px(t.gap)
                .gap(t.gap)
                .child(icon(glyph, 16.0).color(if selected { t.text } else { t.muted }))
                .child(ui(t, title, if selected { t.text } else { t.muted }))
                .children(
                    (tab == WorkspaceTab::Files)
                        .then(|| caption(t, WorkspaceFile::ALL.len().to_string())),
                )
                .on_press(move |state: &mut State| {
                    if let Some(fixture) = &mut state.design {
                        fixture.workspace_tab = tab;
                    }
                })
        }));
    col()
        .key("design-workspace")
        .role("region")
        .label("Workspace")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(t.panel)
        .radius(t.pane_radius)
        .clip_rounded(t.pane_radius)
        .child(tabs)
        .child(separator(t))
        .child(
            col()
                .key("design-workspace-view")
                .role("tabpanel")
                .labelled_by(if fixture.workspace_tab == WorkspaceTab::Files {
                    "design-workspace-files"
                } else {
                    "design-workspace-terminal"
                })
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .child(match fixture.workspace_tab {
                    WorkspaceTab::Files => files(t, fixture, narrow),
                    WorkspaceTab::Terminal => terminal(t),
                }),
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
                .child(stats(t, totals)),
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

fn file_header(t: Tokens, file: WorkspaceFile) -> El {
    let (status, description, ink) = file_status(t, file);
    row()
        .w_full()
        .h(36.0)
        .px(t.padding)
        .gap(t.gap)
        .center_y()
        .child(caption(t, status).color(ink).label(description))
        .child(icon(&FILE, 14.0).color(t.muted))
        .child(
            text(file.name())
                .font(t.ui_font(t.body, 600.0))
                .color(t.text)
                .truncate()
                .min_w(0.0),
        )
        .child(caption(t, file.directory()).truncate().min_w(0.0))
        .child(el().grow(1.0))
        .child(stats(t, file.totals()))
}

fn file_status(t: Tokens, file: WorkspaceFile) -> (&'static str, &'static str, Color) {
    match file {
        WorkspaceFile::RetryTest => ("A", "Added", t.addition),
        _ => ("M", "Modified", t.accent),
    }
}

fn stats(t: Tokens, (added, removed): (usize, usize)) -> El {
    row()
        .gap(t.gap)
        .child(caption(t, format!("+{added}")).color(t.addition))
        .child(caption(t, format!("−{removed}")).color(t.removal))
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
            Line::Context(code) => {
                old_line += 1;
                new_line += 1;
                (
                    Some((old_line, Change::Context, code)),
                    Some((new_line, Change::Context, code)),
                )
            }
            Line::Removed(code) => {
                old_line += 1;
                let added = if !unified && let Some(Line::Added(code)) = lines.peek().copied() {
                    lines.next();
                    new_line += 1;
                    Some((new_line, Change::Added, code))
                } else {
                    None
                };
                (Some((old_line, Change::Removed, code)), added)
            }
            Line::Added(code) => {
                new_line += 1;
                (None, Some((new_line, Change::Added, code)))
            }
        };
        patch = patch.child(if unified {
            row().w_full().child(diff_cell(t, new.or(old), true))
        } else {
            row()
                .w_full()
                .items_stretch()
                .child(diff_cell(t, old, false))
                .child(el().w(1.0).fill(t.border))
                .child(diff_cell(t, new, false))
        });
    }
    patch
}

fn diff_cell(t: Tokens, cell: Option<DiffCell>, unified: bool) -> El {
    let cell_layout = row()
        .grow(1.0)
        .min_w(0.0)
        .min_h(24.0)
        .items_start()
        .py(2.0)
        .pl(t.gap)
        .pr(t.compact)
        .gap(t.gap);
    let Some((number, change, source)) = cell else {
        return cell_layout.fill(t.surface);
    };
    let (fill, ink, sign) = match change {
        Change::Context => (t.panel, t.muted, " "),
        Change::Removed => (t.removed_row, t.removal, "−"),
        Change::Added => (t.added_row, t.addition, "+"),
    };
    let gutter = if unified {
        format!("{number:>3} {sign}")
    } else {
        format!("{number:>2} {sign}")
    };
    cell_layout
        .fill(fill)
        .child(
            text(gutter)
                .font(t.mono_font(t.caption))
                .color(ink)
                .w(if unified { 38.0 } else { 32.0 }),
        )
        .child(
            text(source)
                .font(t.mono_font(13.0))
                .color(t.text)
                .spans(rust_spans(t, source))
                .wrap_anywhere()
                .selectable(true)
                .grow(1.0)
                .min_w(0.0),
        )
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

fn terminal_line(t: Tokens, content: &str, tint_end: usize, tint: Color) -> El {
    text(content)
        .font(t.mono_font(14.0))
        .color(t.text)
        .spans(vec![Span::new(0, tint_end).color(tint)])
        .wrap_anywhere()
        .selectable(true)
        .w_full()
        .min_w(0.0)
}

fn control(t: Tokens, key: &str, title: &str) -> El {
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .h(t.control_height)
        .center_y()
        .radius(t.radius)
        .hover_fill(t.selected)
}

fn separator(t: Tokens) -> El {
    el().w_full().h(1.0).fill(t.border)
}

fn ui(t: Tokens, value: &str, ink: Color) -> El {
    text(value)
        .font(t.ui_font(t.body, 500.0))
        .color(ink)
        .min_w(0.0)
        .truncate()
}

static CHANGES: Icon = Icon {
    name: "lens-changed-files",
    view: 16.0,
    body: r#"<path d="M3.5 4.5h5m-2.5-2.5v5m2 5h5m-9.5 0h.5m6.5-7.5h1" fill="none" stroke="currentColor" stroke-linecap="round"/>"#,
};

static TERMINAL: Icon = Icon {
    name: "lens-terminal",
    view: 16.0,
    body: r#"<rect x="1.8" y="2.5" width="12.4" height="11" rx="1.3" fill="none" stroke="currentColor"/><path d="m4.5 5.5 2.3 2.3-2.3 2.3m4.1.1h2.8" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static TREE: Icon = Icon {
    name: "lens-files-tree",
    view: 16.0,
    body: r#"<path d="M3.25 2.25v10.5m0-8h4m-4 6.25h4m1-7.75h4.5v3h-4.5zm0 6.25h4.5v3h-4.5z" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static SEARCH: Icon = Icon {
    name: "lens-file-search",
    view: 16.0,
    body: r#"<circle cx="6.8" cy="6.8" r="4.1" fill="none" stroke="currentColor"/><path d="m9.7 9.7 3.6 3.6" fill="none" stroke="currentColor" stroke-linecap="round"/>"#,
};

static FOLDER: Icon = Icon {
    name: "lens-file-folder",
    view: 16.0,
    body: r#"<path d="M2 4h4.2l1.5 1.5H14v6.7H2z" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#,
};

static FILE: Icon = Icon {
    name: "lens-tree-file",
    view: 16.0,
    body: r#"<path d="M4 2.25h5l3 3v8.5H4zm5 0v3h3M6.2 8h3.6m-3.6 2h3.6" fill="none" stroke="currentColor" stroke-linejoin="round" stroke-linecap="round"/>"#,
};

static PREVIOUS: Icon = Icon {
    name: "lens-previous-file",
    view: 16.0,
    body: r#"<path d="M13 8H3m4-4L3 8l4 4" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static NEXT: Icon = Icon {
    name: "lens-next-file",
    view: 16.0,
    body: r#"<path d="M3 8h10m-4-4 4 4-4 4" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static SPLIT: Icon = Icon {
    name: "lens-split-diff",
    view: 16.0,
    body: r#"<rect x="2.25" y="3" width="11.5" height="10" rx="0.8" fill="none" stroke="currentColor"/><path d="M8 3v10" fill="none" stroke="currentColor"/>"#,
};

static UNIFIED: Icon = Icon {
    name: "lens-unified-diff",
    view: 16.0,
    body: r#"<rect x="2.25" y="3" width="11.5" height="10" rx="0.8" fill="none" stroke="currentColor"/><path d="M2.5 8h11" fill="none" stroke="currentColor"/>"#,
};
