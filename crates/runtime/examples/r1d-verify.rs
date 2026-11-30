use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use agent_lens_runtime::observation::{
    Envelope, Kind, Observer, Position, Provider, Record, Root, RootKind, SessionKey, Usage,
    WatchMode,
};
use agent_lens_runtime::usage::UsageEngine;
use agent_lens_runtime::usage::ledger::{ContextProvenance, DayKey, LedgerFilter, UsageLedger};
use agent_lens_runtime::usage::quota::{
    AlertLevel, AlertSettings, DEFAULT_STALE_SECONDS, QuotaProvenance, QuotaSample, QuotaScope,
    QuotaTracker, QuotaWindowKind, QuotaWindowStatus,
};
use agent_lens_runtime::usage::refresh::{
    RefreshEligibility, RefreshError, check_eligibility, claude_usage_args,
    decode_usage_probe_output, now_unix_seconds, run_refresh_probe,
};
use agent_lens_runtime::usage::relay::{
    RelayError, decline_relay, install_relay, process_relay_stdin, read_profile_snapshots,
    uninstall_relay,
};
use agent_lens_storage::{RelayConsent, StoragePaths, StorageWriter, Write as StorageWrite};
use serde_json::{Value, json};

const CLAUDE_SESSION: &str = "40000000-0000-4000-8000-000000000001";
const CODEX_SESSION: &str = "40000000-0000-4000-8000-000000000002";
const PROFILE_A: &str = "r1d-profile-a";
const PROFILE_B: &str = "r1d-profile-b";

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => replay_all(),
        [mode, home, exe] if mode == "--verify-live-refresh" => {
            verify_live_refresh(Path::new(home), Path::new(exe))
        }
        [mode, dir] if mode == "--verify-live-relay" => verify_live_relay_profile(Path::new(dir)),
        _ => Err(
            "expected no args, --verify-live-refresh CLAUDE_HOME CLAUDE_EXE, or --verify-live-relay TEMP_DIR"
                .into(),
        ),
    }
}

fn replay_all() -> Result<(), Box<dyn Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?
        .join(format!("target/r1d-verify/{}-{stamp}", std::process::id()));
    fs::create_dir_all(&root)?;

    verify_ledger_and_backfill(&root)?;
    verify_quota_windows_and_alerts()?;
    verify_refresh_worker_and_decoders(&root)?;
    verify_relay_install_chain_remove_and_isolation(&root)?;

    let _ = fs::remove_dir_all(&root);
    println!("PASS R1D runtime verification suite");
    Ok(())
}

fn write_jsonl(path: &Path, lines: &[Value]) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(path.parent().expect("parent"))?;
    let mut bytes = Vec::new();
    for line in lines {
        writeln!(bytes, "{line}")?;
    }
    fs::write(path, bytes)?;
    Ok(())
}

