use std::error::Error;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agent_lens_runtime::observation::{
    CatalogEntry, Change, Envelope, Kind, Observer, ObserverError, Page, Provider, Root, RootKind,
    SourceClass, SourceKey, SourceState, StartupEvidence, WatchMode,
};
use serde_json::json;

const SESSION: &str = "10000000-0000-4000-8000-000000000001";
const ABSENT_SESSION: &str = "10000000-0000-4000-8000-000000000002";
const LEGACY_SESSION: &str = "10000000-0000-4000-8000-000000000003";
const ARCHIVE_SESSION: &str = "10000000-0000-4000-8000-000000000004";
const OUTSIDE_SESSION: &str = "10000000-0000-4000-8000-000000000005";
const RETURNED_SESSION: &str = "10000000-0000-4000-8000-000000000006";
const WATCHED_SESSION: &str = "10000000-0000-4000-8000-000000000007";
const MIDNIGHT_SESSION: &str = "10000000-0000-4000-8000-000000000008";
const ROOT_SESSION: &str = "10000000-0000-4000-8000-000000000009";
const HARDLINK_SESSION: &str = "10000000-0000-4000-8000-00000000000a";

const CLAUDE_TRANSCRIPT: &[u8] =
    include_bytes!("../../../test/fixtures/claude-code/transcript.jsonl");
const CLAUDE_CHILD: &[u8] = include_bytes!("../../../test/fixtures/claude-code/child.meta.json");
const CLAUDE_PRESENCE: &[u8] = include_bytes!("../../../test/fixtures/claude-code/presence.json");
const CODEX_CURRENT: &[u8] = include_bytes!("../../../test/fixtures/codex/current-rollout.jsonl");
const CODEX_LEGACY: &[u8] = include_bytes!("../../../test/fixtures/codex/legacy-rollout.jsonl");
const CODEX_INDEX: &[u8] = include_bytes!("../../../test/fixtures/codex/session-index.jsonl");

