use std::io;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, Weak};
use std::thread::{self, JoinHandle};

use crate::{
    CacheSnapshot, QuotaSnapshotRow, RecoveryState, RetainedState, ShellRetainedState,
    StoragePaths, Store, UsageAggregateRow, UsageRetainedState, Write, WriteOutcome,
};

const CAPACITY: usize = 8;

type Completion<T> = Result<T, RecoveryState>;
pub type PendingWrite = Receiver<Result<WriteOutcome, RecoveryState>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueError {
    Busy,
    Closed,
}

impl std::fmt::Display for QueueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => f.write_str("The storage request queue is full"),
            Self::Closed => f.write_str("The storage writer has closed"),
        }
    }
}

impl std::error::Error for QueueError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriterStatus {
    Starting,
    Ready,
    Recovery(RecoveryState),
    Closed,
}

enum Request {
    Write(Box<Write>, SyncSender<Completion<WriteOutcome>>),
    Retained(SyncSender<Completion<RetainedState>>),
    UsageRetained(SyncSender<Completion<UsageRetainedState>>),
    ShellRetained(SyncSender<Completion<ShellRetainedState>>),
    Source(String, SyncSender<Completion<Option<CacheSnapshot>>>),
    UsageAggregates(SyncSender<Completion<Vec<UsageAggregateRow>>>),
    QuotaSnapshots(SyncSender<Completion<Vec<QuotaSnapshotRow>>>),
}

/// Owns the single connection thread and bounded queue for one app runtime.
pub struct StorageWriter {
    requests: Option<Arc<SyncSender<Request>>>,
    thread: Option<JoinHandle<()>>,
    status: Arc<Mutex<WriterStatus>>,
}

/// Submits writes through the owning runtime's queue without keeping it alive on shutdown.
#[derive(Clone)]
pub struct StorageWriteHandle {
    requests: Weak<SyncSender<Request>>,
}

impl StorageWriteHandle {
    pub fn try_write(&self, write: Write) -> Result<PendingWrite, QueueError> {
        let requests = self.requests.upgrade().ok_or(QueueError::Closed)?;
        submit(&requests, |reply| Request::Write(Box::new(write), reply))
    }
}

impl StorageWriter {
    pub fn start(
        paths: StoragePaths,
        observe: impl Fn(WriterStatus) + Send + 'static,
    ) -> io::Result<Self> {
        let (requests, incoming) = mpsc::sync_channel(CAPACITY);
        let status = Arc::new(Mutex::new(WriterStatus::Starting));
        let writer_status = status.clone();
        let thread = thread::Builder::new()
            .name("agent-lens-storage".into())
            .spawn(move || {
                let mut store = Store::open(paths.clone());
                let publish = |next| {
                    let mut current = writer_status.lock().expect("storage status lock");
                    if *current != next {
                        *current = next;
                        drop(current);
                        observe(next);
                    }
                };
                publish(status_for(store.as_ref(), None));
                for request in incoming {
                    if matches!(
                        &store,
                        Err(RecoveryState::Busy(_) | RecoveryState::Inaccessible(_))
                    ) {
                        store = Store::open(paths.clone());
                    }
                    match request {
                        Request::Write(write, reply) => {
                            complete(&mut store, |store| store.apply(*write), reply, &publish)
                        }
                        Request::Retained(reply) => {
                            complete(&mut store, |store| store.retained(), reply, &publish)
                        }
                        Request::UsageRetained(reply) => {
                            complete(&mut store, |store| store.usage_retained(), reply, &publish)
                        }
                        Request::ShellRetained(reply) => {
                            complete(&mut store, |store| store.shell_retained(), reply, &publish)
                        }
                        Request::Source(id, reply) => {
                            complete(&mut store, |store| store.source(&id), reply, &publish)
                        }
                        Request::UsageAggregates(reply) => complete(
                            &mut store,
                            |store| store.usage_aggregates(),
                            reply,
                            &publish,
                        ),
                        Request::QuotaSnapshots(reply) => {
                            complete(&mut store, |store| store.quota_snapshots(), reply, &publish)
                        }
                    }
                }
            })?;
        Ok(Self {
            requests: Some(Arc::new(requests)),
            thread: Some(thread),
            status,
        })
    }

