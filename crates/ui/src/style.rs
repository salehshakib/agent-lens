use rune::{Color, El, TextStyle, row, text};

// Rune's Color channels are linear sRGB.
pub(super) const BG: Color = linear(0.00700, 0.00857, 0.00972);
pub(super) const PANEL: Color = linear(0.01096, 0.01298, 0.01600);
pub(super) const SURFACE: Color = linear(0.01850, 0.02315, 0.02843);
pub(super) const BORDER: Color = linear(0.03434, 0.04519, 0.05448);
pub(super) const TEXT: Color = linear(0.84687, 0.87137, 0.85499);
pub(super) const MUTED: Color = linear(0.35640, 0.39676, 0.41789);
pub(super) const ACCENT: Color = linear(0.35153, 0.76052, 0.56471);

const fn linear(r: f32, g: f32, b: f32) -> Color {
    Color { r, g, b, a: 1.0 }
}

pub(super) fn label(value: impl Into<String>, size: f32, color: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, 400.0))
        .color(color)
}

pub(super) fn button(key: &'static str, title: &'static str) -> El {
    row()
        .key(key)
        .role("button")
        .label(title)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, ACCENT)
        .h(36.0)
        .px(11.0)
        .center()
        .radius(6.0)
        .fill(SURFACE)
        .hover_fill(BORDER)
        .border(1.0, BORDER)
        .child(label(title, 13.0, TEXT))
}
