use std::error::Error;
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use agent_lens_runtime::observation::session::{
    ApprovedProjects, DiffCompleteness, EvidenceState, FileOperation, FileStatus, LaneId,
    LaunchRole, ProjectId, RowId, SessionModel, Snapshot, TurnKey,
};
use agent_lens_runtime::observation::{Kind, Observer, Provider, Root, SourceClass, WatchMode};
use serde_json::{Value, json};

const CLAUDE: &str = "10000000-0000-4000-8000-000000000001";
const CODEX: &str = "10000000-0000-4000-8000-000000000002";
const CHILD: &str = "10000000-0000-4000-8000-000000000001";
const PROFILE: &str = "r1b-disposable";
const FRESH: &str = "codex exec --json --skip-git-repo-check --sandbox read-only -o fresh.txt 'Reply with R1B fresh.'";
const RESUME_ARGS: &str =
    "--skip-git-repo-check --sandbox read-only -o resume.txt 'Reply with R1B resume.'";
const MARKER: &str = "AGENT_LENS_CODEX_SESSION=";

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => replay(),
        [mode, log] if mode == "--relay-startup" => relay(Path::new(log), None),
        [mode, log, thread] if mode == "--relay-startup" => relay(Path::new(log), Some(thread)),
        [mode, root] if mode == "--verify-live" => verify_live(Path::new(root)),
        _ => Err("expected no args, --relay-startup LOG [THREAD], or --verify-live ROOT".into()),
    }
}

struct Fixture {
    root: PathBuf,
    repo: PathBuf,
    claude: PathBuf,
    codex: PathBuf,
    tasks: PathBuf,
}

impl Fixture {
    fn new(root: PathBuf) -> Self {
        Self {
            repo: root.join("project"),
            claude: root.join("claude"),
            codex: root.join("codex"),
            tasks: root.join("tasks"),
            root,
        }
    }

    fn main_path(&self) -> PathBuf {
        self.claude
            .join(format!("projects/sanitized/{CLAUDE}.jsonl"))
    }

    fn child(&self, agent: &str, extension: &str) -> PathBuf {
        self.claude.join(format!(
            "projects/sanitized/{CLAUDE}/subagents/agent-{agent}.{extension}"
        ))
    }

    fn task(&self, task: &str) -> PathBuf {
        self.tasks
            .join(format!("sanitized/{CLAUDE}/tasks/{task}.output"))
    }

    fn rollout(&self, id: &str) -> PathBuf {
        self.codex.join(format!(
            "sessions/2026/01/03/rollout-2026-01-03T10-00-00-{id}.jsonl"
        ))
    }

    fn observer(&self) -> Result<Observer, Box<dyn Error>> {
        Ok(Observer::new(
            vec![
                Root::profile(Provider::Claude, PROFILE, &self.claude),
                Root::profile(Provider::Codex, PROFILE, &self.codex),
                Root::claude_tasks(PROFILE, &self.tasks),
            ],
            WatchMode::PollOnly,
        )?)
    }

    fn approved(&self) -> io::Result<ApprovedProjects> {
        let mut approved = ApprovedProjects::default();
        approved.approve(&self.repo)?;
        Ok(approved)
    }
}

fn write(path: &Path, content: impl AsRef<[u8]>) -> io::Result<()> {
    fs::create_dir_all(path.parent().expect("fixture path parent"))?;
    fs::write(path, content)
}

fn jsonl(path: &Path, records: &[Value]) -> io::Result<()> {
    let mut bytes = Vec::new();
    for record in records {
        writeln!(bytes, "{record}")?;
    }
    write(path, bytes)
}

