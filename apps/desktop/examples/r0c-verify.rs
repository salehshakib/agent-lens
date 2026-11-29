//! Restart and recovery probe using synthetic metadata and disposable app directories.

#![forbid(unsafe_code)]

use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::time::Duration;

use agent_lens_runtime::Runtime;
use agent_lens_storage::{
    ApprovedRoot, CACHE_SCHEMA_VERSION, CacheSnapshot, CatalogEntry, Database, LedgerEntry,
    NavigationAnchor, Preferences, Profile, RETAINED_SCHEMA_VERSION, RecoveryState, RetainedState,
    SourcePosition, StoragePaths, StorageWriter, Write, WriteOutcome, WriterStatus,
};
use rusqlite::{Connection, OpenFlags};

const RETAINED_V1: &str = include_str!("../../../crates/storage/src/schema/retained-v1.sql");
const RETAINED_V2: &str = include_str!("../../../crates/storage/src/schema/retained-v2.sql");
const WAIT: Duration = Duration::from_secs(5);
const INTERRUPTED: i32 = 73;
const SOURCE: &str = "fixture-source";
const SESSION: &str = "session-export";

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    if let Some(action) = args.next() {
        assert_eq!(action, "interrupt-migration");
        let path = PathBuf::from(args.next().expect("disposable retained database path"));
        assert!(args.next().is_none());
        return interrupt_migration(&path);
    }

    let temp = tempfile::tempdir_in(env::current_dir()?.join("target"))?;
    verify_restart_and_cache(temp.path())?;
    verify_migrations(temp.path())?;
    verify_unavailable_storage(temp.path())?;
    println!("R0C storage verification passed");
    Ok(())
}

fn paths(base: &Path, scenario: &str) -> StoragePaths {
    let dir = base.join(scenario);
    StoragePaths::new(dir.join("config"), dir.join("data"), dir.join("cache"))
}

fn start(paths: &StoragePaths) -> Result<Runtime, Box<dyn Error>> {
    let (runtime, _, _) = Runtime::start_with_storage(|| {}, paths.clone())?;
    Ok(runtime)
}

fn writer(runtime: &Runtime) -> &StorageWriter {
    runtime.storage().expect("runtime-owned storage writer")
}

fn retained(storage: &StorageWriter) -> Result<RetainedState, Box<dyn Error>> {
    Ok(storage.try_retained()?.recv_timeout(WAIT)??)
}

fn source(storage: &StorageWriter) -> Result<Option<CacheSnapshot>, Box<dyn Error>> {
    Ok(storage
        .try_source(SOURCE.to_owned())?
        .recv_timeout(WAIT)??)
}

fn write(storage: &StorageWriter, operation: Write) -> Result<WriteOutcome, Box<dyn Error>> {
    Ok(storage.try_write(operation)?.recv_timeout(WAIT)??)
}

fn anchor() -> NavigationAnchor {
    NavigationAnchor {
        view_id: "transcript".to_owned(),
        session_id: SESSION.to_owned(),
        row_key: "export-tool".to_owned(),
    }
}

fn fixture(generation: &str, cursor: i64) -> CacheSnapshot {
    CacheSnapshot {
        position: SourcePosition {
            generation: generation.to_owned(),
            cursor,
        },
        catalog: vec![CatalogEntry {
            session_id: SESSION.to_owned(),
        }],
        ledger: vec![LedgerEntry {
            session_id: SESSION.to_owned(),
            event_count: 3,
        }],
    }
}

fn replace(expected: Option<SourcePosition>, snapshot: &CacheSnapshot) -> Write {
    Write::ReplaceSource {
        source_id: SOURCE.to_owned(),
        expected,
        snapshot: snapshot.clone(),
    }
}

