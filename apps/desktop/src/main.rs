#![forbid(unsafe_code)]

#[path = "features/inspection/mod.rs"]
mod inspection;
#[path = "features/projects/mod.rs"]
mod projects;
#[path = "features/transcript/mod.rs"]
mod transcript;

use std::error::Error;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use agent_lens_runtime::Runtime;
use agent_lens_runtime::profiles::{ProfileRegistry, detected_default_homes_within};
use agent_lens_runtime::signals::SignalSettings;
use agent_lens_runtime::usage::refresh::now_unix_seconds;
use agent_lens_runtime::usage::relay::process_relay_stdin;
use agent_lens_storage::StoragePaths;
use projects::observer::Worker;
use projects::shared::{claude_homes_from_profiles, roots_from_profiles};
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
        if _first == "--claude-relay" {
            return run_claude_relay(args);
        }
        #[cfg(feature = "dev-fixtures")]
        {
            if rune::is_headless() {
                rune::text::set_system_fonts(false);
            }
            if _first == "--r1c-launch" {
                let base = std::path::absolute(
                    args.next()
                        .ok_or("Expected an isolated app storage directory")?,
                )?;
                let mut args = args.peekable();
                let mut projects = Vec::new();
                if args
                    .peek()
                    .is_some_and(|arg| arg == "--r1f-fixture-project")
                {
                    args.next();
                    let expected = base.canonicalize()?.join("repo");
                    let project = base.join("repo").canonicalize()?;
                    if project != expected || !project.is_dir() {
                        return Err("Expected a fixture project directory inside the isolated launch directory".into());
                    }
                    projects.push(project);
                }
                let args = args
                    .map(std::ffi::OsString::into_string)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "Invalid Rune argument")?;
                let storage =
                    StoragePaths::new(base.join("config"), base.join("data"), base.join("cache"));
                run_observation(storage, args, Some(base), projects)?;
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

    run_observation(StoragePaths::local()?, Vec::new(), None, Vec::new())
}

fn run_observation(
    storage: StoragePaths,
    args: Vec<String>,
    isolated_base: Option<PathBuf>,
    projects: Vec<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    let app = transcript::shell::native_app().args(args);
    let handle = app.handle();
    let runtime_handle = handle.clone();
    let (runtime, controller, client) =
        Runtime::start_with_storage(move || runtime_handle.wake(), storage.clone())?;
    let window = (|| -> Result<(), Box<dyn Error>> {
        let writer = runtime.storage().expect("runtime started with storage");
        let retained = writer.try_retained()?.recv()?;
        let shell_retained = writer.try_shell_retained()?.recv()?;
        let shell_storage = (retained.is_ok() && shell_retained.is_ok()).then(|| writer.handle());
        let shell_retained = shell_retained.unwrap_or_default();
        // Storage recovery is reported by the runtime. Leave observation unconfigured
        // until the persisted approvals can be read successfully.
        let (private, profiles) = retained.map_or_else(
            |_| (true, ProfileRegistry::default()),
            |state| {
                (
                    state.preferences.private_display,
                    ProfileRegistry::from_storage(&state, &shell_retained),
                )
            },
        );
        let signal_settings = SignalSettings::from_storage_record(&shell_retained.signal_settings);
        let detected_homes = if profiles.profiles.is_empty() {
            detected_default_homes_within(isolated_base.as_deref())
        } else {
            Vec::new()
        };
        let app_handle = handle.clone();
        let usage_wake = handle.clone();
        let worker = Worker::start(roots_from_profiles(&profiles), projects, move || {
            handle.wake()
        })?;
        inspection::usage::start_worker(
            roots_from_profiles(&profiles),
            claude_homes_from_profiles(&profiles),
            storage,
            &profiles,
            move || usage_wake.wake(),
        );
        let state = Workspace::new(worker, private)
            .with_runtime(controller, client)
            .with_app_handle(app_handle)
            .with_detected_homes(detected_homes)
            .with_isolated_base(isolated_base)
            .with_shell_state(
                profiles,
                signal_settings,
                &shell_retained.context_alert_watermarks,
                shell_storage,
            );
        let run = app.init(move || state).try_run().map_err(Into::into);
        inspection::usage::stop_worker();
        run
    })();
    let settled = runtime.finish()?;
    if !settled.shutdown_complete {
        return Err(io::Error::other("Runtime did not complete shutdown").into());
    }
    window
}

fn run_claude_relay(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<(), Box<dyn Error>> {
    let mut profile = String::from("default");
    let mut snapshot_dir = None;
    let mut prior = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--profile") => {
                if let Some(val) = args.next().and_then(|v| v.into_string().ok()) {
                    profile = val;
                }
            }
            Some("--snapshot-dir") => {
                if let Some(val) = args.next() {
                    snapshot_dir = Some(PathBuf::from(val));
                }
            }
            Some("--chain") => {
                if let Some(val) = args.next().and_then(|v| v.into_string().ok()) {
                    prior = Some(val);
                }
            }
            _ => {}
        }
    }
    let snapshot_dir = snapshot_dir.ok_or("Missing --snapshot-dir for --claude-relay")?;
    let mut stdin_bytes = Vec::new();
    io::stdin()
        .lock()
        .take(64 * 1024)
        .read_to_end(&mut stdin_bytes)?;
    let out = process_relay_stdin(
        &stdin_bytes,
        &profile,
        "local",
        &snapshot_dir,
        prior.as_deref(),
        now_unix_seconds(),
    )?;
    io::stdout().lock().write_all(&out)?;
    Ok(())
}
