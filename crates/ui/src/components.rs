//! Shared presentation for chat and inspection surfaces.

use rune::{
    Anim, Color, Current, Curve, Easing, El, Icon, ScrollSpec, Span, Transition, col, el, icon,
    row, text,
};

use crate::icons::{ATTENTION, RING};
use crate::tokens::Tokens;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentBrand {
    #[default]
    Claude,
    Codex,
}

impl AgentBrand {
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionActivity {
    Running,
    Waiting,
    Finished,
    Unread,
    #[default]
    Idle,
}

impl SessionActivity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Waiting => "Needs attention",
            Self::Finished => "Finished",
            Self::Unread => "Unread",
            Self::Idle => "Idle",
        }
    }
}

pub fn label(t: Tokens, value: impl Into<String>) -> El {
    ink(t, value, t.body, 400.0, t.text).font(t.ui_font(t.body, 400.0).lh(22.0))
}

pub fn caption(t: Tokens, value: impl Into<String>) -> El {
    ink(t, value, t.caption, 400.0, t.muted)
}

pub fn heading(t: Tokens, value: impl Into<String>) -> El {
    ink(t, value, t.heading, 600.0, t.text)
        .role("heading")
        .level(2)
}

pub fn ui_label(t: Tokens, value: impl Into<String>, weight: f32, color: Color) -> El {
    text(value.into())
        .font(t.ui_font(t.body, weight))
        .color(color)
        .min_w(0.0)
        .truncate()
}

pub fn separator(t: Tokens) -> El {
    el().w_full().h(1.0).fill(t.border)
}

pub fn scrim() -> El {
    el().absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.45))
}

pub fn disclosure_motion(t: Tokens, content: El) -> El {
    let motion = if t.disclosure_seconds == 0.0 {
        Anim::INSTANT
    } else {
        Curve::tween(t.disclosure_seconds, Easing::EASE_OUT).into()
    };
    content
        .transition(Transition::opacity())
        .transition_motion(motion, motion)
}

pub fn reading_viewport(t: Tokens, key: &'static str, content: El) -> El {
    col()
        .key(key)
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
                .child(content),
        )
}

pub fn agent_badge(t: Tokens, brand: AgentBrand) -> El {
    let claude = brand == AgentBrand::Claude;
    el().size(19.0, 19.0)
        .center()
        .radius(5.0)
        .fill(if claude {
            t.claude_badge
        } else {
            t.codex_badge
        })
        .child(
            text(if claude { "C" } else { "X" })
                .font(t.ui_font(11.0, 700.0))
                .color(Color::WHITE)
                .a11y_hidden(),
        )
}

pub fn activity_icon(t: Tokens, status: SessionActivity) -> El {
    let indicator = match status {
        SessionActivity::Running => Some(icon(&RING, 15.0).color(t.working)),
        SessionActivity::Waiting => Some(icon(&ATTENTION, 14.0).color(t.warning)),
        SessionActivity::Finished | SessionActivity::Unread => {
            Some(el().size(6.0, 6.0).radius(3.0).fill(t.text))
        }
        SessionActivity::Idle => None,
    };
    el().key("session-activity")
        .size(18.0, 18.0)
        .center()
        .a11y_hidden()
        .children(indicator)
}

pub fn disclosure_row(t: Tokens, key: &str, title: &str, open: bool) -> El {
    let indicator = if open { "⌄" } else { "›" };
    row()
        .key(key)
        .role("button")
        .label(title)
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .self_start()
        .h(t.control_height)
        .gap(t.gap)
        .center_y()
        .px(t.compact)
        .radius(t.radius)
        .hover_fill(t.surface)
        .child(caption(t, title))
        .child(caption(t, indicator).a11y_hidden())
}

pub fn usage_meter(t: Tokens, title: &str, value: &str, fill: f32, detail: &str) -> El {
    let fill = fill.clamp(0.0, 1.0);
    col()
        .w_full()
        .gap(t.compact)
        .child(label(t, title))
        .child(
            row()
                .key(title)
                .role("progressbar")
                .label(title)
                .description(value)
                .w_full()
                .h(7.0)
                .fill(t.selected)
                .radius(t.radius)
                .child(el().grow(fill).h_full().fill(t.accent).radius(t.radius))
                .child(el().grow(1.0 - fill)),
        )
        .child(caption(t, value))
        .child(caption(t, detail))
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

pub fn plain_control(t: Tokens, key: &str, title: &str) -> El {
    focusable(
        t,
        row()
            .key(key)
            .role("button")
            .label(title)
            .h(t.control_height)
            .center_y()
            .radius(t.radius)
            .hover_fill(t.selected),
    )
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
            .child(ink(t, title, t.caption, 550.0, t.text)),
    )
}

pub fn primary_button(t: Tokens, key: &str, title: &str) -> El {
    focusable(
        t,
        row()
            .key(key)
            .role("button")
            .label(title)
            .min_h(t.control_height + 4.0)
            .px(t.padding)
            .py(t.compact)
            .center()
            .radius(t.radius)
            .fill(t.accent)
            .hover_fill(t.working)
            .child(ink(t, title, t.caption, 600.0, t.inverse)),
    )
}

