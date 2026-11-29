#![forbid(unsafe_code)]

fn main() {
    let has_arguments = std::env::args_os().nth(1).is_some();
    #[cfg(feature = "dev-fixtures")]
    if has_arguments {
        if rune::is_headless() {
            rune::text::set_system_fonts(false);
        }
        rune::run(agent_lens_ui::app());
        return;
    }
    #[cfg(not(feature = "dev-fixtures"))]
    if has_arguments {
        eprintln!("Agent Lens: command-line tooling requires the dev-fixtures feature");
        std::process::exit(2);
    }

    if let Err(error) = run_native() {
        eprintln!("Agent Lens: {error}");
        std::process::exit(1);
    }
}

fn run_native() -> Result<(), Box<dyn std::error::Error>> {
    let storage = agent_lens_storage::StoragePaths::local()?;
    let app = agent_lens_ui::native_app().args([]);
    let handle = app.handle();
    let (runtime, controller, client) =
        agent_lens_runtime::Runtime::start_with_storage(move || handle.wake(), storage)?;
    let window = app
        .init(move || agent_lens_ui::State::with_runtime(controller, client))
        .try_run();
    runtime.finish()?;
    window.map_err(Into::into)
}
