//! Shared R1U desktop shell chrome: title bar, session items, sidebar nav, header, and status bar.

use rune::{ChromeInsets, Color, Current, El, Icon, col, el, icon, row, text};

use crate::components::{
    AgentBrand, SessionActivity, activity_icon, agent_badge, caption, icon_button,
};
use crate::icons::{FOLDER, LENS, RING, SIDEBAR, SIDEBAR_OPEN};
use crate::tokens::Tokens;

pub struct SessionItemProps<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub brand: AgentBrand,
    pub activity: SessionActivity,
    pub selected: bool,
    pub tab: bool,
}

pub fn session_item(t: Tokens, props: SessionItemProps<'_>) -> El {
    render_session_item(t, props, None)
}

pub fn sidebar_session_item(t: Tokens, props: SessionItemProps<'_>, child: bool) -> El {
    render_session_item(t, props, Some(child))
}

fn render_session_item(t: Tokens, props: SessionItemProps<'_>, sidebar_child: Option<bool>) -> El {
    let fill = if props.selected {
        t.surface
    } else {
        Color::TRANSPARENT
    };
    let (weight, title_color, hover_fill, activity_tokens) = match sidebar_child {
        Some(child) => (
            400.0,
            if child { t.muted } else { t.text },
            fill,
            Tokens {
                working: t.muted,
                text: t.muted,
                ..t
            },
        ),
        None => (
            if props.selected { 600.0 } else { 450.0 },
            if props.selected { t.text } else { t.muted },
            t.selected,
            t,
        ),
    };
    let mut item = row()
        .key(props.key)
        .role(if props.tab { "tab" } else { "button" })
        .label(props.title)
        .description(props.description)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .center_y()
        .gap(t.gap)
        .px(t.gap)
        .py(t.compact)
        .min_w(0.0)
        .radius(t.radius)
        .hover_fill(hover_fill)
        .fill(fill)
        .child(agent_badge(t, props.brand))
        .child(
            text(props.title)
                .font(t.ui_font(t.body, weight))
                .color(title_color)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(activity_icon(activity_tokens, props.activity))
        .children((props.selected && !props.tab).then(|| {
            el().key("selected-session-marker")
                .pin(Some(0.0), Some(8.0), None, Some(8.0))
                .w(2.0)
                .radius(1.0)
                .fill(t.focus)
                .a11y_hidden()
        }));
    if props.selected {
        item = item.current(Current::Page);
    }
    if props.tab {
        item.w(164.0).min_h(t.control_height).shrink()
    } else {
        item.w_full()
            .h(t.session_row_height)
            .px(if sidebar_child.is_some() {
                t.gap
            } else {
                t.padding
            })
            .radius(9.0)
    }
}

pub fn sidebar_toggle(t: Tokens, key: &str, open: bool) -> El {
    let label = if open { "Hide sidebar" } else { "Show sidebar" };
    icon_button(t, key, label, if open { &SIDEBAR_OPEN } else { &SIDEBAR })
        .size(36.0, 32.0)
        .fill(t.surface)
        .expanded(open)
        .help(label)
}

#[allow(clippy::too_many_arguments)]
pub fn titlebar_frame(
    t: Tokens,
    key: &str,
    narrow: bool,
    insets: ChromeInsets,
    sidebar_btn: El,
    views_btn: El,
    search_btn: El,
    tabs: El,
    new_tab: Option<El>,
    trailing: Vec<El>,
) -> El {
    let mut bar = row()
        .key(key)
        .role("toolbar")
        .label("Agent Lens title bar")
        .w_full()
        .h(t.titlebar_height)
        .center_y()
        .pl(t.padding + insets.leading)
        .pr(insets.trailing + if trailing.is_empty() { 0.0 } else { t.gap })
        .gap(t.compact)
        .window_drag()
        .child(sidebar_btn)
        .child(views_btn)
        .child(search_btn);
    if !narrow {
        bar = bar.child(icon(&LENS, 18.0).color(t.muted).a11y_hidden());
    }
    bar = bar.child(tabs);
    if !narrow {
        if let Some(new_tab) = new_tab {
            bar = bar.child(new_tab);
        }
        bar = bar.child(el().grow(1.0));
    }
    for action in trailing {
        bar = bar.child(action);
    }
    bar
}

pub fn sidebar_nav(t: Tokens, key: &str, title: &str, glyph: &'static Icon) -> El {
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .w_full()
        .h(t.control_height)
        .px(t.gap)
        .gap(t.gap)
        .center_y()
        .radius(t.radius)
        .hover_fill(t.selected)
        .child(icon(glyph, 15.0).color(t.muted).a11y_hidden())
        .child(text(title).font(t.ui_font(13.0, 450.0)).color(t.muted))
}

pub fn sidebar_section_heading(t: Tokens, title: &str) -> El {
    text(title)
        .font(t.ui_font(11.0, 550.0).tracking(0.7))
        .color(t.muted)
        .px(t.padding)
        .pb(t.compact)
        .role("heading")
        .level(2)
}

#[allow(clippy::too_many_arguments)]
pub fn session_header(
    t: Tokens,
    narrow: bool,
    key: &str,
    brand: Option<AgentBrand>,
    project: &str,
    title: &str,
    title_key: Option<&str>,
    token_count: &str,
    extra_actions: Vec<El>,
    split_btn: Option<El>,
) -> El {
    let mut heading_text = text(title)
        .font(t.ui_font(t.body, 600.0))
        .color(t.text)
        .min_w(0.0)
        .grow(1.0)
        .truncate();
    if let Some(k) = title_key {
        heading_text = heading_text.key(k).focusable(true);
    }
    let mut header = row()
        .key(key)
        .role("banner")
        .w_full()
        .h(48.0)
        .px(if narrow { t.padding } else { t.padding + 4.0 })
        .gap(t.gap)
        .center_y()
        .children(brand.map(|b| agent_badge(t, b)));
    if !project.is_empty() {
        header = header
            .child(caption(t, project).nowrap())
            .child(caption(t, "/").a11y_hidden());
    }
    header = header.child(heading_text);
    for action in extra_actions {
        header = header.child(action);
    }
    if !token_count.is_empty() {
        header = header.child(
            row()
                .role("status")
                .label(format!("{token_count} tokens"))
                .center_y()
                .gap(t.compact)
                .child(icon(&RING, 15.0).color(t.muted).a11y_hidden())
                .child(caption(t, format!("{token_count} tokens")).nowrap()),
        );
    }
    if let Some(split_btn) = split_btn {
        header = header.child(split_btn);
    }
    header
}

pub fn status_bar(
    t: Tokens,
    narrow: bool,
    key: &str,
    folder_text: &str,
    agent_name: &str,
    status_text: &str,
    trailing: Vec<El>,
) -> El {
    let mut bar = row()
        .key(key)
        .role("status")
        .label("Session status")
        .w_full()
        .h(26.0)
        .gap(t.gap)
        .px(t.padding)
        .center_y()
        .child(icon(&FOLDER, 13.0).color(t.muted).a11y_hidden())
        .child(caption(t, folder_text).grow(1.0).min_w(0.0).truncate());
    if !narrow && !agent_name.is_empty() {
        bar = bar.child(caption(t, agent_name).nowrap());
    }
    bar = bar
        .child(el().size(5.0, 5.0).radius(2.5).fill(t.muted).a11y_hidden())
        .child(caption(t, status_text).nowrap());
    for item in trailing {
        bar = bar.child(item);
    }
    bar
}

pub fn drawer_container(t: Tokens, key: &str, label: &str, content: El) -> El {
    col()
        .key(key)
        .role("dialog")
        .label(label)
        .w(t.sidebar_width + t.section)
        .pin(
            Some(t.pane_gap),
            Some(t.titlebar_height),
            None,
            Some(t.pane_gap),
        )
        .fill(t.panel)
        .clip_rounded(t.pane_radius)
        .child(content)
}