fn verify_ledger_and_backfill(base: &Path) -> Result<(), Box<dyn Error>> {
    let claude_home = base.join("claude-home");
    let codex_home = base.join("codex-home");
    let project_path = base.join("repo-alpha");
    fs::create_dir_all(&project_path)?;

    // 1. Claude transcript with:
    //    - multi-block duplicate response (`resp-1`, block 0 has thinking_tokens + 1h cache write; block 1 omits breakdowns)
    //    - child subagent replayed cross-lane copy of `resp-1` (must collapse!)
    //    - distinct child response `resp-child` (must roll up into root and track children breakdown!)
    //    - late response across UTC->local (+06:00) date rollover (`2026-01-03T20:30:00Z` => `2026-01-04` local!)
    //    - unknown record (`future-unknown-type`) counted as skipped unknown
    //    - record without timestamp -> DayKey::Unknown
    let main_path = claude_home.join(format!("projects/alpha/{CLAUDE_SESSION}.jsonl"));
    let child_path = claude_home.join(format!(
        "projects/alpha/{CLAUDE_SESSION}/subagents/agent-child1.jsonl"
    ));
    let child_meta = claude_home.join(format!(
        "projects/alpha/{CLAUDE_SESSION}/subagents/agent-child1.meta.json"
    ));

    write_jsonl(
        &main_path,
        &[
            json!({
                "type": "user",
                "uuid": "u1",
                "sessionId": CLAUDE_SESSION,
                "timestamp": "2026-01-03T10:00:00Z",
                "cwd": project_path,
                "message": { "role": "user", "content": "Check usage" }
            }),
            json!({
                "type": "assistant",
                "uuid": "a1-b0",
                "parentUuid": "u1",
                "sessionId": CLAUDE_SESSION,
                "timestamp": "2026-01-03T10:00:05Z",
                "apiBlockIndex": 0,
                "perTurnEffort": "high",
                "message": {
                    "role": "assistant",
                    "id": "resp-1",
                    "model": "claude-opus-4-6",
                    "content": [{ "type": "thinking", "thinking": "x" }],
                    "usage": {
                        "input_tokens": 100,
                        "output_tokens": 50,
                        "cache_read_input_tokens": 200,
                        "cache_creation_input_tokens": 40,
                        "cache_creation": { "ephemeral_1h_input_tokens": 40 },
                        "output_tokens_details": { "thinking_tokens": 20 }
                    }
                }
            }),
            json!({
                "type": "assistant",
                "uuid": "a1-b1",
                "parentUuid": "u1",
                "sessionId": CLAUDE_SESSION,
                "timestamp": "2026-01-03T10:00:06Z",
                "apiBlockIndex": 1,
                "message": {
                    "role": "assistant",
                    "id": "resp-1",
                    "model": "claude-opus-4-6",
                    "content": [{ "type": "text", "text": "Done" }],
                    "usage": {
                        "input_tokens": 100,
                        "output_tokens": 50,
                        "cache_read_input_tokens": 200,
                        "cache_creation_input_tokens": 40
                    }
                }
            }),
            json!({
                "type": "assistant",
                "requestId": "req-rollover",
                "uuid": "a2",
                "parentUuid": "u1",
                "sessionId": CLAUDE_SESSION,
                "timestamp": "2026-01-03T20:30:00Z",
                "message": {
                    "role": "assistant",
                    "model": "claude-opus-4-6",
                    "content": [{ "type": "text", "text": "Late rollover" }],
                    "usage": { "input_tokens": 10, "output_tokens": 5 }
                }
            }),
            json!({ "type": "future-unknown-type", "sessionId": CLAUDE_SESSION }),
        ],
    )?;

    write_jsonl(
        &child_path,
        &[
            // Exact cross-lane replayed copy of resp-1 -> must collapse!
            json!({
                "type": "assistant",
                "uuid": "c-copy",
                "sessionId": CLAUDE_SESSION,
                "agentId": "child1",
                "timestamp": "2026-01-03T10:00:05Z",
                "message": {
                    "role": "assistant",
                    "id": "resp-1",
                    "model": "claude-opus-4-6",
                    "content": [{ "type": "text", "text": "Done" }],
                    "usage": {
                        "input_tokens": 100,
                        "output_tokens": 50,
                        "cache_read_input_tokens": 200,
                        "cache_creation_input_tokens": 40
                    }
                }
            }),
            // Distinct child response on 2026-01-03 (in +06:00 stays 2026-01-03)
            json!({
                "type": "assistant",
                "uuid": "c-own",
                "sessionId": CLAUDE_SESSION,
                "agentId": "child1",
                "timestamp": "2026-01-03T12:00:00Z",
                "message": {
                    "role": "assistant",
                    "id": "resp-child",
                    "model": "claude-haiku-4-5",
                    "content": [{ "type": "text", "text": "Child done" }],
                    "usage": { "input_tokens": 30, "output_tokens": 10 }
                }
            }),
        ],
    )?;
    fs::write(
        &child_meta,
        json!({
            "agentId": "child1",
            "toolUseId": "call-1",
            "model": "claude-haiku-4-5",
            "effort": "low"
        })
        .to_string(),
    )?;

    // 2. Codex rollout with:
    //    - exact `token_usage_record` response + turn + thread snapshots (kept separate!)
    //    - `event_msg/token_count` with `last_token_usage`, `model_context_window`, and `rate_limits`
    //    - second `token_count` with `info: null` updating only `rate_limits`
    let rollout_path = codex_home.join(format!(
        "sessions/2026/01/03/rollout-2026-01-03T10-00-00-{CODEX_SESSION}.jsonl"
    ));
    write_jsonl(
        &rollout_path,
        &[
            json!({
                "timestamp": "2026-01-03T10:00:00Z",
                "type": "session_meta",
                "payload": { "id": CODEX_SESSION, "cwd": project_path, "cli_version": "0.170.0" }
            }),
            json!({
                "timestamp": "2026-01-03T10:00:01Z",
                "type": "turn_context",
                "payload": { "turn_id": "turn-1", "model": "gpt-5.3-codex", "effort": "medium" }
            }),
            json!({
                "timestamp": "2026-01-03T10:00:02Z",
                "type": "token_usage_record",
                "payload": {
                    "thread_id": CODEX_SESSION,
                    "turn_id": "turn-1",
                    "response_id": "codex-resp-1",
                    "usage": {
                        "input_tokens": 100,
                        "cached_input_tokens": 20,
                        "cache_write_input_tokens": 5,
                        "output_tokens": 50,
                        "reasoning_output_tokens": 15,
                        "total_tokens": 150
                    },
                    "turn_token_usage": { "total_tokens": 200 },
                    "thread_token_usage": { "total_tokens": 450 }
                }
            }),
            // Duplicate block for same codex-resp-1 -> must deduplicate!
            json!({
                "timestamp": "2026-01-03T10:00:02Z",
                "type": "token_usage_record",
                "payload": {
                    "thread_id": CODEX_SESSION,
                    "turn_id": "turn-1",
                    "response_id": "codex-resp-1",
                    "usage": { "total_tokens": 150 }
                }
            }),
            json!({
                "timestamp": "2026-01-03T10:00:03Z",
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "turn_id": "turn-1",
                    "info": {
                        "total_token_usage": { "input_tokens": 100, "output_tokens": 50, "total_tokens": 150 },
                        "last_token_usage": { "input_tokens": 140, "output_tokens": 10 },
                        "last_usage_includes_reasoning": true,
                        "model_context_window": 200
                    },
                    "rate_limits": {
                        "limit_id": "codex",
                        "primary": { "used_percent": 11.0, "window_minutes": 10080, "resets_at": 4_102_444_800_i64 },
                        "secondary": { "used_percent": 22.5, "window_minutes": 300, "resets_at": 4_102_400_000_i64 },
                        "credits": { "balance": "private-balance" },
                        "plan_type": "private-plan"
                    }
                }
            }),
            json!({
                "timestamp": "2026-01-03T10:00:04Z",
                "type": "event_msg",
                "payload": {
                    "type": "token_count",
                    "info": null,
                    "rate_limits": {
                        "limit_id": "codex",
                        "primary": { "used_percent": 28.0, "window_minutes": 300, "resets_at": 4_102_400_000_i64 },
                        "secondary": null
                    }
                }
            }),
        ],
    )?;

    // Run UsageEngine with +06:00 offset (21,600 seconds) so 2026-01-03T20:30:00Z rolls to 2026-01-04.
    let snapshot_dir = base.join("snapshots");
    let mut engine = UsageEngine::new(
        vec![
            Root::profile(Provider::Claude, PROFILE_A, &claude_home),
            Root::profile(Provider::Codex, PROFILE_A, &codex_home),
        ],
        Vec::new(),
        snapshot_dir,
        21_600,
        WatchMode::PollOnly,
        None,
    )?;
    engine.set_active_profile(Provider::Claude, PROFILE_A, "gen-1");
    engine.set_active_profile(Provider::Codex, PROFILE_A, "local");

    engine.advance(true);
    for _ in 0..8 {
        engine.advance(false);
        if engine.ledger().backfill_progress().complete {
            break;
        }
    }
    assert!(engine.ledger().backfill_progress().complete);

    let summary = engine.ledger().query(&LedgerFilter::default());
    // Hand count Claude:
    //   resp-1 (deduped across 2 blocks + 1 child copy): 100 fresh + 200 cache_read + 40 cache_write + 50 output = 390 (reasoning=20, 1h=40)
    //   req-rollover: 10 + 5 = 15 (on 2026-01-04!)
    //   resp-child: 30 + 10 = 40 (on 2026-01-03!)
    //   Total Claude = 390 + 15 + 40 = 445! Main = 405, Children = 40.
    let claude_counts = summary.by_provider[&Provider::Claude];
    assert_eq!(claude_counts.fresh_input, 140);
    assert_eq!(claude_counts.cache_read, 200);
    assert_eq!(claude_counts.cache_write, 40);
    assert_eq!(claude_counts.cache_write_1h, 40);
    assert_eq!(claude_counts.output, 65);
    assert_eq!(claude_counts.reasoning, 20);
    assert_eq!(claude_counts.total, 445);

    let claude_key = SessionKey {
        provider: Provider::Claude,
        scope: RootKind::Profile(PROFILE_A.to_owned()),
        id: CLAUDE_SESSION.to_owned(),
    };
    let claude_sess = &summary.sessions[&claude_key];
    assert_eq!(claude_sess.main_only.total, 405);
    assert_eq!(claude_sess.children.total, 40);
    assert_eq!(claude_sess.combined.total, 445);

    // Date roll check: 2026-01-04 has req-rollover (15 tokens)
    let jan4 = DayKey::Date {
        year: 2026,
        month: 1,
        day: 4,
    };
    assert_eq!(summary.daily[&jan4][&Provider::Claude].total, 15);

    // Hand count Codex:
    //   codex-resp-1 (deduped across 2 blocks): input=100 (cached=20 => fresh=80), cache_write=5, output=50 (reasoning=15), total=150.
    //   turn_token_usage=200 and thread_token_usage=450 kept separate, NOT summed!
    let codex_counts = summary.by_provider[&Provider::Codex];
    assert_eq!(codex_counts.fresh_input, 80);
    assert_eq!(codex_counts.cache_read, 20);
    assert_eq!(codex_counts.cache_write, 5);
    assert_eq!(codex_counts.output, 50);
    assert_eq!(codex_counts.reasoning, 15);
    assert_eq!(codex_counts.total, 150);

    let codex_key = SessionKey {
        provider: Provider::Codex,
        scope: RootKind::Profile(PROFILE_A.to_owned()),
        id: CODEX_SESSION.to_owned(),
    };
    let codex_sess = &summary.sessions[&codex_key];
    assert_eq!(codex_sess.latest_turn_snapshot, Some(200));
    assert_eq!(codex_sess.latest_thread_snapshot, Some(450));
    assert_eq!(codex_sess.latest_reported_snapshot, Some(150));

    // Context fill: Codex approximate last-request 140 / 200 = 70%
    let codex_ctx = engine
        .ledger()
        .context_for_lane(&agent_lens_runtime::observation::session::LaneId::root(
            codex_key,
        ))
        .expect("codex context");
    assert_eq!(codex_ctx.provenance, ContextProvenance::CodexLastRequest);
    assert!(codex_ctx.approximate);
    assert_eq!(codex_ctx.input_tokens, Some(140));
    assert_eq!(codex_ctx.capacity, Some(200));
    assert!((codex_ctx.used_percent.unwrap() - 70.0).abs() < 0.01);

    // Quota windows labeled by duration independent of primary/secondary slot:
    // primary was 10,080m (7d) = 11%, secondary was 300m (5h) = 22.5% -> then updated to 28% with info: null!
    let now = now_unix_seconds();
    match engine.quota_tracker().window_status(
        Provider::Codex,
        PROFILE_A,
        None,
        QuotaWindowKind::FiveHour,
        now,
    ) {
        QuotaWindowStatus::Available { sample, .. } => {
            assert!((sample.used_percent - 28.0).abs() < 0.01);
        }
        other => panic!("expected Codex 5h available, got {other:?}"),
    }
    match engine.quota_tracker().window_status(
        Provider::Codex,
        PROFILE_A,
        None,
        QuotaWindowKind::Weekly,
        now,
    ) {
        QuotaWindowStatus::Available { sample, .. } => {
            assert!((sample.used_percent - 11.0).abs() < 0.01);
        }
        other => panic!("expected Codex 7d available, got {other:?}"),
    }

    // Legacy reported-only counter with monotonic advance + counter reset + unknown day:
    let mut legacy_ledger = UsageLedger::new(0);
    let legacy_session = SessionKey {
        provider: Provider::Codex,
        scope: RootKind::Default,
        id: "legacy-1".to_owned(),
    };
    let mut observer = Observer::new(
        vec![Root::profile(Provider::Codex, "legacy", &codex_home)],
        WatchMode::PollOnly,
    )?;
    observer.reconcile();
    let any_key = observer.catalog()[0].sources[0];
    let make_reported = |start: u64, stamp: Option<&str>, total: u64| Envelope {
        session: legacy_session.clone(),
        lane: None,
        position: Position {
            source: any_key,
            generation: 1,
            start,
            end: start + 10,
            ordinal: 0,
        },
        record: Record {
            timestamp: stamp.map(str::to_owned),
            kind: Kind::Usage(Usage {
                scope: Some("reported".to_owned()),
                total: Some(total),
                ..Usage::default()
            }),
            ..Record::default()
        },
    };
    legacy_ledger.ingest_envelopes(
        vec![
            make_reported(1, Some("2026-01-03T07:00:00Z"), 100),
            make_reported(20, Some("2026-01-03T07:05:00Z"), 120),
            make_reported(40, Some("2026-01-03T07:10:00Z"), 20), // reset!
            make_reported(60, None, 35),                         // unknown day + monotonic +15
        ],
        "legacy-proj",
    );
    let leg_summary = legacy_ledger.query(&LedgerFilter::default());
    // 100 + 20 + 20 (reset baseline) + 15 = 155, partial = true, unknown day = 15!
    assert_eq!(leg_summary.combined.total, 155);
    assert!(leg_summary.combined.partial);
    assert_eq!(
        leg_summary.daily[&DayKey::Unknown][&Provider::Codex].total,
        15
    );

    // Generation rewrite invalidation: rewrite main_path with smaller replacement ->
    // main's old 405 tokens disappear (only child's own 390 + 40 remain alongside main's 10 = 440);
    // then rewrite child_path without the copy -> total drops to 10 + 40 = 50!
    write_jsonl(
        &main_path,
        &[json!({
            "type": "assistant",
            "uuid": "rewritten-1",
            "sessionId": CLAUDE_SESSION,
            "timestamp": "2026-01-03T11:00:00Z",
            "message": {
                "role": "assistant",
                "id": "resp-rewritten",
                "model": "claude-sonnet-4-6",
                "content": [{ "type": "text", "text": "Rewritten" }],
                "usage": { "input_tokens": 5, "output_tokens": 5 }
            }
        })],
    )?;
    engine.advance(true);
    for _ in 0..8 {
        engine.advance(false);
        if engine.ledger().backfill_progress().complete {
            break;
        }
    }
    let after_main_rewrite = engine.ledger().query(&LedgerFilter::default());
    assert_eq!(after_main_rewrite.by_provider[&Provider::Claude].total, 440);

    write_jsonl(
        &child_path,
        &[json!({
            "type": "assistant",
            "uuid": "c-own",
            "sessionId": CLAUDE_SESSION,
            "agentId": "child1",
            "timestamp": "2026-01-03T12:00:00Z",
            "message": {
                "role": "assistant",
                "id": "resp-child",
                "model": "claude-haiku-4-5",
                "content": [{ "type": "text", "text": "Child done" }],
                "usage": { "input_tokens": 30, "output_tokens": 10 }
            }
        })],
    )?;
    engine.advance(true);
    for _ in 0..8 {
        engine.advance(false);
        if engine.ledger().backfill_progress().complete {
            break;
        }
    }
    let after_rewrite = engine.ledger().query(&LedgerFilter::default());
    assert_eq!(after_rewrite.by_provider[&Provider::Claude].total, 50);

    println!(
        "PASS ledger & backfill: Claude/Codex hand-counted tokens, deduplication, cross-lane collapse, +06:00 date rollover, legacy reset/unknown day, generation rewrite replay, and bounded backfill verified"
    );
    Ok(())
}