pub fn icon_button(t: Tokens, key: &str, title: &str, glyph: &'static Icon) -> El {
    focusable(
        t,
        el().key(key)
            .role("button")
            .label(title)
            .size(t.control_height, t.control_height)
            .center()
            .radius(t.radius)
            .hover_fill(t.selected)
            .child(icon(glyph, 16.0).color(t.muted).a11y_hidden()),
    )
}

pub fn badge(t: Tokens, title: &str, color: Color) -> El {
    row()
        .self_start()
        .px(t.compact + 2.0)
        .py(2.0)
        .radius(t.radius)
        .fill(t.surface)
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
        .radius(t.pane_radius)
        .fill(t.surface)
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
        item = item.fill(t.selected).current(Current::Page);
    }
    item
}

fn message(speaker: &str) -> El {
    col().role("article").label(speaker).w_full()
}

pub fn user_row(t: Tokens, body: &str) -> El {
    col()
        .role("article")
        .label("You")
        .self_end()
        .max_w(460.0)
        .min_w(0.0)
        .padding(t.padding)
        .fill(t.surface)
        .radius(t.pane_radius)
        .child(label(t, body).selectable(true))
}

/// A display-only Markdown subset for transcripts. Unrecognized markup stays visible as text.
pub fn assistant_row(t: Tokens, body: &str) -> El {
    let mut message = message("Assistant").gap(t.gap);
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
            let source = source.strip_suffix('\n').unwrap_or(&source);
            if matches!(line.trim_start_matches('`').trim(), "" | "rs" | "rust") {
                code_block(t, source)
            } else {
                code_panel(t, "Code").child(code_text(t, source, t.text))
            }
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

static CHEVRON_RIGHT: Icon = Icon {
    name: "agent-lens-disclosure-right",
    view: 16.0,
    body: r#"<path d="m6 4 4 4-4 4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static CHEVRON_DOWN: Icon = Icon {
    name: "agent-lens-disclosure-down",
    view: 16.0,
    body: r#"<path d="m4 6 4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub fn tool_row(
    t: Tokens,
    key: &str,
    name: &str,
    target: &str,
    outcome: &str,
    expanded: bool,
) -> El {
    let arrow = if expanded {
        &CHEVRON_DOWN
    } else {
        &CHEVRON_RIGHT
    };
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
            .px(t.compact)
            .py(t.compact)
            .center_y()
            .radius(t.radius)
            .hover_fill(t.selected)
            .child(icon(arrow, 14.0).color(t.muted).a11y_hidden())
            .child(ink(t, name, t.caption, 550.0, t.text))
            .child(
                text(target)
                    .font(t.mono_font(t.caption))
                    .color(t.muted)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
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
}

pub fn code_block(t: Tokens, source: &str) -> El {
    code_panel(t, "Code").child(syntax_code(t, source))
}

pub(crate) fn syntax_code(t: Tokens, source: &str) -> El {
    code_text(t, source, t.text).spans(rust_spans(t, source))
}

/// Colors the Rust tokens used by the synthetic code and diff fixtures.
pub fn rust_spans(t: Tokens, source: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut chars = source.char_indices().peekable();
    while let Some((start, first)) = chars.next() {
        let color = if first == '/' && chars.next_if(|&(_, ch)| ch == '/').is_some() {
            while chars.next_if(|&(_, ch)| ch != '\n').is_some() {}
            t.muted
        } else if first == '"' {
            for (_, ch) in chars.by_ref() {
                if ch == '"' {
                    break;
                }
            }
            t.code_literal
        } else if first.is_ascii_alphanumeric() || first == '_' {
            while chars
                .next_if(|&(_, ch)| ch.is_ascii_alphanumeric() || ch == '_')
                .is_some()
            {}
            let end = chars.peek().map_or(source.len(), |&(index, _)| index);
            match &source[start..end] {
                "as" | "async" | "await" | "const" | "else" | "enum" | "fn" | "for" | "if"
                | "impl" | "let" | "match" | "mod" | "mut" | "pub" | "ref" | "return"
                | "static" | "struct" | "type" | "use" | "where" => t.code_keyword,
                "bool" | "str" | "u8" | "u32" | "u64" | "usize" => t.code_type,
                "false" | "true" => t.code_literal,
                _ if first.is_ascii_uppercase() => t.code_type,
                _ if first.is_ascii_digit() => t.code_literal,
                _ => continue,
            }
        } else {
            continue;
        };
        let end = chars.peek().map_or(source.len(), |&(index, _)| index);
        spans.push(Span::new(start, end).color(color));
    }
    spans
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
        .fill(t.surface)
        .child(ink(t, title, t.body, 600.0, color))
        .child(caption(t, detail))
}

pub fn status_line(t: Tokens, narrow: bool, model: &str, context: &str, limits: &str) -> El {
    row()
        .key("design-status-line")
        .role("status")
        .label("Session status")
        .w_full()
        .gap(if narrow { t.compact } else { t.gap })
        .child(ink(t, model, t.caption, 600.0, t.text))
        .child(caption(t, context).shrink())
        .child(caption(t, limits).shrink())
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
