//! Shared presentation for chat and inspection surfaces.

use rune::{Anim, Color, Current, Curve, Easing, El, Span, Transition, col, el, row, text};

use crate::tokens::Tokens;

pub fn label(t: Tokens, value: impl Into<String>) -> El {
    ink(t, value, t.body, 400.0, t.text)
}

pub fn caption(t: Tokens, value: impl Into<String>) -> El {
    ink(t, value, t.caption, 400.0, t.muted)
}

pub fn heading(t: Tokens, value: impl Into<String>) -> El {
    ink(t, value, t.heading, 600.0, t.text)
        .role("heading")
        .level(2)
}

fn ink(t: Tokens, value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into())
        .font(t.ui_font(size, weight))
        .color(color)
        .min_w(0.0)
        .wrap_anywhere()
}

fn focusable(t: Tokens, element: El) -> El {
    element
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
}

pub fn button(t: Tokens, key: &str, title: &str) -> El {
    focusable(
        t,
        row()
            .key(key)
            .role("button")
            .label(title)
            .min_h(t.control_height)
            .px(t.gap)
            .py(t.compact)
            .center()
            .radius(t.radius)
            .fill(t.surface)
            .hover_fill(t.selected)
            .border(1.0, t.border)
            .child(ink(t, title, t.caption, 600.0, t.text)),
    )
}

pub fn badge(t: Tokens, title: &str, color: Color) -> El {
    row()
        .self_start()
        .px(t.compact + 2.0)
        .py(2.0)
        .radius(t.radius)
        .fill(t.surface)
        .border(1.0, t.border)
        .child(ink(t, title, t.caption, 600.0, color))
}

#[derive(Clone, Copy)]
pub enum AgentState {
    Working,
    Done,
    Waiting,
    Stopped,
}

pub fn state_chip(t: Tokens, state: AgentState) -> El {
    let color = match state {
        AgentState::Working => t.working,
        AgentState::Done => t.success,
        AgentState::Waiting => t.warning,
        AgentState::Stopped => t.muted,
    };
    badge(t, state.label(), color)
}

impl AgentState {
    fn label(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::Done => "Done",
            Self::Waiting => "Waiting",
            Self::Stopped => "Stopped",
        }
    }
}

pub fn card(t: Tokens, key: &str, title: &str, scope: &str, body: El) -> El {
    let mut title_block = col().w_full().gap(t.compact).child(heading(t, title));
    if !scope.is_empty() {
        title_block = title_block.child(caption(t, scope));
    }
    col()
        .key(key)
        .role("region")
        .label(title)
        .w_full()
        .min_w(0.0)
        .gap(t.gap)
        .padding(t.padding)
        .radius(t.radius)
        .fill(t.panel)
        .border(1.0, t.border)
        .child(title_block)
        .child(body)
}

pub fn list_row(t: Tokens, key: &str, title: &str, detail: &str, selected: bool) -> El {
    let mut item = focusable(
        t,
        col()
            .key(key)
            .role("button")
            .label(title)
            .description(detail)
            .w_full()
            .gap(t.compact)
            .px(t.gap)
            .py(t.compact + 2.0)
            .radius(t.radius)
            .hover_fill(t.selected)
            .child(ink(t, title, t.body, 600.0, t.text))
            .child(caption(t, detail)),
    );
    if selected {
        item = item
            .fill(t.selected)
            .border(1.0, t.accent)
            .current(Current::Page);
    }
    item
}

fn message(t: Tokens, speaker: &str) -> El {
    col()
        .role("article")
        .label(speaker)
        .w_full()
        .gap(t.compact)
        .child(ink(t, speaker, t.caption, 600.0, t.accent))
}

pub fn user_row(t: Tokens, body: &str) -> El {
    message(t, "You")
        .padding(t.padding)
        .fill(t.selected)
        .radius(t.radius)
        .child(label(t, body).selectable(true))
}