fn ingest(observer: &mut Observer, model: &mut SessionModel) -> Result<(), Box<dyn Error>> {
    for change in observer.reconcile() {
        model.apply_change(change);
    }
    let mut sources: Vec<_> = observer
        .catalog()
        .iter()
        .flat_map(|entry| entry.sources.iter().copied())
        .collect();
    sources.sort_unstable();
    sources.dedup();
    for key in sources {
        if matches!(
            key.class,
            SourceClass::CodexIndex | SourceClass::CodexWriter
        ) {
            continue;
        }
        let mut cursor = 0;
        loop {
            let page = observer.read(&key, cursor)?;
            cursor = page.next;
            let more = page.more;
            assert!(model.ingest_page(key, page));
            if !more {
                break;
            }
        }
    }
    model.replace_catalog(observer.catalog());
    Ok(())
}

fn row(
    snapshot: &Snapshot,
    provider: Provider,
    native: &str,
    pick: impl Fn(&Kind) -> bool,
) -> RowId {
    snapshot
        .rows
        .values()
        .find(|row| {
            row.id.lane.session.provider == provider
                && row.record.id.as_deref() == Some(native)
                && pick(&row.record.kind)
        })
        .unwrap_or_else(|| panic!("expected {provider:?} {native}"))
        .id
        .clone()
}

fn call(snapshot: &Snapshot, native: &str) -> RowId {
    row(snapshot, Provider::Claude, native, |kind| {
        matches!(kind, Kind::ToolCall { .. })
    })
}

fn prompt(id: &str, parent: Option<&str>, cwd: &Path, stamp: &str) -> Value {
    json!({"type":"user","uuid":id,"parentUuid":parent,"cwd":cwd,"sessionId":CLAUDE,
        "timestamp":stamp,"message":{"role":"user","content":id}})
}

fn tool(id: &str, parent: &str, cwd: &Path, stamp: &str, name: &str, input: Value) -> Value {
    json!({"type":"assistant","uuid":id,"parentUuid":parent,"cwd":cwd,"sessionId":CLAUDE,
    "timestamp":stamp,"message":{"role":"assistant","content":[
        {"type":"tool_use","name":name,"id":id,"input":input}
    ]}})
}

fn result(id: &str, call: &str, cwd: &Path, stamp: &str, metadata: Value) -> Value {
    json!({"type":"user","uuid":id,"parentUuid":call,"cwd":cwd,"sessionId":CLAUDE,
    "timestamp":stamp,"sourceToolUseID":call,"sourceToolAssistantUUID":call,
    "toolUseResult":metadata,"message":{"role":"user","content":[
        {"type":"tool_result","tool_use_id":call,"is_error":false,"content":"bounded fixture result"}
    ]}})
}

fn launch(cwd: &Path, id: &str, start: &str, end: &str, command: &str) -> [Value; 3] {
    [
        tool(
            id,
            "branch-b",
            cwd,
            start,
            "Bash",
            json!({"command":command,"run_in_background":true}),
        ),
        result(
            &format!("{id}-result"),
            id,
            cwd,
            start,
            json!({"backgroundTaskId":id,"backgroundCwdHint":cwd}),
        ),
        json!({"type":"attachment","timestamp":end,"sourceToolUseID":id,
            "attachment":{"type":"task_status","taskId":id,"status":"completed"}}),
    ]
}

fn event(stamp: &str, payload: Value) -> Value {
    json!({"timestamp":stamp,"type":"event_msg","payload":payload})
}

fn response(stamp: &str, payload: Value) -> Value {
    json!({"timestamp":stamp,"type":"response_item","payload":payload})
}

fn header(thread: &str, cwd: &Path, at: &str, parent: Option<&str>) -> Value {
    json!({"timestamp":at,"type":"session_meta","payload":{
        "id":thread,"timestamp":at,"cwd":cwd,"cli_version":"0.170.0",
        "thread_source":"cli","parent_thread_id":parent
    }})
}

fn start(at: &str, turn: &str) -> Value {
    event(at, json!({"type":"task_started","turn_id":turn}))
}

fn end(at: &str, turn: &str) -> Value {
    event(at, json!({"type":"task_complete","turn_id":turn}))
}

