use rune::{Color, Family, TextStyle, color::hex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
    HighContrast,
}

/// Color, type, and dimensions shared by the R1U surfaces.
#[derive(Clone, Copy)]
pub struct Tokens {
    pub canvas: Color,
    pub panel: Color,
    pub surface: Color,
    pub selected: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub focus: Color,
    pub tool: Color,
    pub working: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub addition: Color,
    pub removal: Color,
    pub added_row: Color,
    pub removed_row: Color,
    pub code_keyword: Color,
    pub code_literal: Color,
    pub code_type: Color,
    pub inverse: Color,
    pub picker_description_selected: Color,
    pub claude_badge: Color,
    pub codex_badge: Color,
    pub compact: f32,
    pub gap: f32,
    pub padding: f32,
    pub section: f32,
    pub radius: f32,
    pub pane_radius: f32,
    pub pane_gap: f32,
    pub titlebar_height: f32,
    pub focus_width: f32,
    pub shadow: Color,
    pub shadow_blur: f32,
    pub sidebar_width: f32,
    pub space_lg: f32,
    pub session_row_height: f32,
    pub reading_width: f32,
    pub caption: f32,
    pub body: f32,
    pub heading: f32,
    pub title: f32,
    pub control_height: f32,
    pub disclosure_seconds: f32,
}

impl Tokens {
    pub fn new(theme: Theme, reduced_motion: bool) -> Self {
        let [
            canvas,
            panel,
            surface,
            selected,
            border,
            text,
            muted,
            accent,
        ] = match theme {
            Theme::Light => [
                "#F7F7F7", "#FDFDFD", "#F2F2F2", "#E8E8E8", "#DADADA", "#171717", "#616161",
                "#2449B8",
            ],
            Theme::Dark => [
                "#0A0A0A", "#171717", "#222222", "#2D2D2D", "#343434", "#F5F5F5", "#A4A4A4",
                "#9BB5FF",
            ],
            Theme::HighContrast => [
                "#000000", "#0B0B0B", "#161616", "#292929", "#A6A6A6", "#FFFFFF", "#DDDDDD",
                "#A8C7FF",
            ],
        }
        .map(color);
        let [tool, working, success, warning, error] = match theme {
            Theme::Light => ["#365273", "#2449B8", "#175F35", "#745308", "#9A2631"],
            Theme::Dark => ["#A5BAE0", "#9BB5FF", "#74D995", "#F2CA72", "#FF9FA5"],
            Theme::HighContrast => ["#AFCFFF", "#A8C7FF", "#93FFB4", "#FFF099", "#FFBBC4"],
        }
        .map(color);
        let [
            added_row,
            removed_row,
            code_keyword,
            code_literal,
            code_type,
            inverse,
        ] = match theme {
            Theme::Light => [
                "#EAF4EC", "#FAEEEE", "#A51E64", "#175F35", "#5332B1", "#FFFFFF",
            ],
            Theme::Dark => [
                "#18271D", "#2E1D1D", "#F59AC8", "#8ADEA7", "#BAAEFF", "#171717",
            ],
            Theme::HighContrast => [
                "#112618", "#341C1C", "#FFB9DB", "#A4FFC2", "#D6C7FF", "#000000",
            ],
        }
        .map(color);

        let contrast = theme == Theme::HighContrast;
        Self {
            canvas,
            panel,
            surface,
            selected,
            border,
            text,
            muted,
            accent,
            focus: if contrast { color("#FFF46B") } else { accent },
            tool,
            working,
            success,
            warning,
            error,
            addition: success,
            removal: error,
            added_row,
            removed_row,
            code_keyword,
            code_literal,
            code_type,
            inverse,
            picker_description_selected: color(match theme {
                Theme::Light => "#E2EAFF",
                Theme::Dark => "#293650",
                Theme::HighContrast => "#14203A",
            }),
            claude_badge: color("#A62557"),
            codex_badge: color("#0D6979"),
            compact: 4.0,
            gap: 8.0,
            padding: 12.0,
            section: 24.0,
            radius: 6.0,
            pane_radius: 12.0,
            pane_gap: 8.0,
            titlebar_height: 44.0,
            focus_width: if contrast { 3.0 } else { 2.0 },
            shadow: Color::BLACK.alpha(if contrast { 0.0 } else { 0.20 }),
            shadow_blur: if contrast { 0.0 } else { 16.0 },
            sidebar_width: 242.0,
            space_lg: 16.0,
            session_row_height: 38.0,
            reading_width: 696.0,
            caption: 12.0,
            body: 14.0,
            heading: 15.0,
            title: 17.0,
            control_height: 28.0,
            disclosure_seconds: if reduced_motion { 0.0 } else { 0.15 },
        }
    }

    pub fn ui_font(self, size: f32, weight: f32) -> TextStyle {
        TextStyle::new(size, weight).lh((size * 1.45).round())
    }

    pub fn mono_font(self, size: f32) -> TextStyle {
        TextStyle::new(size, 400.0).family(Family::Mono).lh(20.0)
    }
}

fn color(value: &str) -> Color {
    hex(value).expect("design token must be valid sRGB hex")
}