fn verify_restart_and_cache(base: &Path) -> Result<(), Box<dyn Error>> {
    let paths = paths(base, "clean");
    let runtime = start(&paths)?;
    let storage = writer(&runtime);
    assert_eq!(retained(storage)?, RetainedState::default());
    let fixture_root = base.join("approved-fixture");
    fs::create_dir(&fixture_root)?;
    let root = ApprovedRoot {
        id: "fixture-root".to_owned(),
        path: fixture_root
            .to_str()
            .expect("UTF-8 fixture path")
            .to_owned(),
    };
    let profile = Profile {
        id: "fixture-profile".to_owned(),
        provider_id: "fixture-provider".to_owned(),
        root_id: root.id.clone(),
    };
    let preferences = Preferences {
        private_display: true,
    };
    let initial = fixture("catalog-v1", 120);
    for operation in [
        Write::Preferences(preferences.clone()),
        Write::ApproveRoot(root.clone()),
        Write::SaveProfile(profile.clone()),
        replace(None, &initial),
    ] {
        assert_eq!(write(storage, operation)?, WriteOutcome::Committed);
    }
    let final_write = storage.try_write(Write::SaveAnchor(anchor()))?;
    let settled = runtime.finish()?;
    assert!(settled.deliveries.is_empty());
    assert_eq!(final_write.recv_timeout(WAIT)??, WriteOutcome::Committed);

    let runtime = start(&paths)?;
    let storage = writer(&runtime);
    let saved = RetainedState {
        preferences,
        roots: vec![root],
        profiles: vec![profile],
        anchors: vec![anchor()],
    };
    assert_eq!(retained(storage)?, saved);
    assert_eq!(storage.status(), WriterStatus::Ready);
    assert_eq!(source(storage)?, Some(initial.clone()));
    println!("clean restart kept preferences, approved root, profile, anchor and cache snapshot");

    let replacement = fixture("catalog-v2", 12);
    assert_eq!(
        write(
            storage,
            replace(Some(initial.position.clone()), &replacement)
        )?,
        WriteOutcome::Committed
    );
    assert_eq!(
        write(
            storage,
            replace(Some(initial.position), &fixture("catalog-v1", 160))
        )?,
        WriteOutcome::StaleSource
    );
    assert_eq!(source(storage)?, Some(replacement.clone()));
    let mut duplicate = fixture("catalog-v2", 24);
    duplicate.catalog[0].session_id = "new-session".to_owned();
    duplicate.ledger.push(duplicate.ledger[0].clone());
    assert_eq!(
        write(
            storage,
            replace(Some(replacement.position.clone()), &duplicate)
        )?,
        WriteOutcome::InvalidMetadata
    );
    assert_eq!(source(storage)?, Some(replacement.clone()));
    assert!(runtime.finish()?.deliveries.is_empty());
    println!(
        "generation rollover committed; stale replay and a partial SQL failure left the prior snapshot intact"
    );

    fs::write(paths.cache_db(), [0x41; 512])?;
    let runtime = start(&paths)?;
    let storage = writer(&runtime);
    assert_eq!(retained(storage)?, saved);
    assert_eq!(
        storage.status(),
        WriterStatus::Recovery(RecoveryState::CacheNeedsRebuild)
    );
    assert_eq!(
        storage
            .try_write(replace(None, &replacement))?
            .recv_timeout(WAIT)?,
        Err(RecoveryState::CacheNeedsRebuild)
    );
    assert_eq!(
        write(storage, Write::ResetDamagedCache)?,
        WriteOutcome::Committed
    );
    assert_eq!(
        write(storage, replace(None, &replacement))?,
        WriteOutcome::Committed
    );
    let settled = runtime.finish()?;
    assert!(settled.deliveries.is_empty());

    let runtime = start(&paths)?;
    let storage = writer(&runtime);
    assert_eq!(retained(storage)?, saved);
    assert_eq!(source(storage)?, Some(replacement));
    assert_eq!(storage.status(), WriterStatus::Ready);
    runtime.finish()?;
    println!("damaged cache rebuilt from approved fixture metadata; retained data survived");
    Ok(())
}

fn verify_migrations(base: &Path) -> Result<(), Box<dyn Error>> {
    let older = paths(base, "older");
    seed_v1(&older)?;
    verify_upgraded(&older)?;
    println!("version 1 upgraded and version 2 navigation anchor survived restart");

    let interrupted = paths(base, "interrupted");
    seed_v1(&interrupted)?;
    let status = Command::new(env::current_exe()?)
        .arg("interrupt-migration")
        .arg(interrupted.retained_db())
        .status()?;
    assert_eq!(status.code(), Some(INTERRUPTED));
    {
        let db = Connection::open(interrupted.retained_db())?;
        assert_eq!(schema_version(&db)?, 1);
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_schema WHERE name = 'navigation_anchors'",
                [],
                |row| { row.get::<_, i64>(0) }
            )?,
            0
        );
    }
    verify_upgraded(&interrupted)?;
    println!("interrupted version 2 transaction rolled back and startup replayed the migration");
    Ok(())
}

fn seed_v1(paths: &StoragePaths) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(paths.data_dir())?;
    let mut db = Connection::open(paths.retained_db())?;
    let transaction = db.transaction()?;
    transaction.execute_batch(RETAINED_V1)?;
    transaction.execute("UPDATE settings SET private_display = 1", [])?;
    transaction.pragma_update(None, "user_version", 1)?;
    transaction.commit()?;
    Ok(())
}