fn replay() -> Result<(), Box<dyn Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let fixture = Fixture::new(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?
            .join(format!("target/r1b-verify/{}-{stamp}", std::process::id())),
    );
    let cwd = &fixture.repo;
    fs::create_dir_all(cwd.join(".git"))?;
    fs::create_dir_all(cwd.join("src"))?;
    let file = cwd.join("src/example.ts");
    write(&file, "current fixture\n")?;
    let source = include_str!("../../../test/fixtures/claude-code/transcript.jsonl");
    let mut main: Vec<Value> = source
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    for record in &mut main {
        if record.get("cwd").is_some() {
            record["cwd"] = json!(cwd);
        }
    }
    let at = "2026-01-03T09:59:50Z";
    main.extend([
        prompt("branch-base", None, cwd, at),
        prompt("branch-a", Some("branch-base"), cwd, at),
        prompt("branch-b", Some("branch-base"), cwd, at),
        result("early", "late-edit", cwd, at, json!({"filePath":"src/example.ts", "structuredPatch":[
            {"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-old fixture","+recorded fixture"]}
        ]})),
        tool("late-edit", "branch-a", cwd, at, "Edit", json!({"file_path":"src/example.ts"})),
        tool("spawn-worker", "branch-b", cwd, at, "Agent", json!({"description":"Fixture worker"})),
        result("worker-result", "spawn-worker", cwd, at, json!({"agentId":"worker","isAsync":true})),
        tool("spawn-conflict", "branch-b", cwd, at, "Agent", json!({"description":"Conflicting fixture"})),
        result("conflict-result", "spawn-conflict", cwd, at, json!({"agentId":"another-worker"})),
        tool("outside-read", "branch-b", cwd, at, "Read", json!({"file_path":"../outside.txt"})),
    ]);
    main.extend(launch(
        cwd,
        "fresh",
        "2026-01-03T09:59:55Z",
        "2026-01-03T10:01:00Z",
        FRESH,
    ));
    let resume = format!("codex exec resume {CODEX} --json {RESUME_ARGS}");
    main.extend(launch(
        cwd,
        "resume",
        "2026-01-03T10:05:00Z",
        "2026-01-03T10:06:00Z",
        &resume,
    ));
    main.extend(launch(
        cwd,
        "stale",
        "2026-01-03T10:10:00Z",
        "2026-01-03T10:11:00Z",
        &resume,
    ));
    main.extend(launch(
        cwd,
        "conflict",
        "2026-01-03T10:05:00Z",
        "2026-01-03T10:06:00Z",
        &resume,
    ));
    main.push(json!({"type":"last-prompt","leafUuid":"branch-b","lastPrompt":"branch-b"}));
    jsonl(&fixture.main_path(), &main)?;
    write(&fixture.root.join("outside.txt"), "outside fixture")?;
    for (id, contents) in [
        (
            "fresh",
            format!("arbitrary UUID {CHILD}\n{MARKER}{CODEX}\n"),
        ),
        ("resume", format!("{MARKER}{CODEX}\n")),
        ("conflict", format!("{MARKER}{CHILD}\n{MARKER}{CODEX}\n")),
    ] {
        write(&fixture.task(id), contents)?;
    }
    for (agent, call) in [
        ("worker", "spawn-worker"),
        ("conflicted", "spawn-conflict"),
        ("cycle-a", "from-b"),
        ("cycle-b", "from-a"),
    ] {
        let mut records = vec![prompt(&format!("prompt-{agent}"), None, cwd, at)];
        if agent.starts_with("cycle") {
            let suffix = agent.strip_prefix("cycle-").unwrap();
            records.push(tool(
                &format!("from-{suffix}"),
                &format!("prompt-{agent}"),
                cwd,
                at,
                "Agent",
                json!({"description":"Cyclic fixture"}),
            ));
        }
        jsonl(&fixture.child(agent, "jsonl"), &records)?;
        if agent != "worker" {
            write(
                &fixture.child(agent, "meta.json"),
                json!({"agentId":agent,"toolUseId":call}).to_string(),
            )?;
        }
    }

    let approved = fixture.approved()?;
    let mut observer = fixture.observer()?;
    let mut model = SessionModel::default();
    ingest(&mut observer, &mut model)?;
    let before = model.snapshot(&approved);
    let launch_id = call(&before, "fresh");
    assert_ne!(
        before.ancestry().launches[&launch_id].state,
        EvidenceState::Resolved
    );

    write(
        &fixture.child("worker", "meta.json"),
        json!({"agentId":"worker","toolUseId":"spawn-worker","spawnDepth":1}).to_string(),
    )?;
    let parent_turns = vec![
        header(CODEX, cwd, "2026-01-03T09:59:57Z", None),
        start("2026-01-03T09:59:58Z", "fresh-turn"),
        event(
            "2026-01-03T10:00:00Z",
            json!({"type":"item_completed","turn_id":"fresh-turn",
            "item":{"id":"spawn-codex","type":"SubAgentActivity","agent_thread_id":CHILD,"kind":"started"}}),
        ),
        response(
            "2026-01-03T10:00:01Z",
            json!({"type":"function_call","turn_id":"fresh-turn",
            "id":"fresh-command","call_id":"reused-call","name":"exec_command","arguments":"{}"}),
        ),
        response(
            "2026-01-03T10:00:02Z",
            json!({"type":"custom_tool_call","turn_id":"fresh-turn",
            "id":"proposed-patch","call_id":"proposed-patch","name":"apply_patch",
            "input":"*** Begin Patch\n*** Add File: src/proposed.ts\n+proposed contents\n*** End Patch"}),
        ),
        end("2026-01-03T10:00:59Z", "fresh-turn"),
        start("2026-01-03T10:05:02Z", "resume-turn"),
        response(
            "2026-01-03T10:05:03Z",
            json!({"type":"function_call","turn_id":"resume-turn",
            "id":"resume-command","call_id":"reused-call","name":"exec_command","arguments":"{}"}),
        ),
        end("2026-01-03T10:05:59Z", "resume-turn"),
        response(
            "2026-01-03T10:06:00Z",
            json!({"type":"function_call_output","turn_id":"fresh-turn",
            "id":"late-codex-result","call_id":"reused-call","output":"late Codex output"}),
        ),
    ];
    jsonl(&fixture.rollout(CODEX), &parent_turns)?;
    let source = include_str!("../../../test/fixtures/codex/current-rollout.jsonl");
    let mut nested: Vec<Value> = source
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    for line in &mut nested {
        let payload = &mut line["payload"];
        if payload.get("cwd").is_some() {
            payload["cwd"] = json!(cwd);
        }
        if payload["item"].get("cwd").is_some() {
            payload["item"]["cwd"] = json!(cwd.join("src"));
        }
    }
    jsonl(&fixture.rollout(CHILD), &nested)?;
    ingest(&mut observer, &mut model)?;
    let snapshot = model.snapshot(&approved);
    verify_reduction(&model, &snapshot);
    verify_ancestry(&fixture, &snapshot, &launch_id);
    let old_action = verify_files(&fixture, &model, &snapshot, &approved)?;

    let edit = call(&snapshot, "late-edit");
    let old_output = snapshot.tools[&edit].output[0].clone();
    let old_page = observer.read(&edit.source, 0)?;
    jsonl(
        &fixture.main_path(),
        &[prompt("replacement", None, cwd, at)],
    )?;
    ingest(&mut observer, &mut model)?;
    assert!(!model.ingest_page(edit.source, old_page));
    assert!(model.output(&old_output).is_none());
    assert!(model.open_recorded_diff(&approved, &old_action).is_err());
    println!(
        "PASS generation invalidation: stale pages, output references, and recorded diff actions expire after rewrite"
    );
    Ok(())
}

