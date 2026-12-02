#![forbid(unsafe_code)]

#[cfg(feature = "dev-fixtures")]
#[path = "../src/features/inspection/mod.rs"]
mod inspection;
#[cfg(feature = "dev-fixtures")]
#[allow(dead_code)]
#[path = "../src/features/projects/mod.rs"]
mod projects;
#[cfg(feature = "dev-fixtures")]
#[allow(dead_code)]
#[path = "../src/features/transcript/mod.rs"]
mod transcript;

#[cfg(feature = "dev-fixtures")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    run_desktop_fixture()
}

#[cfg(not(feature = "dev-fixtures"))]
fn main() {
    eprintln!("R1E desktop verification requires the dev-fixtures feature.");
    std::process::exit(2);
}

#[cfg(feature = "dev-fixtures")]
fn run_desktop_fixture() -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use agent_lens_runtime::observation::session::LaneId;
    use agent_lens_runtime::observation::{
        Observer, Provider, Root, RootKind, SessionKey, WatchMode,
    };
    use agent_lens_runtime::profiles::{AccountCheckResult, ProfileRegistry};
    use agent_lens_runtime::signals::SignalSettings;
    use agent_lens_runtime::usage::ledger::{
        ContextFill, ContextProvenance, DayKey, LedgerEntry, MetadataProvenance, TokenCounts,
    };
    use agent_lens_runtime::usage::refresh::now_unix_seconds;
    use agent_lens_runtime::usage::{UsageLedgerSnapshot, UsageProjection};
    use agent_lens_storage::{
        AccountState, ActiveProfileRecord, ApprovedRoot, Profile, ProfileMetadata, RetainedState,
        ShellRetainedState, StoragePaths, Store, Write as StorageWrite, WriteOutcome,
    };
    use rune::App;
    use serde_json::{Value, json};

    use crate::projects::observer::Engine;
    use crate::projects::session_key;
    use crate::projects::shared::{Page, stable_key};
    use crate::transcript::Workspace;
    use crate::transcript::shell::spec;

    if rune::is_headless() {
        rune::text::set_system_fonts(false);
    }

    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, provider, executable, home, neutral] = args.as_slice()
        && mode == "--official-status-terminal"
    {
        use agent_lens_runtime::profiles::{open_official_status_terminal, parse_provider};

        let provider = parse_provider(provider).ok_or("Use claude or codex")?;
        let mut profiles = ProfileRegistry::default();
        profiles.validate_and_register(
            "operator-check",
            "Disposable status check",
            provider,
            "operator-role-home",
            Path::new(home),
            false,
        )?;
        let profile = profiles
            .active_profile_for(provider)
            .ok_or("Disposable profile was not selected")?;
        open_official_status_terminal(profile, Some(Path::new(executable)), Path::new(neutral))?;
        println!("PASS opened the official status command in a scoped terminal");
        return Ok(());
    }
    let print_keys = args.iter().any(|a| a == "--print-keys");
    let launch_dir = match args.as_slice() {
        [mode, path] if mode == "--seed-launch" => {
            let path = std::path::PathBuf::from(path);
            fs::create_dir(&path)?;
            Some(fs::canonicalize(path)?)
        }
        _ => None,
    };

    let claude_id = "70000000-0000-4000-8000-000000000001";
    let codex_id = "70000000-0000-4000-8000-000000000002";
    let codex_child_id = "70000000-0000-4000-8000-000000000003";
    let obs_id = "70000000-0000-4000-8000-000000000009";

    let fixture_parent = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target"))
        .join("r1e-disposable");
    fs::create_dir_all(&fixture_parent)?;
    let temp = tempfile::tempdir_in(fixture_parent)?;
    let canonical_temp = temp.path().canonicalize()?;
    let fixture_root = launch_dir.as_deref().unwrap_or(&canonical_temp);
    let repo = fixture_root.join("repo");
    let claude_home = fixture_root.join("claude-home");
    let codex_home = fixture_root.join("codex-home");
    let obs_home = fixture_root.join("obs-home");
    fs::create_dir_all(repo.join(".git"))?;
    fs::create_dir_all(repo.join("src"))?;
    fs::create_dir_all(&claude_home)?;
    fs::create_dir_all(&codex_home)?;
    fs::create_dir_all(obs_home.join("projects/obs"))?;
    fs::write(repo.join("src/export.rs"), "pub fn run() {}\n")?;

    let write_jsonl = |path: &Path, rows: &[Value]| -> Result<(), Box<dyn std::error::Error>> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        let mut buf = Vec::new();
        for r in rows {
            writeln!(buf, "{r}")?;
        }
        fs::write(path, buf)?;
        Ok(())
    };

    write_jsonl(
        &claude_home.join(format!("projects/repo/{claude_id}.jsonl")),
        &[
            json!({"type":"user","uuid":"u1","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:00Z","message":{"role":"user","content":"Fix export flow"}}),
            json!({"type":"assistant","uuid":"a1","parentUuid":"u1","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:01Z","perTurnEffort":"high","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"c1","name":"Read","input":{"file_path":"src/export.rs"}}]}}),
            json!({"type":"user","uuid":"r1","parentUuid":"a1","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:02Z","sourceToolUseID":"c1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"c1","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"a2","parentUuid":"r1","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:03Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"c2","name":"Read","input":{"file_path":"src/export.rs"}}]}}),
            json!({"type":"user","uuid":"r2","parentUuid":"a2","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:04Z","sourceToolUseID":"c2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"c2","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"a3","parentUuid":"r2","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:05Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"c3","name":"Read","input":{"file_path":"src/export.rs"}}]}}),
            json!({"type":"user","uuid":"r3","parentUuid":"a3","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:06Z","sourceToolUseID":"c3","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"c3","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"a4","parentUuid":"r3","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:07Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"c4","name":"Edit","input":{"file_path":"src/export.rs"}}]}}),
            json!({"type":"user","uuid":"r4","parentUuid":"a4","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:08Z","sourceToolUseID":"c4","toolUseResult":{"filePath":"src/export.rs","structuredPatch":[{"oldStart":1,"oldLines":1,"newStart":1,"newLines":1,"lines":["-pub fn run() {}","+pub fn run() { let _ = 1; }"]}]},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"c4","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"a-sp","parentUuid":"r4","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:09Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"c-sp","name":"Agent","input":{"description":"Reviewer"}}]}}),
            json!({"type":"user","uuid":"r-sp","parentUuid":"a-sp","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:10Z","sourceToolUseID":"c-sp","toolUseResult":{"agentId":"sub-1","isAsync":true},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"c-sp","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"a-cx1","parentUuid":"r-sp","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:11Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"c-cx1","name":"Bash","input":{"command":"codex exec --json -o a.txt 'check'","run_in_background":true}}]}}),
            json!({"type":"user","uuid":"r-cx1","parentUuid":"a-cx1","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:00:12Z","sourceToolUseID":"c-cx1","toolUseResult":{"backgroundTaskId":"t-cx1","backgroundCwdHint":repo,"stdout":format!("AGENT_LENS_CODEX_SESSION={codex_id}\n")},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"c-cx1","is_error":false,"content":"ok"}]}}),
            json!({"type":"attachment","timestamp":"2026-01-03T10:00:20Z","sessionId":claude_id,"sourceToolUseID":"c-cx1","attachment":{"type":"task_status","taskId":"t-cx1","status":"completed"}}),
            json!({"type":"assistant","uuid":"a-cx2","parentUuid":"r-cx1","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:01:00Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"c-cx2","name":"Bash","input":{"command":format!("codex exec resume {codex_id} --json -o b.txt 'more'"),"run_in_background":true}}]}}),
            json!({"type":"user","uuid":"r-cx2","parentUuid":"a-cx2","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:01:01Z","sourceToolUseID":"c-cx2","toolUseResult":{"backgroundTaskId":"t-cx2","backgroundCwdHint":repo,"stdout":format!("AGENT_LENS_CODEX_SESSION={codex_id}\n")},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"c-cx2","is_error":false,"content":"ok"}]}}),
            json!({"type":"attachment","timestamp":"2026-01-03T10:01:20Z","sessionId":claude_id,"sourceToolUseID":"c-cx2","attachment":{"type":"task_status","taskId":"t-cx2","status":"completed"}}),
            json!({"type":"assistant","uuid":"a-chk","parentUuid":"r-cx2","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:01:30Z","message":{"role":"assistant","model":"claude-opus-4-6","content":[{"type":"tool_use","id":"c-chk","name":"Bash","input":{"command":"cargo test"}}]}}),
            json!({"type":"user","uuid":"r-chk","parentUuid":"a-chk","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:01:31Z","sourceToolUseID":"c-chk","toolUseResult":{"exitCode":1},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"c-chk","is_error":true,"content":"fail"}]}}),
            json!({"type":"assistant","uuid":"a-end","parentUuid":"r-chk","cwd":repo,"sessionId":claude_id,"timestamp":"2026-01-03T10:01:32Z","message":{"id":"export-response","role":"assistant","model":"claude-opus-4-6","stop_reason":"end_turn","usage":{"input_tokens":12000,"cache_read_input_tokens":40000,"cache_creation_input_tokens":2000,"output_tokens":5000},"content":[{"type":"text","text":"Turn completed"}]}}),
        ],
    )?;

    fs::create_dir_all(claude_home.join(format!("projects/repo/{claude_id}/subagents")))?;
    fs::write(
        claude_home.join(format!(
            "projects/repo/{claude_id}/subagents/agent-sub-1.meta.json"
        )),
        serde_json::to_string(
            &json!({"agentId":"sub-1","toolUseId":"c-sp","agentType":"Reviewer","model":"claude-sonnet-4-5","spawnDepth":1}),
        )?,
    )?;
    write_jsonl(
        &claude_home.join(format!(
            "projects/repo/{claude_id}/subagents/agent-sub-1.jsonl"
        )),
        &[
            json!({"type":"user","uuid":"su1","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:10Z","message":{"role":"user","content":"Inspect exports"}}),
            json!({"type":"assistant","uuid":"sa1","parentUuid":"su1","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:11Z","message":{"role":"assistant","model":"claude-sonnet-4-5","content":[{"type":"tool_use","id":"sc1","name":"Read","input":{"file_path":"src/export.rs"}}]}}),
            json!({"type":"user","uuid":"sr1","parentUuid":"sa1","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:11Z","sourceToolUseID":"sc1","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"sc1","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"sa2","parentUuid":"sr1","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:12Z","message":{"role":"assistant","model":"claude-sonnet-4-5","content":[{"type":"tool_use","id":"sc2","name":"Read","input":{"file_path":"src/export.rs"}}]}}),
            json!({"type":"user","uuid":"sr2","parentUuid":"sa2","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:12Z","sourceToolUseID":"sc2","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"sc2","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"sa3","parentUuid":"sr2","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:13Z","message":{"role":"assistant","model":"claude-sonnet-4-5","content":[{"type":"tool_use","id":"sc3","name":"Read","input":{"file_path":"src/export.rs"}}]}}),
            json!({"type":"user","uuid":"sr3","parentUuid":"sa3","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:13Z","sourceToolUseID":"sc3","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"sc3","is_error":false,"content":"ok"}]}}),
            json!({"type":"assistant","uuid":"sa-nested","parentUuid":"sr3","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:14Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"sc-nested","name":"Agent","input":{"description":"Verify the retry case"}}]}}),
            json!({"type":"user","uuid":"sr-nested","parentUuid":"sa-nested","cwd":repo,"sessionId":claude_id,"agentId":"sub-1","timestamp":"2026-01-03T10:00:15Z","sourceToolUseID":"sc-nested","toolUseResult":{"agentId":"sub-2","isAsync":true},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"sc-nested","is_error":false,"content":"ok"}]}}),
        ],
    )?;

    fs::write(
        claude_home.join(format!(
            "projects/repo/{claude_id}/subagents/agent-sub-2.meta.json"
        )),
        serde_json::to_string(
            &json!({"agentId":"sub-2","toolUseId":"sc-nested","agentType":"Verifier","model":"claude-sonnet-4-5","spawnDepth":2,"finished":true}),
        )?,
    )?;
    write_jsonl(
        &claude_home.join(format!(
            "projects/repo/{claude_id}/subagents/agent-sub-2.jsonl"
        )),
        &[
            json!({"type":"user","uuid":"nested-u","cwd":repo,"sessionId":claude_id,"agentId":"sub-2","timestamp":"2026-01-03T10:00:15Z","message":{"role":"user","content":"Verify the retry case"}}),
            json!({"type":"assistant","uuid":"nested-a","parentUuid":"nested-u","cwd":repo,"sessionId":claude_id,"agentId":"sub-2","timestamp":"2026-01-03T10:00:18Z","message":{"role":"assistant","stop_reason":"end_turn","content":[{"type":"text","text":"The retry preserves the attachment."}]}}),
        ],
    )?;

    write_jsonl(
        &codex_home.join(format!(
            "sessions/2026/01/03/rollout-2026-01-03T10-00-11-{codex_id}.jsonl"
        )),
        &[
            json!({"timestamp":"2026-01-03T10:00:11Z","type":"session_meta","payload":{"id":codex_id,"timestamp":"2026-01-03T10:00:11Z","cwd":repo,"cli_version":"0.170.0","thread_source":"cli"}}),
            json!({"timestamp":"2026-01-03T10:00:12Z","type":"turn_context","payload":{"model":"gpt-5.3-codex","effort":"medium"}}),
            json!({"timestamp":"2026-01-03T10:00:12Z","type":"event_msg","payload":{"type":"task_started","turn_id":"cx-1"}}),
            json!({"timestamp":"2026-01-03T10:00:15Z","type":"event_msg","payload":{"type":"item_completed","turn_id":"cx-1","item":{"type":"SubAgentActivity","id":"sa-c","agent_thread_id":codex_child_id,"kind":"started"}}}),
            json!({"timestamp":"2026-01-03T10:00:16Z","type":"event_msg","payload":{"type":"token_count","info":{"model_context_window":100000,"last_token_usage":{"input_tokens":92000,"output_tokens":300}}}}),
            json!({"timestamp":"2026-01-03T10:00:19Z","type":"event_msg","payload":{"type":"task_complete","turn_id":"cx-1"}}),
            json!({"timestamp":"2026-01-03T10:01:01Z","type":"event_msg","payload":{"type":"task_started","turn_id":"cx-2"}}),
            json!({"timestamp":"2026-01-03T10:01:19Z","type":"event_msg","payload":{"type":"task_complete","turn_id":"cx-2"}}),
        ],
    )?;
    write_jsonl(
        &codex_home.join(format!(
            "sessions/2026/01/03/rollout-2026-01-03T10-00-15-{codex_child_id}.jsonl"
        )),
        &[
            json!({"timestamp":"2026-01-03T10:00:15Z","type":"session_meta","payload":{"id":codex_child_id,"timestamp":"2026-01-03T10:00:15Z","cwd":repo,"cli_version":"0.170.0","thread_source":"subagent","parent_thread_id":codex_id}}),
            json!({"timestamp":"2026-01-03T10:00:16Z","type":"event_msg","payload":{"type":"task_started","turn_id":"cx-ch-1"}}),
            json!({"timestamp":"2026-01-03T10:00:18Z","type":"event_msg","payload":{"type":"task_complete","turn_id":"cx-ch-1"}}),
        ],
    )?;
    write_jsonl(
        &obs_home.join(format!("projects/obs/{obs_id}.jsonl")),
        &[
            json!({"type":"user","uuid":"obs-u","cwd":repo,"sessionId":obs_id,"timestamp":"2026-01-03T09:00:00Z","message":{"role":"user","content":"Unassigned check"}}),
        ],
    )?;

    if let Some(base) = &launch_dir {
        let previous_id = "70000000-0000-4000-8000-000000000010";
        write_jsonl(
            &claude_home.join(format!("projects/repo/{previous_id}.jsonl")),
            &[
                json!({"type":"user","uuid":"previous-u","cwd":repo,"sessionId":previous_id,"timestamp":"2026-01-02T10:00:00Z","message":{"role":"user","content":"Review export tests"}}),
                json!({"type":"assistant","uuid":"previous-a","parentUuid":"previous-u","cwd":repo,"sessionId":previous_id,"timestamp":"2026-01-02T10:01:00Z","message":{"id":"previous-response","role":"assistant","stop_reason":"end_turn","usage":{"input_tokens":1700,"output_tokens":500},"content":[{"type":"text","text":"Reviewed the download tests."}]}}),
            ],
        )?;
        let paths = StoragePaths::new(base.join("config"), base.join("data"), base.join("cache"));
        let mut store = Store::open(paths)?;
        for (profile_id, provider_id, home, label, account_state) in [
            (
                "work-claude",
                "claude",
                &claude_home,
                "Work Claude",
                AccountState::Unknown,
            ),
            (
                "work-codex",
                "codex",
                &codex_home,
                "Work Codex",
                AccountState::SignedOut,
            ),
        ] {
            let root_id = format!("root-{profile_id}");
            let writes = [
                StorageWrite::ApproveRoot(ApprovedRoot {
                    id: root_id.clone(),
                    path: home.to_str().ok_or("Invalid fixture path")?.to_owned(),
                }),
                StorageWrite::SaveProfile(Profile {
                    id: profile_id.into(),
                    provider_id: provider_id.into(),
                    root_id,
                }),
                StorageWrite::SaveProfileMetadata(ProfileMetadata {
                    profile_id: profile_id.into(),
                    label: label.into(),
                    is_default_home: false,
                    last_checked_at: (account_state == AccountState::SignedOut)
                        .then_some(now_unix_seconds() - 120),
                    account_state,
                    unknown_reason: None,
                }),
                StorageWrite::SetActiveProfile(ActiveProfileRecord {
                    provider_id: provider_id.into(),
                    profile_id: profile_id.into(),
                }),
            ];
            for write in writes {
                assert_eq!(store.apply(write)?, WriteOutcome::Committed);
            }
        }
        println!("PASS seeded disposable regular-executable state with two approved profiles");
        return Ok(());
    }

    let roots = vec![
        Root::profile(Provider::Claude, "work-claude", &claude_home),
        Root::profile(Provider::Codex, "work-codex", &codex_home),
        Root::observation(Provider::Claude, obs_home.join("projects")),
    ];
    let mut engine = Engine::new(roots, vec![repo.clone()], WatchMode::PollOnly)?;
    let main_lane = LaneId::root(SessionKey {
        provider: Provider::Claude,
        scope: RootKind::Profile("work-claude".into()),
        id: claude_id.into(),
    });
    // The production observer pages child transcripts and metadata on session selection.
    while engine.advance(Some(&main_lane), true) {}
    let projection = engine.project(None);

    let claude_key = projection
        .snapshot
        .sessions
        .keys()
        .find(|k| k.id == claude_id)
        .expect("claude session")
        .clone();
    let codex_key = projection
        .snapshot
        .sessions
        .keys()
        .find(|k| k.id == codex_id)
        .expect("codex session")
        .clone();
    let codex_child_key = projection
        .snapshot
        .sessions
        .keys()
        .find(|k| k.id == codex_child_id)
        .expect("codex child session")
        .clone();
    let obs_key = projection
        .snapshot
        .sessions
        .keys()
        .find(|k| k.id == obs_id)
        .expect("obs session")
        .clone();

    let claude_lane = LaneId::root(claude_key.clone());
    let sub_lane = LaneId {
        session: claude_key.clone(),
        agent: Some("sub-1".to_owned()),
    };
    let codex_lane = LaneId::root(codex_key.clone());
    let codex_child_lane = LaneId::root(codex_child_key.clone());

    if print_keys {
        println!("claude={}", session_key(&claude_lane));
        println!("sub={}", session_key(&sub_lane));
        println!("agent_sub={}", stable_key("r1c-agent", &sub_lane));
        let loop_signal = projection
            .signals
            .row_to_loop
            .values()
            .find(|signal| signal.anchor.lane == claude_lane)
            .ok_or("Fixture loop unavailable")?;
        println!(
            "loop_toggle={}-toggle",
            stable_key("r1e-loop-group", &loop_signal.anchor)
        );
        for (name, lane) in [("sub_spawn", &sub_lane), ("child_spawn", &codex_child_lane)] {
            let edge = projection
                .ancestry
                .parents
                .get(lane)
                .ok_or("Fixture parent unavailable")?;
            let spawn = edge.spawn.as_ref().ok_or("Fixture spawn row unavailable")?;
            println!("{name}={}", crate::transcript::row_key(spawn));
            if name == "child_spawn" {
                println!(
                    "codex_child={}",
                    stable_key("r1c-linked-agent", &(spawn, lane))
                );
            }
        }
        let launches = projection.ancestry.launches_for_session(&codex_key);
        if launches.len() != 2 {
            return Err("Expected two exact launch edges".into());
        }
        println!("launch_spawn={}", crate::transcript::row_key(launches[0].0));
        println!(
            "codex={}",
            stable_key("r1c-linked-agent", &(launches[0].0, &codex_lane))
        );
        return Ok(());
    }

    // Build ProfileRegistry with Work Claude (Unknown + reason) and Work Codex (Simulated SignedOut)
    let retained = RetainedState {
        roots: vec![
            ApprovedRoot {
                id: "r1".into(),
                path: claude_home.to_string_lossy().into_owned(),
            },
            ApprovedRoot {
                id: "r2".into(),
                path: codex_home.to_string_lossy().into_owned(),
            },
        ],
        profiles: vec![
            Profile {
                id: "work-claude".into(),
                provider_id: "claude".into(),
                root_id: "r1".into(),
            },
            Profile {
                id: "work-codex".into(),
                provider_id: "codex".into(),
                root_id: "r2".into(),
            },
        ],
        ..RetainedState::default()
    };
    let shell_ret = ShellRetainedState {
        profile_metadata: vec![
            ProfileMetadata {
                profile_id: "work-claude".into(),
                label: "Work Claude".into(),
                is_default_home: false,
                last_checked_at: None,
                account_state: AccountState::Unknown,
                unknown_reason: Some("Automatic status probe gated until R2J.".into()),
            },
            ProfileMetadata {
                profile_id: "work-codex".into(),
                label: "Work Codex".into(),
                is_default_home: false,
                last_checked_at: Some(now_unix_seconds() - 120),
                account_state: AccountState::SignedOut,
                unknown_reason: None,
            },
        ],
        ..ShellRetainedState::default()
    };
    let mut profiles = ProfileRegistry::from_storage(&retained, &shell_ret);
    profiles.apply_simulated_check(
        "work-codex",
        AccountCheckResult {
            state: AccountState::SignedOut,
            auth_mode: None,
            checked_at: now_unix_seconds() - 120,
            unknown_reason: None,
        },
    );

    // Seed UsageProjection for Usage & Model table verification with missing effort and unassigned scope.
    let now = now_unix_seconds();
    let day = DayKey::from_unix_seconds(now, 0);
    let dummy_src = {
        let mut obs = Observer::new(
            vec![Root::profile(Provider::Claude, "work-claude", &claude_home)],
            WatchMode::PollOnly,
        )?;
        obs.reconcile();
        obs.catalog()[0].sources[0]
    };
    let usage_entries = vec![
        LedgerEntry {
            source: dummy_src,
            generation: 1,
            session: claude_key.clone(),
            lane: claude_lane.clone(),
            is_child: false,
            project: "repo".into(),
            day: day.clone(),
            timestamp_unix: Some(now),
            model: "claude-opus-4-6".into(),
            model_provenance: MetadataProvenance::Recorded,
            effort: "high".into(),
            effort_provenance: MetadataProvenance::Recorded,
            counts: TokenCounts {
                fresh_input: 12_000,
                cache_read: 40_000,
                cache_write: 2_000,
                output: 5_000,
                total: 59_000,
                ..TokenCounts::default()
            },
        },
        LedgerEntry {
            source: dummy_src,
            generation: 1,
            session: obs_key.clone(),
            lane: LaneId::root(obs_key),
            is_child: false,
            project: "repo".into(),
            day,
            timestamp_unix: Some(now),
            model: "unknown".into(),
            model_provenance: MetadataProvenance::Missing,
            effort: "unknown".into(),
            effort_provenance: MetadataProvenance::Missing,
            counts: TokenCounts {
                fresh_input: 1_000,
                output: 500,
                total: 1_500,
                ..TokenCounts::default()
            },
        },
    ];
    let mut contexts = BTreeMap::new();
    contexts.insert(
        codex_lane.clone(),
        ContextFill {
            lane: codex_lane.clone(),
            input_tokens: Some(92_000),
            capacity: Some(100_000),
            used_percent: Some(92.0),
            approximate: true,
            provenance: ContextProvenance::CodexLastRequest,
            observed_at: Some(now),
            unavailable_reason: None,
        },
    );
    let mut active = BTreeMap::new();
    active.insert(Provider::Claude, "work-claude".into());
    active.insert(Provider::Codex, "work-codex".into());
    inspection::usage::set_fixture_projection(
        UsageProjection {
            ledger: UsageLedgerSnapshot {
                entries: usage_entries,
                backfill: agent_lens_runtime::usage::ledger::BackfillProgress {
                    discovered_sources: 2,
                    scanned_sources: 2,
                    complete: true,
                },
                skipped_unknown: 0,
            },
            session_snapshots: BTreeMap::new(),
            session_provenance: BTreeMap::new(),
            contexts,
            quota_samples: Vec::new(),
            alerts: Vec::new(),
            alert_settings: Default::default(),
            relay_records: BTreeMap::new(),
            last_refresh_error: BTreeMap::new(),
            last_refresh_summary: BTreeMap::new(),
            signed_in_route_verified: false,
            active_profiles: active,
        },
        0,
    );

    let mut app = spec(Workspace::default);
    app.scenes = &[
        ("r1e-accounts", |state| {
            state.page = Page::Accounts;
        }),
        ("r1e-settings", |state| {
            state.page = Page::Settings;
        }),
        ("r1e-usage", |state| {
            state.page = Page::Usage;
        }),
    ];

    App::new(app)
        .init(move || {
            let mut state = Workspace::default().with_shell_state(
                profiles,
                SignalSettings::default(),
                &[],
                None,
            );
            state.projection = projection;
            state.selected = Some(claude_lane.clone());
            state.rows = crate::transcript::build_rows(&state.projection, &claude_lane, Page::Chat);
            state.row_end = state.rows.len();
            state
        })
        .try_run()?;

    Ok(())
}