fn main() -> Result<(), Box<dyn Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let fixture = workspace
        .join("target/r1a-verify")
        .join(format!("{}-{stamp}", std::process::id()));
    fs::create_dir_all(&fixture)?;
    let claude = fixture.join("claude");
    let codex = fixture.join("codex");
    let tasks = fixture.join("approved-tasks");
    let current = codex
        .join("sessions/2026/01/03")
        .join(rollout_name("2026-01-03", SESSION));
    let legacy = codex
        .join("sessions")
        .join(rollout_name("2026-01-04", LEGACY_SESSION));
    let main = claude
        .join("projects/synthetic-export")
        .join(format!("{SESSION}.jsonl"));
    let children = claude
        .join("projects/synthetic-export")
        .join(SESSION)
        .join("subagents");

    write(&main, CLAUDE_TRANSCRIPT)?;
    let child_line = CLAUDE_TRANSCRIPT
        .split_inclusive(|byte| *byte == b'\n')
        .next()
        .expect("Claude fixture has one complete message");
    write(&children.join("agent-fixture.jsonl"), child_line)?;
    write(&children.join("agent-fixture.meta.json"), CLAUDE_CHILD)?;
    write(&claude.join("sessions/2468.json"), CLAUDE_PRESENCE)?;
    write(&current, CODEX_CURRENT)?;
    write(&legacy, CODEX_LEGACY)?;
    write(&codex.join("session_index.jsonl"), CODEX_INDEX)?;
    write(
        &codex.join(format!("thread-writer-locks/{SESSION}.lock")),
        b"",
    )?;
    write(
        &codex.join(format!("thread-writer-locks/{ABSENT_SESSION}.lock")),
        b"",
    )?;
    write(
        &codex
            .join("archived_sessions")
            .join(rollout_name("2026-01-03", ARCHIVE_SESSION)),
        &codex_metadata(ARCHIVE_SESSION),
    )?;
    write(
        &tasks.join(format!(
            "recorded-project/{SESSION}/tasks/synthetic-task.output"
        )),
        format!("arbitrary UUID {ABSENT_SESSION}\r\nAGENT_LENS_CODEX_SESSION={SESSION}\r\n")
            .as_bytes(),
    )?;
    let outside_date = fixture.join("outside");
    write(
        &outside_date.join(rollout_name("2026-01-05", OUTSIDE_SESSION)),
        &codex_metadata(OUTSIDE_SESSION),
    )?;
    let escaped_date = codex.join("sessions/2026/01/05");
    create_directory_alias(&outside_date, &escaped_date)?;
    write(
        &codex.join("history.jsonl"),
        &codex_metadata(OUTSIDE_SESSION),
    )?;
    write(&codex.join("auth.json"), b"private-credentials-fixture")?;
    verify_root_resolution(&fixture, &codex)?;
    verify_root_recovery(&fixture)?;

    let profile = "disposable";
    let roots = vec![
        Root::profile(Provider::Claude, profile, &claude),
        Root::profile(Provider::Codex, profile, &codex),
        Root::claude_tasks(profile, &tasks),
    ];
    let mut observer = Observer::new(roots, WatchMode::PollOnly)?;
    observer.reconcile();
    assert_eq!(
        observer.catalog().len(),
        3,
        "one catalog row per provider and real session"
    );
    assert!(!observer.catalog().iter().any(|entry| {
        [ABSENT_SESSION, ARCHIVE_SESSION, OUTSIDE_SESSION].contains(&entry.key.id.as_str())
    }));
    assert!(observer.coverage().iter().any(|entry| {
        entry.provider == Provider::Codex
            && entry.class == Some(SourceClass::CodexRollout)
            && entry.state == SourceState::Rejected
    }));

    let claude_row = catalog(&observer, Provider::Claude, SESSION);
    assert!(claude_row.external);
    assert_eq!(claude_row.version.as_deref(), Some("2.1.330"));
    let claude_main = source(claude_row, SourceClass::ClaudeMain);
    let claude_lane = source(claude_row, SourceClass::ClaudeChild);
    let claude_child = source(claude_row, SourceClass::ClaudeChildMetadata);
    let claude_presence = source(claude_row, SourceClass::ClaudePresence);
    let codex_row = catalog(&observer, Provider::Codex, SESSION);
    assert!(codex_row.external);
    assert_eq!(codex_row.version.as_deref(), Some("0.170.0"));
    assert_eq!(codex_row.source.as_deref(), Some("subagent"));
    let current_key = source(codex_row, SourceClass::CodexRollout);
    assert_eq!(codex_row.title.as_deref(), Some("Renamed fixture renderer"));
    assert!(
        observer
            .catalog()
            .windows(2)
            .all(|rows| rows[0].updated >= rows[1].updated)
    );
    assert_eq!(
        source(codex_row, SourceClass::CodexWriter).class,
        SourceClass::CodexWriter
    );
    let legacy_key = source(
        catalog(&observer, Provider::Codex, LEGACY_SESSION),
        SourceClass::CodexRollout,
    );
    println!(
        "PASS catalog: 3 unique sessions ordered by recency; versions and provenance verified; stale index/lock, opt-in archive, and outside alias excluded"
    );

    let claude_page = observer.read(&claude_main, 0)?;
    let child_transcript = observer.read(&claude_lane, 0)?;
    let child_page = observer.read(&claude_child, 0)?;
    let presence_page = observer.read(&claude_presence, 0)?;
    let codex_page = observer.read(&current_key, 0)?;
    let legacy_page = observer.read(&legacy_key, 0)?;
    assert_eq!(claude_page.next, CLAUDE_TRANSCRIPT.len() as u64);
    assert_eq!(codex_page.next, CODEX_CURRENT.len() as u64);
    assert_eq!(legacy_page.next, CODEX_LEGACY.len() as u64);
    assert_relative_positions(&claude_page, CLAUDE_TRANSCRIPT);
    assert_relative_positions(&codex_page, CODEX_CURRENT);
    assert_relative_positions(&legacy_page, CODEX_LEGACY);
    assert!(has_message(&claude_page, "Review the synthetic export."));
    assert!(
        child_transcript
            .records
            .iter()
            .any(|row| row.lane.is_some())
    );
    assert!(has_message(&codex_page, "Check the fixture renderer."));
    assert!(has_message(&legacy_page, "Review fixture output."));
    for (page, version) in [
        (&claude_page, "2.1.310"),
        (&codex_page, "0.170.0"),
        (&legacy_page, "0.58.0"),
    ] {
        assert!(page.records.iter().any(|row| matches!(
            &row.record.kind, Kind::Session(meta) if meta.version.as_deref() == Some(version)
        )));
    }
    assert!(child_page.records.iter().any(|row| matches!(
        &row.record.kind,
        Kind::Lifecycle(event) if event.stopped == Some(true) && event.tool_use_id.as_deref() == Some("synthetic-spawn")
    )));
    assert!(presence_page.records.iter().any(|row| matches!(
        &row.record.kind, Kind::Lifecycle(event) if event.pid == Some(2468) && event.status.as_deref() == Some("idle")
    )));
    assert!(codex_page.records.iter().any(|row| matches!(
        &row.record.kind, Kind::Lifecycle(event) if event.failed == Some(true) && event.duration_ms == Some(11000)
    )));
    assert!(claude_page.diagnostics.identity_mismatch > 0 && claude_page.diagnostics.unknown > 0);
    assert!(codex_page.diagnostics.identity_mismatch > 0 && codex_page.diagnostics.unknown > 0);
    for page in [
        &claude_page,
        &child_transcript,
        &child_page,
        &presence_page,
        &codex_page,
        &legacy_page,
    ] {
        let projection = format!("{:?}", page.records);
        for private in [
            "IGNORE-",
            "hidden-",
            "private-",
            "synthetic-token-text",
            "foreign-thread-marker",
            "auth.json",
        ] {
            assert!(
                !projection.contains(private),
                "fixture private class crossed the projection boundary"
            );
        }
    }
    println!(
        "PASS replay: Claude main, child and presence plus Codex current and legacy; byte ranges and private-field filtering verified"
    );

    observer.reconcile();
    let task_key = source(
        catalog(&observer, Provider::Claude, SESSION),
        SourceClass::ClaudeTask,
    );
    let task = observer.read(&task_key, 0)?;
    let startup: Vec<_> = task
        .records
        .iter()
        .filter_map(|row| match &row.record.kind {
            Kind::Startup {
                thread_id,
                evidence,
                ..
            } => Some((thread_id.as_str(), *evidence)),
            _ => None,
        })
        .collect();
    assert_eq!(startup, [(SESSION, StartupEvidence::LauncherMarker)]);
    println!(
        "PASS launcher evidence: accepted one exact marker from a scoped Bash task; arbitrary UUID ignored"
    );

    verify_append(&mut observer, &codex, &current, &current_key, &codex_page)?;
    let recreated =
        verify_replacement(&mut observer, &current, &current_key, codex_page.generation)?;
    verify_rewrite(&mut observer, &current, &current_key, &recreated)?;
    verify_record_recovery(&mut observer, &current, &current_key)?;
    verify_truncation(&mut observer, &current, &current_key)?;
    verify_metadata_replacement(
        &mut observer,
        &children.join("agent-fixture.meta.json"),
        &claude_child,
        child_page.generation,
    )?;
    verify_denied_directory(&mut observer, &codex)?;

    let mut archive = Observer::new(
        vec![
            Root::profile(Provider::Codex, profile, &codex),
            Root::archive(profile, &codex),
        ],
        WatchMode::PollOnly,
    )?;
    archive.reconcile();
    let archive_key = source(
        catalog(&archive, Provider::Codex, ARCHIVE_SESSION),
        SourceClass::CodexArchive,
    );
    assert_eq!(
        archive.read(&archive_key, 0)?.records[0].session.id,
        ARCHIVE_SESSION
    );
    println!("PASS archive: explicit approval discovers the archive in a separate source class");
    verify_native_watch(&codex, profile)?;
    println!("R1A fixture verification passed");
    Ok(())
}

fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(path.parent().expect("fixture path has parent"))?;
    fs::write(path, bytes)
}

fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new().append(true).open(path)?.write_all(bytes)
}

fn rollout_name(date: &str, session: &str) -> String {
    format!("rollout-{date}T10-00-00-{session}.jsonl")
}

fn codex_metadata(session: &str) -> Vec<u8> {
    codex_metadata_at(session, "2026-01-03T10:00:00.000Z")
}

fn codex_metadata_at(session: &str, timestamp: &str) -> Vec<u8> {
    let record = json!({
        "timestamp": timestamp,
        "type": "session_meta",
        "payload": { "id": session, "cwd": "X:\\Fixture Labs\\engine", "source": "cli", "cli_version": "0.170.0" },
    });
    format!("{record}\n").into_bytes()
}

fn verify_root_resolution(fixture: &Path, codex: &Path) -> Result<(), Box<dyn Error>> {
    let user_home = fixture.join("disposable-user-home");
    let fallback = user_home
        .join(".codex/sessions/2026/01/03")
        .join(rollout_name("2026-01-03", SESSION));
    write(&fallback, &codex_metadata(SESSION))?;
    let mut scoped = Observer::new(
        vec![
            Root::default_home(Provider::Codex, &user_home, None),
            Root::observation(Provider::Codex, codex.join("sessions")),
        ],
        WatchMode::PollOnly,
    )?;
    scoped.reconcile();
    assert!(
        scoped
            .catalog()
            .iter()
            .any(|entry| entry.key.id == SESSION && entry.key.scope == RootKind::Default)
    );
    assert!(scoped.catalog().iter().any(
        |entry| entry.key.id == SESSION && matches!(entry.key.scope, RootKind::Observation(_))
    ));
    let mut overridden = Observer::new(
        vec![Root::default_home(Provider::Codex, &user_home, Some(codex))],
        WatchMode::PollOnly,
    )?;
    overridden.reconcile();
    assert_eq!(
        catalog(&overridden, Provider::Codex, LEGACY_SESSION)
            .key
            .scope,
        RootKind::Default
    );
    println!(
        "PASS root resolution: disposable default and override, plus independent observation-only scope"
    );
    Ok(())
}