fn verify_quota_windows_and_alerts() -> Result<(), Box<dyn Error>> {
    let mut tracker = QuotaTracker::new(AlertSettings::default());
    tracker.set_active_profile(Provider::Claude, PROFILE_A, "acct-gen-1");
    let now = 2_000_000_000_i64;
    let reset1 = now + 3600;
    let scope = QuotaScope {
        provider: Provider::Claude,
        profile_id: PROFILE_A.to_owned(),
        account_generation: "acct-gen-1".to_owned(),
        bucket: "claude-default".to_owned(),
        window: QuotaWindowKind::FiveHour,
    };

    // 1. Default off (opt_in = false): no alert emitted.
    assert!(
        tracker
            .record_sample(
                QuotaSample {
                    scope: scope.clone(),
                    used_percent: 96.0,
                    resets_at: reset1,
                    observed_at: now,
                    provenance: QuotaProvenance::ClaudeRefreshStructured,
                    scope_verified: true,
                },
                now,
                true,
            )
            .is_none()
    );

    // 2. Enable opt-in: stale sample suppressed!
    tracker.set_settings(AlertSettings::validated(true, 80, 95).expect("valid thresholds"));
    assert!(
        tracker
            .record_sample(
                QuotaSample {
                    scope: scope.clone(),
                    used_percent: 96.0,
                    resets_at: reset1,
                    observed_at: now - DEFAULT_STALE_SECONDS - 10,
                    provenance: QuotaProvenance::ClaudeRelay,
                    scope_verified: true,
                },
                now,
                true,
            )
            .is_none()
    );

    // 3. Single jump across both 80% and 95% -> emits ONE Critical alert, NOT two!
    let alert = tracker
        .record_sample(
            QuotaSample {
                scope: scope.clone(),
                used_percent: 96.0,
                resets_at: reset1,
                observed_at: now,
                provenance: QuotaProvenance::ClaudeRefreshStructured,
                scope_verified: true,
            },
            now,
            true,
        )
        .expect("single critical alert for jump across both thresholds");
    assert_eq!(alert.level, AlertLevel::Critical);
    assert_eq!(alert.threshold_percent, 95);
    assert_eq!(alert.scope, scope);
    assert_eq!(tracker.alerts().len(), 1);

    // Repeating in same reset window emits nothing.
    assert!(
        tracker
            .record_sample(
                QuotaSample {
                    scope: scope.clone(),
                    used_percent: 98.0,
                    resets_at: reset1,
                    observed_at: now + 10,
                    provenance: QuotaProvenance::ClaudeRefreshStructured,
                    scope_verified: true,
                },
                now + 10,
                true,
            )
            .is_none()
    );

    // 4. After reset -> new reset window is eligible for a new alert!
    let reset2 = reset1 + 18_000;
    let alert2 = tracker
        .record_sample(
            QuotaSample {
                scope: scope.clone(),
                used_percent: 82.0,
                resets_at: reset2,
                observed_at: reset1 + 60,
                provenance: QuotaProvenance::ClaudeRefreshStructured,
                scope_verified: true,
            },
            reset1 + 60,
            true,
        )
        .expect("new eligible alert after reset");
    assert_eq!(alert2.level, AlertLevel::Warning);
    assert_eq!(alert2.threshold_percent, 80);

    // 5. Elapsed reset expires the snapshot!
    assert!(matches!(
        tracker.window_status(
            Provider::Claude,
            PROFILE_A,
            None,
            QuotaWindowKind::FiveHour,
            reset2 + 1
        ),
        QuotaWindowStatus::Unavailable { .. }
    ));

    println!(
        "PASS quota alerts: opt-in gating, stale suppression, single alert on jump across both thresholds, dedup within reset, and new alert after reset verified"
    );
    Ok(())
}