    pub fn status(&self) -> WriterStatus {
        if self.thread.as_ref().is_some_and(JoinHandle::is_finished) {
            return WriterStatus::Closed;
        }
        *self.status.lock().expect("storage status lock")
    }

    pub fn handle(&self) -> StorageWriteHandle {
        StorageWriteHandle {
            requests: self
                .requests
                .as_ref()
                .map_or_else(Weak::new, Arc::downgrade),
        }
    }

    /// Accepts a metadata write. The reply is available after its transaction completes.
    pub fn try_write(&self, write: Write) -> Result<PendingWrite, QueueError> {
        self.submit(|reply| Request::Write(Box::new(write), reply))
    }

    /// Queues a retained state snapshot on the connection thread.
    pub fn try_retained(&self) -> Result<Receiver<Completion<RetainedState>>, QueueError> {
        self.submit(Request::Retained)
    }

    /// Queues a cache snapshot for a single source on the connection thread.
    pub fn try_source(
        &self,
        source_id: String,
    ) -> Result<Receiver<Completion<Option<CacheSnapshot>>>, QueueError> {
        self.submit(|reply| Request::Source(source_id, reply))
    }

    pub fn try_usage_retained(
        &self,
    ) -> Result<Receiver<Completion<UsageRetainedState>>, QueueError> {
        self.submit(Request::UsageRetained)
    }

    pub fn try_shell_retained(
        &self,
    ) -> Result<Receiver<Completion<ShellRetainedState>>, QueueError> {
        self.submit(Request::ShellRetained)
    }

    pub fn try_usage_aggregates(
        &self,
    ) -> Result<Receiver<Completion<Vec<UsageAggregateRow>>>, QueueError> {
        self.submit(Request::UsageAggregates)
    }

    pub fn try_quota_snapshots(
        &self,
    ) -> Result<Receiver<Completion<Vec<QuotaSnapshotRow>>>, QueueError> {
        self.submit(Request::QuotaSnapshots)
    }

    /// Stops intake, drains accepted requests in order, and joins the connection thread.
    pub fn finish(mut self) -> io::Result<WriterStatus> {
        self.join()?;
        Ok(*self.status.lock().expect("storage status lock"))
    }

    fn submit<T>(
        &self,
        request: impl FnOnce(SyncSender<Completion<T>>) -> Request,
    ) -> Result<Receiver<Completion<T>>, QueueError> {
        let requests = self.requests.as_ref().ok_or(QueueError::Closed)?;
        submit(requests, request)
    }

    fn join(&mut self) -> io::Result<()> {
        self.requests.take();
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| io::Error::other("storage writer thread failed"))?;
        }
        Ok(())
    }
}

fn submit<T>(
    requests: &SyncSender<Request>,
    request: impl FnOnce(SyncSender<Completion<T>>) -> Request,
) -> Result<Receiver<Completion<T>>, QueueError> {
    // An abandoned caller or an unread result cannot stall the writer.
    let (reply, pending) = mpsc::sync_channel(1);
    requests
        .try_send(request(reply))
        .map_err(|error| match error {
            TrySendError::Full(_) => QueueError::Busy,
            TrySendError::Disconnected(_) => QueueError::Closed,
        })?;
    Ok(pending)
}

impl Drop for StorageWriter {
    fn drop(&mut self) {
        let _ = self.join();
    }
}

fn status_for(
    store: Result<&Store, &RecoveryState>,
    operation_error: Option<RecoveryState>,
) -> WriterStatus {
    let recovery = operation_error.or_else(|| match store {
        Ok(store) => store.cache_status().err(),
        Err(error) => Some(*error),
    });
    recovery.map_or(WriterStatus::Ready, WriterStatus::Recovery)
}

fn complete<T>(
    store: &mut Result<Store, RecoveryState>,
    operation: impl FnOnce(&mut Store) -> Completion<T>,
    reply: SyncSender<Completion<T>>,
    publish: &impl Fn(WriterStatus),
) {
    let result = store.as_mut().map_err(|error| *error).and_then(operation);
    publish(status_for(store.as_ref(), result.as_ref().err().copied()));
    let _ = reply.send(result);
}