fn verify_root_recovery(fixture: &Path) -> Result<(), Box<dyn Error>> {
    let home = fixture.join("reappearing-profile");
    let detached = fixture.join("detached-profile");
    let date = home.join("sessions/2026/01/03");
    write(
        &date.join(rollout_name("2026-01-03", ROOT_SESSION)),
        &codex_metadata(ROOT_SESSION),
    )?;
    let outside = fixture.join("outside-hardlink.jsonl");
    write(&outside, &codex_metadata(HARDLINK_SESSION))?;
    fs::hard_link(
        &outside,
        date.join(rollout_name("2026-01-03", HARDLINK_SESSION)),
    )?;

    let mut observer = Observer::new(
        vec![Root::profile(Provider::Codex, "returning", &home)],
        WatchMode::PollOnly,
    )?;
    observer.reconcile();
    assert_eq!(
        observer.catalog().len(),
        1,
        "hardlinked rollout was excluded"
    );
    assert!(observer.coverage().iter().any(|entry| {
        entry.class == Some(SourceClass::CodexRollout) && entry.state == SourceState::Rejected
    }));
    let entry = catalog(&observer, Provider::Codex, ROOT_SESSION);
    let session = entry.key.clone();
    assert_eq!(session.scope, RootKind::Profile("returning".into()));
    let key = source(entry, SourceClass::CodexRollout);
    let generation = observer.read(&key, 0)?.generation;

    fs::rename(&home, &detached)?;
    let changes = observer.reconcile();
    assert!(changes.contains(&Change::Invalidated {
        source: key,
        generation
    }));
    assert!(observer.catalog().is_empty());
    assert!(
        observer
            .coverage()
            .iter()
            .any(|entry| entry.class.is_none() && entry.state == SourceState::Missing)
    );
    assert!(matches!(
        observer.read(&key, 0),
        Err(ObserverError::Source(SourceState::Missing))
    ));

    create_directory_alias(&detached, &home)?;
    observer.reconcile();
    assert!(observer.catalog().is_empty());
    assert!(
        observer
            .coverage()
            .iter()
            .any(|entry| entry.class.is_none() && entry.state == SourceState::Rejected)
    );
    #[cfg(windows)]
    fs::remove_dir(&home)?;
    #[cfg(unix)]
    fs::remove_file(&home)?;

    fs::rename(&detached, &home)?;
    observer.reconcile();
    assert_eq!(observer.catalog().len(), 1);
    let entry = catalog(&observer, Provider::Codex, ROOT_SESSION);
    assert_eq!(entry.key, session);
    let page = observer.read(&source(entry, SourceClass::CodexRollout), 0)?;
    assert_ne!(page.generation, generation);
    assert_eq!(page.records[0].session, session);
    println!(
        "PASS root recovery: hardlink and replacement alias rejected; restored profile kept its session scope and acquired a new generation"
    );
    Ok(())
}

