use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use agent_lens_runtime::Runtime;
use agent_lens_runtime::observation::session::{EvidenceState, LaneId};
use agent_lens_runtime::observation::{Kind, Provider, Root, RootKind, SessionKey, WatchMode};
use agent_lens_storage::{
    ApprovedRoot, Profile, StoragePaths, Store, Write as StorageWrite, WriteOutcome,
};
use rune::App;

use crate::projects::observer::{Engine, Request, Worker};
use crate::projects::shared::{Detail, Page, Projection};
use crate::transcript::Workspace;
use crate::transcript::shell::{native_app, spec};

const SESSION: &str = "30000000-0000-4000-8000-000000000001";
const CODEX: &str = "30000000-0000-4000-8000-000000000003";
const PRESENCE_ONLY: &str = "30000000-0000-4000-8000-000000000004";
const CHILD: &str = "fixture-reviewer";
const PROFILE: &str = "r1c-disposable";
const AT: &str = "2026-01-03T10:00:00Z";
const FILE: &str = "src/export.txt";
const CURRENT: &str = "Current fixture export";
const RECORDED: &str = "Recorded fixture export";
const RESULT: &str = "Fixture read output";
const APPEND: &str = "Fixture append arrived";

pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "--r1c-replay" => replay(),
        [mode, executable] if mode == "--r1c-launch-check" => launch_check(Path::new(executable)),
        [mode] if mode == "--r1c-perf" => performance(),
        [mode] if mode == "--r1c-keys" => keys(),
        [mode, claude, codex] if mode == "--r1c-native-catalog" => {
            native_roots(catalog_roots(claude, codex), Vec::new(), true)
        }
        [mode, claude, codex] if mode == "--r1c-catalog" => catalog(claude, codex),
        [mode] if mode == "--r1c-native" => native(Fixture::new()?),
        [mode] if mode == "--r1c-native-long" => {
            let fixture = Fixture::new()?;
            fixture.add_long_history()?;
            native(fixture)
        }
        _ => {
            let fixture = Fixture::new()?;
            if args.iter().any(|arg| arg == "r1c-long") {
                fixture.add_long_history()?;
            }
            if rune::is_headless() {
                rune::text::set_system_fonts(false);
            }
            let mut app = spec(Workspace::default);
            app.scenes = &[
                ("r1c", |_| {}),
                ("r1c-long", |_| {}),
                ("r1c-hc", |state| state.high_contrast = true),
            ];
            let mut engine = fixture.engine(WatchMode::PollOnly)?;
            let (projection, _) = materialize(&mut engine)?;
            App::new(app)
                .init(move || {
                    let mut state = Workspace::default();
                    state.projection = projection;
                    state.fixture = Some(engine);
                    state
                })
                .try_run()?;
            Ok(())
        }
    }
}

