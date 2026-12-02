//! Shared R1U composer frame and read-only R1F composer state.

use rune::{El, HasPopup, col, el, icon, row, text};

use crate::components::{caption, icon_button};
use crate::icons::{CHEVRON, COMPOSE_PLUS, MIC, SEND};
use crate::tokens::Tokens;

pub fn composer_panel(t: Tokens, key: &str, input_area: El, controls_row: El) -> El {
    col()
        .key(key)
        .w_full()
        .padding(t.padding)
        .gap(t.compact)
        .fill(t.surface)
        .radius(t.pane_radius)
        .child(input_area)
        .child(controls_row)
}

pub fn picker_chip(
    t: Tokens,
    key: &str,
    accessible_label: &str,
    title: &str,
    expanded: bool,
    controls: &str,
) -> El {
    let mut chip = row()
        .key(key)
        .role("button")
        .label(accessible_label)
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
        .child(icon(&CHEVRON, 11.0).color(t.muted).a11y_hidden());
    if !controls.is_empty() {
        chip = chip
            .has_popup(HasPopup::Dialog)
            .controls(controls)
            .expanded(expanded);
    }
    chip
}

pub fn send_button(t: Tokens, key: &str, can_send: bool, disabled_reason: &str) -> El {
    let send = el()
        .key(key)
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
    if can_send {
        send
    } else {
        send.disabled(true).description(disabled_reason)
    }
}

/// R1U-styled read-only composer for R1F before R2B enables live sending.
pub fn read_only_composer(
    t: Tokens,
    key_prefix: &str,
    mode_label: &str,
    model_label: &str,
    notice_text: &str,
) -> El {
    let prompt_area = row()
        .key(format!("{key_prefix}-prompt"))
        .role("group")
        .label(notice_text)
        .w_full()
        .min_h(44.0)
        .items_start()
        .child(
            text(notice_text)
                .font(t.ui_font(t.body, 400.0))
                .color(t.muted)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(caption(t, "Read-only").nowrap());

    let controls = row()
        .w_full()
        .min_w(0.0)
        .gap(t.compact)
        .center_y()
        .child(
            icon_button(
                t,
                &format!("{key_prefix}-commands"),
                "Commands",
                &COMPOSE_PLUS,
            )
            .disabled(true)
            .description(notice_text),
        )
        .child(
            picker_chip(
                t,
                &format!("{key_prefix}-mode"),
                &format!("Permission mode: {mode_label}"),
                mode_label,
                false,
                "",
            )
            .disabled(true)
            .description(notice_text),
        )
        .child(
            picker_chip(
                t,
                &format!("{key_prefix}-model"),
                &format!("Model: {model_label}"),
                model_label,
                false,
                "",
            )
            .shrink()
            .min_w(0.0)
            .disabled(true)
            .description(notice_text),
        )
        .child(el().grow(1.0).min_w(0.0))
        .child(
            icon_button(t, &format!("{key_prefix}-dictation"), "Dictate", &MIC)
                .disabled(true)
                .description(notice_text),
        )
        .child(send_button(
            t,
            &format!("{key_prefix}-send"),
            false,
            notice_text,
        ));

    composer_panel(t, &format!("{key_prefix}-panel"), prompt_area, controls)
}
