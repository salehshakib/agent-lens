//! Windows verification of the disposable R0B worker and the native Rune shell.

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("R0B process verification requires Windows");
    std::process::ExitCode::FAILURE
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    windows::verify().map_err(Into::into)
}

#[cfg(windows)]
mod windows {
    use std::ffi::OsString;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::path::PathBuf;
    use std::process::{self, Child, Command, Stdio};
    use std::sync::mpsc::{self, Receiver};
    use std::thread;
    use std::time::{Duration, Instant};

    use agent_lens_runtime::{
        Client, Controller, DeliveryStatus, LaunchSpec, Projection, Runtime, Stage,
    };
    use agent_lens_ui::State;
    use rune::AppHandle;
    use serde_json::Value;
    use windows_sys::Win32::Foundation::{FILETIME, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CHAR, WM_CLOSE,
    };

    const DEADLINE: Duration = Duration::from_secs(15);
    const FLOOD_BYTES: u64 = 2 * 1024 * 1024;
    const PRESSURE_INPUTS: usize = 8;
    const PROBE_KEY: char = 'λ';
    const UNAPPROVED: &str = "AGENT_LENS_R0B_UNAPPROVED";
    const ESCALATION_CODE: u32 = 0xE000_0001;

    pub fn verify() -> io::Result<()> {
        let mut args = std::env::args_os().skip(1);
        let mode = args.next().unwrap_or_default();
        let worker = args.next().ok_or_else(|| {
            io::Error::other("usage: r0b-verify process|native <path to r0b-worker.exe>")
        })?;
        require(args.next().is_none(), "unexpected fixture argument")?;
        require(
            std::env::var_os(UNAPPROVED).is_some(),
            "set the unapproved fixture environment marker in the parent",
        )?;
        let fixture = Fixture::prepare(worker.into())?;
        println!("Fixture install folder and cwd contain spaces; cwd is workspace café 日本");
        match mode.to_str() {
            Some("process") => {
                for scenario in [Scenario::Graceful, Scenario::Escalate, Scenario::Uncertain] {
                    verify_process(&fixture, scenario)?;
                }
                verify_invalid_launch(&fixture)
            }
            Some("native") => verify_native(fixture),
            _ => Err(io::Error::other("select process or native verification")),
        }
    }

    struct Fixture {
        executable: PathBuf,
        cwd: PathBuf,
    }

    impl Fixture {
        fn prepare(worker: PathBuf) -> io::Result<Self> {
            let root = std::env::current_dir()?
                .join("target")
                .join("r0b-verify")
                .join(process::id().to_string());
            let install = root.join("approved install");
            let cwd = root.join("workspace café 日本");
            std::fs::create_dir_all(&install)?;
            std::fs::create_dir_all(&cwd)?;
            let executable = install.join("worker.exe");
            std::fs::copy(worker, &executable)?;
            Ok(Self { executable, cwd })
        }