struct Fixture {
    temp: tempfile::TempDir,
    home: PathBuf,
    codex: PathBuf,
    repo: PathBuf,
    transcript: PathBuf,
    children: PathBuf,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        let fixture_root = std::env::current_dir()?.join("target/r1c-fixtures");
        fs::create_dir_all(&fixture_root)?;
        let temp = tempfile::tempdir_in(fixture_root)?;
        let home = temp.path().join("profile");
        let repo = temp.path().join("Workbench");
        let codex = temp.path().join("alternate");
        let rollouts = codex.join("sessions/2026/01/03");
        fs::create_dir_all(&rollouts)?;
        let project = home.join("projects/workbench");
        let transcript = project.join(format!("{SESSION}.jsonl"));
        let children = project.join(format!("{SESSION}/subagents"));
        fs::create_dir_all(repo.join("src"))?;
        fs::create_dir_all(&children)?;
        fs::write(repo.join(FILE), format!("{CURRENT}\n"))?;
        let cwd = quoted(&repo.to_string_lossy());
        fs::write(
            rollouts.join(format!("rollout-2026-01-03T10-00-00-{CODEX}.jsonl")),
            format!(
                r#"{{"timestamp":"{AT}","type":"session_meta","payload":{{"id":"{CODEX}","cwd":{cwd},"timestamp":"{AT}","source":"cli"}}}}
{{"timestamp":"{AT}","type":"event_msg","payload":{{"type":"user_message","message":"Codex alternate profile"}}}}
"#
            ),
        )?;
        fs::create_dir_all(home.join("sessions"))?;
        fs::write(
            home.join("sessions/43210.json"),
            format!(
                r#"{{"sessionId":"{PRESENCE_ONLY}","pid":43210,"status":"idle","cwd":{cwd},"entrypoint":"cli"}}"#
            ),
        )?;
        let main = [
            prompt("root-prompt", &cwd, "Preserve exports after retry", None),
            tool(
                "edit-call",
                "root-prompt",
                &cwd,
                "Edit",
                r#"{"file_path":"src/export.txt"}"#,
            ),
            result(
                "edit-result",
                "edit-call",
                &cwd,
                "fixture edit applied",
                &format!(
                    r#", "toolUseResult":{{"filePath":"{FILE}","structuredPatch":[{{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-Original fixture export","+{RECORDED}"]}}]}}"#
                ),
            ),
            tool(
                "spawn-call",
                "edit-result",
                &cwd,
                "Agent",
                r#"{"description":"Review export cases","run_in_background":true}"#,
            ),
            result(
                "spawn-result",
                "spawn-call",
                &cwd,
                "reviewer started",
                r#", "toolUseResult":{"agentId":"fixture-reviewer","isAsync":true}"#,
            ),
        ];
        fs::write(&transcript, format!("{}\n", main.join("\n")))?;
        let child = [
            prompt("child-prompt", &cwd, "Review export cases", Some(CHILD)),
            tool(
                "read-call",
                "child-prompt",
                &cwd,
                "Read",
                r#"{"file_path":"src/export.txt"}"#,
            ),
            result("read-result", "read-call", &cwd, RESULT, ""),
        ];
        fs::write(
            children.join(format!("agent-{CHILD}.jsonl")),
            format!("{}\n", child.join("\n")),
        )?;
        fs::write(
            project.join("30000000-0000-4000-8000-000000000002.jsonl"),
            format!(
                "{}\n",
                prompt("today", &cwd, "Today project notes", None)
                    .replace(SESSION, "30000000-0000-4000-8000-000000000002")
            ),
        )?;
        for index in 10..44 {
            let id = format!("30000000-0000-4000-8000-{index:012}");
            let older = File::create(project.join(format!("{id}.jsonl")))?;
            let mut file = &older;
            writeln!(
                file,
                "{}",
                prompt("past", &cwd, &format!("Earlier project {index:02}"), None)
                    .replace(SESSION, &id)
            )?;
            older.set_modified(SystemTime::now() - Duration::from_secs(3 * 86_400 + index))?;
        }
        Ok(Self {
            temp,
            home,
            codex,
            repo,
            transcript,
            children,
        })
    }

    fn add_long_history(&self) -> io::Result<()> {
        let cwd = quoted(&self.repo.to_string_lossy());
        let mut transcript = OpenOptions::new().append(true).open(&self.transcript)?;
        let body = "Earlier export evidence. ".repeat(23);
        for index in 0..1470 {
            writeln!(
                transcript,
                "{}",
                prompt(&format!("long-{index:04}"), &cwd, &body, None)
            )?;
        }
        let bytes = transcript.metadata()?.len();
        println!("FIXTURE scroll: transcript_bytes={bytes}");
        Ok(())
    }

    fn roots(&self) -> Vec<Root> {
        vec![
            Root::profile(Provider::Claude, PROFILE, &self.home),
            Root::profile(Provider::Codex, "r1c-alternate", &self.codex),
            Root::profile(Provider::Codex, PROFILE, self.home.join("missing-codex")),
        ]
    }

    fn engine(&self, mode: WatchMode) -> Result<Engine, Box<dyn Error>> {
        Ok(Engine::new(self.roots(), vec![self.repo.clone()], mode)?)
    }
}

fn native(fixture: Fixture) -> Result<(), Box<dyn Error>> {
    native_roots(fixture.roots(), vec![fixture.repo.clone()], false)
}

fn catalog_roots(claude: &str, codex: &str) -> Vec<Root> {
    vec![
        Root::profile(Provider::Claude, PROFILE, Path::new(claude)),
        Root::profile(Provider::Codex, PROFILE, Path::new(codex)),
    ]
}

