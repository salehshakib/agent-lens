use rune::{
    Align, Anim, Color, Curve, Easing, El, Icon, Key, KeyEvent, Mods, ScrollSpec, Side, Transition,
    Tx, col, el, icon, row, text,
};

use crate::{State, tokens::Tokens};

use super::{EDITOR, plain_key};
use crate::design::{
    Fixture,
    chrome::{self, Agent},
};

pub(super) const PANEL: &str = "design-composer-choices";
const ULTRACODE: &str = "design-ultracode";

macro_rules! glyph {
    ($name:ident, $body:literal) => {
        static $name: Icon = Icon {
            name: stringify!($name),
            view: 16.0,
            body: $body,
        };
    };
}

glyph!(
    HAND,
    r#"<path d="M5 8V5a1 1 0 0 1 2 0v2-4a1 1 0 0 1 2 0v4-3a1 1 0 0 1 2 0v4-2a1 1 0 0 1 2 0v4c0 2.4-1.7 4-4 4H8c-1.6 0-2.8-.8-3.6-2L2.7 9.3a1 1 0 0 1 1.6-1.2L5 9" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    EDIT,
    r#"<path d="m5 4-4 4 4 4m6-8 4 4-4 4M9.5 2.5l-3 11" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    PLAN,
    r#"<path d="M3 2h7l3 3v9H3zm7 0v4h3M5.5 9h5m-5 2h5" fill="none" stroke="currentColor" stroke-linejoin="round" stroke-linecap="round"/>"#
);
glyph!(
    BOLT,
    r#"<path d="m9 1-6 8h4l-1 6 7-9H9z" fill="none" stroke="currentColor" stroke-linejoin="round"/>"#
);
glyph!(
    SHIELD,
    r#"<path d="M8 2 2.5 4v3.5c0 3 2.5 5.3 5.5 6.5 3-1.2 5.5-3.5 5.5-6.5V4zM6 8l1.4 1.4L10 7" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    UNLOCK,
    r#"<rect x="3" y="7" width="10" height="7" rx="1" fill="none" stroke="currentColor"/><path d="M6 7V5a2.5 2.5 0 0 1 5-0.5M8 10v1.5" fill="none" stroke="currentColor" stroke-linecap="round"/>"#
);
glyph!(
    CHECK,
    r#"<path d="m3.5 8 3 3 6-6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#
);
glyph!(
    LEVELS,
    r#"<path d="M3 6v4m3-6v8m4-9v10m3-7v4" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#
);
glyph!(
    ROCKET,
    r#"<path d="M6 10 4 8c1-3 4-5 9-6 0 5-2 8-5 9l-2-1Zm2-4h.1M4 8 2 9l2 1 1 3 2-3m-3 2-2 2" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round"/>"#
);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::design) enum Mode {
    Manual,
    AcceptEdits,
    Plan,
    #[default]
    Auto,
    BypassPermissions,
    Workspace,
    FullAccess,
}

impl Mode {
    const CLAUDE: [Self; 5] = [
        Self::Manual,
        Self::AcceptEdits,
        Self::Plan,
        Self::Auto,
        Self::BypassPermissions,
    ];
    const CODEX: [Self; 2] = [Self::Workspace, Self::FullAccess];

    pub(in crate::design) fn default_for(agent: Agent) -> Self {
        match agent {
            Agent::Claude => Self::Auto,
            Agent::Codex => Self::Workspace,
        }
    }

