use std::io;
use std::io::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc as projection_channel;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use agent_lens_storage::{StoragePaths, StorageWriter};
use tokio::sync::{Notify, mpsc, watch};

use crate::streams::{WriteRequest, encode};
use crate::{Failure, LaunchSpec, Projection, WriterStatus, supervisor};

const COMMAND_CAPACITY: usize = 8;
const PROJECTION_CAPACITY: usize = 8;
const MAX_SENDS: u64 = 16;

pub(crate) enum Command {
    Start(LaunchSpec),
    Send(WriteRequest),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandError {
    Busy,
    Closed,
    AlreadyStarted,
    SendLimit,
    FrameTooLarge,
}

#[derive(Clone)]
pub struct Controller {
    commands: mpsc::Sender<Command>,
    shutdown: watch::Sender<bool>,
    started: Arc<AtomicBool>,
    next_id: Arc<Mutex<u64>>,
}

impl Controller {
    pub fn try_start(&self, launch: LaunchSpec) -> Result<(), CommandError> {
        let permit = self.reserve()?;
        if self.started.swap(true, Ordering::Relaxed) {
            return Err(CommandError::AlreadyStarted);
        }
        permit.send(Command::Start(launch));
        Ok(())
    }

    /// Accepts one in-memory send. The returned ID remains in projections until shutdown.
    pub fn try_send(&self, payload: serde_json::Value) -> Result<u64, CommandError> {
        let permit = self.reserve()?;
        let mut next = self.next_id.try_lock().map_err(|_| CommandError::Busy)?;
        let id = *next;
        if id > MAX_SENDS {
            return Err(CommandError::SendLimit);
        }
        let bytes = encode("input", Some(id), Some(payload)).ok_or(CommandError::FrameTooLarge)?;
        *next += 1;
        permit.send(Command::Send(WriteRequest { id, bytes }));
        Ok(id)
    }

    pub fn request_shutdown(&self) {
        self.shutdown.send_if_modified(|closing| {
            let changed = !*closing;
            *closing = true;
            changed
        });
    }

    fn reserve(&self) -> Result<mpsc::Permit<'_, Command>, CommandError> {
        if *self.shutdown.borrow() {
            return Err(CommandError::Closed);
        }
        self.commands.try_reserve().map_err(|error| match error {
            mpsc::error::TrySendError::Full(()) => CommandError::Busy,
            mpsc::error::TrySendError::Closed(()) => CommandError::Closed,
        })
    }
}

pub struct Client {
    updates: projection_channel::Receiver<Projection>,
    snapshots: watch::Receiver<Projection>,
    snapshot_request: Arc<Notify>,
    latest_sequence: Arc<AtomicU64>,
    current: Projection,
    recovering: bool,
    gaps: u64,
    resyncs: u64,
}

impl Client {
    /// Call on a UI wake. Work per call is bounded by the projection queue capacity.
    pub fn poll(&mut self) -> Option<Projection> {
        let before = self.current.sequence;
        let snapshot = self.snapshots.borrow_and_update();
        if snapshot.sequence > self.current.sequence {
            self.current = snapshot.clone();
            self.resyncs += 1;
            self.recovering = false;
        }
        drop(snapshot);

        // Capture the watermark before draining, so a concurrent publish does not look like a gap.
        let published = self.latest_sequence.load(Ordering::Acquire);
        for _ in 0..PROJECTION_CAPACITY {
            let Ok(update) = self.updates.try_recv() else {
                break;
            };
            if update.sequence <= self.current.sequence || self.recovering {
                continue;
            }
            if update.sequence == self.current.sequence + 1 {
                self.current = update;
            } else {
                self.recover_gap();
            }
        }
        // A dropped final batch can leave no later batch to expose its missing sequence.
        if self.current.sequence < published {
            self.recover_gap();
        }
        (before != self.current.sequence).then(|| self.current.clone())
    }

    pub fn request_snapshot(&self) {
        self.snapshot_request.notify_one();
    }

    pub fn sequence_gaps(&self) -> u64 {
        self.gaps
    }

    pub fn snapshot_recoveries(&self) -> u64 {
        self.resyncs
    }

    fn recover_gap(&mut self) {
        if !self.recovering {
            self.recovering = true;
            self.gaps += 1;
        }
        // A snapshot may have raced with a second overflow.
        self.request_snapshot();
    }
}

