#![forbid(unsafe_code)]

fn main() {
    if rune::is_headless() {
        rune::text::set_system_fonts(false);
        rune::run(agent_lens_ui::app());
        return;
    }
    if let Err(error) = run_native() {
        eprintln!("Agent Lens: {error}");
        std::process::exit(1);
    }
}

fn run_native() -> Result<(), Box<dyn std::error::Error>> {
    let app = agent_lens_ui::native_app();
    let handle = app.handle();
    let (runtime, controller, client) = agent_lens_runtime::Runtime::start(move || handle.wake())?;
    let window = app
        .init(move || agent_lens_ui::State::with_runtime(controller, client))
        .try_run();
    runtime.finish()?;
    window.map_err(Into::into)
}