        fn launch(&self, ignore_shutdown: bool) -> LaunchSpec {
            let mode = if ignore_shutdown {
                "--ignore-shutdown"
            } else {
                "--graceful"
            };
            let args = [
                "--worker",
                mode,
                "two words",
                "",
                "café 日本",
                r#"quote\" and trailing\\"#,
                "|&<>^%!",
            ];
            let mut environment =
                vec![("AGENT_LENS_R0B_PROFILE".into(), "fixture café 日本".into())];
            if let Some(root) = std::env::var_os("SystemRoot") {
                environment.push(("SystemRoot".into(), root));
            }
            LaunchSpec {
                executable: self.executable.clone(),
                cwd: self.cwd.clone(),
                args: args.map(OsString::from).into(),
                environment,
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Scenario {
        Graceful,
        Escalate,
        Uncertain,
    }

    fn verify_process(fixture: &Fixture, scenario: Scenario) -> io::Result<()> {
        let mut sibling = Sibling::start(fixture)?;
        let (runtime, controller, mut client) = Runtime::start(|| {})?;
        start(&controller, fixture.launch(scenario == Scenario::Escalate))?;
        let ready = wait_projection(&mut client, |p| p.streams.ready.is_some())?;
        let owned = Observed::open(&ready)?;
        let inputs = if scenario == Scenario::Escalate {
            1
        } else {
            PRESSURE_INPUTS
        };
        send_pressure(&controller, inputs)?;

        if scenario != Scenario::Escalate {
            // Let projections overtake an intentionally stalled reader.
            thread::sleep(Duration::from_millis(450));
            let pressure = until(
                || {
                    let projection = client.poll();
                    Ok(projection.filter(|_| client.snapshot_recoveries() > 0))
                },
                |p| blocked_writer(p) && p.streams.stderr_bytes > 0,
            )?;
            require(
                client.sequence_gaps() > 0 && client.snapshot_recoveries() > 0,
                "sequence gap recovered from a snapshot",
            )?;
            println!(
                "{scenario:?}: writer blocked with stderr progressing ({} bytes), gaps={}, snapshots={}",
                pressure.streams.stderr_bytes,
                client.sequence_gaps(),
                client.snapshot_recoveries(),
            );
        }
        if scenario != Scenario::Uncertain {
            let progress = wait_projection(&mut client, |p| acknowledged(p) == inputs)?;
            require(
                progress.streams.stderr_bytes == FLOOD_BYTES,
                "complete stderr flood",
            )?;
        }
        controller.request_shutdown();
        let final_projection = runtime.finish()?;
        validate_terminal(&final_projection, scenario)?;
        owned.require_exited()?;
        require(
            sibling.0.try_wait()?.is_none(),
            "unrelated sibling is still live",
        )?;
        println!(
            "{scenario:?}: worker {} and descendant {} exited; unrelated sibling {} remains live",
            owned.worker_pid,
            owned.child_pid,
            sibling.0.id()
        );
        println!("{scenario:?}: {final_projection:?}");
        Ok(())
    }

    fn verify_invalid_launch(fixture: &Fixture) -> io::Result<()> {
        let (runtime, controller, mut client) = Runtime::start(|| {})?;
        let mut launch = fixture.launch(false);
        launch.executable.set_extension("cmd");
        start(&controller, launch)?;
        let failure = wait_projection(&mut client, |p| p.stage == Stage::Failed)?;
        require(
            failure.identity.is_none(),
            "rejected path yielded no process authority",
        )?;
        println!(
            "Rejected a non-native executable path: {:?}",
            failure.terminal
        );
        runtime.finish()?;
        Ok(())
    }

    fn verify_native(fixture: Fixture) -> io::Result<()> {
        let (first_frame, first_frame_rx) = mpsc::sync_channel(1);
        let (input_frame, input_frame_rx) = mpsc::sync_channel(1);
        let app = agent_lens_ui::native_app()
            .args(["r0b-verify".into()])
            .on_frame_drawn(move |frame| {
                let _ = first_frame.try_send(());
                if frame.state.worker_projection().is_some_and(blocked_writer) {
                    let elements = frame.elements();
                    let input_drawn = elements.iter().any(|element| {
                        element.key.as_deref() == Some("composer")
                            && element.focused
                            && element
                                .text
                                .as_deref()
                                .is_some_and(|text| text.contains(PROBE_KEY))
                    });
                    let status_drawn = elements.iter().any(|element| {
                        element.key.as_deref() == Some("worker-status")
                            && element.text.as_deref() == Some("Worker running")
                    });
                    if input_drawn && status_drawn {
                        let _ = input_frame.try_send(Instant::now());
                    }
                }
            });
        let handle = app.handle();
        let wake = handle.clone();
        let (runtime, controller, client) = Runtime::start(move || wake.wake())?;
        let driver = {
            let controller = controller.clone();
            thread::spawn(move || {
                let result = drive_native(
                    &handle,
                    &controller,
                    &fixture,
                    first_frame_rx,
                    input_frame_rx,
                );
                if result.is_err() {
                    handle.quit();
                }
                result
            })
        };
        let window = app
            .init(move || State::with_runtime(controller, client))
            .try_run();
        let driver = driver
            .join()
            .map_err(|_| io::Error::other("native driver panicked"))?;
        let exited_before_join = match &driver {
            Ok((owned, _)) => owned.require_exited(),
            Err(_) => Ok(()),
        };
        let final_projection = runtime.finish()?;
        window.map_err(io::Error::other)?;
        let (owned, mut sibling) = driver?;
        exited_before_join?;
        validate_terminal(&final_projection, Scenario::Graceful)?;
        require(
            sibling.0.try_wait()?.is_none(),
            "sibling survived native window shutdown",
        )?;
        println!(
            "Native close: worker {} and descendant {} exited; unrelated sibling {} remains live",
            owned.worker_pid,
            owned.child_pid,
            sibling.0.id()
        );
        println!("Native close: {final_projection:?}");
        Ok(())
    }

    fn drive_native(
        handle: &AppHandle<State>,
        controller: &Controller,
        fixture: &Fixture,
        first_frame: Receiver<()>,
        input_frame: Receiver<Instant>,
    ) -> io::Result<(Observed, Sibling)> {
        first_frame
            .recv_timeout(DEADLINE)
            .map_err(io::Error::other)?;
        let window = own_window()?;
        let sibling = Sibling::start(fixture)?;
        start(controller, fixture.launch(false))?;
        let ready = until(|| window_projection(handle), |p| p.streams.ready.is_some())?;
        let owned = Observed::open(&ready)?;
        send_pressure(controller, PRESSURE_INPUTS)?;
        let pressure = until(
            || window_projection(handle),
            |p| blocked_writer(p) && p.streams.stderr_bytes > 0,
        )?;
        let posted = Instant::now();
        // SAFETY: this HWND was selected from the verifier's own visible Win32 windows.
        require(
            unsafe { PostMessageW(window, WM_CHAR, PROBE_KEY as usize, 1) } != 0,
            "post native character",
        )?;
        let drawn = input_frame
            .recv_timeout(DEADLINE)
            .map_err(io::Error::other)?;
        println!(
            "Native WM_CHAR {PROBE_KEY:?} reached the focused composer and drew in {:.1} ms while stdin was blocked and stderr had delivered {} bytes",
            (drawn - posted).as_secs_f64() * 1000.0,
            pressure.streams.stderr_bytes
        );
        until(
            || window_projection(handle),
            |p| acknowledged(p) == PRESSURE_INPUTS,
        )?;
        // SAFETY: the same verifier-owned window remains open until it processes this request.
        require(
            unsafe { PostMessageW(window, WM_CLOSE, 0, 0) } != 0,
            "post native close request",
        )?;
        println!("Posted WM_CLOSE while the owned worker was live");
        Ok((owned, sibling))
    }

    fn own_window() -> io::Result<HWND> {
        unsafe extern "system" fn find(window: HWND, output: LPARAM) -> i32 {
            let mut pid = 0;
            // SAFETY: EnumWindows provides a window handle; output points to the caller's slot.
            unsafe {
                GetWindowThreadProcessId(window, &mut pid);
                if pid == process::id() && IsWindowVisible(window) != 0 {
                    *(output as *mut HWND) = window;
                    return 0;
                }
            }
            1
        }
        let mut window: HWND = std::ptr::null_mut();
        // SAFETY: EnumWindows invokes find synchronously while the output slot is live.
        unsafe { EnumWindows(Some(find), (&raw mut window) as LPARAM) };
        require(
            !window.is_null(),
            "find the verifier's visible native window",
        )?;
        Ok(window)
    }

    fn window_projection(handle: &AppHandle<State>) -> io::Result<Option<Projection>> {
        let (reply, response) = mpsc::sync_channel(1);
        handle.update_if(move |state, _| {
            let _ = reply.try_send(state.worker_projection().cloned());
            false
        });
        response
            .recv_timeout(Duration::from_secs(2))
            .map_err(io::Error::other)
    }

    fn validate_terminal(p: &Projection, scenario: Scenario) -> io::Result<()> {
        let terminal = p
            .terminal
            .ok_or_else(|| io::Error::other(format!("worker lacked terminal result: {p:?}")))?;
        require(
            p.shutdown_complete && terminal.job_empty && terminal.drain_complete,
            "shutdown drained both outputs and emptied the owned job",
        )?;
        require(
            p.streams.malformed_frames == 2
                && p.streams.oversized_frames == 1
                && p.streams.frames >= 3,
            "split Unicode CRLF and post-oversize frame recovered, malformed lines counted",
        )?;
        require(
            terminal.graceful_requested,
            "graceful shutdown request queued before escalation",
        )?;
        match scenario {
            Scenario::Graceful => {
                require(
                    p.stage == Stage::Exited
                        && terminal.exit_code == Some(0)
                        && !terminal.escalated
                        && p.streams.graceful_receipt
                        && p.streams.tail_received
                        && p.streams.truncated_frames == 1
                        && acknowledged(p) == PRESSURE_INPUTS,
                    "graceful exit and complete terminal evidence",
                )?;
            }
            Scenario::Escalate => {
                require(
                    terminal.escalated
                        && terminal.exit_code == Some(ESCALATION_CODE)
                        && p.streams.graceful_receipt
                        && acknowledged(p) == 1,
                    "worker received graceful request before Job Object escalation",
                )?;
            }
            Scenario::Uncertain => {
                require(
                    terminal.escalated
                        && terminal.exit_code == Some(ESCALATION_CODE)
                        && !p.streams.graceful_receipt
                        && p.deliveries
                            .iter()
                            .any(|entry| entry.status == DeliveryStatus::Uncertain)
                        && p.deliveries
                            .iter()
                            .any(|entry| entry.status == DeliveryStatus::NotSent),
                    "blocked write remains uncertain and queued sends remain unsent after escalation",
                )?;
            }
        }
        Ok(())
    }

    fn start(controller: &Controller, launch: LaunchSpec) -> io::Result<()> {
        controller
            .try_start(launch)
            .map_err(|error| io::Error::other(format!("launch command: {error:?}")))
    }

    fn send_pressure(controller: &Controller, count: usize) -> io::Result<()> {
        for _ in 0..count {
            controller
                .try_send(Value::String("a".repeat(60 * 1024)))
                .map_err(|error| io::Error::other(format!("send command: {error:?}")))?;
        }
        Ok(())
    }

    fn wait_projection(
        client: &mut Client,
        predicate: impl Fn(&Projection) -> bool,
    ) -> io::Result<Projection> {
        until(|| Ok(client.poll()), predicate)
    }

    fn until(
        mut poll: impl FnMut() -> io::Result<Option<Projection>>,
        predicate: impl Fn(&Projection) -> bool,
    ) -> io::Result<Projection> {
        let start = Instant::now();
        let mut last = Projection::default();
        while start.elapsed() < DEADLINE {
            if let Some(projection) = poll()? {
                require(
                    projection.stage != Stage::Failed || predicate(&projection),
                    &format!("worker failed: {projection:?}"),
                )?;
                if predicate(&projection) {
                    return Ok(projection);
                }
                last = projection;
            }
            thread::sleep(Duration::from_millis(15));
        }
        Err(io::Error::other(format!(
            "projection deadline expired: {last:?}"
        )))
    }

    fn blocked_writer(p: &Projection) -> bool {
        p.stage == Stage::Running
            && acknowledged(p) == 0
            && p.deliveries
                .iter()
                .any(|entry| entry.status == DeliveryStatus::Writing)
    }

    fn acknowledged(p: &Projection) -> usize {
        p.deliveries
            .iter()
            .filter(|entry| entry.status == DeliveryStatus::Acknowledged)
            .count()
    }

    fn require(condition: bool, description: &str) -> io::Result<()> {
        if condition {
            Ok(())
        } else {
            Err(io::Error::other(description.to_owned()))
        }
    }

    struct Sibling(Child);

    impl Sibling {
        fn start(fixture: &Fixture) -> io::Result<Self> {
            Command::new(&fixture.executable)
                .arg("--sibling")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(Self)
        }
    }

    impl Drop for Sibling {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct Observed {
        worker: OwnedHandle,
        descendant: OwnedHandle,
        worker_pid: u32,
        child_pid: u32,
    }

    impl Observed {
        fn open(p: &Projection) -> io::Result<Self> {
            let ready = p
                .streams
                .ready
                .ok_or_else(|| io::Error::other("worker never became ready"))?;
            require(
                ready.argv_ok && ready.cwd_ok && ready.env_ok,
                "typed argv, Unicode cwd and profile environment must match exactly",
            )?;
            let identity = p
                .identity
                .ok_or_else(|| io::Error::other("worker lacks retained identity"))?;
            let worker = observation_handle(identity.pid)?;
            let descendant = observation_handle(ready.child_pid)?;
            let (mut creation, mut exit, mut kernel, mut user) = (
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
                FILETIME::default(),
            );
            // SAFETY: the retained inspection handle is valid and file times are writable.
            require(
                unsafe {
                    GetProcessTimes(
                        worker.as_raw_handle(),
                        &mut creation,
                        &mut exit,
                        &mut kernel,
                        &mut user,
                    )
                } != 0,
                "read worker creation time from an independent observation handle",
            )?;
            require(
                (u64::from(creation.dwHighDateTime) << 32 | u64::from(creation.dwLowDateTime))
                    == identity.creation_time,
                "worker creation time matches the platform identity",
            )?;
            // SAFETY: these handles were opened with synchronize access.
            for handle in [&worker, &descendant] {
                require(
                    unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } == WAIT_TIMEOUT,
                    "owned process initially live",
                )?;
            }
            println!(
                "Observed live worker {} at creation time {} and live descendant {}; argv, cwd and environment matched",
                identity.pid, identity.creation_time, ready.child_pid
            );
            Ok(Self {
                worker,
                descendant,
                worker_pid: identity.pid,
                child_pid: ready.child_pid,
            })
        }

        fn require_exited(&self) -> io::Result<()> {
            for handle in [&self.worker, &self.descendant] {
                // SAFETY: retained observation handles identify the same processes as before shutdown.
                require(
                    unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } == WAIT_OBJECT_0,
                    "exact observed process exited",
                )?;
            }
            Ok(())
        }
    }

    fn observation_handle(pid: u32) -> io::Result<OwnedHandle> {
        // SAFETY: the verifier opens a handle for identity and liveness checks only.
        let handle = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: OpenProcess returned a unique, valid handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }
}