fn verify_reduction(model: &SessionModel, snapshot: &Snapshot) {
    let user = |name| {
        row(snapshot, Provider::Claude, name, |kind| {
            matches!(kind, Kind::Message { .. })
        })
    };
    let a = &snapshot.rows[&user("branch-a")];
    let b = &snapshot.rows[&user("branch-b")];
    assert_ne!(a.turn, b.turn);
    assert_eq!(
        snapshot.turns[a.turn.as_ref().unwrap()].parent,
        snapshot.turns[b.turn.as_ref().unwrap()].parent
    );
    assert_eq!(b.current_branch, Some(true));
    assert_eq!(a.current_branch, Some(false));
    let edit = call(snapshot, "late-edit");
    let run = &snapshot.tools[&edit];
    assert_eq!(run.state, EvidenceState::Resolved);
    assert_eq!(snapshot.rows[&run.results[0]].turn, a.turn);
    assert_eq!(model.output(&run.output[0]), Some("bounded fixture result"));
    let fresh = row(snapshot, Provider::Codex, "fresh-command", |kind| {
        matches!(kind, Kind::ToolCall { .. })
    });
    let resume = row(snapshot, Provider::Codex, "resume-command", |kind| {
        matches!(kind, Kind::ToolCall { .. })
    });
    assert_eq!(
        model.output(&snapshot.tools[&fresh].output[0]),
        Some("late Codex output")
    );
    assert!(snapshot.tools[&resume].results.is_empty());
    let provisional = row(
        snapshot,
        Provider::Codex,
        "fixture-provisional-user",
        |kind| matches!(kind, Kind::Message { .. }),
    );
    let completed = row(snapshot, Provider::Codex, "fixture-visible-user", |kind| {
        matches!(kind, Kind::Message { .. })
    });
    assert!(
        snapshot.rows[&provisional].duplicate_of.as_ref() == Some(&completed)
            || snapshot.rows[&completed].duplicate_of.as_ref() == Some(&provisional)
    );
    assert!(
        snapshot
            .result_states
            .values()
            .any(|state| *state == EvidenceState::Unmatched)
    );
    let codex: Vec<_> = snapshot
        .lanes
        .values()
        .find(|lane| lane.id.session.id == CODEX && lane.id.session.provider == Provider::Codex)
        .unwrap()
        .turns
        .iter()
        .map(|turn| &turn.key)
        .collect();
    assert_eq!(
        codex,
        [
            &TurnKey::Native("fresh-turn".into()),
            &TurnKey::Native("resume-turn".into())
        ]
    );
    assert_eq!(
        snapshot
            .sessions
            .values()
            .filter(|session| matches!(session.project, ProjectId::Local(_)))
            .count(),
        3
    );
    println!(
        "PASS session reduction: scoped identity, Claude branches and pre-call result, native Codex item reconciliation and turn order, and a late result bound to its first turn"
    );
}

