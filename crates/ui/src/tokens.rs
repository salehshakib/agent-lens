use rune::{Color, Family, TextStyle, color::hex};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Workbench,
    Thread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
    HighContrast,
}

/// Semantic colors and dimensions shared by all design surfaces.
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
    pub compact: f32,
    pub gap: f32,
    pub padding: f32,
    pub section: f32,
    pub radius: f32,
    pub focus_width: f32,
    pub shadow: Color,
    pub shadow_blur: f32,
    pub sidebar_width: f32,
    pub reading_width: f32,
    pub caption: f32,
    pub body: f32,
    pub heading: f32,
    pub title: f32,
    pub control_height: f32,
    pub disclosure_seconds: f32,
}

impl Tokens {
    pub fn new(direction: Direction, theme: Theme, reduced_motion: bool) -> Self {
        let [
            canvas,
            panel,
            surface,
            selected,
            border,
            text,
            muted,
            accent,
        ] = match (direction, theme) {
            (Direction::Workbench, Theme::Light) => [
                "#F5F6FA", "#EAEDF6", "#FFFFFF", "#DDE4FA", "#8A96B3", "#171F31", "#46536D",
                "#3646A1",
            ],
            (Direction::Workbench, Theme::Dark) => [
                "#131822", "#1B2230", "#232C3D", "#2D3750", "#596782", "#EDF0F9", "#B6C2D9",
                "#B8C4FF",
            ],
            (Direction::Thread, Theme::Light) => [
                "#FBF7F5", "#F2E9E9", "#FFFCFA", "#F4DFE9", "#A590A1", "#302634", "#605063",
                "#773456",
            ],
            (Direction::Thread, Theme::Dark) => [
                "#1B1720", "#271D2B", "#302537", "#432D45", "#826A84", "#F8EEF2", "#D5BACD",
                "#F5ACD1",
            ],
            (_, Theme::HighContrast) => [
                "#000000", "#080808", "#101010", "#202020", "#FFFFFF", "#FFFFFF", "#F0F0F0",
                "#8FFFF9",
            ],
        }
        .map(color);
        let [tool, working, success, warning, error] = match theme {
            Theme::Light => ["#324980", "#3D4188", "#21593F", "#674013", "#882D43"],
            Theme::Dark => ["#B0C5EF", "#C5B9FF", "#9BE0B5", "#F3CE8C", "#FFA8AE"],
            Theme::HighContrast => ["#AFCFFF", "#E7CBFF", "#93FFB4", "#FFF099", "#FFBBC4"],
        }
        .map(color);

        let thread = direction == Direction::Thread;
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
            compact: if thread { 6.0 } else { 4.0 },
            gap: if thread { 10.0 } else { 8.0 },
            padding: if thread { 16.0 } else { 12.0 },
            section: if thread { 26.0 } else { 20.0 },
            radius: if thread { 12.0 } else { 4.0 },
            focus_width: if contrast { 3.0 } else { 2.0 },
            shadow: Color::BLACK.alpha(if contrast { 0.0 } else { 0.24 }),
            shadow_blur: if contrast {
                0.0
            } else if thread {
                26.0
            } else {
                14.0
            },
            sidebar_width: if thread { 252.0 } else { 216.0 },
            reading_width: if thread { 728.0 } else { 676.0 },
            caption: 12.0,
            body: if thread { 15.0 } else { 14.0 },
            heading: if thread { 17.0 } else { 16.0 },
            title: if thread { 23.0 } else { 20.0 },
            control_height: if thread { 36.0 } else { 32.0 },
            disclosure_seconds: if reduced_motion {
                0.0
            } else if thread {
                0.16
            } else {
                0.12
            },
        }
    }

    pub fn ui_font(self, size: f32, weight: f32) -> TextStyle {
        TextStyle::new(size, weight)
    }

    pub fn mono_font(self, size: f32) -> TextStyle {
        TextStyle::new(size, 400.0).family(Family::SystemMono)
    }
}

fn color(value: &str) -> Color {
    hex(value).expect("design token must be valid sRGB hex")
}