pub(crate) struct Publisher {
    updates: projection_channel::SyncSender<Projection>,
    snapshots: watch::Sender<Projection>,
    pub(crate) snapshot_request: Arc<Notify>,
    latest_sequence: Arc<AtomicU64>,
    wake: Box<dyn Fn() + Send>,
}

impl Publisher {
    fn startup_failed(&self, error: Option<i32>) {
        let mut state = Projection::default();
        supervisor::launch_failed(&mut state, Failure::Runtime(error));
        state.shutdown_complete = true;
        self.update(&mut state);
        self.snapshot(&state);
    }

    pub(crate) fn update(&self, state: &mut Projection) {
        state.sequence += 1;
        let _ = self.updates.try_send(state.clone());
        self.latest_sequence
            .store(state.sequence, Ordering::Release);
        (self.wake)();
    }

    pub(crate) fn snapshot(&self, state: &Projection) {
        self.snapshots.send_replace(state.clone());
        (self.wake)();
    }
}

pub struct Runtime {
    thread: Option<JoinHandle<io::Result<Projection>>>,
    controller: Controller,
    storage: Option<StorageWriter>,
}

impl Runtime {
    pub fn start(wake: impl Fn() + Send + 'static) -> io::Result<(Self, Controller, Client)> {
        Self::start_inner(wake, None)
    }

    pub fn start_with_storage(
        wake: impl Fn() + Send + 'static,
        paths: StoragePaths,
    ) -> io::Result<(Self, Controller, Client)> {
        Self::start_inner(wake, Some(paths))
    }

    pub fn storage(&self) -> Option<&StorageWriter> {
        self.storage.as_ref()
    }

    fn start_inner(
        wake: impl Fn() + Send + 'static,
        paths: Option<StoragePaths>,
    ) -> io::Result<(Self, Controller, Client)> {
        let (commands, command_rx) = mpsc::channel(COMMAND_CAPACITY);
        let (shutdown, shutdown_rx) = watch::channel(false);
        let (update_tx, updates) = projection_channel::sync_channel(PROJECTION_CAPACITY);
        let (snapshot_tx, snapshots) = watch::channel(Projection::default());
        let (storage_tx, storage_rx) =
            watch::channel(paths.as_ref().map(|_| WriterStatus::Starting));
        let storage = paths
            .map(|paths| {
                StorageWriter::start(paths, move |status| {
                    storage_tx.send_replace(Some(status));
                    if let WriterStatus::Recovery(recovery) = status {
                        let _ = writeln!(io::stderr().lock(), "Agent Lens storage: {recovery}");
                    }
                })
            })
            .transpose()?;
        let controller = Controller {
            commands,
            shutdown,
            started: Arc::default(),
            next_id: Arc::new(Mutex::new(1)),
        };
        let client = Client {
            updates,
            snapshots,
            snapshot_request: Arc::default(),
            latest_sequence: Arc::default(),
            current: Projection::default(),
            recovering: false,
            gaps: 0,
            resyncs: 0,
        };
        let publisher = Publisher {
            updates: update_tx,
            snapshots: snapshot_tx,
            snapshot_request: client.snapshot_request.clone(),
            latest_sequence: client.latest_sequence.clone(),
            wake: Box::new(wake),
        };
        let thread = thread::Builder::new()
            .name("agent-lens-runtime".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .max_blocking_threads(4)
                    .enable_all()
                    .build();
                let runtime = match runtime {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        publisher.startup_failed(error.raw_os_error());
                        return Err(error);
                    }
                };
                let settled = runtime.block_on(supervisor::run(
                    command_rx,
                    shutdown_rx,
                    publisher,
                    storage_rx,
                ));
                runtime.shutdown_timeout(std::time::Duration::from_secs(1));
                Ok(settled)
            })?;
        Ok((
            Self {
                thread: Some(thread),
                controller: controller.clone(),
                storage,
            },
            controller,
            client,
        ))
    }

    /// Settle the process boundary and drain accepted storage requests.
    pub fn finish(mut self) -> io::Result<Projection> {
        self.controller.request_shutdown();
        let settled = self
            .thread
            .take()
            .expect("runtime thread")
            .join()
            .map_err(|_| io::Error::other("runtime thread failed"))
            .and_then(|settled| settled);
        let storage = self.storage.take().map(StorageWriter::finish).transpose();
        let mut settled = settled?;
        if let Some(status) = storage? {
            settled.storage = Some(status);
        }
        Ok(settled)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.controller.request_shutdown();
    }
}
