use rune::{
    Align, El, HasPopup, Icon, Key, KeyEvent, Mods, Side, TextEdit, Tx, auto_grow, col, el, icon,
    row, text, text_input,
};

use crate::State;
use crate::components::{button, caption, icon_button, label, popover};
use crate::tokens::Tokens;

use super::{Fixture, Screen};

const EDITOR: &str = "design-composer";
const COMMANDS: &str = "design-commands-menu";

static PLUS: Icon = Icon {
    name: "agent-lens-compose-add",
    view: 16.0,
    body: r#"<path d="M3 8h10M8 3v10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/>"#,
};
static MIC: Icon = Icon {
    name: "agent-lens-compose-mic",
    view: 16.0,
    body: r#"<rect x="6" y="2" width="4" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.25"/><path d="M4 8a4 4 0 0 0 8 0M8 12v2" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};
static SEND: Icon = Icon {
    name: "agent-lens-compose-send",
    view: 16.0,
    body: r#"<path d="M8 12.5v-9m-4 4 4-4 4 4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static CHEVRON: Icon = Icon {
    name: "agent-lens-compose-chevron",
    view: 16.0,
    body: r#"<path d="m4 6 4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mode {
    Default,
    AcceptEdits,
    Plan,
    #[default]
    Auto,
    BypassPermissions,
}

impl Mode {
    fn title(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::AcceptEdits => "Accept edits",
            Self::Plan => "Plan",
            Self::Auto => "Auto",
            Self::BypassPermissions => "Bypass permissions",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Model {
    #[default]
    Opus,
    Sonnet,
    Codex,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Effort {
    Low,
    Medium,
    #[default]
    High,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Picker {
    Mode,
    Model,
    Effort,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OptionValue {
    Mode(Mode),
    Model(Model),
    Effort(Effort),
}

#[derive(Clone, Copy)]
struct Choice {
    key: &'static str,
    label: &'static str,
    value: OptionValue,
}

impl Choice {
    const fn new(key: &'static str, label: &'static str, value: OptionValue) -> Self {
        Self { key, label, value }
    }
}

impl Picker {
    fn key(self) -> &'static str {
        match self {
            Self::Mode => "design-mode-picker",
            Self::Model => "design-model-picker",
            Self::Effort => "design-effort-picker",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Mode => "Claude Code permission mode",
            Self::Model => "Model",
            Self::Effort => "Effort",
        }
    }

    fn choices(self) -> &'static [Choice] {
        match self {
            Self::Mode => {
                const {
                    &[
                        Choice::new(
                            "design-mode-default",
                            "default",
                            OptionValue::Mode(Mode::Default),
                        ),
                        Choice::new(
                            "design-mode-accept-edits",
                            "acceptEdits",
                            OptionValue::Mode(Mode::AcceptEdits),
                        ),
                        Choice::new("design-mode-plan", "plan", OptionValue::Mode(Mode::Plan)),
                        Choice::new("design-mode-auto", "auto", OptionValue::Mode(Mode::Auto)),
                        Choice::new(
                            "design-mode-bypass-permissions",
                            "bypassPermissions",
                            OptionValue::Mode(Mode::BypassPermissions),
                        ),
                    ]
                }
            }
            Self::Model => {
                const {
                    &[
                        Choice::new(
                            "design-model-opus",
                            "Anthropic / Claude Opus",
                            OptionValue::Model(Model::Opus),
                        ),
                        Choice::new(
                            "design-model-sonnet",
                            "Anthropic / Claude Sonnet",
                            OptionValue::Model(Model::Sonnet),
                        ),
                        Choice::new(
                            "design-model-codex",
                            "OpenAI / GPT-5 Codex",
                            OptionValue::Model(Model::Codex),
                        ),
                    ]
                }
            }
            Self::Effort => {
                const {
                    &[
                        Choice::new("design-effort-low", "Low", OptionValue::Effort(Effort::Low)),
                        Choice::new(
                            "design-effort-medium",
                            "Medium",
                            OptionValue::Effort(Effort::Medium),
                        ),
                        Choice::new(
                            "design-effort-high",
                            "High",
                            OptionValue::Effort(Effort::High),
                        ),
                    ]
                }
            }
        }
    }

    fn selected(self, fixture: &Fixture) -> Choice {
        let value = match self {
            Self::Mode => OptionValue::Mode(fixture.composer_mode),
            Self::Model => OptionValue::Model(fixture.composer_model),
            Self::Effort => OptionValue::Effort(fixture.composer_effort),
        };
        *self
            .choices()
            .iter()
            .find(|choice| choice.value == value)
            .expect("picker choice")
    }
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Files,
    Usage,
}

impl Command {
    const ALL: [Self; 2] = [Self::Files, Self::Usage];

    fn name(self) -> &'static str {
        match self {
            Self::Files => "/files",
            Self::Usage => "/usage",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Files => "design-command-files",
            Self::Usage => "design-command-usage",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Files => "Inspect files in this conversation",
            Self::Usage => "Inspect tokens and limit windows",
        }
    }
}

pub(super) fn view(t: Tokens, fixture: &Fixture, showcase: bool) -> El {
    let options = available(fixture);
    let field = text_input(&fixture.draft, t.ui_font(t.body, 400.0))
        .key(EDITOR)
        .label("Message")
        .description("Enter to send. Shift+Enter for a new line. Type slash for commands.")
        .placeholder("Ask anything, / for commands, @ for context…", t.muted)
        .color(t.text)
        .caret(t.focus, t.selected)
        .w_full()
        .wrap_anywhere()
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .on_edit(|state: &mut State| &mut state.design.as_mut().expect("fixture composer").draft)
        .on_input_change(|state: &mut State, _| {
            if let Some(fixture) = &mut state.design {
                fixture.commands = query(fixture).starts_with('/');
            }
        })
        .on_input_key(move |state: &mut State, event, tx| {
            state.design.as_ref().is_some_and(|fixture| {
                if (fixture.commands || showcase)
                    && !fixture.draft.is_composing()
                    && plain_key(event, Key::Down)
                    && let Some(first) = available(fixture).next()
                {
                    tx.focus(first.key(), true);
                    return true;
                }
                false
            })
        })
        .on_submit(submit);
    let commands = icon_button(t, "design-commands-trigger", "Add or run a command", &PLUS)
        .has_popup(HasPopup::Menu)
        .controls(COMMANDS)
        .expanded(fixture.commands || showcase)
        .on_press_tx(move |state: &mut State, tx| {
            if let Some(fixture) = &mut state.design {
                fixture.composer_picker = None;
                fixture.commands = showcase || !fixture.commands;
                if fixture.commands
                    && let Some(first) = available(fixture).next()
                {
                    tx.focus_when_shown(first.key(), true);
                } else {
                    tx.focus(EDITOR, true);
                }
            }
        });
    let can_send =
        !query(fixture).is_empty() && (!fixture.commands || options.clone().next().is_some());
    let send = el()
        .key("design-send")
        .role("button")
        .label("Send")
        .focusable(true)
        .press_on_return()
        .size(t.control_height, t.control_height)
        .center()
        .radius(t.control_height / 2.0)
        .fill(if can_send { t.text } else { t.selected })
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.control_height / 2.0)
        .child(
            icon(&SEND, 16.0)
                .color(if can_send { t.inverse } else { t.muted })
                .a11y_hidden(),
        );
    let send = if can_send {
        send.on_press_tx(submit)
    } else {
        send.disabled(true)
            .description("Enter a message to continue.")
    };

    col()
        .w_full()
        .gap(t.gap)
        .on_key_preview(|state: &mut State, event, tx| {
            if let Some(fixture) = &mut state.design
                && fixture.commands
                && !fixture.draft.is_composing()
                && plain_key(event, Key::Escape)
            {
                fixture.commands = false;
                tx.focus(EDITOR, true);
                return true;
            }
            false
        })
        .children((fixture.commands || showcase).then(|| menu(t, options)))
        .child(
            col()
                .key("design-composer-panel")
                .w_full()
                .padding(t.padding)
                .gap(t.compact)
                .fill(t.surface)
                .radius(t.pane_radius)
                .child(auto_grow(field, 2, 5))
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(t.compact)
                        .center_y()
                        .child(commands)
                        .child(picker_button(t, fixture, Picker::Mode))
                        .child(picker_button(t, fixture, Picker::Model).shrink().min_w(0.0))
                        .child(picker_button(t, fixture, Picker::Effort))
                        .child(el().grow(1.0).min_w(0.0))
                        .child(
                            icon_button(t, "design-dictation", "Dictate", &MIC)
                                .disabled(true)
                                .description("Dictation is unavailable in the fixture."),
                        )
                        .child(send),
                ),
        )
        .children(
            fixture
                .composer_picker
                .map(|picker| choices(t, fixture, picker)),
        )
}

fn picker_button(t: Tokens, fixture: &Fixture, picker: Picker) -> El {
    let choice = picker.selected(fixture);
    let title = match choice.value {
        OptionValue::Mode(mode) => mode.title(),
        _ => choice.label,
    };
    row()
        .key(picker.key())
        .role("button")
        .label(format!("{}: {title}", picker.label()))
        .has_popup(HasPopup::Menu)
        .controls("design-composer-choices")
        .expanded(fixture.composer_picker == Some(picker))
        .focusable(true)
        .press_on_return()
        .h(t.control_height)
        .px(t.compact)
        .gap(t.compact)
        .center_y()
        .radius(t.radius)
        .hover_fill(t.selected)
        .focus_ring(t.focus_width, -t.focus_width, t.focus)
        .focus_ring_radius(t.radius)
        .child(
            text(title)
                .font(t.ui_font(13.0, 500.0))
                .color(t.muted)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(icon(&CHEVRON, 11.0).color(t.muted).a11y_hidden())
        .on_press_tx(move |state: &mut State, tx| {
            if let Some(fixture) = &mut state.design {
                fixture.commands = false;
                fixture.composer_picker = Some(picker);
                tx.focus_when_shown(choice.key, true);
            }
        })
}

fn choices(t: Tokens, fixture: &Fixture, picker: Picker) -> El {
    let selected = picker.selected(fixture).value;
    let mut options = col().w_full().gap(t.compact);
    for choice in picker.choices().iter().copied() {
        let active = selected == choice.value;
        options = options.child(
            button(t, choice.key, choice.label)
                .role("menuitemradio")
                .checked(active)
                .w_full()
                .justify_start()
                .fill(if active { t.selected } else { t.surface })
                .on_press_tx(move |state: &mut State, tx| {
                    if let Some(fixture) = &mut state.design {
                        match choice.value {
                            OptionValue::Mode(mode) => fixture.composer_mode = mode,
                            OptionValue::Model(model) => fixture.composer_model = model,
                            OptionValue::Effort(effort) => fixture.composer_effort = effort,
                        }
                        fixture.composer_picker = None;
                        tx.focus(picker.key(), true);
                    }
                }),
        );
    }
    popover(
        t,
        "design-composer-choices",
        picker.label(),
        options.role("menu"),
    )
    .w(match picker {
        Picker::Mode => 228.0,
        Picker::Model => 248.0,
        Picker::Effort => 142.0,
    })
    .anchored_fit(picker.key(), Side::Top, Align::Start, t.gap)
    .modal_tx(true, move |state: &mut State, tx| {
        if let Some(fixture) = &mut state.design {
            fixture.composer_picker = None;
            tx.focus(picker.key(), true);
        }
    })
}

fn menu(t: Tokens, options: impl Iterator<Item = Command>) -> El {
    let options: Vec<_> = options.collect();
    let mut list = col().w_full().gap(t.compact);
    if options.is_empty() {
        list = list.child(caption(t, "No matching commands."));
    }
    for (index, command) in options.iter().copied().enumerate() {
        let previous = index.checked_sub(1).map(|i| options[i].key());
        let next = options.get(index + 1).map(|item| item.key());
        list = list.child(
            row()
                .key(command.key())
                .role("button")
                .label(command.name())
                .description(command.description())
                .focusable(true)
                .press_on_return()
                .focus_ring(t.focus_width, -t.focus_width, t.focus)
                .focus_ring_radius(t.radius)
                .w_full()
                .min_h(t.control_height)
                .center_y()
                .gap(t.gap)
                .padding(t.compact)
                .radius(t.radius)
                .hover_fill(t.selected)
                .child(label(t, command.name()))
                .child(caption(t, command.description()).shrink())
                .on_key(move |_: &mut State, event, tx| {
                    if plain_key(event, Key::Up) {
                        tx.focus(previous.unwrap_or(EDITOR), true);
                        true
                    } else if plain_key(event, Key::Down)
                        && let Some(key) = next
                    {
                        tx.focus(key, true);
                        true
                    } else {
                        false
                    }
                })
                .on_press_tx(move |state: &mut State, tx| {
                    if let Some(fixture) = &mut state.design {
                        accept(fixture, command, tx);
                    }
                }),
        );
    }
    popover(t, COMMANDS, "Slash commands", list)
}

fn query(fixture: &Fixture) -> &str {
    fixture.draft.text.trim()
}

fn available(fixture: &Fixture) -> impl Iterator<Item = Command> + Clone + '_ {
    let prefix = query(fixture);
    Command::ALL
        .into_iter()
        .filter(move |item| !prefix.starts_with('/') || item.name().starts_with(prefix))
}

fn submit(state: &mut State, tx: &mut Tx) {
    let Some(fixture) = &mut state.design else {
        return;
    };
    let first = fixture
        .commands
        .then(|| available(fixture).next())
        .flatten();
    if let Some(command) = first {
        accept(fixture, command, tx);
    } else if !query(fixture).is_empty() && !fixture.commands {
        fixture.sent.push(std::mem::take(&mut fixture.draft.text));
        return_to_composer(fixture, tx);
    }
}

fn accept(fixture: &mut Fixture, command: Command, tx: &mut Tx) {
    fixture.inline = Some(command);
    if query(fixture).starts_with('/') {
        fixture.draft = TextEdit::default();
    }
    return_to_composer(fixture, tx);
}

fn return_to_composer(fixture: &mut Fixture, tx: &mut Tx) {
    fixture.screen = Screen::Chat;
    fixture.commands = false;
    tx.scroll_to_bottom_instant("design-transcript");
    tx.focus_when_shown(EDITOR, true);
}

fn plain_key(event: &KeyEvent, key: Key) -> bool {
    event.key == key && event.mods == Mods::default()
}