fn interrupt_migration(path: &Path) -> Result<(), Box<dyn Error>> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    assert_eq!(schema_version(&db)?, 1);
    db.execute_batch("PRAGMA cache_size = 1; BEGIN IMMEDIATE;")?;
    db.execute_batch(RETAINED_V2)?;
    db.execute("UPDATE settings SET private_display = 0", [])?;
    db.pragma_update(None, "user_version", RETAINED_SCHEMA_VERSION)?;
    assert_eq!(schema_version(&db)?, RETAINED_SCHEMA_VERSION);
    // Simulate abrupt termination with an uncommitted DDL and version update.
    process::exit(INTERRUPTED);
}

fn schema_version(db: &Connection) -> rusqlite::Result<i64> {
    db.pragma_query_value(None, "user_version", |row| row.get(0))
}

fn verify_upgraded(paths: &StoragePaths) -> Result<(), Box<dyn Error>> {
    let runtime = start(paths)?;
    let storage = writer(&runtime);
    assert!(retained(storage)?.preferences.private_display);
    assert_eq!(
        write(storage, Write::SaveAnchor(anchor()))?,
        WriteOutcome::Committed
    );
    runtime.finish()?;

    let runtime = start(paths)?;
    let saved = retained(writer(&runtime))?;
    assert!(saved.preferences.private_display);
    assert_eq!(saved.anchors, vec![anchor()]);
    runtime.finish()?;
    let db = Connection::open(paths.retained_db())?;
    assert_eq!(schema_version(&db)?, RETAINED_SCHEMA_VERSION);
    Ok(())
}

fn verify_unavailable_storage(base: &Path) -> Result<(), Box<dyn Error>> {
    let busy = paths(base, "busy");
    let runtime = start(&busy)?;
    let storage = writer(&runtime);
    assert!(!retained(storage)?.preferences.private_display);
    let lock = Connection::open(busy.retained_db())?;
    lock.execute_batch("BEGIN IMMEDIATE")?;
    assert_eq!(
        storage
            .try_write(Write::Preferences(Preferences {
                private_display: true
            }))?
            .recv_timeout(WAIT)?,
        Err(RecoveryState::Busy(Database::Retained))
    );
    lock.execute_batch("ROLLBACK")?;
    assert!(!retained(storage)?.preferences.private_display);
    assert!(runtime.finish()?.deliveries.is_empty());
    println!(
        "busy write returned a recovery error, kept prior data and produced no send acknowledgment"
    );

    let inaccessible = paths(base, "inaccessible");
    fs::create_dir_all(
        inaccessible
            .data_dir()
            .parent()
            .expect("scenario directory"),
    )?;
    fs::write(inaccessible.data_dir(), b"not a directory")?;
    let runtime = start(&inaccessible)?;
    let storage = writer(&runtime);
    assert_eq!(
        storage.try_retained()?.recv_timeout(WAIT)?,
        Err(RecoveryState::Inaccessible(Database::Retained))
    );
    assert_eq!(
        runtime.finish()?.storage,
        Some(WriterStatus::Recovery(RecoveryState::Inaccessible(
            Database::Retained
        )))
    );
    println!("inaccessible retained location returned its explicit recovery state");

    let future = paths(base, "future");
    seed_v1(&future)?;
    let newer = RETAINED_SCHEMA_VERSION + 1;
    let db = Connection::open(future.retained_db())?;
    db.pragma_update(None, "user_version", newer)?;
    drop(db);
    let runtime = start(&future)?;
    let storage = writer(&runtime);
    assert_eq!(
        storage.try_retained()?.recv_timeout(WAIT)?,
        Err(RecoveryState::IncompatibleSchema {
            database: Database::Retained,
            found: newer,
            supported: RETAINED_SCHEMA_VERSION,
        })
    );
    runtime.finish()?;
    let db = Connection::open(future.retained_db())?;
    assert_eq!(schema_version(&db)?, newer);
    assert!(!future.cache_db().exists());
    println!("future retained schema was reported and preserved");

    let future_cache = paths(base, "future-cache");
    let runtime = start(&future_cache)?;
    assert_eq!(retained(writer(&runtime))?, RetainedState::default());
    runtime.finish()?;
    let newer = CACHE_SCHEMA_VERSION + 1;
    let db = Connection::open(future_cache.cache_db())?;
    db.pragma_update(None, "user_version", newer)?;
    drop(db);
    let runtime = start(&future_cache)?;
    let storage = writer(&runtime);
    assert_eq!(retained(storage)?, RetainedState::default());
    assert_eq!(
        storage
            .try_write(Write::ResetDamagedCache)?
            .recv_timeout(WAIT)?,
        Err(RecoveryState::IncompatibleSchema {
            database: Database::Cache,
            found: newer,
            supported: CACHE_SCHEMA_VERSION,
        })
    );
    runtime.finish()?;
    let db = Connection::open(future_cache.cache_db())?;
    assert_eq!(schema_version(&db)?, newer);
    println!("future cache schema was preserved and retained data remained readable");
    Ok(())
}