fn verify_ancestry(fixture: &Fixture, snapshot: &Snapshot, launch_id: &RowId) {
    let ancestry = snapshot.ancestry();
    let claude = &launch_id.lane.session;
    let child = |agent: &str| LaneId {
        session: claude.clone(),
        agent: Some(agent.into()),
    };
    assert_eq!(
        ancestry.parents[&child("worker")].spawn,
        Some(call(snapshot, "spawn-worker"))
    );
    for agent in ["conflicted", "cycle-a", "cycle-b"] {
        assert_eq!(
            ancestry.parents[&child(agent)].state,
            EvidenceState::Conflicting
        );
    }
    let codex_child = snapshot
        .lanes
        .keys()
        .find(|lane| lane.session.provider == Provider::Codex && lane.session.id == CHILD)
        .unwrap();
    assert_eq!(
        ancestry.parents[codex_child]
            .parent
            .as_ref()
            .unwrap()
            .session
            .id,
        CODEX
    );
    let spawn = ancestry.parents[codex_child].spawn.as_ref().unwrap();
    assert_eq!(
        snapshot.rows[spawn].record.id.as_deref(),
        Some("spawn-codex")
    );
    let fresh = &ancestry.launches[launch_id];
    let resume = &ancestry.launches[&call(snapshot, "resume")];
    assert_eq!(
        fresh.target.as_ref().unwrap().key,
        TurnKey::Native("fresh-turn".into())
    );
    assert_eq!(
        resume.target.as_ref().unwrap().key,
        TurnKey::Native("resume-turn".into())
    );
    assert_eq!(resume.role, LaunchRole::Resume);
    assert!(ancestry.launches[&call(snapshot, "stale")].target.is_none());
    assert_eq!(
        ancestry.launches[&call(snapshot, "conflict")].state,
        EvidenceState::Conflicting
    );
    assert!(fixture.task("fresh").is_file());
    println!(
        "PASS ancestry: late rollout and metadata, exact root and nested spawn, fresh and resumed turns, conflicting task and child claims, rejected stale interval and cycles"
    );
}