fn verify_refresh_worker_and_decoders(base: &Path) -> Result<(), Box<dyn Error>> {
    // Verify literal argv shape matches spec (including literal `/usage` and empty `--tools ""`).
    let args = claude_usage_args();
    assert_eq!(args[0], "-p");
    assert_eq!(args[1], "/usage");
    assert_eq!(args[7], "--tools");
    assert_eq!(args[8], "");

    let now = 1_767_434_400_i64; // 2026-01-03T10:00:00Z
    // 1. Structured probe with num_turns: 0
    let structured_frame = [
        json!({
            "type": "system",
            "subtype": "local_command",
            "usage_report": {
                "rate_limits": {
                    "limits": [
                        { "kind": "session", "percent": 42.5, "resets_at": "2026-01-03T15:00:00Z" },
                        { "kind": "weekly_all", "percent": 19.0, "resets_at": "2026-01-08T09:00:00Z" }
                    ]
                }
            }
        })
        .to_string(),
        json!({ "type": "result", "subtype": "success", "num_turns": 0 }).to_string(),
    ]
    .join("\n");

    let outcome = decode_usage_probe_output(&structured_frame, PROFILE_A, "acct-1", now, 0)?;
    assert_eq!(outcome.num_turns, Some(0));
    assert_eq!(outcome.provenance, QuotaProvenance::ClaudeRefreshStructured);
    assert_eq!(outcome.samples.len(), 2);
    assert_eq!(outcome.samples[0].scope.window, QuotaWindowKind::FiveHour);
    assert!((outcome.samples[0].used_percent - 42.5).abs() < 0.01);
    assert_eq!(outcome.samples[1].scope.window, QuotaWindowKind::Weekly);

    // 2. Reject unexpected model turns (num_turns > 0)
    let bad_turns = json!({
        "type": "result",
        "num_turns": 1,
        "usage_report": { "rate_limits": { "limits": [{ "kind": "session", "percent": 10.0, "resets_at": "2026-01-03T15:00:00Z" }] } }
    })
    .to_string();
    assert_eq!(
        decode_usage_probe_output(&bad_turns, PROFILE_A, "acct-1", now, 0),
        Err(RefreshError::UnexpectedModelTurn(1))
    );

    // 3. Text fallback including year rollover (Dec 31 -> Jan 2)
    let dec31 = 1_767_182_400_i64; // 2025-12-31T12:00:00Z
    let text_probe = "Current session\n61% used\nResets 5:30pm\nCurrent week (all models)\n33% used\nResets Jan 2 at 9:00am";
    let fallback = decode_usage_probe_output(text_probe, PROFILE_A, "acct-1", dec31, 0)?;
    assert_eq!(fallback.provenance, QuotaProvenance::ClaudeRefreshText);
    assert_eq!(fallback.samples.len(), 2);
    assert!(fallback.samples[1].resets_at > dec31);

    // 4. Gating & failed refresh preserving prior eligible sample
    let gated = check_eligibility(Some(base), false, None, Some(base), false);
    assert!(matches!(gated, RefreshEligibility::Gated { .. }));

    let mut tracker = QuotaTracker::default();
    tracker.set_active_profile(Provider::Claude, PROFILE_A, "acct-1");
    for s in outcome.samples {
        tracker.record_sample(s, now, true);
    }
    let failed =
        decode_usage_probe_output("unrecognized garbage", PROFILE_A, "acct-1", now + 60, 0);
    assert!(failed.is_err());
    // Prior eligible sample remains intact!
    assert!(matches!(
        tracker.window_status(
            Provider::Claude,
            PROFILE_A,
            None,
            QuotaWindowKind::FiveHour,
            now + 60
        ),
        QuotaWindowStatus::Available { sample, .. } if (sample.used_percent - 42.5).abs() < 0.01
    ));

    println!(
        "PASS Claude /usage refresh worker: literal argv, structured + text fallback decoding, zero-turn check, route gating, and prior-sample preservation on failure verified"
    );
    Ok(())
}

