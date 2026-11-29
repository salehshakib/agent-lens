//! Disposable worker for the R0B process boundary verification.

use std::env;
use std::ffi::OsStr;
use std::io::{self, BufRead, Read, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

const CWD_NAME: &str = "workspace café 日本";
const PROFILE_VALUE: &str = "fixture café 日本";
const EXPECTED_ARGS: [&str; 5] = [
    "two words",
    "",
    "café 日本",
    r#"quote\" and trailing\\"#,
    "|&<>^%!",
];

const DISPOSABLE_LIFETIME: Duration = Duration::from_secs(90);
const SLOW_READER_DELAY: Duration = Duration::from_secs(3);
const INPUT_LIMIT_WITH_LF: u64 = 64 * 1024 + 1;

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1);
    match args.next().as_deref().and_then(OsStr::to_str) {
        Some("--descendant" | "--sibling") => {
            thread::sleep(DISPOSABLE_LIFETIME);
            Ok(())
        }
        Some("--worker") => {
            let mode = args.next();
            let ignore_shutdown = match mode.as_deref().and_then(OsStr::to_str) {
                Some("--graceful") => false,
                Some("--ignore-shutdown") => true,
                _ => return Err(io::Error::other("invalid shutdown mode")),
            };
            let argv: Vec<_> = args.collect();
            let argv_ok = argv.iter().map(|arg| arg.as_os_str()).eq(EXPECTED_ARGS);
            let verified_argv =
                argv_ok.then(|| argv.iter().filter_map(|arg| arg.to_str()).collect());
            run_worker(verified_argv, ignore_shutdown)
        }
        _ => Err(io::Error::other("expected a fixture mode")),
    }
}

fn run_worker(verified_argv: Option<Vec<&str>>, ignore_shutdown: bool) -> io::Result<()> {
    let cwd_ok = env::current_dir()?.file_name() == Some(OsStr::new(CWD_NAME));
    let env_ok = env::var_os("AGENT_LENS_R0B_PROFILE").as_deref()
        == Some(OsStr::new(PROFILE_VALUE))
        && env::var_os("AGENT_LENS_R0B_UNAPPROVED").is_none();
    let child = Command::new(env::current_exe()?)
        .arg("--descendant")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let child_pid = child.id();
    // Leave the disposable descendant live so the supervisor must clean up the job.
    drop(child);

    let mut stdout = io::stdout().lock();
    frame(
        &mut stdout,
        json!({
            "kind": "ready",
            "argv_ok": verified_argv.is_some(),
            "cwd_ok": cwd_ok,
            "env_ok": env_ok,
            "child_pid": child_pid,
            "argv": verified_argv,
        }),
    )?;
    let stderr = thread::spawn(flood_stderr);
    exercise_framing(&mut stdout)?;
    thread::sleep(SLOW_READER_DELAY);

    let mut stdin = io::stdin().lock();
    let mut input = Vec::new();
    while stdin
        .by_ref()
        .take(INPUT_LIMIT_WITH_LF)
        .read_until(b'\n', &mut input)?
        != 0
    {
        if input.last() != Some(&b'\n') {
            return Err(io::Error::other("incomplete fixture input frame"));
        }
        let parsed = serde_json::from_slice::<Value>(&input);
        input.clear();
        let Ok(message) = parsed else {
            continue;
        };
        match message["kind"].as_str() {
            Some("input") => {
                thread::sleep(Duration::from_millis(150));
                if let Some(id) = message["id"].as_u64() {
                    frame(&mut stdout, json!({"kind": "ack", "id": id}))?;
                }
            }
            Some("shutdown") => {
                frame(&mut stdout, json!({"kind": "stopping"}))?;
                if ignore_shutdown {
                    thread::sleep(DISPOSABLE_LIFETIME);
                } else {
                    frame(&mut stdout, json!({"kind": "tail"}))?;
                    stdout.write_all(b"{\"kind\":\"unterminated\"")?;
                    stdout.flush()?;
                    break;
                }
            }
            _ => {}
        }
    }

    stderr
        .join()
        .map_err(|_| io::Error::other("fixture stderr writer panicked"))?
}

fn frame(stdout: &mut impl Write, value: Value) -> io::Result<()> {
    serde_json::to_writer(&mut *stdout, &value)?;
    stdout.write_all(b"\n")?;
    stdout.flush()
}

fn exercise_framing(stdout: &mut impl Write) -> io::Result<()> {
    let prefix = b"{\"kind\":\"fixture\",\"text\":\"caf\xc3";
    stdout.write_all(prefix)?;
    stdout.flush()?;
    thread::sleep(Duration::from_millis(40));
    stdout.write_all(b"\xa9\"}\r")?;
    stdout.flush()?;
    thread::sleep(Duration::from_millis(40));
    stdout.write_all(b"\n")?;
    stdout.flush()?;

    stdout.write_all(b"{\"bad\":}\r\n")?;
    stdout.write_all(b"{\"bad_utf8\":\"\xff\"}\n")?;
    for _ in 0..17 {
        stdout.write_all(&[b'x'; 4096])?;
    }
    stdout.write_all(b"\n")?;
    frame(stdout, json!({"kind": "fixture", "after_oversize": true}))
}

fn flood_stderr() -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    let bytes = [b'e'; 16 * 1024];
    for _ in 0..128 {
        stderr.write_all(&bytes)?;
        thread::sleep(Duration::from_millis(10));
    }
    stderr.flush()
}