fn verify_files(
    fixture: &Fixture,
    model: &SessionModel,
    snapshot: &Snapshot,
    approved: &ApprovedProjects,
) -> Result<agent_lens_runtime::observation::session::FileActionId, Box<dyn Error>> {
    let index = snapshot.files();
    let edit = call(snapshot, "late-edit");
    let action = index
        .actions()
        .find(|action| action.tool.as_ref() == Some(&edit))
        .expect("Claude edit action");
    assert_eq!(action.operation, FileOperation::Edit);
    assert_eq!(action.status, FileStatus::Applied);
    assert_eq!(action.completeness, DiffCompleteness::Hunks);
    let proposed = index
        .actions()
        .find(|action| action.path.ends_with("proposed.ts"))
        .unwrap();
    assert_eq!(proposed.status, FileStatus::Requested);
    let proposed_entry = index
        .entries()
        .find(|entry| entry.path == proposed.path)
        .unwrap();
    assert_eq!((proposed_entry.proposed, proposed_entry.applied), (1, 0));
    assert!(
        index
            .actions()
            .any(|action| action.status == FileStatus::Read)
    );
    assert!(
        index
            .actions()
            .any(|action| action.lane.session.provider == Provider::Codex
                && action.operation == FileOperation::Add
                && action.completeness == DiffCompleteness::Complete)
    );
    assert!(index.actions().all(|action| !action.path.ends_with(".env")));
    let outside = index
        .actions()
        .find(|action| action.path.ends_with("outside.txt"))
        .unwrap();
    assert!(model.open_file(approved, &outside.id).is_err());
    assert!(
        model
            .open_file(&ApprovedProjects::default(), &action.id)
            .is_err()
    );
    let current = model.open_file(approved, &action.id)?;
    assert_eq!(current.lines().next(), Some((1, "current fixture")));
    let recorded = model.open_recorded_diff(approved, &action.id)?;
    assert!(recorded.patch.contains("+recorded fixture"));
    assert_eq!(recorded.hunks[0].lines.len(), 2);
    let file = fixture.repo.join("src/example.ts");
    write(&file, "after working-file replacement\n")?;
    assert_eq!(
        model.open_file(approved, &action.id)?.text,
        "after working-file replacement\n"
    );
    assert_eq!(model.open_recorded_diff(approved, &action.id)?, recorded);
    assert_eq!(
        snapshot.files().action(&action.id).unwrap().tool.as_ref(),
        Some(&edit)
    );
    fs::remove_file(&file)?;
    assert!(model.open_file(approved, &action.id).is_err());
    assert_eq!(model.open_recorded_diff(approved, &action.id)?, recorded);
    println!(
        "PASS files: mixed Claude and Codex provenance, applied and complete recorded evidence, path fencing, current preview, and unchanged historical diff after edit and removal"
    );
    Ok(action.id.clone())
}

fn thread_id(text: &str) -> Option<&str> {
    (text.len() == 36
        && text.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        }))
    .then_some(text)
}

