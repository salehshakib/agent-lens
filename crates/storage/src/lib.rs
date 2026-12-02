//! App-owned metadata and a replayable index over approved provider sources.

#![forbid(unsafe_code)]

mod database;
mod writer;

pub use database::{StoragePaths, Store};
pub use writer::{PendingWrite, QueueError, StorageWriteHandle, StorageWriter, WriterStatus};

/// Retained metadata and the derived cache each track an independent schema version.
pub const RETAINED_SCHEMA_VERSION: i64 = 4;
pub const CACHE_SCHEMA_VERSION: i64 = 2;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsagePreferences {
    pub quota_notifications_enabled: bool,
    pub quota_warning_percent: u8,
    pub quota_critical_percent: u8,
}

impl Default for UsagePreferences {
    fn default() -> Self {
        Self {
            quota_notifications_enabled: false,
            quota_warning_percent: 80,
            quota_critical_percent: 95,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RelayConsent {
    #[default]
    Unset,
    Declined,
    Enabled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayProfileRecord {
    pub profile_id: String,
    pub consent: RelayConsent,
    pub prior_status_line_json: Option<String>,
    pub managed_command: Option<String>,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaAlertWatermark {
    pub alert_scope_key: String,
    pub resets_at: i64,
    pub highest_threshold: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsageRetainedState {
    pub preferences: UsagePreferences,
    pub relay_profiles: Vec<RelayProfileRecord>,
    pub alert_watermarks: Vec<QuotaAlertWatermark>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageAggregateRow {
    pub day_key: String,
    pub provider_id: String,
    pub profile_id: String,
    pub project_key: String,
    pub session_id: String,
    pub lane_id: String,
    pub model: String,
    pub effort: String,
    pub fresh_input: i64,
    pub cache_read: i64,
    pub cache_write: i64,
    pub output: i64,
    pub reasoning: i64,
    pub total: i64,
    pub partial: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QuotaSnapshotRow {
    pub scope_key: String,
    pub provider_id: String,
    pub profile_id: String,
    pub account_generation: String,
    pub bucket: String,
    pub window_minutes: i64,
    pub used_percent: f64,
    pub resets_at: i64,
    pub observed_at: i64,
    pub provenance: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountState {
    SignedIn,
    SignedOut,
    ExternalConfiguration,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileMetadata {
    pub profile_id: String,
    pub label: String,
    pub is_default_home: bool,
    pub last_checked_at: Option<i64>,
    pub account_state: AccountState,
    pub unknown_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveProfileRecord {
    pub provider_id: String,
    pub profile_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignalSettingsRecord {
    pub loop_threshold: u32,
    pub ignore_globs_json: String,
    pub check_patterns_json: Option<String>,
    pub project_check_patterns_json: String,
    pub context_high_percent: u8,
    pub context_critical_percent: u8,
    pub context_alerts_enabled: bool,
}

impl Default for SignalSettingsRecord {
    fn default() -> Self {
        Self {
            loop_threshold: 3,
            ignore_globs_json: r#"["**/*.md","**/*.mdx","**/*.txt"]"#.to_owned(),
            check_patterns_json: None,
            project_check_patterns_json: "{}".to_owned(),
            context_high_percent: 70,
            context_critical_percent: 90,
            context_alerts_enabled: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ContextAlertLevel {
    High,
    Critical,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextAlertWatermark {
    pub alert_scope_key: String,
    pub compaction_epoch: u64,
    pub highest_level: ContextAlertLevel,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellRetainedState {
    pub profile_metadata: Vec<ProfileMetadata>,
    pub active_profiles: Vec<ActiveProfileRecord>,
    pub signal_settings: SignalSettingsRecord,
    pub context_alert_watermarks: Vec<ContextAlertWatermark>,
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
    SaveUsagePreferences(UsagePreferences),
    SaveRelayProfile(RelayProfileRecord),
    SaveQuotaWatermark(QuotaAlertWatermark),
    ReplaceUsageSource {
        source_id: String,
        expected: Option<SourcePosition>,
        snapshot: CacheSnapshot,
        aggregates: Vec<UsageAggregateRow>,
    },
    SaveQuotaSnapshot(QuotaSnapshotRow),
    RegisterProfile {
        root: ApprovedRoot,
        profile: Profile,
        metadata: ProfileMetadata,
        active: Option<ActiveProfileRecord>,
    },
    RemoveProfile {
        profile_id: String,
        next_active: Option<ActiveProfileRecord>,
    },
    SaveProfileMetadata(ProfileMetadata),
    SetActiveProfile(ActiveProfileRecord),
    SaveSignalSettings(SignalSettingsRecord),
    SaveContextAlertWatermark(ContextAlertWatermark),
    ResetDamagedCache,
}

/// The completion of a metadata write carries no provider-send authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    Committed,
    StaleSource,
    InvalidMetadata,
    ProfileRelayEnabled,
}
