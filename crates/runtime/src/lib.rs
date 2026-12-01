//! Worker supervision and projections for the desktop shell.

#![deny(unsafe_code)]

mod client;
pub mod observation;
pub mod profiles;
pub mod signals;
mod streams;
mod supervisor;
pub mod usage;

pub use agent_lens_platform::{LaunchSpec, ProcessIdentity};
pub use agent_lens_storage::WriterStatus;
pub use client::{Client, CommandError, Controller, Runtime};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Starting,
    Running,
    Draining,
    Exited,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryStatus {
    Queued,
    Writing,
    Written,
    Acknowledged,
    NotSent,
    Uncertain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub id: u64,
    pub status: DeliveryStatus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamSummary {
    pub frames: u64,
    pub malformed_frames: u64,
    pub oversized_frames: u64,
    pub truncated_frames: u64,
    pub stderr_bytes: u64,
    pub ready: Option<WorkerReady>,
    pub graceful_receipt: bool,
    pub tail_received: bool,
    pub stdout_closed: bool,
    pub stderr_closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkerReady {
    pub argv_ok: bool,
    pub cwd_ok: bool,
    pub env_ok: bool,
    pub child_pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub exit_code: Option<u32>,
    pub graceful_requested: bool,
    pub escalated: bool,
    pub job_empty: bool,
    pub drain_complete: bool,
    pub failure: Option<Failure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Runtime(Option<i32>),
    Launch(Option<i32>),
    UnsupportedPlatform,
    Stdin,
    Stdout,
    Stderr,
    Process(Option<i32>),
    ExitCode(u32),
    DrainTimeout,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Projection {
    pub sequence: u64,
    pub stage: Stage,
    pub storage: Option<WriterStatus>,
    pub identity: Option<ProcessIdentity>,
    pub streams: StreamSummary,
    pub deliveries: Vec<Delivery>,
    pub terminal: Option<Terminal>,
    pub shutdown_complete: bool,
}
