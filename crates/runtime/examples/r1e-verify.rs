use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use agent_lens_runtime::observation::session::{
    ApprovedProjects, LaneId, SessionModel, TurnId, TurnKey,
};
use agent_lens_runtime::observation::{Observer, Provider, Root, RootKind, SourceClass, WatchMode};
use agent_lens_runtime::profiles::{
    ProfileError, ProfileRegistry, VERIFIED_PROBE_ENABLED, build_official_status_launch,
    decode_claude_auth_status, decode_codex_login_status, detect_ambient_override,
};
use agent_lens_runtime::signals::{
    ChecksOutcome, ContextAlertTracker, LoopState, ParentTarget, RunStatsLedger, SignalSettings,
    derive_signals, resolve_parent,
};
use agent_lens_runtime::usage::ledger::{
    ContextFill, ContextLevel, ContextProvenance, MetadataProvenance,
};
use agent_lens_storage::{
    AccountState, ApprovedRoot, Profile, ProfileMetadata, RetainedState, ShellRetainedState,
};
use serde_json::{Value, json};

const CLAUDE_SESS: &str = "60000000-0000-4000-8000-000000000001";
const CODEX_SESS: &str = "60000000-0000-4000-8000-000000000002";
const CODEX_CHILD: &str = "60000000-0000-4000-8000-000000000003";
const CLAUDE_PROFILE: &str = "work-claude";
const CODEX_PROFILE: &str = "work-codex";

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return run_offline_replay();
    }
    Err("r1e-verify supports no live CLI flags; run offline with no arguments".into())
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    Ok(())
}

fn jsonl(path: &Path, records: &[Value]) -> Result<(), Box<dyn Error>> {
    let mut buf = Vec::new();
    for rec in records {
        writeln!(buf, "{rec}")?;
    }
    write_file(path, &buf)
}