// Relay one structured startup ID promptly, while retaining full JSONL separately.
fn relay(log: &Path, expected: Option<&str>) -> Result<(), Box<dyn Error>> {
    let mut log = fs::File::create(log)?;
    let mut input = io::stdin().lock();
    let mut prefix = (&mut input).take(64 * 1024);
    let mut line = Vec::new();
    let mut startup = None::<String>;
    loop {
        line.clear();
        if prefix.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        log.write_all(&line)?;
        let Some(frame) = (line.last() == Some(&b'\n'))
            .then(|| serde_json::from_slice::<Value>(&line).ok())
            .flatten()
        else {
            continue;
        };
        if frame["type"] != "thread.started" {
            continue;
        }
        let id = frame["thread_id"]
            .as_str()
            .and_then(thread_id)
            .ok_or("invalid thread.started thread_id")?;
        if expected.is_some_and(|expected| !expected.eq_ignore_ascii_case(id))
            || startup
                .as_ref()
                .is_some_and(|prior| !prior.eq_ignore_ascii_case(id))
        {
            return Err("conflicting Codex startup identity".into());
        }
        if startup.is_none() {
            let mut output = io::stdout().lock();
            writeln!(output, "{MARKER}{id}")?;
            output.flush()?;
            startup = Some(id.to_owned());
        }
    }
    io::copy(&mut input, &mut log)?;
    startup.ok_or("no complete thread.started event in the first 64 KiB")?;
    Ok(())
}

fn verify_live(root: &Path) -> Result<(), Box<dyn Error>> {
    let target = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()?;
    let root = root.canonicalize()?;
    if root.parent() != Some(&target)
        || !root
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("r1b-live-"))
    {
        return Err("expected a disposable target/r1b-live-* run".into());
    }
    let mut fixture = Fixture::new(root);
    fixture.codex = target.join("r1b-live-profile");
    if fixture.codex.canonicalize()? != fixture.codex {
        return Err("expected a local disposable target/r1b-live-profile directory".into());
    }
    let marker = fs::read_to_string(fixture.task("fresh"))?;
    let thread = marker
        .trim_end()
        .strip_prefix(MARKER)
        .and_then(thread_id)
        .ok_or("missing fresh marker")?;
    let resumed = fs::read_to_string(fixture.task("resume"))?;
    assert_eq!(resumed.trim_end(), format!("{MARKER}{thread}"));
    let intervals = fs::read_to_string(fixture.root.join("intervals.txt"))?;
    let [fresh_start, fresh_end, resume_start, resume_end] =
        intervals.lines().collect::<Vec<_>>()[..]
    else {
        return Err("expected four launcher boundary timestamps".into());
    };
    let mut records = vec![prompt("branch-b", None, &fixture.repo, fresh_start)];
    records.extend(launch(
        &fixture.repo,
        "fresh",
        fresh_start,
        fresh_end,
        FRESH,
    ));
    records.extend(launch(
        &fixture.repo,
        "resume",
        resume_start,
        resume_end,
        &format!("codex exec resume {thread} --json {RESUME_ARGS}"),
    ));
    jsonl(&fixture.main_path(), &records)?;
    let mut observer = fixture.observer()?;
    let mut model = SessionModel::default();
    ingest(&mut observer, &mut model)?;
    let snapshot = model.snapshot(&fixture.approved()?);
    let ancestry = snapshot.ancestry();
    let fresh = &ancestry.launches[&call(&snapshot, "fresh")];
    let resumed = &ancestry.launches[&call(&snapshot, "resume")];
    let target = |launch: &agent_lens_runtime::observation::session::Launch| {
        assert_eq!(launch.state, EvidenceState::Resolved, "{launch:?}");
        assert_eq!(
            launch.evidence,
            Some(
                agent_lens_runtime::observation::session::LaunchEvidence::Startup(
                    agent_lens_runtime::observation::StartupEvidence::LauncherMarker,
                )
            )
        );
        launch.target.clone().expect("exact turn target")
    };
    let fresh_target = target(fresh);
    let resume_target = target(resumed);
    assert_eq!(fresh_target.lane, resume_target.lane);
    assert_eq!(fresh_target.lane.session.id, thread);
    assert_ne!(fresh_target.key, resume_target.key);
    assert!(
        matches!(fresh_target.key, TurnKey::Native(_))
            && matches!(resume_target.key, TurnKey::Native(_))
    );
    println!(
        "PASS Git Bash launcher: real fresh and resumed Codex runs emitted exact markers; one rollout matched two distinct native turns"
    );
    Ok(())
}