    fn options(fixture: &Fixture) -> &'static [Self] {
        match fixture.agent() {
            Agent::Claude if fixture.allow_bypass_permissions => &Self::CLAUDE,
            Agent::Claude => &Self::CLAUDE[..4],
            Agent::Codex => &Self::CODEX,
        }
    }

    pub(super) fn title(self) -> &'static str {
        self.row().title
    }

    fn row(self) -> Choice {
        let (key, title, description, icon) = match self {
            Self::Manual => (
                "design-mode-default",
                "Manual",
                "Claude will ask for approval before making each edit",
                &HAND,
            ),
            Self::AcceptEdits => (
                "design-mode-accept-edits",
                "Edit automatically",
                "Claude will edit your selected text or the whole file",
                &EDIT,
            ),
            Self::Plan => (
                "design-mode-plan",
                "Plan",
                "Claude will explore the code and present a plan before editing",
                &PLAN,
            ),
            Self::Auto => (
                "design-mode-auto",
                "Auto",
                "Claude will approve actions that pass a safety check and pause for anything risky",
                &BOLT,
            ),
            Self::BypassPermissions => (
                "design-mode-bypass-permissions",
                "Bypass permissions",
                "Claude will continue without permission prompts",
                &UNLOCK,
            ),
            Self::Workspace => (
                "design-mode-workspace",
                "Workspace write",
                "Codex can write within the workspace. Approval prompts are off.",
                &SHIELD,
            ),
            Self::FullAccess => (
                "design-mode-full-access",
                "Full access",
                "Codex runs without sandboxing or approval prompts.",
                &UNLOCK,
            ),
        };
        Choice {
            key,
            title,
            description,
            icon: Some(icon),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::design) enum Model {
    #[default]
    ClaudeDefault,
    Opus,
    Sonnet,
    Fable,
    Haiku,
    CodexDefault,
    Codex,
}

impl Model {
    const CLAUDE: [Self; 5] = [
        Self::ClaudeDefault,
        Self::Opus,
        Self::Sonnet,
        Self::Fable,
        Self::Haiku,
    ];
    const CODEX: [Self; 2] = [Self::CodexDefault, Self::Codex];

    pub(in crate::design) fn agent(self) -> Agent {
        match self {
            Self::CodexDefault | Self::Codex => Agent::Codex,
            _ => Agent::Claude,
        }
    }

    pub(in crate::design) fn default_for(agent: Agent) -> Self {
        match agent {
            Agent::Claude => Self::ClaudeDefault,
            Agent::Codex => Self::CodexDefault,
        }
    }

    fn options(agent: Agent) -> &'static [Self] {
        match agent {
            Agent::Claude => &Self::CLAUDE,
            Agent::Codex => &Self::CODEX,
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::ClaudeDefault => Self::Opus.row().title,
            Self::CodexDefault => Self::Codex.row().title,
            _ => self.row().title,
        }
    }

    fn row(self) -> Choice {
        let (key, title, description) = match self {
            Self::ClaudeDefault => (
                "design-model-claude-default",
                "Default (recommended)",
                "Opus 5.5 · Best for everyday, complex tasks",
            ),
            Self::Opus => (
                "design-model-opus",
                "Opus 5.5",
                "For complex work and everyday tasks",
            ),
            Self::Sonnet => (
                "design-model-sonnet",
                "Sonnet 5.5",
                "Most efficient for simpler tasks",
            ),
            Self::Fable => (
                "design-model-fable",
                "Fable 5.2",
                "For your toughest challenges",
            ),
            Self::Haiku => (
                "design-model-haiku",
                "Haiku 5.5",
                "Fastest for quick answers",
            ),
            Self::CodexDefault => (
                "design-model-codex-default",
                "Default (recommended)",
                "gpt-6.2-sol · Codex's configured default",
            ),
            Self::Codex => (
                "design-model-codex",
                "gpt-6.2-sol",
                "For complex coding work",
            ),
        };
        Choice {
            key,
            title,
            description,
            icon: None,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::design) enum Effort {
    Low,
    Medium,
    #[default]
    High,
    XHigh,
    Max,
}

impl Effort {
    const ALL: [Self; 5] = [Self::Low, Self::Medium, Self::High, Self::XHigh, Self::Max];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::XHigh => "XHigh",
            Self::Max => "Max",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Low => "design-effort-low",
            Self::Medium => "design-effort-medium",
            Self::High => "design-effort-high",
            Self::XHigh => "design-effort-xhigh",
            Self::Max => "design-effort-max",
        }
    }

    fn adjacent(self, offset: isize) -> Option<Self> {
        let index = self as usize;
        Self::ALL.get(index.checked_add_signed(offset)?).copied()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::design) enum Picker {
    Mode,
    Model,
}

impl Picker {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Mode => "design-mode-picker",
            Self::Model => "design-model-picker",
        }
    }

    pub(super) fn heading(self, agent: Agent) -> &'static str {
        match self {
            Self::Mode if agent == Agent::Codex => "Codex permissions",
            Self::Mode => "Modes",
            Self::Model => "Select a model",
        }
    }

    fn selected_key(self, fixture: &Fixture) -> &'static str {
        match self {
            Self::Mode => fixture.composer_mode.row().key,
            Self::Model => fixture.composer_model.row().key,
        }
    }

    pub(super) fn open(self, state: &mut State, tx: &mut Tx) {
        if let Some(fixture) = &mut state.design {
            fixture.commands = false;
            fixture.composer_picker = Some(self);
            if self == Self::Model {
                fixture
                    .model_thumb
                    .get_or_insert_with(|| rune::Live::new([0.0; 4]));
            }
            let selected = self.selected_key(fixture);
            tx.focus_when_shown(selected, true);
        }
    }
}

