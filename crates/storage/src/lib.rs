//! App-owned metadata and a replayable index over approved provider sources.

#![forbid(unsafe_code)]

mod database;
mod writer;

pub use database::{StoragePaths, Store};
pub use writer::{PendingWrite, QueueError, StorageWriter, WriterStatus};

/// Retained metadata and the derived cache each track an independent schema version.
pub const RETAINED_SCHEMA_VERSION: i64 = 2;
pub const CACHE_SCHEMA_VERSION: i64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Database {
    Retained,
    Cache,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    IncompatibleSchema {
        database: Database,
        found: i64,
        supported: i64,
    },
    Busy(Database),
    Inaccessible(Database),
    CacheNeedsRebuild,
}

impl std::fmt::Display for RecoveryState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IncompatibleSchema {
                database,
                found,
                supported,
            } => {
                write!(
                    f,
                    "{database:?} schema version {found} is incompatible with version {supported}"
                )
            }
            Self::Busy(database) => write!(
                f,
                "{database:?} storage is busy; retry when it is available"
            ),
            Self::Inaccessible(database) => write!(f, "{database:?} storage is inaccessible"),
            Self::CacheNeedsRebuild => {
                f.write_str("The derived cache needs to be rebuilt from approved sources")
            }
        }
    }
}

impl std::error::Error for RecoveryState {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preferences {
    pub private_display: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovedRoot {
    pub id: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub provider_id: String,
    pub root_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationAnchor {
    pub view_id: String,
    pub session_id: String,
    pub row_key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetainedState {
    pub preferences: Preferences,
    pub roots: Vec<ApprovedRoot>,
    pub profiles: Vec<Profile>,
    pub anchors: Vec<NavigationAnchor>,
}

/// Caller-generated opaque identity changes on replacement, truncation or parser invalidation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePosition {
    pub generation: String,
    pub cursor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub session_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerEntry {
    pub session_id: String,
    pub event_count: i64,
}

/// A bounded replacement snapshot containing metadata only, scoped to an approved source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheSnapshot {
    pub position: SourcePosition,
    pub catalog: Vec<CatalogEntry>,
    pub ledger: Vec<LedgerEntry>,
}

#[derive(Debug)]
pub enum Write {
    Preferences(Preferences),
    ApproveRoot(ApprovedRoot),
    SaveProfile(Profile),
    SaveAnchor(NavigationAnchor),
    ReplaceSource {
        source_id: String,
        expected: Option<SourcePosition>,
        snapshot: CacheSnapshot,
    },
    ResetDamagedCache,
}

/// The completion of a metadata write carries no provider-send authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    Committed,
    StaleSource,
    InvalidMetadata,
}