fn create_directory_alias(target: &Path, alias: &Path) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, alias);

    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target, alias).is_ok() {
            return Ok(());
        }
        // Junction creation works on Windows hosts lacking the symbolic-link privilege.
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command",
                "$ErrorActionPreference = 'Stop'; New-Item -ItemType Junction -Path $env:R1A_FIXTURE_ALIAS -Target $env:R1A_FIXTURE_TARGET | Out-Null"])
            .env("R1A_FIXTURE_ALIAS", alias)
            .env("R1A_FIXTURE_TARGET", target)
            .output()?;
        if output.status.success() {
            return Ok(());
        }
        Err(io::Error::other(format!(
            "could not create disposable fixture junction: {}",
            String::from_utf8_lossy(&output.stderr)
        )))
    }
}

fn catalog<'a>(observer: &'a Observer, provider: Provider, id: &str) -> &'a CatalogEntry {
    observer
        .catalog()
        .iter()
        .find(|entry| entry.key.provider == provider && entry.key.id == id)
        .unwrap_or_else(|| panic!("missing disposable fixture session {provider:?}/{id}"))
}

fn source(entry: &CatalogEntry, class: SourceClass) -> SourceKey {
    entry
        .sources
        .iter()
        .find(|source| source.class == class)
        .cloned()
        .unwrap_or_else(|| panic!("missing disposable fixture source {class:?}"))
}

fn has_message(page: &Page, expected: &str) -> bool {
    page.records.iter().any(|row| match &row.record.kind {
        Kind::Message { text, .. } => text == expected,
        _ => false,
    })
}

fn assert_relative_positions(page: &Page, original: &[u8]) {
    let mut previous = 0;
    for Envelope { position, .. } in &page.records {
        assert!(position.start >= previous);
        assert!(position.end <= original.len() as u64 && position.end > position.start);
        assert!(position.start == 0 || original[position.start as usize - 1] == b'\n');
        assert_eq!(original[position.end as usize - 1], b'\n');
        previous = position.start;
    }
}

fn verify_append(
    observer: &mut Observer,
    codex: &Path,
    path: &Path,
    key: &SourceKey,
    initial: &Page,
) -> Result<(), Box<dyn Error>> {
    let message = "Fixture append: 日本語";
    let body = json!({
        "timestamp": "2026-02-01T00:00:00.000Z",
        "type": "event_msg",
        "payload": { "type": "user_message", "message": message },
    });
    let bytes = format!("{body}\r\n").into_bytes();
    let split = bytes
        .iter()
        .position(|byte| *byte >= 0x80)
        .expect("Unicode fixture")
        + 1;
    append(path, &bytes[..split])?;
    observer.reconcile();
    let pending = observer.read(key, initial.next)?;
    assert!(pending.records.is_empty());
    assert_eq!(pending.next, initial.next);
    assert_eq!(pending.diagnostics.malformed, 0);

    append(path, &bytes[split..])?;
    write(
        &codex
            .join("sessions/2026/02/01")
            .join(rollout_name("2026-02-01", MIDNIGHT_SESSION)),
        &codex_metadata_at(MIDNIGHT_SESSION, "2026-02-01T00:00:00.000Z"),
    )?;
    observer.reconcile();
    assert_eq!(
        catalog(observer, Provider::Codex, MIDNIGHT_SESSION).key.id,
        MIDNIGHT_SESSION
    );
    let completed = observer.read(key, initial.next)?;
    let appended = completed
        .records
        .iter()
        .find(|row| {
            matches!(&row.record.kind,
        Kind::Message { text, .. } if text == message)
        })
        .expect("complete Unicode record");
    assert_eq!(completed.generation, initial.generation);
    assert_eq!(appended.position.start, initial.next);
    assert_eq!(appended.position.end, initial.next + bytes.len() as u64);
    assert_eq!(completed.next, appended.position.end);
    println!(
        "PASS lost watch: polling discovered the midnight folder and completed a split UTF-8/CRLF append in an older folder at bytes {}..{}",
        appended.position.start, appended.position.end
    );
    Ok(())
}