#[derive(Clone, Copy)]
struct Choice {
    key: &'static str,
    title: &'static str,
    description: &'static str,
    icon: Option<&'static Icon>,
}

pub(super) fn view(t: Tokens, fixture: &Fixture, picker: Picker) -> El {
    let agent = fixture.agent();
    let title = picker.heading(agent);
    let content = match picker {
        Picker::Mode => mode_list(t, fixture),
        Picker::Model => model_list(t, fixture),
    };
    let mut header = row()
        .w_full()
        .center_y()
        .justify_between()
        .gap(t.gap)
        .px(t.compact)
        .child(
            text(title)
                .font(t.ui_font(t.body, 600.0))
                .color(t.text)
                .role("heading")
                .level(2),
        );
    if picker == Picker::Mode {
        header = header.child(
            row()
                .gap(t.compact)
                .center_y()
                .role("group")
                .label("Shift plus Tab to switch modes")
                .child(keycap(t, "⇧"))
                .child(muted(t, "+"))
                .child(keycap(t, "tab"))
                .child(muted(t, "to switch")),
        );
    }
    let fade = if t.disclosure_seconds > 0.0 {
        Curve::tween(t.disclosure_seconds, Easing::EASE_OUT).into()
    } else {
        Anim::INSTANT
    };
    col()
        .key(PANEL)
        .role("dialog")
        .label(title)
        .w(350.0)
        .gap(t.gap)
        .padding(t.gap)
        .radius(t.pane_radius)
        .fill(t.surface)
        .shadow(t.compact, t.shadow_blur, t.shadow)
        .transition(Transition::opacity())
        .transition_motion(fade, fade)
        .anchored_fit(picker.key(), Side::Top, Align::Start, t.gap)
        .modal_tx(true, move |state: &mut State, tx| close(state, tx, picker))
        .on_key_preview(move |state: &mut State, event, tx| navigate(state, event, tx, picker))
        .child(header)
        .child(content)
        .child(el().w_full().h(1.0).fill(t.border))
        .child(effort_row(t, fixture.composer_effort))
        .children((agent == Agent::Claude).then(|| ultracode_row(t, fixture.composer_ultracode)))
}

fn keycap(t: Tokens, key: &'static str) -> El {
    muted(t, key).px(3.0).radius(3.0).fill(t.selected)
}

fn muted(t: Tokens, value: impl Into<String>) -> El {
    text(value.into())
        .font(t.ui_font(t.caption, 400.0))
        .color(t.muted)
}

fn mode_list(t: Tokens, fixture: &Fixture) -> El {
    col()
        .w_full()
        .gap(2.0)
        .role("radiogroup")
        .label("Permission modes")
        .children(Mode::options(fixture).iter().copied().map(|mode| {
            choice_row(t, mode.row(), fixture.composer_mode == mode, None).on_press_tx(
                move |state: &mut State, tx| {
                    if let Some(fixture) = &mut state.design {
                        fixture.composer_mode = mode;
                    }
                    close(state, tx, Picker::Mode);
                },
            )
        }))
}