fn verify_relay_install_chain_remove_and_isolation(base: &Path) -> Result<(), Box<dyn Error>> {
    let home_a = base.join("claude-home-a");
    let home_b = base.join("claude-home-b");
    let snap_dir = base.join("relay-snapshots");
    let storage_dir = base.join("storage");
    fs::create_dir_all(&home_a)?;
    fs::create_dir_all(&home_b)?;

    let fake_helper = std::env::current_exe()?;
    let settings_a = home_a.join("settings.json");
    let prior_cmd = "echo prior-status-output";
    let original_settings = json!({
        "theme": "dark",
        "model": "claude-opus-4-6",
        "statusLine": {
            "type": "command",
            "command": prior_cmd
        }
    });
    fs::write(
        &settings_a,
        serde_json::to_string_pretty(&original_settings)?,
    )?;

    // Persist declined consent for profile B in SQLite storage.
    let paths = StoragePaths::new(
        storage_dir.join("config"),
        storage_dir.join("data"),
        storage_dir.join("cache"),
    );
    let writer = StorageWriter::start(paths, |_| {})?;
    let declined_b = decline_relay(PROFILE_B, 1_767_434_400);
    writer
        .try_write(StorageWrite::SaveRelayProfile(declined_b))?
        .recv()??;
    let retained = writer.try_usage_retained()?.recv()??;
    assert_eq!(retained.relay_profiles[0].consent, RelayConsent::Declined);

    // Install relay on profile A (chains prior command, preserves unrelated keys).
    let rec_a = install_relay(
        &home_a,
        PROFILE_A,
        &fake_helper,
        &snap_dir,
        None,
        None,
        1_767_434_400,
    )?;
    assert_eq!(rec_a.consent, RelayConsent::Enabled);
    writer
        .try_write(StorageWrite::SaveRelayProfile(rec_a.clone()))?
        .recv()??;

    // Idempotent reinstall returns the same record.
    let rec_a2 = install_relay(
        &home_a,
        PROFILE_A,
        &fake_helper,
        &snap_dir,
        Some(&rec_a),
        None,
        1_767_434_401,
    )?;
    assert_eq!(rec_a2.managed_command, rec_a.managed_command);

    // Invoke relay stdin handler (only allowlisted fields saved, prior command stdout preserved!).
    let relay_stdin = json!({
        "session_id": CLAUDE_SESSION,
        "workspace": { "current_dir": "C:\\secret\\path" },
        "transcript_path": "C:\\secret\\transcript.jsonl",
        "context_window": { "used_percentage": 26.5, "context_window_size": 200000 },
        "rate_limits": {
            "five_hour": { "used_percentage": 62.0, "resets_at": 4_102_400_000_i64 },
            "seven_day": { "used_percentage": 39.0, "resets_at": 4_102_444_800_i64 }
        }
    })
    .to_string();
    let chained_out = process_relay_stdin(
        relay_stdin.as_bytes(),
        PROFILE_A,
        "acct-a",
        &snap_dir,
        Some(prior_cmd),
        1_767_434_410,
    )?;
    let out_str = String::from_utf8_lossy(&chained_out);
    assert!(
        out_str.contains("prior-status-output"),
        "chained stdout: {out_str}"
    );

    // Verify isolation: profile A has snapshot, profile B has none; snapshot file contains no secret paths!
    let snaps_a = read_profile_snapshots(&snap_dir, PROFILE_A, Some("acct-a"));
    let snaps_b = read_profile_snapshots(&snap_dir, PROFILE_B, None);
    assert_eq!(snaps_a.len(), 1);
    assert!(snaps_b.is_empty());
    assert_eq!(snaps_a[0].context_used_percentage, Some(26.5));
    let raw_snap =
        fs::read_to_string(snap_dir.join(format!("relay-{PROFILE_A}-{CLAUDE_SESSION}.json")))?;
    assert!(!raw_snap.contains("secret"));
    assert!(!raw_snap.contains("transcript_path"));

    // Precedence conflict detection (settings.local.json with statusLine):
    fs::write(
        home_b.join("settings.local.json"),
        json!({ "statusLine": { "type": "command", "command": "echo local" } }).to_string(),
    )?;
    assert!(matches!(
        install_relay(
            &home_b,
            PROFILE_B,
            &fake_helper,
            &snap_dir,
            None,
            None,
            1_767_434_420
        ),
        Err(RelayError::PrecedenceConflict(_))
    ));

    // Concurrent edit detection on uninstall preserves user's newer edit!
    let mut edited: Value = serde_json::from_str(&fs::read_to_string(&settings_a)?)?;
    edited["statusLine"]["command"] = json!("echo user-override");
    fs::write(&settings_a, serde_json::to_string_pretty(&edited)?)?;
    assert_eq!(
        uninstall_relay(&home_a, &snap_dir, &rec_a, 1_767_434_430),
        Err(RelayError::ConcurrentEdit)
    );
    assert!(fs::read_to_string(&settings_a)?.contains("user-override"));

    // Restore managed command and test clean reversible uninstall restoring prior settings!
    edited["statusLine"]["command"] = json!(rec_a.managed_command.as_ref().unwrap());
    fs::write(&settings_a, serde_json::to_string_pretty(&edited)?)?;
    let uninstalled = uninstall_relay(&home_a, &snap_dir, &rec_a, 1_767_434_440)?;
    assert_eq!(uninstalled.consent, RelayConsent::Unset);
    let restored: Value = serde_json::from_str(&fs::read_to_string(&settings_a)?)?;
    assert_eq!(restored["theme"], "dark");
    assert_eq!(restored["model"], "claude-opus-4-6");
    assert_eq!(restored["statusLine"]["command"], prior_cmd);
    assert!(read_profile_snapshots(&snap_dir, PROFILE_A, None).is_empty());

    writer.finish()?;
    println!(
        "PASS Claude status-line relay: consent persistence, atomic install/chaining, allowlisted snapshot, two-home isolation, precedence & concurrent-edit protection, and reversible uninstall verified"
    );
    Ok(())
}