fn verify_record_recovery(
    observer: &mut Observer,
    path: &Path,
    key: &SourceKey,
) -> Result<(), Box<dyn Error>> {
    const OVERSIZED: u64 = 16 * 1024 * 1024 + 7;
    let initial = observer.read(key, 0)?;
    let malformed = b"{\"broken\":}\n";
    let message = "Recovered after oversized record";
    let record = format!(
        "{}\n",
        json!({
            "timestamp": "2026-02-01T00:01:00.000Z",
            "type": "event_msg",
            "payload": { "type": "user_message", "message": message },
        })
    );
    {
        let mut file = OpenOptions::new().append(true).open(path)?;
        assert_eq!(
            io::copy(&mut io::repeat(b'x').take(OVERSIZED), &mut file)?,
            OVERSIZED
        );
        file.write_all(b"\n")?;
        file.write_all(malformed)?;
        file.write_all(record.as_bytes())?;
    }
    observer.reconcile();
    let start = initial.next + OVERSIZED + 1 + malformed.len() as u64;
    let mut cursor = initial.next;
    let mut oversized = 0;
    let mut malformed = 0;
    for _ in 0..4 {
        let page = observer.read_generation(key, initial.generation, cursor)?;
        oversized += page.diagnostics.oversized;
        malformed += page.diagnostics.malformed;
        cursor = page.next;
        if has_message(&page, message) {
            assert_eq!(oversized, 1);
            assert_eq!(malformed, 1);
            assert_eq!(page.records[0].position.start, start);
            assert_eq!(cursor, start + record.len() as u64);
            println!(
                "PASS record bounds: skipped one oversized and one malformed record; resumed at exact byte {start}"
            );
            return Ok(());
        }
        assert!(page.more, "expected continuation after an oversized record");
    }
    panic!("expected a valid record after the oversized line");
}

fn verify_replacement(
    observer: &mut Observer,
    path: &Path,
    key: &SourceKey,
    previous: u64,
) -> Result<Page, Box<dyn Error>> {
    let mut recreated = b"\xef\xbb\xbf".to_vec();
    recreated.extend(codex_metadata(SESSION));
    let replacement = path.with_extension("replacement");
    write(&replacement, &recreated)?;
    fs::remove_file(path)?;
    fs::rename(replacement, path)?;
    let changes = observer.reconcile();
    assert!(changes.iter().any(|change| matches!(change,
        Change::Invalidated { source, generation } if source == key && *generation == previous)));
    let page = observer.read(key, 0)?;
    assert_ne!(page.generation, previous);
    assert_eq!(page.next, recreated.len() as u64);
    assert_eq!(page.records[0].position.start, 0);
    assert_eq!(page.records[0].position.end, page.next);
    assert!(!has_message(&page, "Check the fixture renderer."));
    assert_eq!(
        observer
            .catalog()
            .iter()
            .filter(|entry| entry.key.provider == Provider::Codex && entry.key.id == SESSION)
            .count(),
        1
    );
    println!(
        "PASS same-path recreation: invalidated generation {previous}; replayed generation {} with BOM and exact cursor {}",
        page.generation, page.next
    );
    Ok(page)
}

fn verify_rewrite(
    observer: &mut Observer,
    path: &Path,
    key: &SourceKey,
    previous: &Page,
) -> Result<(), Box<dyn Error>> {
    let mut rewritten = fs::read(path)?;
    let drive = rewritten
        .iter_mut()
        .find(|byte| **byte == b'X')
        .expect("fixture drive letter");
    *drive = b'Y';
    assert_eq!(rewritten.len() as u64, previous.next);
    {
        let mut file = OpenOptions::new().write(true).open(path)?;
        file.write_all(&rewritten)?;
        file.set_modified(SystemTime::now() - Duration::from_secs(2))?;
    }
    let changes = observer.reconcile();
    assert!(changes.iter().any(|change| matches!(change,
        Change::Invalidated { source, generation } if source == key && *generation == previous.generation)));
    let page = observer.read(key, 0)?;
    assert_ne!(page.generation, previous.generation);
    assert_eq!(page.next, previous.next);
    assert!(page.records.iter().any(|row| matches!(&row.record.kind,
        Kind::Session(meta) if meta.cwd.as_deref() == Some(r"Y:\Fixture Labs\engine"))));
    println!(
        "PASS same-size rewrite: prior generation {} invalidated at unchanged {}-byte length",
        previous.generation, previous.next
    );
    Ok(())
}

