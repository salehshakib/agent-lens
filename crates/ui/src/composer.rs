use rune::{El, Key, KeyEvent, Mods, TextStyle, Tx, auto_grow, col, row, text_input};

use crate::State;
use crate::style::{ACCENT, BORDER, MUTED, PANEL, SURFACE, TEXT, button, label};

pub(super) const FILES_COMMAND: &str = "/files";
const FILES_OPTION: &str = "slash-files";

pub(super) fn composer(state: &State) -> El {
    let field = text_input(&state.draft, TextStyle::new(15.0, 400.0))
        .key("composer")
        .label("Message")
        .description("Enter to send. Shift+Enter for a new line. Type slash for commands.")
        .placeholder("Message or / for commands", MUTED)
        .color(TEXT)
        .caret(ACCENT, ACCENT.alpha(0.32))
        .wrap_anywhere()
        .w_full()
        .no_focus_ring()
        .on_edit(|state: &mut State| &mut state.draft)
        .on_input_change(update_commands)
        .on_input_key(|state: &mut State, event, tx| {
            if state.slash_menu && !state.draft.is_composing() && plain_key(event, Key::Down) {
                tx.focus(FILES_OPTION, true);
                return true;
            }
            false
        })
        .on_submit(State::submit);

    let commands = button("slash-trigger", "/ Commands")
        .label("Commands")
        .expanded(state.slash_menu)
        .controls("slash-menu")
        .on_press_tx(|state: &mut State, tx| {
            if state.slash_menu {
                dismiss_commands(state, tx);
            } else {
                state.show_slash();
                tx.focus_when_shown(FILES_OPTION, true);
            }
        });

    let can_send = !state.draft.text.trim().is_empty() || state.slash_menu;
    let send = button(
        "send",
        if state.slash_menu {
            "Run command"
        } else {
            "Send"
        },
    );
    let send = if can_send {
        send.fill(ACCENT.alpha(0.18)).on_press_tx(State::submit)
    } else {
        send.opacity(0.55).disabled(true)
    };

    let editor = col()
        .key("composer-box")
        .w_full()
        .gap(12.0)
        .padding(12.0)
        .radius(12.0)
        .fill(SURFACE)
        .border(1.0, BORDER)
        .focus_ring_for("composer", 1.0, 0.0, ACCENT)
        .focus_ring_radius(12.0)
        .child(auto_grow(field, 2, 5))
        .child(
            row()
                .w_full()
                .center_y()
                .justify_between()
                .gap(8.0)
                .child(commands)
                .child(send),
        );

    let mut area = col().key("composer-area").w_full().gap(8.0).on_key_preview(
        |state: &mut State, event, tx| {
            if state.slash_menu && plain_key(event, Key::Escape) {
                dismiss_commands(state, tx);
                return true;
            }
            false
        },
    );
    if state.slash_menu {
        area = area.child(command_menu());
    }
    area.child(editor)
}

fn update_commands(state: &mut State, _: &mut Tx) {
    let query = state.draft.text.trim_start();
    state.slash_menu = is_files_query(query);
}

pub(super) fn is_files_query(query: &str) -> bool {
    query.starts_with('/') && FILES_COMMAND.starts_with(query.trim_end())
}

fn dismiss_commands(state: &mut State, tx: &mut Tx) {
    state.slash_menu = false;
    state.focus_composer(tx);
}

fn plain_key(event: &KeyEvent, key: Key) -> bool {
    event.key == key && event.mods == Mods::default()
}

fn command_menu() -> El {
    col()
        .key("slash-menu")
        .role("group")
        .label("Slash commands")
        .w_full()
        .padding(4.0)
        .radius(10.0)
        .fill(PANEL)
        .border(1.0, BORDER)
        .child(
            row()
                .key(FILES_OPTION)
                .role("button")
                .label("/files")
                .description("List files in this conversation")
                .focusable(true)
                .press_on_return()
                .focus_ring(1.0, -1.0, ACCENT)
                .w_full()
                .center_y()
                .gap(12.0)
                .padding(10.0)
                .radius(7.0)
                .fill(SURFACE)
                .hover_fill(ACCENT.alpha(0.13))
                .on_press_tx(State::open_card)
                .on_key(|state: &mut State, event, tx| {
                    if plain_key(event, Key::Up) {
                        state.focus_composer(tx);
                        return true;
                    }
                    false
                })
                .child(label(FILES_COMMAND, 14.0, ACCENT))
                .child(label("List files in this conversation", 13.0, MUTED).wrap()),
        )
}

pub(super) fn slash_card() -> El {
    col()
        .key("slash-card")
        .role("group")
        .label("Files in this conversation")
        .w_full()
        .gap(8.0)
        .padding(14.0)
        .radius(10.0)
        .fill(PANEL)
        .border(1.0, BORDER)
        .child(label("Files", 16.0, TEXT).role("heading").level(2))
        .child(file_row("src/export.rs", "Edited"))
        .child(file_row("tests/export_flow.rs", "Read"))
}

fn file_row(path: &'static str, activity: &'static str) -> El {
    row()
        .w_full()
        .center_y()
        .gap(8.0)
        .px(10.0)
        .py(7.0)
        .radius(5.0)
        .fill(SURFACE)
        .child(
            label(path, 13.0, TEXT)
                .grow(1.0)
                .min_w(0.0)
                .wrap_anywhere()
                .selectable(true),
        )
        .child(label(activity, 12.0, MUTED))
}