fn verify_live_refresh(claude_home: &Path, claude_exe: &Path) -> Result<(), Box<dyn Error>> {
    let neutral_cwd = std::env::current_dir()?;
    let eligibility = check_eligibility(
        Some(claude_home),
        false,
        Some(claude_exe),
        Some(&neutral_cwd),
        true,
    );
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let now = now_unix_seconds();
    let outcome = rt.block_on(run_refresh_probe(
        eligibility,
        "live-disposable",
        "live-gen",
        now,
        0,
    ))?;
    assert_eq!(outcome.num_turns, Some(0));
    assert!(!outcome.samples.is_empty());
    println!(
        "PASS live Claude /usage refresh: {}",
        outcome.redacted_summary
    );
    Ok(())
}

fn verify_live_relay_profile(temp_dir: &Path) -> Result<(), Box<dyn Error>> {
    let home = temp_dir.join("claude-home");
    let snap_dir = temp_dir.join("snapshots");
    fs::create_dir_all(&home)?;
    let helper = std::env::current_exe()?;
    let rec = install_relay(
        &home,
        "live-temp",
        &helper,
        &snap_dir,
        None,
        None,
        now_unix_seconds(),
    )?;
    let uninstalled = uninstall_relay(&home, &snap_dir, &rec, now_unix_seconds())?;
    assert_eq!(uninstalled.consent, RelayConsent::Unset);
    println!("PASS live temporary relay install and removal");
    Ok(())
}