fn model_list(t: Tokens, fixture: &Fixture) -> El {
    let groups = model_groups(fixture);
    let viewport = col()
        .key("design-model-list")
        .w_full()
        .h(404.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(t.gap)
        .gap(t.gap)
        .role("radiogroup")
        .label("Models by agent")
        .children(groups.into_iter().map(|agent| {
            let hint =
                (fixture.agent() != agent && fixture.has_messages()).then_some(match agent {
                    Agent::Claude => "Starts a new Claude chat",
                    Agent::Codex => "Starts a new Codex chat",
                });
            col()
                .w_full()
                .gap(2.0)
                .role("group")
                .label(agent.name())
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(t.gap)
                        .px(t.compact)
                        .py(t.compact)
                        .child(chrome::agent_badge(t, agent))
                        .child(muted(t, agent.name()).role("heading").level(3)),
                )
                .children(Model::options(agent).iter().copied().map(|model| {
                    choice_row(t, model.row(), fixture.composer_model == model, hint).on_press_tx(
                        move |state: &mut State, tx| {
                            if let Some(fixture) = &mut state.design {
                                let different_agent = fixture.agent() != model.agent();
                                fixture.select_model(model);
                                if different_agent {
                                    tx.scroll_to_instant("design-transcript", 0.0, 0.0);
                                }
                            }
                            close(state, tx, Picker::Model);
                        },
                    )
                }))
        }));

    let thumb = fixture
        .model_thumb
        .as_ref()
        .expect("model picker scroll thumb");
    let watch = (*thumb).clone();
    let viewport = viewport
        .grow(1.0)
        .min_w(0.0)
        .on_scroll_offset(move |position| {
            let height = position.drawn[1];
            let extent = position.max[1];
            let thumb_height = if extent > 0.0 {
                (height * height / (height + extent)).min(height)
            } else {
                0.0
            };
            let y =
                (height - thumb_height) * (position.offset[1] / extent.max(1.0)).clamp(0.0, 1.0);
            watch.set([0.0, y, 3.0, thumb_height]);
        });
    row().w_full().gap(t.compact).child(viewport).child(
        el().w(3.0)
            .h_full()
            .wheel_scrolls("design-model-list")
            .a11y_hidden()
            .child(
                el().absolute(0.0, 0.0)
                    .live_rect(thumb)
                    .radius(1.5)
                    .fill(t.muted),
            ),
    )
}

fn model_groups(fixture: &Fixture) -> [Agent; 2] {
    match fixture.agent() {
        Agent::Claude => [Agent::Claude, Agent::Codex],
        Agent::Codex => [Agent::Codex, Agent::Claude],
    }
}

fn choice_row(t: Tokens, choice: Choice, active: bool, hint: Option<&'static str>) -> El {
    let ink = if active { t.inverse } else { t.text };
    let description_ink = if active {
        t.picker_description_selected
    } else {
        t.muted
    };
    let focus = if active { t.inverse } else { t.focus };
    let description = if let Some(hint) = hint {
        format!("{} · {hint}", choice.description)
    } else {
        choice.description.to_owned()
    };
    row()
        .key(choice.key)
        .role("radio")
        .label(choice.title)
        .description(description)
        .checked(active)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, focus)
        .focus_ring_radius(t.radius)
        .w_full()
        .min_w(0.0)
        .gap(t.gap)
        .px(t.gap)
        .py(t.compact + 2.0)
        .radius(t.radius)
        .center_y()
        .fill(if active { t.accent } else { Color::TRANSPARENT })
        .hover_fill(if active { t.accent } else { t.selected })
        .children(
            choice
                .icon
                .map(|glyph| icon(glyph, 17.0).color(description_ink).a11y_hidden()),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(choice.title).font(t.ui_font(13.0, 600.0)).color(ink))
                .child(
                    text(choice.description)
                        .key("picker-description")
                        .font(t.ui_font(t.caption, 400.0))
                        .color(description_ink)
                        .min_w(0.0)
                        .wrap_anywhere(),
                )
                .children(hint.map(|hint| muted(t, hint).key("picker-agent-hint"))),
        )
        .child(
            el().size(16.0, 16.0)
                .children(active.then(|| icon(&CHECK, 16.0).color(ink).a11y_hidden())),
        )
}

fn effort_row(t: Tokens, active: Effort) -> El {
    row()
        .w_full()
        .gap(t.gap)
        .px(t.compact)
        .center_y()
        .child(icon(&LEVELS, 16.0).color(t.muted).a11y_hidden())
        .child(
            text(format!("Effort ({})", active.title()))
                .font(t.ui_font(13.0, 500.0))
                .color(t.text)
                .grow(1.0),
        )
        .child(
            row()
                .role("radiogroup")
                .label("Effort")
                .center_y()
                .fill(t.selected)
                .radius(12.0)
                .padding(2.0)
                .children(
                    Effort::ALL
                        .into_iter()
                        .map(|effort| effort_dot(t, effort, active)),
                ),
        )
}

fn effort_dot(t: Tokens, effort: Effort, active: Effort) -> El {
    let selected = effort == active;
    el().key(effort.key())
        .role("radio")
        .label(effort.title())
        .checked(selected)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(11.0)
        .size(21.0, 22.0)
        .center()
        .radius(11.0)
        .hover_fill(t.panel)
        .child(
            if selected {
                el().size(13.0, 13.0).radius(6.5).fill(t.accent)
            } else {
                el().size(5.0, 5.0).radius(2.5).fill(t.muted)
            }
            .a11y_hidden(),
        )
        .on_press_tx(move |state: &mut State, tx| set_effort(state, tx, effort))
        .on_key(move |state: &mut State, event, tx| {
            let offset = match event.key {
                Key::Left if event.mods == Mods::default() => -1,
                Key::Right if event.mods == Mods::default() => 1,
                _ => return false,
            };
            if let Some(next) = effort.adjacent(offset) {
                set_effort(state, tx, next);
            }
            true
        })
}

