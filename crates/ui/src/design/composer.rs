use rune::{El, HasPopup, Key, KeyEvent, Mods, TextEdit, Tx, auto_grow, col, row, text_input};

use crate::State;
use crate::components::{button, caption, label, popover};
use crate::tokens::Tokens;

use super::{Fixture, Screen};

const EDITOR: &str = "design-composer";
const COMMANDS: &str = "design-commands-menu";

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
        .placeholder("Message or / for commands", t.muted)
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
    let commands = button(t, "design-commands-trigger", "Commands")
        .has_popup(HasPopup::Menu)
        .controls(COMMANDS)
        .expanded(fixture.commands || showcase)
        .on_press_tx(move |state: &mut State, tx| {
            if let Some(fixture) = &mut state.design {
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
    let send = button(t, "design-send", "Send");
    let send = if can_send {
        send.fill(t.selected).on_press_tx(submit)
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
                .padding(t.gap)
                .gap(t.gap)
                .fill(t.surface)
                .border(1.0, t.border)
                .radius(t.radius)
                .child(auto_grow(field, 2, 5))
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .gap(t.gap)
                        .justify_between()
                        .child(
                            row()
                                .gap(t.compact)
                                .child(
                                    button(t, "design-attach", "Attach")
                                        .disabled(true)
                                        .description("Attachments are unavailable in the fixture."),
                                )
                                .child(commands),
                        )
                        .child(send),
                ),
        )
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