/// A display-only Markdown subset for transcripts. Unrecognized markup stays visible as text.
pub fn assistant_row(t: Tokens, body: &str) -> El {
    let mut message = message(t, "Assistant").gap(t.gap);
    let mut lines = body.lines().peekable();
    while let Some(line) = lines.next() {
        if line.is_empty() {
            continue;
        }
        let block = if line.starts_with("```") {
            let mut source = String::new();
            while let Some(next) = lines.next_if(|line| line.trim_end() != "```") {
                source.push_str(next);
                source.push('\n');
            }
            let closed = lines.next().is_some();
            if !closed {
                // Keep an incomplete opening fence visible while a transcript is streaming.
                source.insert(0, '\n');
                source.insert_str(0, line);
            }
            code_block(t, source.strip_suffix('\n').unwrap_or(&source))
        } else if let Some(title) = line
            .strip_prefix("### ")
            .or_else(|| line.strip_prefix("## "))
            .or_else(|| line.strip_prefix("# "))
        {
            heading(t, title)
        } else if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            row()
                .gap(t.compact)
                .child(label(t, "•"))
                .child(inline_markdown(t, item).shrink())
        } else {
            inline_markdown(t, line)
        };
        message = message.child(block);
    }
    message
}

fn inline_markdown(t: Tokens, mut source: &str) -> El {
    let mut content = String::new();
    let mut spans = Vec::new();
    while let Some(index) = source.find(['`', '*']) {
        content.push_str(&source[..index]);
        source = &source[index..];
        let open = if source.starts_with("**") {
            "**"
        } else {
            &source[..1]
        };
        let after_open = &source[open.len()..];
        if let Some(end) = after_open.find(open).filter(|end| *end > 0) {
            let start = content.len();
            content.push_str(&after_open[..end]);
            let span = Span::new(start, content.len());
            spans.push(match open {
                "`" => span.mono().bg(t.surface, 2.0),
                "**" => span.bold(),
                _ => span.italic(),
            });
            source = &after_open[end + open.len()..];
        } else {
            content.push_str(open);
            source = after_open;
        }
    }
    content.push_str(source);
    label(t, content)
        .spans(spans)
        .span_radius(t.compact)
        .selectable(true)
}

pub fn tool_row(
    t: Tokens,
    key: &str,
    name: &str,
    target: &str,
    outcome: &str,
    expanded: bool,
) -> El {
    focusable(
        t,
        row()
            .key(key)
            .role("button")
            .label(format!("{name} {target}"))
            .description(outcome)
            .expanded(expanded)
            .w_full()
            .min_h(t.control_height)
            .gap(t.gap)
            .px(t.gap)
            .py(t.compact)
            .center_y()
            .radius(t.radius)
            .border(1.0, t.border)
            .fill(t.panel)
            .hover_fill(t.selected)
            .child(ink(t, if expanded { "−" } else { "+" }, t.body, 600.0, t.tool).a11y_hidden())
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(ink(t, name, t.caption, 600.0, t.tool))
                    .child(
                        text(target)
                            .font(t.mono_font(t.caption))
                            .color(t.text)
                            .wrap_anywhere(),
                    ),
            )
            .child(caption(t, outcome)),
    )
}

pub fn agent_row(t: Tokens, key: &str, name: &str, detail: &str, state: AgentState) -> El {
    focusable(
        t,
        row()
            .key(key)
            .role("button")
            .label(format!("Agent {name}"))
            .description(format!("{detail}. {}", state.label()))
            .w_full()
            .min_h(t.control_height)
            .center_y()
            .gap(t.gap)
            .px(t.gap)
            .py(t.compact)
            .radius(t.radius)
            .border(1.0, t.border)
            .fill(t.panel)
            .hover_fill(t.selected)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(ink(t, name, t.body, 600.0, t.text))
                    .child(caption(t, detail)),
            )
            .child(state_chip(t, state).self_center()),
    )
}

fn code_text(t: Tokens, source: impl Into<String>, color: Color) -> El {
    text(source.into())
        .font(t.mono_font(t.caption))
        .color(color)
        .w_full()
        .min_w(0.0)
        .wrap_anywhere()
        .selectable(true)
}

fn code_panel(t: Tokens, title: &str) -> El {
    col()
        .role("group")
        .label(title)
        .w_full()
        .min_w(0.0)
        .gap(t.compact)
        .padding(t.gap)
        .radius(t.radius)
        .fill(t.surface)
        .border(1.0, t.border)
}