fn set_effort(state: &mut State, tx: &mut Tx, effort: Effort) {
    if let Some(fixture) = &mut state.design {
        fixture.composer_effort = effort;
        tx.focus(effort.key(), true);
    }
}

fn ultracode_row(t: Tokens, on: bool) -> El {
    row()
        .key(ULTRACODE)
        .role("switch")
        .label("Ultracode")
        .description(if on { "On" } else { "Off" })
        .checked(on)
        .focusable(true)
        .press_on_return()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .w_full()
        .h(t.control_height)
        .px(t.compact)
        .gap(t.gap)
        .center_y()
        .radius(t.radius)
        .hover_fill(t.selected)
        .child(icon(&ROCKET, 16.0).color(t.muted).a11y_hidden())
        .child(
            text("Ultracode")
                .font(t.ui_font(13.0, 500.0))
                .color(t.text)
                .grow(1.0),
        )
        .child(
            row()
                .size(32.0, 18.0)
                .center_y()
                .px(3.0)
                .radius(9.0)
                .fill(if on { t.accent } else { t.selected })
                .children(on.then(|| el().grow(1.0)))
                .child(
                    el().size(12.0, 12.0)
                        .radius(6.0)
                        .fill(if on { t.inverse } else { t.muted }),
                )
                .a11y_hidden(),
        )
        .on_press(toggle_ultracode)
}

fn toggle_ultracode(state: &mut State) {
    if let Some(fixture) = &mut state.design {
        fixture.composer_ultracode = !fixture.composer_ultracode;
    }
}

fn close(state: &mut State, tx: &mut Tx, picker: Picker) {
    if let Some(fixture) = &mut state.design {
        fixture.composer_picker = None;
        tx.focus_when_shown(picker.key(), true);
    }
}

pub(super) fn cycle_mode(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Tab
        || event.mods
            != (Mods {
                shift: true,
                ..Mods::default()
            })
    {
        return false;
    }
    let Some(fixture) = &mut state.design else {
        return false;
    };
    let open = fixture.composer_picker == Some(Picker::Mode);
    if fixture.draft.is_composing()
        || (!open
            && (fixture.composer_picker.is_some()
                || !matches!(tx.focused(), Some(EDITOR | "design-mode-picker"))))
    {
        return false;
    }
    let options = Mode::options(fixture);
    let next = options
        .iter()
        .position(|mode| *mode == fixture.composer_mode)
        .map_or(0, |index| (index + 1) % options.len());
    fixture.composer_mode = options[next];
    if open {
        tx.focus_when_shown(fixture.composer_mode.row().key, true);
    }
    true
}

fn navigate(state: &mut State, event: &KeyEvent, tx: &mut Tx, picker: Picker) -> bool {
    if picker == Picker::Mode && cycle_mode(state, event, tx) {
        return true;
    }
    let delta = if plain_key(event, Key::Up) {
        -1
    } else if plain_key(event, Key::Down) {
        1
    } else {
        return false;
    };
    let Some(fixture) = &state.design else {
        return false;
    };
    let mut keys: Vec<_> = match picker {
        Picker::Mode => Mode::options(fixture)
            .iter()
            .map(|mode| mode.row().key)
            .collect(),
        Picker::Model => model_groups(fixture)
            .into_iter()
            .flat_map(Model::options)
            .map(|model| model.row().key)
            .collect(),
    };
    let effort = fixture.composer_effort.key();
    keys.push(effort);
    if fixture.agent() == Agent::Claude {
        keys.push(ULTRACODE);
    }
    let focused = tx.focused();
    let current = if Effort::ALL
        .into_iter()
        .any(|item| focused == Some(item.key()))
    {
        Some(effort)
    } else {
        focused
    };
    let Some(next) = keys
        .iter()
        .position(|key| current == Some(*key))
        .and_then(|index| index.checked_add_signed(delta))
        .and_then(|index| keys.get(index))
    else {
        return true;
    };
    tx.focus(*next, true);
    if picker == Picker::Model {
        tx.scroll_into_view(*next);
    }
    true
}
