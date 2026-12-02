//! Shared vector glyphs for the Agent Lens desktop UI.

use rune::Icon;

macro_rules! glyph {
    ($name:ident, $body:literal) => {
        pub static $name: Icon = Icon {
            name: stringify!($name),
            view: 16.0,
            body: $body,
        };
    };
}

glyph!(
    SIDEBAR,
    r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1" fill="none" stroke="currentColor" stroke-width="1.2"/><path d="M6 2.5v11" stroke="currentColor" stroke-width="1.2"/>"#
);
glyph!(
    SIDEBAR_OPEN,
    r#"<rect x="1.5" y="2.5" width="13" height="11" rx="1" fill="none" stroke="currentColor" stroke-width="1.2"/><path d="M2 3h4v10H2z" fill="currentColor"/>"#
);
glyph!(
    ATTENTION,
    r#"<path d="M8 1.7 14.3 8 8 14.3 1.7 8zM8 5v3.5m0 2v.4" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    LAYERS,
    r#"<path d="M2 6 8 3l6 3-6 3zM2 9l6 3 6-3M2 12l6 3 6-3" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#
);
glyph!(
    HOME,
    r#"<path d="M2 7.5 8 2l6 5.5V14H9.5v-4h-3v4H2z" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#
);
glyph!(
    FIND,
    r#"<circle cx="6.5" cy="6.5" r="4" fill="none" stroke="currentColor"/><path d="m10 10 4 4" stroke="currentColor" stroke-linecap="round"/>"#
);
glyph!(
    NEW,
    r#"<path d="M7 3H3v10h10V9M8 8l5-5 1 1-5 5-2 1z" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    PLUS,
    r#"<path d="M8 2.5v11m-5.5-5.5h11" fill="none" stroke="currentColor" stroke-linecap="round"/>"#
);
glyph!(
    CLOSE,
    r#"<path d="m4 4 8 8m0-8-8 8" fill="none" stroke="currentColor" stroke-linecap="round"/>"#
);
glyph!(
    SPLIT,
    r#"<rect x="2" y="3" width="12" height="10" rx="1" fill="none" stroke="currentColor"/><path d="M9.5 3v10" stroke="currentColor"/>"#
);
glyph!(
    RING,
    r#"<circle cx="8" cy="8" r="5.4" fill="none" stroke="currentColor" opacity=".4" stroke-width="1.6"/><path d="M8 2.6a5.4 5.4 0 0 1 5.1 3.7" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>"#
);
glyph!(
    FOLDER,
    r#"<path d="M2 4h4l2 2h6v6H2z" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#
);
glyph!(
    MORE,
    r#"<circle cx="3" cy="8" r="1" fill="currentColor"/><circle cx="8" cy="8" r="1" fill="currentColor"/><circle cx="13" cy="8" r="1" fill="currentColor"/>"#
);
glyph!(
    EYE,
    r#"<path d="M1.5 8s2.4-4 6.5-4 6.5 4 6.5 4-2.4 4-6.5 4-6.5-4-6.5-4Z" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round"/><circle cx="8" cy="8" r="1.8" fill="none" stroke="currentColor" stroke-width="1.2"/>"#
);
glyph!(
    EYE_OFF,
    r#"<path d="M2 2 14 14M6.2 4.3A6.8 6.8 0 0 1 8 4c4.1 0 6.5 4 6.5 4a11 11 0 0 1-2.2 2.6M4 5.4A11.4 11.4 0 0 0 1.5 8s2.4 4 6.5 4c.9 0 1.8-.2 2.5-.5" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    CHANGES,
    r#"<path d="M3.5 4.5h5m-2.5-2.5v5m2 5h5m-9.5 0h.5m6.5-7.5h1" fill="none" stroke="currentColor" stroke-linecap="round"/>"#
);
glyph!(
    TERMINAL,
    r#"<rect x="1.8" y="2.5" width="12.4" height="11" rx="1.3" fill="none" stroke="currentColor"/><path d="m4.5 5.5 2.3 2.3-2.3 2.3m4.1.1h2.8" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    TREE,
    r#"<path d="M3.25 2.25v10.5m0-8h4m-4 6.25h4m1-7.75h4.5v3h-4.5zm0 6.25h4.5v3h-4.5z" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    FILE,
    r#"<path d="M4 2.25h5l3 3v8.5H4zm5 0v3h3M6.2 8h3.6m-3.6 2h3.6" fill="none" stroke="currentColor" stroke-linejoin="round" stroke-linecap="round"/>"#
);
glyph!(
    PREVIOUS,
    r#"<path d="M13 8H3m4-4L3 8l4 4" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    NEXT,
    r#"<path d="M3 8h10m-4-4 4 4-4 4" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    SPLIT_DIFF,
    r#"<rect x="2.25" y="3" width="11.5" height="10" rx="0.8" fill="none" stroke="currentColor"/><path d="M8 3v10" fill="none" stroke="currentColor"/>"#
);
glyph!(
    UNIFIED_DIFF,
    r#"<rect x="2.25" y="3" width="11.5" height="10" rx="0.8" fill="none" stroke="currentColor"/><path d="M2.5 8h11" fill="none" stroke="currentColor"/>"#
);
glyph!(
    COMPOSE_PLUS,
    r#"<path d="M3 8h10M8 3v10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#
);
glyph!(
    MIC,
    r#"<rect x="6" y="2" width="4" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.25"/><path d="M4 8a4 4 0 0 0 8 0M8 12v2" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#
);
glyph!(
    SEND,
    r#"<path d="M8 12.5v-9m-4 4 4-4 4 4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    CHEVRON,
    r#"<path d="m4 6 4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    CHEVRON_RIGHT,
    r#"<path d="m6 4 4 4-4 4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#
);

glyph!(
    USAGE,
    r#"<path d="M2.5 2.5v11h11m-8-3v-3m3 3v-6m3 6V3" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    TASKS,
    r#"<path d="m2 4 1 1 2-2m-3 5 1 1 2-2m-3 5 1 1 2-2m2-7h7M7 8h7m-7 4h7" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    ACCOUNTS,
    r#"<circle cx="8" cy="5" r="2.6" fill="none" stroke="currentColor" stroke-width="1.25"/><path d="M2.5 13.5v-1a4 4 0 0 1 4-4h3a4 4 0 0 1 4 4v1z" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/>"#
);
glyph!(
    SETTINGS,
    r#"<path d="m6.5 2-.4 1.8-1 .6-1.8-.5-1.4 2.4 1.4 1.3v1l-1.4 1.2 1.4 2.4 1.8-.5 1 .6.4 1.7h3l.4-1.7 1-.6 1.8.5 1.4-2.4-1.4-1.2v-1l1.4-1.3-1.4-2.4-1.8.5-1-.6L9.5 2z" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round"/><circle cx="8" cy="8" r="2" fill="none" stroke="currentColor" stroke-width="1.25"/>"#
);

pub static LENS: Icon = Icon::svg(
    "agent-lens-mark",
    include_str!("../../../media/activity.svg"),
);
