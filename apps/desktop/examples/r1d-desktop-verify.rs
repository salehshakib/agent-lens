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
    eprintln!("R1D desktop verification requires the dev-fixtures feature.");
    std::process::exit(2);
}

#[cfg(feature = "dev-fixtures")]
fn run_desktop_fixture() -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;

    use agent_lens_runtime::observation::session::LaneId;
    use agent_lens_runtime::observation::{
        Kind, Position, Provider, RootKind, SessionKey, SourceClass, WatchMode,
    };
    use agent_lens_runtime::usage::ledger::{
        ContextFill, ContextProvenance, DayKey, LedgerEntry, MetadataProvenance, TokenCounts,
    };
    use agent_lens_runtime::usage::quota::{
        AlertLevel, AlertSettings, QuotaAlert, QuotaProvenance, QuotaSample, QuotaScope,
        QuotaWindowKind,
    };
    use agent_lens_runtime::usage::refresh::now_unix_seconds;
    use agent_lens_runtime::usage::{UsageLedgerSnapshot, UsageProjection};
    use agent_lens_storage::{RelayConsent, RelayProfileRecord};
    use rune::App;

    use crate::projects::observer::Engine;
    use crate::projects::shared::{Page, Projection};
    use crate::transcript::Workspace;
    use crate::transcript::shell::spec;

    if rune::is_headless() {
        rune::text::set_system_fonts(false);
    }

    let now = now_unix_seconds();
    let claude_session = SessionKey {
        provider: Provider::Claude,
        scope: RootKind::Profile("work".to_owned()),
        id: "50000000-0000-4000-8000-000000000001".to_owned(),
    };
    let codex_session = SessionKey {
        provider: Provider::Codex,
        scope: RootKind::Profile("work".to_owned()),
        id: "50000000-0000-4000-8000-000000000002".to_owned(),
    };

    let temp = tempfile::tempdir_in(std::env::current_dir()?.join("target"))?;
    let mut engine = Engine::new(Vec::new(), Vec::new(), WatchMode::PollOnly)?;
    engine.advance(None, true);
    let _ = temp.path();

    let day_today = DayKey::from_unix_seconds(now, 0);
    let dummy_source = {
        let mut obs = agent_lens_runtime::observation::Observer::new(
            vec![agent_lens_runtime::observation::Root::profile(
                Provider::Claude,
                "work",
                temp.path(),
            )],
            WatchMode::PollOnly,
        )?;
        let claude_file = temp
            .path()
            .join("projects/alpha/50000000-0000-4000-8000-000000000001.jsonl");
        std::fs::create_dir_all(claude_file.parent().unwrap())?;
        std::fs::write(
            &claude_file,
            "{\"type\":\"user\",\"uuid\":\"u1\",\"sessionId\":\"50000000-0000-4000-8000-000000000001\",\"timestamp\":\"2026-01-03T10:00:00Z\",\"message\":{\"role\":\"user\",\"content\":\"hi\"}}\n",
        )?;
        obs.reconcile();
        obs.catalog()[0].sources[0]
    };
    let _ = (
        Kind::Compacted,
        Position {
            source: dummy_source,
            generation: 1,
            start: 0,
            end: 1,
            ordinal: 0,
        },
        SourceClass::ClaudeMain,
    );

    let entries = vec![
        LedgerEntry {
            source: dummy_source,
            generation: 1,
            session: claude_session.clone(),
            lane: LaneId::root(claude_session.clone()),
            is_child: false,
            project: "agent-lens".to_owned(),
            day: day_today.clone(),
            timestamp_unix: Some(now),
            model: "claude-opus-4-6".to_owned(),
            model_provenance: MetadataProvenance::Recorded,
            effort: "high".to_owned(),
            effort_provenance: MetadataProvenance::Recorded,
            counts: TokenCounts {
                fresh_input: 31_000,
                cache_read: 402_000,
                cache_write: 5_000,
                cache_write_5m: 0,
                cache_write_1h: 5_000,
                output: 42_000,
                reasoning: 6_000,
                total: 480_000,
                partial: false,
                skipped_unknown: 0,
            },
        },
        LedgerEntry {
            source: dummy_source,
            generation: 1,
            session: codex_session.clone(),
            lane: LaneId::root(codex_session.clone()),
            is_child: false,
            project: "agent-lens".to_owned(),
            day: day_today,
            timestamp_unix: Some(now),
            model: "gpt-5.3-codex".to_owned(),
            model_provenance: MetadataProvenance::TurnContext,
            effort: "medium".to_owned(),
            effort_provenance: MetadataProvenance::TurnContext,
            counts: TokenCounts {
                fresh_input: 44_000,
                cache_read: 141_000,
                cache_write: 0,
                cache_write_5m: 0,
                cache_write_1h: 0,
                output: 20_000,
                reasoning: 4_000,
                total: 205_000,
                partial: false,
                skipped_unknown: 0,
            },
        },
    ];

    let mut contexts = BTreeMap::new();
    contexts.insert(
        LaneId::root(claude_session.clone()),
        ContextFill {
            lane: LaneId::root(claude_session.clone()),
            input_tokens: Some(144_000),
            capacity: Some(200_000),
            used_percent: Some(72.0),
            approximate: false,
            provenance: ContextProvenance::ClaudeRelay,
            observed_at: Some(now - 30),
            unavailable_reason: None,
        },
    );
    contexts.insert(
        LaneId::root(codex_session.clone()),
        ContextFill {
            lane: LaneId::root(codex_session.clone()),
            input_tokens: Some(184_000),
            capacity: Some(200_000),
            used_percent: Some(92.0),
            approximate: true,
            provenance: ContextProvenance::CodexLastRequest,
            observed_at: Some(now - 20),
            unavailable_reason: None,
        },
    );

    let claude_5h = QuotaScope {
        provider: Provider::Claude,
        profile_id: "work".to_owned(),
        account_generation: "acct-1".to_owned(),
        bucket: "claude-default".to_owned(),
        window: QuotaWindowKind::FiveHour,
    };
    let quota_samples = vec![
        QuotaSample {
            scope: claude_5h.clone(),
            used_percent: 84.0,
            resets_at: now + 7200,
            observed_at: now - 45,
            provenance: QuotaProvenance::ClaudeRelay,
            scope_verified: true,
        },
        QuotaSample {
            scope: QuotaScope {
                window: QuotaWindowKind::Weekly,
                ..claude_5h.clone()
            },
            used_percent: 39.0,
            resets_at: now + 172_800,
            observed_at: now - 45,
            provenance: QuotaProvenance::ClaudeRelay,
            scope_verified: true,
        },
        QuotaSample {
            scope: QuotaScope {
                provider: Provider::Codex,
                profile_id: "work".to_owned(),
                account_generation: "local".to_owned(),
                bucket: "codex".to_owned(),
                window: QuotaWindowKind::FiveHour,
            },
            used_percent: 46.0,
            resets_at: now + 5400,
            observed_at: now - 60,
            provenance: QuotaProvenance::CodexRollout,
            scope_verified: true,
        },
    ];
    let alerts = vec![QuotaAlert {
        id: "work-5h-80".to_owned(),
        scope: claude_5h,
        level: AlertLevel::Warning,
        threshold_percent: 80,
        used_percent: 84.0,
        resets_at: now + 7200,
        observed_at: now - 45,
        provenance: QuotaProvenance::ClaudeRelay,
    }];

    let mut relay_records = BTreeMap::new();
    relay_records.insert(
        "work".to_owned(),
        RelayProfileRecord {
            profile_id: "work".to_owned(),
            consent: RelayConsent::Enabled,
            prior_status_line_json: None,
            managed_command: Some("agent-lens.exe --claude-relay".to_owned()),
            updated_at: now,
        },
    );

    let mut active_profiles = BTreeMap::new();
    active_profiles.insert(Provider::Claude, "work".to_owned());
    active_profiles.insert(Provider::Codex, "work".to_owned());

    let proj = UsageProjection {
        ledger: UsageLedgerSnapshot {
            entries,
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
        quota_samples,
        alerts,
        alert_settings: AlertSettings::validated(true, 80, 95).unwrap(),
        relay_records,
        last_refresh_error: BTreeMap::new(),
        last_refresh_summary: BTreeMap::new(),
        signed_in_route_verified: false,
        active_profiles,
    };

    inspection::usage::set_fixture_projection(proj, 0);

    let mut app = spec(Workspace::default);
    app.scenes = &[
        ("r1d-usage", |state| {
            state.page = Page::Usage;
        }),
        ("r1d-usage-hc", |state| {
            state.page = Page::Usage;
            state.high_contrast = true;
        }),
        ("r1d-usage-private", |state| {
            state.page = Page::Usage;
            state.display.private = true;
        }),
    ];
    App::new(app)
        .init(move || {
            let mut state = Workspace::default();
            state.projection = Projection::default();
            state.page = Page::Usage;
            state.selected = Some(LaneId::root(claude_session));
            state
        })
        .try_run()?;

    Ok(())
}