pub fn code_block(t: Tokens, source: &str) -> El {
    code_panel(t, "Code").child(code_text(t, source, t.text))
}

pub fn diff_block(t: Tokens, removed: &str, added: &str) -> El {
    let lines = |prefix: char, source: &str| {
        source
            .lines()
            .map(|line| format!("{prefix} {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut panel = code_panel(t, "Recorded diff");
    if !removed.is_empty() {
        panel = panel.child(code_text(t, lines('-', removed), t.removal));
    }
    if !added.is_empty() {
        panel = panel.child(code_text(t, lines('+', added), t.addition));
    }
    panel
}

#[derive(Clone, Copy)]
pub enum Notice {
    Empty,
    Loading,
    Error,
    Unavailable,
}

pub fn notice(t: Tokens, state: Notice, title: &str, detail: &str) -> El {
    let (name, role, color) = match state {
        Notice::Empty => ("Empty", "group", t.muted),
        Notice::Loading => ("Loading", "status", t.working),
        Notice::Error => ("Error", "alert", t.error),
        Notice::Unavailable => ("Unavailable", "group", t.warning),
    };
    col()
        .role(role)
        .label(format!("{name}: {title}"))
        .w_full()
        .gap(t.compact)
        .padding(t.gap)
        .radius(t.radius)
        .border(1.0, t.border)
        .child(ink(t, title, t.body, 600.0, color))
        .child(caption(t, detail))
}

pub fn status_line(t: Tokens, narrow: bool, model: &str, context: &str, limits: &str) -> El {
    let layout = if narrow { col() } else { row() };
    layout
        .key("design-status-line")
        .role("status")
        .label("Session status")
        .w_full()
        .gap(if narrow { t.compact } else { t.gap })
        .child(ink(t, model, t.caption, 600.0, t.text))
        .child(caption(t, context))
        .child(caption(t, limits))
}

fn floating(t: Tokens, key: &str, title: &str, body: El) -> El {
    let fade = if t.disclosure_seconds > 0.0 {
        Curve::tween(t.disclosure_seconds, Easing::EASE_OUT).into()
    } else {
        Anim::INSTANT
    };
    card(t, key, title, "", body)
        .shadow(t.compact, t.shadow_blur, t.shadow)
        .transition(Transition::opacity())
        .transition_motion(fade, fade)
}

pub fn overlay(t: Tokens, key: &str, title: &str, body: El) -> El {
    floating(t, key, title, body).role("dialog")
}

pub fn popover(t: Tokens, key: &str, title: &str, body: El) -> El {
    floating(t, key, title, body).role("group")
}

pub fn frame(t: Tokens, sidebar: Option<El>, chat: El) -> El {
    let mut shell = row().w_full().h_full().fill(t.canvas);
    if let Some(sidebar) = sidebar {
        shell = shell
            .child(
                el().w(t.sidebar_width)
                    .h_full()
                    .fill(t.panel)
                    .child(sidebar),
            )
            .child(el().w(1.0).h_full().fill(t.border));
    }
    shell.child(col().h_full().grow(1.0).min_w(0.0).child(chat))
}

pub fn header(t: Tokens, title: &str, meta: &str, projects: Option<El>, views: El) -> El {
    let mut header = row()
        .role("banner")
        .w_full()
        .center_y()
        .gap(t.gap)
        .px(t.padding)
        .py(t.gap)
        .fill(t.canvas);
    if let Some(projects) = projects {
        header = header.child(projects);
    }
    header
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(t.compact)
                .child(
                    ink(t, title, t.title, 600.0, t.text)
                        .role("heading")
                        .level(1),
                )
                .child(caption(t, meta)),
        )
        .child(views)
}

pub fn tabs(t: Tokens, chat: El, gallery: El, gallery_selected: bool) -> El {
    let tab = |content: El, selected| {
        let content = content.role("tab");
        if selected {
            content.current(Current::Page).fill(t.selected)
        } else {
            content
        }
    };
    row()
        .role("tablist")
        .label("Conversations")
        .w_full()
        .gap(t.compact)
        .px(t.padding)
        .py(t.compact)
        .fill(t.panel)
        .child(tab(chat, !gallery_selected))
        .child(tab(gallery, gallery_selected))
}
