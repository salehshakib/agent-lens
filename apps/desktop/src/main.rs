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
use agent_lens_runtime::observation::{Provider, Root};
use agent_lens_runtime::profiles::ProfileRegistry;
use agent_lens_runtime::signals::SignalSettings;
use agent_lens_runtime::usage::ConfiguredClaudeHome;
use agent_lens_runtime::usage::refresh::now_unix_seconds;
use agent_lens_runtime::usage::relay::process_relay_stdin;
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
        if _first == "--claude-relay" {
            return run_claude_relay(args);
        }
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
        Runtime::start_with_storage(move || runtime_handle.wake(), storage.clone())?;
    let window = (|| -> Result<(), Box<dyn Error>> {
        let writer = runtime.storage().expect("runtime started with storage");
        let retained = writer.try_retained()?.recv()?;
        let shell_retained = writer.try_shell_retained()?.recv()?;
        let shell_storage = (retained.is_ok() && shell_retained.is_ok()).then(|| writer.handle());
        let shell_retained = shell_retained.unwrap_or_default();
        // Storage recovery is reported by the runtime. Leave observation unconfigured
        // until the persisted approvals can be read successfully.
        let (roots, usage_roots, claude_homes, private, profiles) = retained.map_or_else(
            |_| {
                (
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    true,
                    ProfileRegistry::default(),
                )
            },
            |state| {
                let profiles = ProfileRegistry::from_storage(&state, &shell_retained);
                (
                    approved_sources(&state),
                    approved_sources(&state),
                    configured_claude_homes(&state),
                    state.preferences.private_display,
                    profiles,
                )
            },
        );
        let signal_settings = SignalSettings::from_storage_record(&shell_retained.signal_settings);
        let usage_wake = handle.clone();
        let worker = Worker::start(roots, Vec::new(), move || handle.wake())?;
        inspection::usage::start_worker(usage_roots, claude_homes, storage, move || {
            usage_wake.wake()
        });
        let state = Workspace::new(worker, private)
            .with_runtime(controller, client)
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

fn configured_claude_homes(state: &RetainedState) -> Vec<ConfiguredClaudeHome> {
    let mut homes = Vec::new();
    for profile in &state.profiles {
        if !matches!(profile.provider_id.as_str(), "claude" | "claude-code") {
            continue;
        }
        let Some(root) = state.roots.iter().find(|r| r.id == profile.root_id) else {
            continue;
        };
        homes.push(ConfiguredClaudeHome {
            profile_id: profile.id.clone(),
            path: PathBuf::from(&root.path),
            use_default_home: false,
            account_generation: "local".to_owned(),
        });
    }
    homes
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