fn verify_truncation(
    observer: &mut Observer,
    path: &Path,
    key: &SourceKey,
) -> Result<(), Box<dyn Error>> {
    let previous = observer.read(key, 0)?.generation;
    let short = codex_metadata(SESSION);
    fs::write(path, &short)?;
    assert!(observer.reconcile().contains(&Change::Invalidated {
        source: *key,
        generation: previous
    }));
    assert!(matches!(
        observer.read_generation(key, previous, 0),
        Err(ObserverError::StaleGeneration)
    ));
    let page = observer.read(key, 0)?;
    assert_ne!(page.generation, previous);
    assert_eq!(page.next, short.len() as u64);
    println!(
        "PASS in-place truncate: stale generation rejected and replayed at {} bytes",
        page.next
    );
    Ok(())
}

fn verify_metadata_replacement(
    observer: &mut Observer,
    path: &Path,
    key: &SourceKey,
    previous: u64,
) -> Result<(), Box<dyn Error>> {
    fs::write(
        path,
        br#"{"toolUseId":"synthetic-spawn","finished":false,"stoppedByUser":false}"#,
    )?;
    assert!(observer.reconcile().contains(&Change::Invalidated {
        source: *key,
        generation: previous
    }));
    let page = observer.read(key, 0)?;
    assert_ne!(page.generation, previous);
    assert!(page.records.iter().any(|row| matches!(&row.record.kind,
        Kind::Lifecycle(event) if event.stopped == Some(false) && event.finished == Some(false))));
    println!(
        "PASS metadata replacement: refreshed child outcome without retaining old lifecycle fields"
    );
    Ok(())
}

fn verify_denied_directory(observer: &mut Observer, codex: &Path) -> Result<(), Box<dyn Error>> {
    let blocked_directory: PathBuf = codex.join("sessions/2026/01/06");
    let blocked = blocked_directory.join(rollout_name("2026-01-06", RETURNED_SESSION));
    write(&blocked, &codex_metadata(RETURNED_SESSION))?;
    observer.deny_directory_for_fixture(Some(blocked_directory));
    observer.reconcile();
    assert!(
        observer
            .coverage()
            .iter()
            .any(|entry| entry.state == SourceState::Denied)
    );
    assert!(
        !observer
            .catalog()
            .iter()
            .any(|entry| entry.key.id == RETURNED_SESSION)
    );
    assert!(
        observer
            .catalog()
            .iter()
            .any(|entry| entry.key.id == LEGACY_SESSION)
    );

    observer.deny_directory_for_fixture(None);
    let elapsed = wait_for_session(observer, RETURNED_SESSION, Duration::from_secs(6))
        .expect("independent polling must recover a directory without a watch hint");
    let recovered = source(
        catalog(observer, Provider::Codex, RETURNED_SESSION),
        SourceClass::CodexRollout,
    );
    assert_eq!(
        observer.read(&recovered, 0)?.records[0].session.id,
        RETURNED_SESSION
    );
    println!(
        "PASS denied directory: scoped PermissionDenied retained unaffected sessions and recovered through independent polling in {} ms",
        elapsed.as_millis()
    );
    Ok(())
}

fn verify_native_watch(codex: &Path, profile: &str) -> Result<(), Box<dyn Error>> {
    let mut observer = Observer::new(
        vec![Root::profile(Provider::Codex, profile, codex)],
        WatchMode::Native,
    )?;
    observer.reconcile();
    observer.tick();
    assert!(
        observer.watching(),
        "native watch registration is required for this probe"
    );
    assert!(
        !observer
            .catalog()
            .iter()
            .any(|entry| entry.key.id == WATCHED_SESSION)
    );
    let watched = codex
        .join("sessions/2026/01/03")
        .join(rollout_name("2026-01-03", WATCHED_SESSION));
    write(&watched, &codex_metadata(WATCHED_SESSION))?;
    let elapsed = wait_for_session(&mut observer, WATCHED_SESSION, Duration::from_millis(2500))
        .expect("native hint must reconcile before the independent poll cadence");
    println!(
        "PASS native watch: discovered rollout from a watch hint in {} ms",
        elapsed.as_millis()
    );
    Ok(())
}

fn wait_for_session(observer: &mut Observer, id: &str, limit: Duration) -> Option<Duration> {
    let started = Instant::now();
    loop {
        observer.tick();
        let elapsed = started.elapsed();
        if elapsed >= limit {
            return None;
        }
        if observer.catalog().iter().any(|entry| entry.key.id == id) {
            return Some(elapsed);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