fn native_roots(
    roots: Vec<Root>,
    projects: Vec<PathBuf>,
    profile_startup: bool,
) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    let app = native_app().args([]);
    let handle = app.handle();
    let observer_handle = handle.clone();
    let worker = Worker::start(roots, projects, move || observer_handle.wake())?;
    let (runtime, controller, client) = Runtime::start(move || handle.wake())?;
    let window = app
        .init(move || {
            let mut workspace = Workspace::new(worker, false).with_runtime(controller, client);
            if profile_startup {
                workspace.startup = Some(start);
            }
            workspace
        })
        .try_run();
    runtime.finish()?;
    window?;
    Ok(())
}

fn quoted(input: &str) -> String {
    let mut json = String::from("\"");
    for ch in input.chars() {
        match ch {
            '"' => json.push_str("\\\""),
            '\\' => json.push_str("\\\\"),
            '\n' => json.push_str("\\n"),
            '\r' => json.push_str("\\r"),
            '\t' => json.push_str("\\t"),
            ch => json.push(ch),
        }
    }
    json.push('"');
    json
}

fn prompt(id: &str, cwd: &str, message: &str, agent: Option<&str>) -> String {
    let agent = agent.map_or_else(String::new, |agent| {
        format!(r#","agentId":"{agent}","isSidechain":true"#)
    });
    format!(
        r#"{{"type":"user","uuid":"{id}","parentUuid":null,"sessionId":"{SESSION}","cwd":{cwd},"timestamp":"{AT}","message":{{"role":"user","content":{}}}{agent}}}"#,
        quoted(message)
    )
}

fn tool(id: &str, parent: &str, cwd: &str, name: &str, input: &str) -> String {
    format!(
        r#"{{"type":"assistant","uuid":"{id}","parentUuid":"{parent}","sessionId":"{SESSION}","cwd":{cwd},"timestamp":"{AT}","message":{{"id":"response-{id}","role":"assistant","content":[{{"type":"tool_use","name":"{name}","id":"{id}","input":{input}}}]}}}}"#
    )
}

fn result(id: &str, call: &str, cwd: &str, text: &str, extra: &str) -> String {
    format!(
        r#"{{"type":"user","uuid":"{id}","parentUuid":"{call}","sessionId":"{SESSION}","cwd":{cwd},"timestamp":"{AT}","sourceToolUseID":"{call}","sourceToolAssistantUUID":"{call}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{call}","content":{}}}]}}{extra}}}"#,
        quoted(text)
    )
}

fn materialize(engine: &mut Engine) -> Result<(Projection, LaneId), Box<dyn Error>> {
    engine.advance(None, true);
    let initial = engine.project(None);
    let root = initial
        .catalog
        .iter()
        .find(|entry| entry.key.id == SESSION)
        .map(|entry| LaneId::root(entry.key.clone()))
        .ok_or_else(|| {
            format!(
                "Fixture root was not discovered ({} catalog rows; coverage {:?})",
                initial.catalog.len(),
                initial.coverage
            )
        })?;
    for _ in 0..4096 {
        engine.advance(Some(&root), false);
        if !engine.loading(Some(&root)) {
            return Ok((engine.project(Some(&root)), root));
        }
    }
    Err("Fixture transcript did not finish within 4096 observer steps".into())
}

fn replay() -> Result<(), Box<dyn Error>> {
    let fixture = Fixture::new()?;
    let mut engine = fixture.engine(WatchMode::PollOnly)?;
    let (projection, root) = materialize(&mut engine)?;
    let child = LaneId {
        session: root.session.clone(),
        agent: Some(CHILD.into()),
    };
    let parent = projection
        .ancestry
        .parents
        .get(&child)
        .ok_or("Missing exact parent")?;
    assert_eq!(parent.state, EvidenceState::Resolved);
    assert_eq!(parent.parent.as_ref(), Some(&root));
    assert!(projection.catalog.iter().any(|entry| entry.key.id == CODEX));
    let missing = projection
        .catalog
        .iter()
        .find(|entry| entry.key.id == PRESENCE_ONLY)
        .ok_or("Missing presence-only catalog row")?;
    assert_eq!(
        projection.unavailable.get(&missing.key).copied(),
        Some("This catalog entry has no readable transcript source.")
    );
    println!("PASS presence-only session gives a concrete missing transcript reason");
    assert!(
        projection.catalog.len() >= 38,
        "Earlier history must exceed one page"
    );
    let rows = crate::transcript::build_rows(&projection, &child, Page::Chat);
    let call = rows
        .iter()
        .find(|id| {
            matches!(&projection.snapshot.rows[*id].record.kind,
        Kind::ToolCall { name, .. } if name == "Read")
        })
        .ok_or("Missing child tool")?;
    assert!(rows.iter().all(|id| id.lane == child));
    let request = Request {
        lane: Some(child),
        detail: Some(Detail::Tool(call.clone())),
        ..Request::default()
    };
    assert!(
        engine
            .detail(&request)
            .outputs
            .values()
            .any(|text| text.contains(RESULT))
    );
    assert!(
        engine
            .detail(&Request {
                private: true,
                ..request
            })
            .outputs
            .is_empty()
    );
    println!(
        "PASS fixture catalog: 34 Earlier sessions, exact nested lane, ordered eligible output and private suppression"
    );

    let edit = projection
        .files
        .actions()
        .find(|action| {
            action.path.ends_with(FILE)
                && action.operation == agent_lens_runtime::observation::session::FileOperation::Edit
        })
        .ok_or("Missing recorded edit")?;
    let file = engine.detail(&Request {
        detail: Some(Detail::File(edit.id.clone())),
        ..Request::default()
    });
    assert!(
        file.file
            .ok_or("Missing file response")??
            .text
            .contains(CURRENT)
    );
    let diff = engine.detail(&Request {
        detail: Some(Detail::Diff(edit.id.clone())),
        ..Request::default()
    });
    assert!(format!("{:?}", diff.diff.ok_or("Missing diff response")??).contains(RECORDED));
    println!("PASS fixture file actions: approved current preview and independent recorded patch");
    Ok(())
}

fn catalog(claude: &str, codex: &str) -> Result<(), Box<dyn Error>> {
    let mut warmup = Engine::new(
        catalog_roots(claude, codex),
        Vec::new(),
        WatchMode::PollOnly,
    )?;
    warmup.advance(None, true);
    drop(warmup);
    let mut engine = Engine::new(catalog_roots(claude, codex), Vec::new(), WatchMode::Native)?;
    let start = Instant::now();
    engine.advance(None, true);
    let projection = engine.project(None);
    let ms = start.elapsed().as_millis();
    println!(
        "CATALOG warm rows={} projection_ms={ms}",
        projection.catalog.len()
    );
    if projection.catalog.is_empty() || ms > 1000 {
        return Err("Warm catalog missed the nonempty one-second budget".into());
    }
    println!("PASS warm catalog: nonempty projection in 1000 ms or less");
    Ok(())
}

fn performance() -> Result<(), Box<dyn Error>> {
    let fixture = Fixture::new()?;
    let cwd = quoted(&fixture.repo.to_string_lossy());
    let mut transcript = OpenOptions::new().append(true).open(&fixture.transcript)?;
    // Replay one 8 MiB record followed by smaller records.
    writeln!(
        transcript,
        "{}",
        prompt("oversized", &cwd, &"q".repeat(8 * 1024 * 1024), None)
    )?;
    let body = "x".repeat(32 * 1024);
    for index in 0..(34 * 1024 / 32) {
        writeln!(
            transcript,
            "{}",
            prompt(&format!("perf-{index}"), &cwd, &body, None)
        )?;
    }
    let child = prompt("watch-child", &cwd, "Watch load", None);
    for index in 0..1805 {
        File::create(fixture.children.join(format!("agent-busy-{index}.jsonl")))?;
    }
    let mut engine = fixture.engine(WatchMode::Native)?;
    let now = Instant::now();
    let (projection, root) = materialize(&mut engine)?;
    let rows = crate::transcript::build_rows(&projection, &root, Page::Timeline);
    let transcript_bytes = transcript.metadata()?.len();
    println!(
        "PERF large replay: bytes={transcript_bytes} witness_rows={} discovery_and_materialization_ms={}",
        rows.len(),
        now.elapsed().as_millis()
    );
    let now = Instant::now();
    writeln!(transcript, "{}", prompt("append", &cwd, APPEND, None))?;
    for index in 0..36 {
        fs::write(
            fixture.children.join(format!("agent-busy-{index}.jsonl")),
            format!("{child}\n"),
        )?;
    }
    while now.elapsed() < Duration::from_secs(5) {
        if engine.advance(Some(&root), false)
            && engine
                .project(Some(&root))
                .snapshot
                .rows
                .values()
                .any(|row| matches!(&row.record.kind, Kind::Message { text, .. } if text == APPEND))
        {
            let ms = now.elapsed().as_millis();
            println!(
                "PERF busy watcher: 1805 child files, 36 simultaneous writes, append_visible_ms={ms}"
            );
            if ms <= 2000 {
                println!("PASS busy fixture append within 2000 ms");
                return Ok(());
            }
            return Err("Busy append missed the two-second budget".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err("Busy watcher did not project the append within five seconds".into())
}

fn keys() -> Result<(), Box<dyn Error>> {
    use crate::projects::session_key;
    use crate::projects::shared::stable_key;
    let fixture = Fixture::new()?;
    let mut engine = fixture.engine(WatchMode::PollOnly)?;
    let (projection, root) = materialize(&mut engine)?;
    let child = LaneId {
        session: root.session.clone(),
        agent: Some(CHILD.into()),
    };
    let child_call = projection
        .snapshot
        .tools
        .keys()
        .find(|id| id.lane == child)
        .ok_or("Fixture child tool key unavailable")?;
    println!("root={}", session_key(&root));
    println!("child={}", session_key(&child));
    println!("tool={}-detail", crate::transcript::row_key(child_call));
    println!("agent={}", stable_key("r1c-agent", &child));

    Ok(())
}

fn launch_check(executable: &Path) -> Result<(), Box<dyn Error>> {
    let fixture = Fixture::new()?;
    let base = fixture.temp.path().join("app-storage");
    let paths = StoragePaths::new(base.join("config"), base.join("data"), base.join("cache"));
    let mut store = Store::open(paths)?;
    let root = ApprovedRoot {
        id: "r1c-launch-root".into(),
        path: fixture.home.to_str().ok_or("Invalid fixture path")?.into(),
    };
    let profile = Profile {
        id: PROFILE.into(),
        provider_id: "claude".into(),
        root_id: root.id.clone(),
    };
    assert_eq!(
        store.apply(StorageWrite::ApproveRoot(root))?,
        WriteOutcome::Committed
    );
    assert_eq!(
        store.apply(StorageWrite::SaveProfile(profile))?,
        WriteOutcome::Committed
    );
    drop(store);

    let lane = LaneId::root(SessionKey {
        provider: Provider::Claude,
        scope: RootKind::Profile(PROFILE.into()),
        id: SESSION.into(),
    });
    let session = crate::projects::session_key(&lane);
    let script = base.join("launch.json");
    let tree = base.join("launch-tree.json");
    fs::write(
        &script,
        format!(
            r#"[
      {{"t":0.2,"type":"tap","key":"{session}","wait_s":8}},
      {{"t":0.7,"type":"tap","key":"r1c-views"}},
      {{"t":1.2,"type":"tap","key":"r1c-view-timeline"}},
      {{"t":1.7,"type":"tap","key":"r1c-timeline-scroll","wait_s":8}},
      {{"t":2.0,"type":"mark","name":"timeline"}}
    ]"#
        ),
    )?;
    let output = std::process::Command::new(fs::canonicalize(executable)?)
        .arg("--r1c-launch")
        .arg(&base)
        .args(["--size", "1120x760", "--scale", "1", "--theme", "dark"])
        .arg("--script")
        .arg(&script)
        .args(["--at", "mark:timeline", "--tree"])
        .arg(&tree)
        .env("CODEX_HOME", &fixture.codex)
        .env("RUNE_CREDENTIALS", "memory")
        .env("RUNE_PERF", "0")
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    print!("{stdout}");
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success()
        || !stdout
            .contains("PASS regular executable joined the observation worker, runtime and storage")
    {
        return Err("Regular executable failed to finish the headless launch and shutdown".into());
    }
    let tree = fs::read_to_string(tree)?;
    assert!(tree.contains("r1c-project-sidebar") && tree.contains(&session));
    assert!(tree.contains("r1c-timeline-scroll") && tree.contains("Review export cases"));
    assert!(!tree.contains("Codex alternate profile"));
    println!(
        "PASS regular executable opened the retained approved session and Timeline with the ambient home excluded"
    );
    Ok(())
}