fn ingest_all(observer: &mut Observer, model: &mut SessionModel) -> Result<(), Box<dyn Error>> {
    for change in observer.reconcile() {
        model.apply_change(change);
    }
    let mut sources: Vec<_> = observer
        .catalog()
        .iter()
        .flat_map(|e| e.sources.iter().copied())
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

fn run_offline_replay() -> Result<(), Box<dyn Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?
        .join(format!("target/r1e-verify/{}-{stamp}", std::process::id()));
    let repo = root.join("repo");
    let claude_home = root.join("claude-home");
    let claude_custom = root.join("claude-custom");
    let codex_home = root.join("codex-home");
    let unassigned_dir = root.join("unassigned-claude");
    fs::create_dir_all(repo.join(".git"))?;
    fs::create_dir_all(repo.join("src"))?;
    fs::create_dir_all(&claude_home)?;
    fs::create_dir_all(&claude_custom)?;
    fs::create_dir_all(&codex_home)?;
    fs::create_dir_all(unassigned_dir.join("projects/obs"))?;
    fs::write(repo.join("src/app.rs"), "fn main() {}\n")?;
    fs::write(repo.join("README.md"), "# Docs\n")?;

    // 1. Mixed parent/child Claude + Codex fixtures:
    // - Turn 1 (Completed): Read loop (3x) -> Edit -> Reset loop -> Failed check (`cargo test` exit 1) => Historical loop + LastCheckFailed
    // - Turn 2 (Completed): Edit README.md only (ignored glob) -> No DoneWithoutChecks!
    // - Turn 3 (Completed): Edit src/app.rs + TaskOutput polling with CHANGED output (no loop) + TaskOutput polling with UNCHANGED output (3x -> live/historical loop) + Unknown check result (`cargo check` without exit code) => CheckResultUnknown
    // - Turn 4 (Completed): Claude spawns Codex fresh & resume launches + Codex child thread; Codex edits src/app.rs, Claude runs passing `cargo test` (exit 0) => cleared!
    // - Turn 5 (Failed): Edit src/app.rs with api_error => NO DoneWithoutChecks badge on Failed turn!
    // - Turn 6 (Completed): Edit src/app.rs with NO checks => NoChecksAfterEdits (and active Live loop on trailing open turn or separate child lane)
    let claude_main = claude_home.join(format!("projects/repo/{CLAUDE_SESS}.jsonl"));
    let claude_records = vec![
        // Turn 1: Read loop x3, Edit, cargo test exit 1
        json!({"type":"user","uuid":"t1-u","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:00Z","message":{"role":"user","content":"Turn 1"}}),
        json!({"type":"assistant","uuid":"t1-r1","parentUuid":"t1-u","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:01Z","perTurnEffort":"high","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-r1","name":"Read","input":{"file_path":"src/app.rs"}}]}}),
        json!({"type":"user","uuid":"t1-r1-res","parentUuid":"t1-r1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:02Z","sourceToolUseID":"call-r1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-r1","is_error":false,"content":"fn main() {}"}]}}),
        json!({"type":"assistant","uuid":"t1-r2","parentUuid":"t1-r1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:03Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-r2","name":"Read","input":{"file_path":"src/app.rs"}}]}}),
        json!({"type":"user","uuid":"t1-r2-res","parentUuid":"t1-r2","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:04Z","sourceToolUseID":"call-r2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-r2","is_error":false,"content":"fn main() {}"}]}}),
        json!({"type":"assistant","uuid":"t1-r3","parentUuid":"t1-r2-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:05Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-r3","name":"Read","input":{"file_path":"src/app.rs"}}]}}),
        json!({"type":"user","uuid":"t1-r3-res","parentUuid":"t1-r3","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:06Z","sourceToolUseID":"call-r3","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-r3","is_error":false,"content":"fn main() {}"}]}}),
        json!({"type":"assistant","uuid":"t1-e1","parentUuid":"t1-r3-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:07Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-e1","name":"Edit","input":{"file_path":"src/app.rs"}}]}}),
        json!({"type":"user","uuid":"t1-e1-res","parentUuid":"t1-e1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:08Z","sourceToolUseID":"call-e1","toolUseResult":{"filePath":"src/app.rs","structuredPatch":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-fn main() {}","+fn main() { println!(\"v1\"); }"]}]},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-e1","is_error":false,"content":"ok"}]}}),
        json!({"type":"assistant","uuid":"t1-c1","parentUuid":"t1-e1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:09Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-c1","name":"Bash","input":{"command":"cargo test --workspace"}}]}}),
        json!({"type":"user","uuid":"t1-c1-res","parentUuid":"t1-c1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:10Z","sourceToolUseID":"call-c1","toolUseResult":{"exitCode":1},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-c1","is_error":true,"content":"test failed"}]}}),
        json!({"type":"assistant","uuid":"t1-end","parentUuid":"t1-c1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:00:11Z","message":{"role":"assistant","model":"claude-opus-4-6","stop_reason":"end_turn","content":[{"type":"text","text":"Done turn 1"}]}}),
        // Turn 2: Ignored docs edit only (README.md)
        json!({"type":"user","uuid":"t2-u","parentUuid":"t1-end","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:01:00Z","message":{"role":"user","content":"Turn 2 docs"}}),
        json!({"type":"assistant","uuid":"t2-e1","parentUuid":"t2-u","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:01:01Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-t2-e1","name":"Edit","input":{"file_path":"README.md"}}]}}),
        json!({"type":"user","uuid":"t2-e1-res","parentUuid":"t2-e1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:01:02Z","sourceToolUseID":"call-t2-e1","toolUseResult":{"filePath":"README.md","structuredPatch":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-# Docs","+# Docs updated"]}]},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-t2-e1","is_error":false,"content":"ok"}]}}),
        json!({"type":"assistant","uuid":"t2-end","parentUuid":"t2-e1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:01:03Z","message":{"role":"assistant","model":"claude-opus-4-6","stop_reason":"end_turn","content":[{"type":"text","text":"Updated README"}]}}),
        // Turn 3: Polling with changed output (progress!) then unchanged output x3 (loop!), plus Edit + Unknown check result
        json!({"type":"user","uuid":"t3-u","parentUuid":"t2-end","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:00Z","message":{"role":"user","content":"Turn 3 poll & unknown check"}}),
        json!({"type":"assistant","uuid":"t3-p1","parentUuid":"t3-u","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:01Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-p1","name":"TaskOutput","input":{"task_id":"bg-1"}}]}}),
        json!({"type":"user","uuid":"t3-p1-res","parentUuid":"t3-p1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:02Z","sourceToolUseID":"call-p1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-p1","content":"step 1"}]}}),
        json!({"type":"assistant","uuid":"t3-p2","parentUuid":"t3-p1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:03Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-p2","name":"TaskOutput","input":{"task_id":"bg-1"}}]}}),
        json!({"type":"user","uuid":"t3-p2-res","parentUuid":"t3-p2","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:04Z","sourceToolUseID":"call-p2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-p2","content":"step 2"}]}}),
        json!({"type":"assistant","uuid":"t3-p3","parentUuid":"t3-p2-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:05Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-p3","name":"TaskOutput","input":{"task_id":"bg-1"}}]}}),
        json!({"type":"user","uuid":"t3-p3-res","parentUuid":"t3-p3","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:06Z","sourceToolUseID":"call-p3","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-p3","content":"step 2"}]}}),
        json!({"type":"assistant","uuid":"t3-p4","parentUuid":"t3-p3-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:07Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-p4","name":"TaskOutput","input":{"task_id":"bg-1"}}]}}),
        json!({"type":"user","uuid":"t3-p4-res","parentUuid":"t3-p4","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:08Z","sourceToolUseID":"call-p4","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-p4","content":"step 2"}]}}),
        json!({"type":"assistant","uuid":"t3-e1","parentUuid":"t3-p4-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:09Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-t3-e1","name":"Edit","input":{"file_path":"src/app.rs"}}]}}),
        json!({"type":"user","uuid":"t3-e1-res","parentUuid":"t3-e1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:10Z","sourceToolUseID":"call-t3-e1","toolUseResult":{"filePath":"src/app.rs","structuredPatch":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-v1","+v2"]}]},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-t3-e1","is_error":false,"content":"ok"}]}}),
        json!({"type":"assistant","uuid":"t3-c1","parentUuid":"t3-e1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:11Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-t3-c1","name":"Bash","input":{"command":"cargo check"}}]}}),
        json!({"type":"user","uuid":"t3-c1-res","parentUuid":"t3-c1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:12Z","sourceToolUseID":"call-t3-c1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-t3-c1"}]}}),
        json!({"type":"assistant","uuid":"t3-end","parentUuid":"t3-c1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:02:13Z","message":{"role":"assistant","model":"claude-opus-4-6","stop_reason":"end_turn","content":[{"type":"text","text":"Done turn 3"}]}}),
        // Turn 4: Subagent + Codex fresh & resume launches + passing check
        json!({"type":"user","uuid":"t4-u","parentUuid":"t3-end","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:03:00Z","message":{"role":"user","content":"Turn 4 multi-agent"}}),
        json!({"type":"assistant","uuid":"t4-spawn","parentUuid":"t4-u","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:03:01Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-agent-1","name":"Agent","input":{"description":"Helper"}}]}}),
        json!({"type":"user","uuid":"t4-spawn-res","parentUuid":"t4-spawn","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:03:02Z","sourceToolUseID":"call-agent-1","toolUseResult":{"agentId":"sub-1","isAsync":true},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-agent-1","is_error":false,"content":"started"}]}}),
        json!({"type":"assistant","uuid":"t4-cx1","parentUuid":"t4-spawn-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:03:05Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-cx1","name":"Bash","input":{"command":"codex exec --json -o a.txt 'edit'","run_in_background":true}}]}}),
        json!({"type":"user","uuid":"t4-cx1-res","parentUuid":"t4-cx1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:03:06Z","sourceToolUseID":"call-cx1","toolUseResult":{"backgroundTaskId":"task-cx1","backgroundCwdHint":repo,"stdout":format!("AGENT_LENS_CODEX_SESSION={CODEX_SESS}\n")},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-cx1","is_error":false,"content":"started"}]}}),
        json!({"type":"attachment","timestamp":"2026-01-03T10:03:20Z","sessionId":CLAUDE_SESS,"sourceToolUseID":"call-cx1","attachment":{"type":"task_status","taskId":"task-cx1","status":"completed"}}),
        json!({"type":"assistant","uuid":"t4-cx2","parentUuid":"t4-cx1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:04:00Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-cx2","name":"Bash","input":{"command":format!("codex exec resume {CODEX_SESS} --json -o b.txt 'more'"),"run_in_background":true}}]}}),
        json!({"type":"user","uuid":"t4-cx2-res","parentUuid":"t4-cx2","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:04:01Z","sourceToolUseID":"call-cx2","toolUseResult":{"backgroundTaskId":"task-cx2","backgroundCwdHint":repo,"stdout":format!("AGENT_LENS_CODEX_SESSION={CODEX_SESS}\n")},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-cx2","is_error":false,"content":"started"}]}}),
        json!({"type":"attachment","timestamp":"2026-01-03T10:04:20Z","sessionId":CLAUDE_SESS,"sourceToolUseID":"call-cx2","attachment":{"type":"task_status","taskId":"task-cx2","status":"completed"}}),
        json!({"type":"assistant","uuid":"t4-pass","parentUuid":"t4-cx2-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:04:30Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-pass","name":"Bash","input":{"command":"cargo test"}}]}}),
        json!({"type":"user","uuid":"t4-pass-res","parentUuid":"t4-pass","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:04:31Z","sourceToolUseID":"call-pass","toolUseResult":{"exitCode":0},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-pass","is_error":false,"content":"all ok"}]}}),
        json!({"type":"assistant","uuid":"t4-end","parentUuid":"t4-pass-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:04:32Z","message":{"role":"assistant","model":"claude-opus-4-6","stop_reason":"end_turn","content":[{"type":"text","text":"Passed after Codex edit"}]}}),
        // Turn 5: Failed turn with edit -> NO DoneWithoutChecks!
        json!({"type":"user","uuid":"t5-u","parentUuid":"t4-end","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:05:00Z","message":{"role":"user","content":"Turn 5 fail"}}),
        json!({"type":"assistant","uuid":"t5-e1","parentUuid":"t5-u","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:05:01Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-t5-e1","name":"Edit","input":{"file_path":"src/app.rs"}}]}}),
        json!({"type":"user","uuid":"t5-e1-res","parentUuid":"t5-e1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:05:02Z","sourceToolUseID":"call-t5-e1","toolUseResult":{"filePath":"src/app.rs","structuredPatch":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-v2","+v3"]}]},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-t5-e1","is_error":false,"content":"ok"}]}}),
        json!({"type":"assistant","uuid":"t5-err","parentUuid":"t5-e1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:05:03Z","isApiErrorMessage":true,"message":{"role":"assistant","model":"claude-opus-4-6","stop_reason":"api_error","content":[{"type":"text","text":"API error"}]}}),
        // Turn 6: Completed with edit and NO check -> NoChecksAfterEdits
        json!({"type":"user","uuid":"t6-u","parentUuid":"t5-err","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:06:00Z","message":{"role":"user","content":"Turn 6 no checks"}}),
        json!({"type":"assistant","uuid":"t6-e1","parentUuid":"t6-u","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:06:01Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"call-t6-e1","name":"Edit","input":{"file_path":"src/app.rs"}}]}}),
        json!({"type":"user","uuid":"t6-e1-res","parentUuid":"t6-e1","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:06:02Z","sourceToolUseID":"call-t6-e1","toolUseResult":{"filePath":"src/app.rs","structuredPatch":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-v3","+v4"]}]},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"call-t6-e1","is_error":false,"content":"ok"}]}}),
        json!({"type":"assistant","uuid":"t6-end","parentUuid":"t6-e1-res","cwd":repo,"sessionId":CLAUDE_SESS,"timestamp":"2026-01-03T10:06:03Z","message":{"role":"assistant","model":"claude-opus-4-6","stop_reason":"end_turn","content":[{"type":"text","text":"Done turn 6"}]}}),
    ];
    jsonl(&claude_main, &claude_records)?;

    // Claude child subagent `sub-1` with a LIVE loop (open turn, 3x Read) + ChildMetadata model/missing effort
    let sub_meta = claude_home.join(format!(
        "projects/repo/{CLAUDE_SESS}/subagents/agent-sub-1.meta.json"
    ));
    write_file(
        &sub_meta,
        serde_json::to_string(&json!({"agentId":"sub-1","toolUseId":"call-agent-1","agentType":"Reviewer","model":"claude-sonnet-4-5","spawnDepth":1}))?.as_bytes(),
    )?;
    let sub_jsonl = claude_home.join(format!(
        "projects/repo/{CLAUDE_SESS}/subagents/agent-sub-1.jsonl"
    ));
    jsonl(
        &sub_jsonl,
        &[
            json!({"type":"user","uuid":"s1-u","cwd":repo,"sessionId":CLAUDE_SESS,"agentId":"sub-1","timestamp":"2026-01-03T10:03:02Z","message":{"role":"user","content":"Review"}}),
            json!({"type":"assistant","uuid":"s1-r1","parentUuid":"s1-u","cwd":repo,"sessionId":CLAUDE_SESS,"agentId":"sub-1","timestamp":"2026-01-03T10:03:03Z","message":{"role":"assistant","model":"claude-sonnet-4-5","content":[{"type":"tool_use","id":"sr1","name":"Read","input":{"file_path":"src/app.rs"}}]}}),
            json!({"type":"user","uuid":"s1-r1-res","parentUuid":"s1-r1","cwd":repo,"sessionId":CLAUDE_SESS,"agentId":"sub-1","timestamp":"2026-01-03T10:03:03Z","sourceToolUseID":"sr1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"sr1","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"s1-r2","parentUuid":"s1-r1-res","cwd":repo,"sessionId":CLAUDE_SESS,"agentId":"sub-1","timestamp":"2026-01-03T10:03:04Z","message":{"role":"assistant","model":"claude-sonnet-4-5","content":[{"type":"tool_use","id":"sr2","name":"Read","input":{"file_path":"src/app.rs"}}]}}),
            json!({"type":"user","uuid":"s1-r2-res","parentUuid":"s1-r2","cwd":repo,"sessionId":CLAUDE_SESS,"agentId":"sub-1","timestamp":"2026-01-03T10:03:04Z","sourceToolUseID":"sr2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"sr2","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"s1-r3","parentUuid":"s1-r2-res","cwd":repo,"sessionId":CLAUDE_SESS,"agentId":"sub-1","timestamp":"2026-01-03T10:03:05Z","message":{"role":"assistant","model":"claude-sonnet-4-5","content":[{"type":"tool_use","id":"sr3","name":"Read","input":{"file_path":"src/app.rs"}}]}}),
            json!({"type":"user","uuid":"s1-r3-res","parentUuid":"s1-r3","cwd":repo,"sessionId":CLAUDE_SESS,"agentId":"sub-1","timestamp":"2026-01-03T10:03:05Z","sourceToolUseID":"sr3","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"sr3","is_error":false,"content":"ok"}]}}),
        ],
    )?;

    // Codex rollout (multi-launch target) + Codex child rollout + context window + compaction!
    let codex_rollout = codex_home.join(format!(
        "sessions/2026/01/03/rollout-2026-01-03T10-03-05-{CODEX_SESS}.jsonl"
    ));
    jsonl(
        &codex_rollout,
        &[
            json!({"timestamp":"2026-01-03T10:03:05Z","type":"session_meta","payload":{"id":CODEX_SESS,"timestamp":"2026-01-03T10:03:05Z","cwd":repo,"cli_version":"0.170.0","thread_source":"cli"}}),
            json!({"timestamp":"2026-01-03T10:03:06Z","type":"turn_context","payload":{"model":"gpt-5.3-codex","effort":"medium"}}),
            json!({"timestamp":"2026-01-03T10:03:06Z","type":"event_msg","payload":{"type":"task_started","turn_id":"cx-turn-1"}}),
            json!({"timestamp":"2026-01-03T10:03:07Z","type":"event_msg","payload":{"type":"item_completed","turn_id":"cx-turn-1","item":{"type":"FileChange","id":"fc1","status":"completed","changes":{"src/app.rs":{"type":"update","move_path":null,"unified_diff":"@@ -1 +1 @@\n-v2\n+v3"}}}}}),
            json!({"timestamp":"2026-01-03T10:03:08Z","type":"event_msg","payload":{"type":"item_completed","turn_id":"cx-turn-1","item":{"type":"SubAgentActivity","id":"sa1","agent_thread_id":CODEX_CHILD,"kind":"started"}}}),
            json!({"timestamp":"2026-01-03T10:03:10Z","type":"event_msg","payload":{"type":"token_count","info":{"model_context_window":100000,"last_token_usage":{"input_tokens":92000,"output_tokens":500}}}}),
            json!({"timestamp":"2026-01-03T10:03:19Z","type":"event_msg","payload":{"type":"task_complete","turn_id":"cx-turn-1"}}),
            json!({"timestamp":"2026-01-03T10:04:01Z","type":"event_msg","payload":{"type":"task_started","turn_id":"cx-turn-2"}}),
            json!({"timestamp":"2026-01-03T10:04:19Z","type":"event_msg","payload":{"type":"task_complete","turn_id":"cx-turn-2"}}),
        ],
    )?;

    let codex_child_rollout = codex_home.join(format!(
        "sessions/2026/01/03/rollout-2026-01-03T10-03-08-{CODEX_CHILD}.jsonl"
    ));
    jsonl(
        &codex_child_rollout,
        &[
            json!({"timestamp":"2026-01-03T10:03:08Z","type":"session_meta","payload":{"id":CODEX_CHILD,"timestamp":"2026-01-03T10:03:08Z","cwd":repo,"cli_version":"0.170.0","thread_source":"subagent","parent_thread_id":CODEX_SESS}}),
            json!({"timestamp":"2026-01-03T10:03:09Z","type":"event_msg","payload":{"type":"task_started","turn_id":"child-t1"}}),
            json!({"timestamp":"2026-01-03T10:03:11Z","type":"event_msg","payload":{"type":"task_complete","turn_id":"child-t1"}}),
        ],
    )?;

    // Unassigned observation-only Claude session (missing effort + missing model!)
    let obs_sess = "60000000-0000-4000-8000-000000000009";
    jsonl(
        &unassigned_dir.join(format!("projects/obs/{obs_sess}.jsonl")),
        &[
            json!({"type":"user","uuid":"obs-1","cwd":repo,"sessionId":obs_sess,"timestamp":"2026-01-03T09:00:00Z","message":{"role":"user","content":"Unassigned prompt"}}),
        ],
    )?;

    let mut observer = Observer::new(
        vec![
            Root::profile(Provider::Claude, CLAUDE_PROFILE, &claude_home),
            Root::profile(Provider::Codex, CODEX_PROFILE, &codex_home),
            Root::observation(Provider::Claude, unassigned_dir.join("projects")),
        ],
        WatchMode::PollOnly,
    )?;
    let mut model = SessionModel::default();
    ingest_all(&mut observer, &mut model)?;

    let mut approved = ApprovedProjects::default();
    approved.approve(&repo)?;
    let snapshot = model.snapshot(&approved);
    let ancestry = snapshot.ancestry();
    let files = snapshot.files();
    let settings = SignalSettings::default();
    let mut stats_ledger = RunStatsLedger::default();
    let sigs = derive_signals(
        &snapshot,
        &ancestry,
        &files,
        &BTreeMap::new(),
        &settings,
        &mut stats_ledger,
        |r| model.output(r),
    );

    let claude_root_lane = LaneId::root(
        snapshot
            .sessions
            .keys()
            .find(|k| k.id == CLAUDE_SESS)
            .expect("claude session")
            .clone(),
    );
    let claude_sub_lane = LaneId {
        session: claude_root_lane.session.clone(),
        agent: Some("sub-1".to_owned()),
    };
    let codex_root_lane = LaneId::root(
        snapshot
            .sessions
            .keys()
            .find(|k| k.id == CODEX_SESS)
            .expect("codex session")
            .clone(),
    );
    let codex_child_lane = LaneId::root(
        snapshot
            .sessions
            .keys()
            .find(|k| k.id == CODEX_CHILD)
            .expect("codex child")
            .clone(),
    );

    // Check loops:
    // - Claude main: Read loop (3x, Historical) + TaskOutput polling loop (3x, Historical; first 2 polls had changed output!)
    let main_loops = sigs
        .loops_by_lane
        .get(&claude_root_lane)
        .expect("main loops");
    assert_eq!(main_loops.len(), 2);
    assert_eq!(main_loops[0].tool_name, "Read");
    assert_eq!(main_loops[0].rows.len(), 3);
    assert_eq!(main_loops[0].state, LoopState::Historical);
    assert!(main_loops[1].is_polling);
    assert_eq!(main_loops[1].rows.len(), 3); // step 2 repeated 3x; step 1->step 2 reset streak!
    assert_eq!(main_loops[1].state, LoopState::Historical);

    // - Subagent: live Read loop (3x, Live)
    let sub_loops = sigs.loops_by_lane.get(&claude_sub_lane).expect("sub loops");
    assert_eq!(sub_loops.len(), 1);
    assert_eq!(sub_loops[0].state, LoopState::Live);

    // Check configurable threshold=4 suppresses 3x streaks:
    let high_thresh_settings = SignalSettings {
        loop_threshold: 4,
        ..SignalSettings::default()
    };
    let mut dummy_ledger = RunStatsLedger::default();
    let high_thresh_sigs = derive_signals(
        &snapshot,
        &ancestry,
        &files,
        &BTreeMap::new(),
        &high_thresh_settings,
        &mut dummy_ledger,
        |r| model.output(r),
    );
    assert!(high_thresh_sigs.loops_by_lane.is_empty());
    println!("PASS loop threshold, reset, and polling progress vs unchanged output");

    // Check Done without checks outcomes:
    let turn_id = |native: &str| TurnId {
        lane: claude_root_lane.clone(),
        key: TurnKey::Native(native.to_owned()),
    };
    assert!(matches!(
        sigs.checks_by_turn
            .get(&turn_id("t1-u"))
            .map(|c| &c.outcome),
        Some(ChecksOutcome::LastCheckFailed {
            exit_code: Some(1),
            ..
        })
    ));
    assert!(
        !sigs.checks_by_turn.contains_key(&turn_id("t2-u")),
        "ignored docs edit"
    );
    assert!(matches!(
        sigs.checks_by_turn
            .get(&turn_id("t3-u"))
            .map(|c| &c.outcome),
        Some(ChecksOutcome::CheckResultUnknown { .. })
    ));
    assert!(
        !sigs.checks_by_turn.contains_key(&turn_id("t4-u")),
        "Codex edit + Claude passing check must clear"
    );
    assert!(
        !sigs.checks_by_turn.contains_key(&turn_id("t5-u")),
        "Failed turn gets no badge"
    );
    assert!(matches!(
        sigs.checks_by_turn
            .get(&turn_id("t6-u"))
            .map(|c| &c.outcome),
        Some(ChecksOutcome::NoChecksAfterEdits {
            changed_files: 1,
            ..
        })
    ));
    println!(
        "PASS all three Done without checks outcomes, ignored docs, cross-lane checks, and failed turn exclusion"
    );

    // Check Context thresholds, compaction reset, and alerts (off by default, 1 alert per epoch, single Critical on jump):
    let cx_ctx = sigs.contexts.get(&codex_root_lane).expect("codex context");
    assert_eq!(cx_ctx.level, Some(ContextLevel::Critical));
    assert_eq!(cx_ctx.compaction_epoch, 0);

    let mut tracker_default = ContextAlertTracker::default();
    let _ = tracker_default.evaluate(&sigs.contexts, &settings, false);
    assert!(
        tracker_default.active_alerts().is_empty(),
        "context alerts must stay off by default"
    );

    let alert_settings = SignalSettings {
        context_alerts_enabled: true,
        ..SignalSettings::default()
    };
    let mut tracker = ContextAlertTracker::default();
    // Historical discovery suppresses alert while recording watermark:
    let _ = tracker.evaluate(&sigs.contexts, &alert_settings, true);
    assert!(tracker.active_alerts().is_empty());

    // Live jump straight past 70% and 90% on a fresh lane gives ONE Critical alert:
    let mut live_contexts = BTreeMap::new();
    live_contexts.insert(
        claude_root_lane.clone(),
        agent_lens_runtime::signals::ContextSignal {
            lane: claude_root_lane.clone(),
            fill: ContextFill {
                lane: claude_root_lane.clone(),
                input_tokens: Some(93_000),
                capacity: Some(100_000),
                used_percent: Some(93.0),
                approximate: false,
                provenance: ContextProvenance::ClaudeRelay,
                observed_at: Some(100),
                unavailable_reason: None,
            },
            level: Some(ContextLevel::Critical),
            compaction_epoch: 0,
            cleared_by_compaction: false,
        },
    );
    let wms1 = tracker.evaluate(&live_contexts, &alert_settings, false);
    assert_eq!(wms1.len(), 1);
    assert_eq!(tracker.active_alerts().len(), 1);
    assert_eq!(tracker.active_alerts()[0].level, ContextLevel::Critical);
    // Re-evaluating same epoch emits no duplicate alert:
    let wms2 = tracker.evaluate(&live_contexts, &alert_settings, false);
    assert!(wms2.is_empty());
    assert_eq!(tracker.active_alerts().len(), 1);

    // Append compaction to Codex rollout and verify context clears until next sample & epoch advances:
    let mut cx_lines: Vec<Value> = fs::read_to_string(&codex_rollout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    cx_lines.push(json!({"timestamp":"2026-01-03T10:04:30Z","type":"compacted","payload":{}}));
    jsonl(&codex_rollout, &cx_lines)?;
    ingest_all(&mut observer, &mut model)?;
    let snap_after_compact = model.snapshot(&approved);
    let sigs_after_compact = derive_signals(
        &snap_after_compact,
        &snap_after_compact.ancestry(),
        &snap_after_compact.files(),
        &BTreeMap::new(),
        &alert_settings,
        &mut stats_ledger,
        |r| model.output(r),
    );
    let cx_after = sigs_after_compact
        .contexts
        .get(&codex_root_lane)
        .expect("codex ctx after compact");
    assert_eq!(cx_after.level, None, "compaction must clear context level");
    assert_eq!(cx_after.compaction_epoch, 1);
    assert_eq!(sigs_after_compact.stats.context_critical_sessions, 1);
    assert_eq!(sigs_after_compact.stats.compactions_after_crossing, 1);

    // New post-compaction sample at 75% in epoch 1 triggers High alert for epoch 1:
    live_contexts
        .get_mut(&claude_root_lane)
        .unwrap()
        .compaction_epoch = 1;
    live_contexts.get_mut(&claude_root_lane).unwrap().level = Some(ContextLevel::High);
    live_contexts
        .get_mut(&claude_root_lane)
        .unwrap()
        .fill
        .used_percent = Some(75.0);
    let wms3 = tracker.evaluate(&live_contexts, &alert_settings, false);
    assert_eq!(wms3.len(), 1);
    assert_eq!(tracker.active_alerts().len(), 2);
    println!("PASS context thresholds, compaction reset, and single alert per epoch");

    // Replacing the snapshot invalidates absent generations; replay restores counts once.
    let prev_tool_calls = sigs_after_compact.stats.tool_calls;
    let empty_snapshot = Default::default();
    let cleared_stats = derive_signals(
        &empty_snapshot,
        &empty_snapshot.ancestry(),
        &empty_snapshot.files(),
        &BTreeMap::new(),
        &alert_settings,
        &mut stats_ledger,
        |_| None,
    );
    assert_eq!(cleared_stats.stats.tool_calls, 0);
    let sigs_replay = derive_signals(
        &snap_after_compact,
        &snap_after_compact.ancestry(),
        &snap_after_compact.files(),
        &BTreeMap::new(),
        &alert_settings,
        &mut stats_ledger,
        |r| model.output(r),
    );
    assert_eq!(sigs_replay.stats.tool_calls, prev_tool_calls);
    assert_eq!(sigs_replay.stats.loop_streaks, 3);
    assert_eq!(sigs_replay.stats.done_without_checks_turns, 2); // t1 + t6
    assert_eq!(sigs_replay.stats.check_unknown_turns, 1); // t3
    println!("PASS generation-safe RunStats without double counting");

    // Check exact parent navigation across every lane relation + multi-launch chooser + unavailable:
    match resolve_parent(
        &snap_after_compact,
        &snap_after_compact.ancestry(),
        &BTreeMap::new(),
        &claude_root_lane,
    ) {
        ParentTarget::Hidden => {}
        other => panic!("expected Hidden for root, got {other:?}"),
    }
    match resolve_parent(
        &snap_after_compact,
        &snap_after_compact.ancestry(),
        &BTreeMap::new(),
        &claude_sub_lane,
    ) {
        ParentTarget::Single {
            parent_lane,
            spawn_row: Some(_),
        } if parent_lane == claude_root_lane => {}
        other => panic!("expected Single Claude parent, got {other:?}"),
    }
    match resolve_parent(
        &snap_after_compact,
        &snap_after_compact.ancestry(),
        &BTreeMap::new(),
        &codex_child_lane,
    ) {
        ParentTarget::Single {
            parent_lane,
            spawn_row: Some(_),
        } if parent_lane == codex_root_lane => {}
        other => panic!("expected Single Codex parent, got {other:?}"),
    }
    match resolve_parent(
        &snap_after_compact,
        &snap_after_compact.ancestry(),
        &BTreeMap::new(),
        &codex_root_lane,
    ) {
        ParentTarget::Multiple { choices } => {
            assert_eq!(choices.len(), 2, "fresh + resume launches");
            assert!(
                choices[0].started >= choices[1].started,
                "newest launch must come first"
            );
        }
        other => panic!("expected Multiple launch choices, got {other:?}"),
    }
    let unresolved_lane = LaneId {
        session: claude_root_lane.session.clone(),
        agent: Some("missing-subagent".to_owned()),
    };
    match resolve_parent(
        &snap_after_compact,
        &snap_after_compact.ancestry(),
        &BTreeMap::new(),
        &unresolved_lane,
    ) {
        ParentTarget::Unavailable { reason } => {
            assert!(!reason.is_empty());
        }
        other => panic!("expected Unavailable for unresolved child, got {other:?}"),
    }
    // Also verify missing parent source:
    let mut unavail = BTreeMap::new();
    unavail.insert(claude_root_lane.session.clone(), "Source removed");
    assert!(matches!(
        resolve_parent(
            &snap_after_compact,
            &snap_after_compact.ancestry(),
            &unavail,
            &claude_sub_lane,
        ),
        ParentTarget::Unavailable { .. }
    ));
    println!(
        "PASS exact parent navigation across Claude child, Codex child, multi-launch Codex, and unresolved states"
    );

    // Check observed model/effort tied to evidence source & Missing state:
    let main_obs = sigs_after_compact
        .model_effort_by_lane
        .get(&claude_root_lane)
        .expect("main obs");
    assert_eq!(main_obs.model.as_deref(), Some("claude-opus-4-6"));
    assert_eq!(main_obs.model_provenance, MetadataProvenance::Recorded);
    assert_eq!(main_obs.effort.as_deref(), Some("high"));
    assert_eq!(main_obs.effort_provenance, MetadataProvenance::Recorded);
    assert!(main_obs.model_evidence.is_some());
    assert!(main_obs.effort_evidence.is_some());

    let sub_obs = sigs_after_compact
        .model_effort_by_lane
        .get(&claude_sub_lane)
        .expect("sub obs");
    assert_eq!(sub_obs.model.as_deref(), Some("claude-sonnet-4-5"));
    assert_eq!(sub_obs.effort, None);
    assert_eq!(sub_obs.effort_provenance, MetadataProvenance::Missing);
    assert_eq!(sub_obs.effort_evidence, None);

    let obs_lane = LaneId::root(
        snapshot
            .sessions
            .keys()
            .find(|k| k.id == obs_sess)
            .expect("obs session")
            .clone(),
    );
    let obs_me = sigs_after_compact
        .model_effort_by_lane
        .get(&obs_lane)
        .expect("obs obs");
    assert_eq!(obs_me.model_provenance, MetadataProvenance::Missing);
    assert_eq!(obs_me.effort_provenance, MetadataProvenance::Missing);
    println!("PASS observed model and effort provenance with explicit Missing state");

    // Check ProfileRegistry validation, active & unassigned scope, decoders, and scoped terminal launch spec:
    assert!(!registry_probe_enabled());
    let retained = RetainedState {
        roots: vec![ApprovedRoot {
            id: "r1".into(),
            path: claude_home.to_string_lossy().into_owned(),
        }],
        profiles: vec![Profile {
            id: CLAUDE_PROFILE.into(),
            provider_id: "claude".into(),
            root_id: "r1".into(),
        }],
        ..RetainedState::default()
    };
    let shell_ret = ShellRetainedState {
        profile_metadata: vec![ProfileMetadata {
            profile_id: CLAUDE_PROFILE.into(),
            label: "Work Claude".into(),
            is_default_home: false,
            last_checked_at: None,
            account_state: AccountState::Unknown,
            unknown_reason: Some("Gated in R1E".into()),
        }],
        ..ShellRetainedState::default()
    };
    let mut registry = ProfileRegistry::from_storage(&retained, &shell_ret);
    assert_eq!(
        registry.profile_label(&RootKind::Profile(CLAUDE_PROFILE.into())),
        "Work Claude"
    );
    assert_eq!(
        registry.profile_label(&RootKind::Observation(123)),
        "Unassigned"
    );

    // Reject duplicate home:
    assert!(matches!(
        registry.validate_and_register(
            "dup",
            "Dup",
            Provider::Claude,
            "r-dup",
            &claude_home,
            false
        ),
        Err(ProfileError::DuplicateHome(_))
    ));
    // Reject overlapping child home:
    let nested_dir = claude_home.join("nested");
    fs::create_dir_all(&nested_dir)?;
    assert!(matches!(
        registry.validate_and_register(
            "nested",
            "Nested",
            Provider::Claude,
            "r-nested",
            &nested_dir,
            false
        ),
        Err(ProfileError::OverlappingHome(_))
    ));
    // Register valid second profile + switch active:
    registry.validate_and_register(
        "custom-claude",
        "Custom Claude",
        Provider::Claude,
        "r2",
        &claude_custom,
        false,
    )?;
    assert!(
        registry
            .set_active(Provider::Claude, "custom-claude")
            .is_some()
    );
    assert_eq!(
        registry
            .active_profile_for(Provider::Claude)
            .map(|p| p.id.as_str()),
        Some("custom-claude")
    );

    // Simulate status decoders (SignedOut, ExternalConfiguration, Unknown):
    let claude_out = decode_claude_auth_status(1, br#"{"loggedIn":false}"#, 100);
    assert_eq!(claude_out.state, AccountState::SignedOut);
    let claude_unk = decode_claude_auth_status(1, b"not-json", 101);
    assert_eq!(claude_unk.state, AccountState::Unknown);
    assert!(claude_unk.unknown_reason.is_some());
    let codex_out = decode_codex_login_status(1, b"", b"Not logged in", 102);
    assert_eq!(codex_out.state, AccountState::SignedOut);
    let codex_ext = decode_codex_login_status(0, b"Logged in using an API key", b"", 103);
    assert_eq!(codex_ext.state, AccountState::ExternalConfiguration);
    let codex_unk = decode_codex_login_status(1, b"garbled", b"", 104);
    assert_eq!(codex_unk.state, AccountState::Unknown);
    assert!(codex_unk.unknown_reason.is_some());

    // Ambient conflict detection & scoped terminal command builder (no live CLI execution!):
    let work_profile = registry.profiles.get(CLAUDE_PROFILE).unwrap();
    let conflict = detect_ambient_override(
        work_profile,
        &[(
            "CLAUDE_CONFIG_DIR".into(),
            claude_custom.to_string_lossy().into_owned(),
        )],
    );
    assert!(conflict.is_some());

    let fake_exe = root.join("claude.exe");
    write_file(&fake_exe, b"MZ")?;
    let spec = build_official_status_launch(work_profile, Some(&fake_exe), &repo)?;
    assert_eq!(spec.args, vec!["auth", "status", "--json"]);
    assert!(
        spec.environment
            .iter()
            .any(|(k, v)| k == "CLAUDE_CONFIG_DIR" && *v == work_profile.home_path)
    );
    let mut mismatched_default = registry.profiles["custom-claude"].clone();
    mismatched_default.is_default_home = true;
    assert!(build_official_status_launch(&mismatched_default, Some(&fake_exe), &repo).is_err());
    println!(
        "PASS profile validation, unassigned scope, status decoders, and scoped terminal launch spec"
    );

    let _ = claude_records;
    Ok(())
}

fn registry_probe_enabled() -> bool {
    VERIFIED_PROBE_ENABLED
}
