//! Read-only provider observation. Raw provider records stay inside this module.

mod claude;
mod codex;
mod discovery;
mod local;
mod privacy;
mod scheduler;
pub mod session;
mod tail;

pub(crate) use codex::timestamp_order_key;
pub use discovery::{CatalogEntry, Coverage, Root, RootKind, SessionKey, SourceKey, SourceState};
pub use scheduler::{Change, Observer, ObserverError, Page, WatchMode};

use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Provider {
    Claude,
    Codex,
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SourceClass {
    ClaudeMain,
    ClaudeChild,
    ClaudeChildMetadata,
    ClaudePresence,
    ClaudeTask,
    CodexRollout,
    CodexArchive,
    CodexIndex,
    CodexWriter,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Position {
    pub source: SourceKey,
    pub generation: u64,
    pub start: u64,
    pub end: u64,
    pub ordinal: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    pub session: SessionKey,
    pub lane: Option<String>,
    pub position: Position,
    pub record: Record,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub timestamp: Option<String>,
    pub id: Option<String>,
    pub parent_id: Option<String>,
    pub turn_id: Option<String>,
    pub root_turn_id: Option<String>,
    pub response_id: Option<String>,
    pub block_index: Option<u64>,
    pub kind: Kind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Metadata,
    Session(SessionMetadata),
    Index {
        title: Option<String>,
    },
    Message {
        role: Role,
        text: String,
        phase: Option<String>,
    },
    Reasoning {
        summary: Option<String>,
        duration_ms: Option<u64>,
    },
    ToolCall {
        call_id: Option<String>,
        name: String,
        details: ToolDetails,
    },
    ToolResult {
        call_id: Option<String>,
        text: Option<String>,
        failed: Option<bool>,
        details: ToolDetails,
    },
    Lifecycle(Lifecycle),
    Usage(Usage),
    File(FileEvidence),
    Agent {
        id: String,
        status: Option<String>,
    },
    Attachment {
        label: Option<String>,
    },
    Compacted,
    Startup {
        thread_id: String,
        evidence: StartupEvidence,
        cwd: Option<String>,
    },
    StartupConflict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    User,
    Assistant,
    Agent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupEvidence {
    LauncherMarker,
    JsonThreadStarted,
    NativeStartup,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionMetadata {
    pub cwd: Option<String>,
    pub branch: Option<String>,
    pub version: Option<String>,
    pub title: Option<String>,
    pub fallback_title: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub parent_thread: Option<String>,
    pub parent_conflict: bool,
    pub session_group: Option<String>,
    pub agent_type: Option<String>,
    pub history_start_ordinal: Option<u64>,
    pub source: Option<String>,
    pub leaf_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lifecycle {
    pub status: Option<String>,
    pub started_at: Option<u64>,
    pub updated_at: Option<u64>,
    pub status_updated_at: Option<u64>,
    pub duration_ms: Option<u64>,
    pub pid: Option<u32>,
    pub process_start: Option<u64>,
    pub pid_domain: Option<String>,
    pub task_id: Option<String>,
    pub tool_use_id: Option<String>,
    pub finished: Option<bool>,
    pub stopped: Option<bool>,
    pub failed: Option<bool>,
    pub error: Option<String>,
    pub context_window: Option<u64>,
    pub label: Option<String>,
    pub depth: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolDetails {
    pub command: Option<String>,
    pub cwd: Option<String>,
    pub label: Option<String>,
    pub status: Option<String>,
    pub background: Option<bool>,
    pub child_id: Option<String>,
    pub task_id: Option<String>,
    pub related_id: Option<String>,
    pub exit_code: Option<i64>,
    pub duration_ms: Option<u64>,
    pub file: Option<FileEvidence>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileEvidence {
    pub path: String,
    pub operation: Option<String>,
    pub patch: Option<String>,
    pub before: Option<String>,
    pub after: Option<String>,
    pub moved_to: Option<String>,
    pub status: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RateLimitWindow {
    pub used_percent: f64,
    pub window_minutes: u64,
    pub resets_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RateLimitSnapshot {
    pub limit_id: Option<String>,
    pub limit_name: Option<String>,
    pub primary: Option<RateLimitWindow>,
    pub secondary: Option<RateLimitWindow>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub scope: Option<String>,
    pub response_id: Option<String>,
    pub input: Option<u64>,
    pub cached_input: Option<u64>,
    pub cache_write_input: Option<u64>,
    pub cache_write_5m_input: Option<u64>,
    pub cache_write_1h_input: Option<u64>,
    pub output: Option<u64>,
    pub reasoning_output: Option<u64>,
    pub total: Option<u64>,
    pub last_usage_includes_reasoning: Option<bool>,
    pub rate_limits: Option<RateLimitSnapshot>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Diagnostics {
    pub malformed: u64,
    pub unknown: u64,
    pub oversized: u64,
    pub identity_mismatch: u64,
}

#[derive(Default)]
struct Decoded {
    session_id: Option<String>,
    lane_id: Option<String>,
    records: Vec<Record>,
}

enum Decode {
    Records(Decoded),
    Drop,
    Unknown,
    Malformed,
}

impl Decoded {
    fn into_outcome(self) -> Decode {
        Decode::Records(self)
    }
}

fn string(value: &Value, field: &str) -> Option<String> {
    value.get(field)?.as_str().and_then(privacy::text)
}

fn path(value: &Value, field: &str) -> Option<String> {
    value.get(field)?.as_str().and_then(privacy::path)
}

fn id(value: &Value, field: &str) -> Option<String> {
    let value = value.get(field)?.as_str()?;
    valid_id(value).then(|| value.to_owned())
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(&byte))
        && !privacy::is_secret(value)
}

fn uuid(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    (bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        }))
    .then(|| value.to_ascii_lowercase())
}
