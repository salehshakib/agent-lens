//! Shared R1U workspace right-pane primitives: Files Changed, diff viewer, and Terminal.

use rune::{Color, El, Icon, Span, col, el, icon, row, text};

use crate::components::{caption, plain_control, rust_spans, separator, ui_label};
use crate::icons::FILE;
use crate::tokens::Tokens;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffCellKind {
    Context,
    Removed,
    Added,
}

#[derive(Clone, Copy, Debug)]
pub struct DiffCell<'a> {
    pub line: usize,
    pub kind: DiffCellKind,
    pub source: &'a str,
}

pub fn workspace_shell(
    t: Tokens,
    key: &str,
    tab_bar: El,
    panel_key: &str,
    labelled_by: &str,
    body: El,
) -> El {
    col()
        .key(key)
        .role("region")
        .label("Workspace")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(t.panel)
        .radius(t.pane_radius)
        .clip_rounded(t.pane_radius)
        .child(tab_bar)
        .child(separator(t))
        .child(
            col()
                .key(panel_key)
                .role("tabpanel")
                .labelled_by(labelled_by)
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0)
                .child(body),
        )
}

pub fn workspace_tab(
    t: Tokens,
    key: &str,
    title: &str,
    glyph: &'static Icon,
    count: Option<usize>,
    selected: bool,
    controls: &str,
) -> El {
    plain_control(t, key, title)
        .role("tab")
        .controls(controls)
        .focus_selected(selected)
        .fill(if selected {
            t.selected
        } else {
            Color::TRANSPARENT
        })
        .px(t.gap)
        .gap(t.gap)
        .child(icon(glyph, 16.0).color(if selected { t.text } else { t.muted }))
        .child(ui_label(
            t,
            title,
            500.0,
            if selected { t.text } else { t.muted },
        ))
        .children(count.map(|n| caption(t, n.to_string())))
}

pub fn diff_stats(t: Tokens, added: usize, removed: usize) -> El {
    row()
        .gap(t.gap)
        .child(caption(t, format!("+{added}")).color(t.addition))
        .child(caption(t, format!("−{removed}")).color(t.removal))
}

#[allow(clippy::too_many_arguments)]
pub fn file_header_bar(
    t: Tokens,
    status_code: &str,
    status_description: &str,
    status_color: Color,
    file_name: &str,
    directory: &str,
    added: usize,
    removed: usize,
) -> El {
    row()
        .w_full()
        .h(36.0)
        .px(t.padding)
        .gap(t.gap)
        .center_y()
        .child(
            caption(t, status_code)
                .color(status_color)
                .label(status_description),
        )
        .child(icon(&FILE, 14.0).color(t.muted))
        .child(
            text(file_name)
                .font(t.ui_font(t.body, 600.0))
                .color(t.text)
                .truncate()
                .min_w(0.0),
        )
        .child(caption(t, directory).truncate().min_w(0.0))
        .child(el().grow(1.0))
        .child(diff_stats(t, added, removed))
}

pub fn diff_row(
    t: Tokens,
    old: Option<DiffCell<'_>>,
    new: Option<DiffCell<'_>>,
    unified: bool,
    highlight_rust: bool,
) -> El {
    if unified {
        row()
            .w_full()
            .child(diff_cell(t, new.or(old), true, highlight_rust))
    } else {
        row()
            .w_full()
            .items_stretch()
            .child(diff_cell(t, old, false, highlight_rust))
            .child(el().w(1.0).fill(t.border))
            .child(diff_cell(t, new, false, highlight_rust))
    }
}

pub fn diff_cell(t: Tokens, cell: Option<DiffCell<'_>>, unified: bool, highlight_rust: bool) -> El {
    let cell_layout = row()
        .grow(1.0)
        .min_w(0.0)
        .min_h(24.0)
        .items_start()
        .py(2.0)
        .pl(t.gap)
        .pr(t.compact)
        .gap(t.gap);
    let Some(cell) = cell else {
        return cell_layout.fill(t.surface);
    };
    let (fill, ink, sign) = match cell.kind {
        DiffCellKind::Context => (t.panel, t.muted, " "),
        DiffCellKind::Removed => (t.removed_row, t.removal, "−"),
        DiffCellKind::Added => (t.added_row, t.addition, "+"),
    };
    let gutter = if unified {
        format!("{:>3} {sign}", cell.line)
    } else {
        format!("{:>2} {sign}", cell.line)
    };
    let mut code = text(cell.source)
        .font(t.mono_font(13.0))
        .color(t.text)
        .wrap_anywhere()
        .selectable(true)
        .grow(1.0)
        .min_w(0.0);
    if highlight_rust {
        code = code.spans(rust_spans(t, cell.source));
    }
    cell_layout
        .fill(fill)
        .child(
            text(gutter)
                .font(t.mono_font(t.caption))
                .color(ink)
                .w(if unified { 38.0 } else { 32.0 }),
        )
        .child(code)
}

pub fn terminal_line(t: Tokens, content: &str, tint_end: usize, tint: Color) -> El {
    let mut item = text(content)
        .font(t.mono_font(14.0))
        .color(t.text)
        .wrap_anywhere()
        .selectable(true)
        .w_full()
        .min_w(0.0);
    if tint_end > 0 && tint_end <= content.len() {
        item = item.spans(vec![Span::new(0, tint_end).color(tint)]);
    }
    item
}
