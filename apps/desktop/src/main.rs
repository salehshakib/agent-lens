#![forbid(unsafe_code)]

fn main() {
    if rune::is_headless() {
        rune::text::set_system_fonts(false);
    }
    rune::run(agent_lens_ui::app());
}
