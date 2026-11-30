#![forbid(unsafe_code)]

#[path = "features/inspection/mod.rs"]
mod inspection;
#[path = "features/projects/mod.rs"]
mod projects;
#[path = "features/transcript/mod.rs"]
mod transcript;

use std::error::Error;
use std::io;

use agent_lens_runtime::Runtime;
use agent_lens_runtime::observation::{Provider, Root};
use agent_lens_storage::{RetainedState, StoragePaths};
use projects::observer::Worker;
use transcript::Workspace;

fn main() {
    if let Err(error) = launch() {
        eprintln!("Agent Lens: {error}");
        std::process::exit(1);
    }
}

fn launch() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    if let Some(_first) = args.next() {
        #[cfg(feature = "dev-fixtures")]
        {
            if rune::is_headless() {
                rune::text::set_system_fonts(false);
            }
            if _first == "--r1c-launch" {
                let base = std::path::PathBuf::from(
                    args.next()
                        .ok_or("Expected an isolated app storage directory")?,
                );
                let args = args
                    .map(std::ffi::OsString::into_string)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "Invalid Rune argument")?;
                let storage =
                    StoragePaths::new(base.join("config"), base.join("data"), base.join("cache"));
                run_observation(storage, args)?;
                println!(
                    "PASS regular executable joined the observation worker, runtime and storage"
                );
            } else {
                rune::run(agent_lens_ui::app());
            }
            return Ok(());
        }
        #[cfg(not(feature = "dev-fixtures"))]
        {
            eprintln!("Agent Lens: command-line tooling requires the dev-fixtures feature");
            std::process::exit(2);
        }
    }

    run_observation(StoragePaths::local()?, Vec::new())
}

fn run_observation(storage: StoragePaths, args: Vec<String>) -> Result<(), Box<dyn Error>> {
    let app = transcript::shell::native_app().args(args);
    let handle = app.handle();
    let runtime_handle = handle.clone();
    let (runtime, controller, client) =
        Runtime::start_with_storage(move || runtime_handle.wake(), storage)?;
    let window = (|| -> Result<(), Box<dyn Error>> {
        let retained = runtime
            .storage()
            .expect("runtime started with storage")
            .try_retained()?
            .recv()?;
        // Storage recovery is reported by the runtime. Leave observation unconfigured
        // until the persisted approvals can be read successfully.
        let (roots, private) = retained.map_or_else(
            |_| (Vec::new(), true),
            |state| (approved_sources(&state), state.preferences.private_display),
        );
        let worker = Worker::start(roots, Vec::new(), move || handle.wake())?;
        let state = Workspace::new(worker, private).with_runtime(controller, client);
        app.init(move || state).try_run().map_err(Into::into)
    })();
    let settled = runtime.finish()?;
    if !settled.shutdown_complete {
        return Err(io::Error::other("Runtime did not complete shutdown").into());
    }
    window
}

fn approved_sources(state: &RetainedState) -> Vec<Root> {
    let mut sources = Vec::new();
    for profile in &state.profiles {
        let provider = match profile.provider_id.as_str() {
            "claude" | "claude-code" => Provider::Claude,
            "codex" => Provider::Codex,
            _ => continue,
        };
        let Some(root) = state.roots.iter().find(|root| root.id == profile.root_id) else {
            continue;
        };
        sources.push(Root::profile(provider, &profile.id, &root.path));
        if provider == Provider::Codex {
            sources.push(Root::archive(&profile.id, &root.path));
        }
    }
    sources
}
