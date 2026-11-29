use std::io;
use std::time::Duration;

use agent_lens_platform::{OWNED_TERMINATION_CODE, OwnedProcess, ProcessIo};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior, interval};

use crate::client::{Command, Publisher};
use crate::streams::{
    Frame, StreamEvent, WriteRequest, encode, read_stderr, read_stdout, write_stdin,
};
use crate::{Delivery, DeliveryStatus, Failure, Projection, Stage, Terminal, WriterStatus};

const STREAM_CAPACITY: usize = 32;
const WRITE_CAPACITY: usize = 8;
const PROCESS_POLL: Duration = Duration::from_millis(15);
const PROJECTION_INTERVAL: Duration = Duration::from_millis(75);
const GRACE_PERIOD: Duration = Duration::from_secs(2);
const DRAIN_PERIOD: Duration = Duration::from_secs(2);

pub(crate) async fn run(
    mut commands: mpsc::Receiver<Command>,
    mut shutdown: watch::Receiver<bool>,
    publisher: Publisher,
    mut storage: watch::Receiver<Option<WriterStatus>>,
) -> Projection {
    let mut state = Projection {
        storage: *storage.borrow_and_update(),
        ..Projection::default()
    };
    let mut watching_storage = state.storage.is_some();
    if watching_storage {
        publisher.update(&mut state);
    }
    let mut worker = None;
    let mut closing = false;
    let mut commands_drained = false;
    let mut dirty = false;
    let mut last_update = Instant::now();
    let (events_tx, mut events) = mpsc::channel(STREAM_CAPACITY);
    let mut tick = interval(PROCESS_POLL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = shutdown.changed(), if !closing => {
                closing = true;
                commands.close();
                if let Some(active) = &mut worker {
                    begin_shutdown(active, &mut state);
                    publisher.update(&mut state);
                }
            }
            command = commands.recv(), if !commands_drained => match command {
                Some(Command::Start(launch)) if !closing && !*shutdown.borrow() => {
                    state.stage = Stage::Starting;
                    publisher.update(&mut state);
                    let result = tokio::task::spawn_blocking(move || agent_lens_platform::spawn(&launch)).await;
                    match result {
                        Ok(Ok((process, pipes))) => {
                            state.identity = Some(process.identity());
                            state.stage = Stage::Running;
                            worker = Some(Worker::new(process, pipes, &events_tx));
                        }
                        Ok(Err(error)) => launch_failed(&mut state, if error.kind() == io::ErrorKind::Unsupported {
                            Failure::UnsupportedPlatform
                        } else {
                            Failure::Launch(error.raw_os_error())
                        }),
                        Err(_) => launch_failed(&mut state, Failure::Launch(None)),
                    }
                    publisher.update(&mut state);
                }
                Some(Command::Start(_)) => {}
                Some(Command::Send(request)) => {
                    let id = request.id;
                    let mut status = DeliveryStatus::NotSent;
                    if !closing && !*shutdown.borrow() && state.stage == Stage::Running
                        && let Some(writer) = worker.as_ref().and_then(|active| active.writer.as_ref())
                        && writer.try_send(request).is_ok()
                    {
                        status = DeliveryStatus::Queued;
                    }
                    state.deliveries.push(Delivery { id, status });
                    publisher.update(&mut state);
                }
                None => commands_drained = true,
            },
            Some(event) = events.recv(), if worker.is_some() => {
                let active = worker.as_mut().expect("active worker");
                apply(event, &mut state, active);
                if active.failure.is_some() && state.stage == Stage::Running {
                    begin_shutdown(active, &mut state);
                    publisher.update(&mut state);
                }
                dirty = true;
            }
            result = storage.changed(), if watching_storage => {
                if result.is_ok() {
                    state.storage = *storage.borrow_and_update();
                } else {
                    watching_storage = false;
                    state.storage = Some(WriterStatus::Closed);
                }
                publisher.update(&mut state);
            }
            _ = publisher.snapshot_request.notified() => publisher.snapshot(&state),
            _ = tick.tick() => {
                if let Some(active) = &mut worker {
                    let previous_stage = state.stage;
                    let (escalated, exit_code) = (active.escalated, active.exit_code);
                    active.poll_process(&mut state);
                    let readers_closed = state.streams.stdout_closed && state.streams.stderr_closed;
                    let drained = active.pipes_finished() && events.is_empty();
                    let finished = active.exit_code.is_some() && active.job_empty && drained;
                    if finished || active.drain_expired() {
                        let active = worker.take().expect("draining worker");
                        settle(&mut state, &active, drained, readers_closed);
                        publisher.update(&mut state);
                        dirty = false;
                    } else if previous_stage != state.stage || escalated != active.escalated || exit_code != active.exit_code {
                        publisher.update(&mut state);
                        dirty = false;
                    }
                }
                if dirty && last_update.elapsed() >= PROJECTION_INTERVAL {
                    publisher.update(&mut state);
                    last_update = Instant::now();
                    dirty = false;
                }
            }
        }
        if closing && commands_drained && worker.is_none() {
            state.shutdown_complete = true;
            publisher.update(&mut state);
            publisher.snapshot(&state);
            return state;
        }
    }
}

struct Worker {
    process: OwnedProcess,
    writer: Option<mpsc::Sender<WriteRequest>>,
    stop: Option<oneshot::Sender<Vec<u8>>>,
    pipes: [JoinHandle<()>; 3],
    graceful_requested: bool,
    grace_deadline: Option<Instant>,
    drain_deadline: Option<Instant>,
    exit_code: Option<u32>,
    escalated: bool,
    job_cleanup_requested: bool,
    job_empty: bool,
    failure: Option<Failure>,
}

impl Worker {
    fn new(process: OwnedProcess, pipes: ProcessIo, events: &mpsc::Sender<StreamEvent>) -> Self {
        let (writer, input) = mpsc::channel(WRITE_CAPACITY);
        let (stop, shutdown) = oneshot::channel();
        Self {
            process,
            writer: Some(writer),
            stop: Some(stop),
            pipes: [
                tokio::spawn(read_stdout(pipes.stdout, events.clone())),
                tokio::spawn(read_stderr(pipes.stderr, events.clone())),
                tokio::spawn(write_stdin(pipes.stdin, input, shutdown, events.clone())),
            ],
            graceful_requested: false,
            grace_deadline: None,
            drain_deadline: None,
            exit_code: None,
            escalated: false,
            job_cleanup_requested: false,
            job_empty: false,
            failure: None,
        }
    }

    fn poll_process(&mut self, state: &mut Projection) {
        let now = Instant::now();
        if self.exit_code.is_none() {
            match self.process.try_wait() {
                Ok(Some(code)) => {
                    self.exit_code = Some(code);
                    state.stage = Stage::Draining;
                    self.writer.take();
                    self.stop.take();
                    self.drain_deadline.get_or_insert(now + DRAIN_PERIOD);
                }
                Ok(None) => {}
                Err(error) => {
                    self.failure
                        .get_or_insert(Failure::Process(error.raw_os_error()));
                    if state.stage == Stage::Running {
                        begin_shutdown(self, state);
                    }
                }
            }
        }
        if self.exit_code.is_some() && !self.job_empty {
            match self.process.active_processes() {
                Ok(0) => self.job_empty = true,
                Ok(_) if !self.job_cleanup_requested => self.terminate_job(false),
                Ok(_) => {}
                Err(error) => {
                    self.failure
                        .get_or_insert(Failure::Process(error.raw_os_error()));
                }
            }
        }
        if self.exit_code.is_none() && self.grace_deadline.is_some_and(|deadline| now >= deadline) {
            self.grace_deadline = None;
            self.terminate_job(true);
            self.drain_deadline = Some(now + DRAIN_PERIOD);
        }
    }

    fn terminate_job(&mut self, escalating_worker: bool) {
        self.job_cleanup_requested = true;
        match self.process.terminate() {
            Ok(()) => self.escalated = escalating_worker,
            Err(error) => {
                self.failure
                    .get_or_insert(Failure::Process(error.raw_os_error()));
            }
        }
    }

    fn pipes_finished(&self) -> bool {
        self.pipes.iter().all(JoinHandle::is_finished)
    }

    fn drain_expired(&self) -> bool {
        self.drain_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        for pipe in &self.pipes {
            pipe.abort();
        }
        // Releasing the platform-owned job is also the fail-closed cleanup path.
    }
}

fn begin_shutdown(worker: &mut Worker, state: &mut Projection) {
    if state.stage != Stage::Running {
        return;
    }
    state.stage = Stage::Draining;
    worker.grace_deadline = Some(Instant::now() + GRACE_PERIOD);
    worker.writer.take();
    if let Some(stop) = worker.stop.take() {
        let bytes = encode("shutdown", None, None).expect("fixed shutdown frame fits");
        worker.graceful_requested = stop.send(bytes).is_ok();
    }
}

fn apply(event: StreamEvent, state: &mut Projection, worker: &mut Worker) {
    let streams = &mut state.streams;
    match event {
        StreamEvent::Frame(frame) => {
            streams.frames += 1;
            match frame {
                Frame::Ready(ready) => {
                    streams.ready.get_or_insert(ready);
                }
                Frame::Ack(id) => {
                    update_delivery(&mut state.deliveries, id, DeliveryStatus::Acknowledged)
                }
                Frame::GracefulReceipt => streams.graceful_receipt = worker.graceful_requested,
                Frame::Tail => streams.tail_received = true,
                Frame::Other => {}
            }
        }
        StreamEvent::Malformed => streams.malformed_frames += 1,
        StreamEvent::Oversized => streams.oversized_frames += 1,
        StreamEvent::Truncated => streams.truncated_frames += 1,
        StreamEvent::StderrBytes(bytes) => streams.stderr_bytes += bytes,
        StreamEvent::StdoutClosed => streams.stdout_closed = true,
        StreamEvent::StderrClosed => streams.stderr_closed = true,
        StreamEvent::StdinClosed => {
            worker.writer.take();
        }
        StreamEvent::WriteStarted(id) => {
            update_delivery(&mut state.deliveries, id, DeliveryStatus::Writing)
        }
        StreamEvent::Written(id) => {
            update_delivery(&mut state.deliveries, id, DeliveryStatus::Written)
        }
        StreamEvent::StdinFailed => {
            worker.writer.take();
            worker.failure.get_or_insert(Failure::Stdin);
        }
        StreamEvent::StdoutFailed => {
            worker.failure.get_or_insert(Failure::Stdout);
        }
        StreamEvent::StderrFailed => {
            worker.failure.get_or_insert(Failure::Stderr);
        }
    }
}

fn update_delivery(deliveries: &mut [Delivery], id: u64, status: DeliveryStatus) {
    if let Some(delivery) = deliveries.iter_mut().find(|delivery| delivery.id == id) {
        delivery.status = match (delivery.status, status) {
            (DeliveryStatus::Queued, DeliveryStatus::Writing)
            | (DeliveryStatus::Writing, DeliveryStatus::Written | DeliveryStatus::Acknowledged)
            | (DeliveryStatus::Written, DeliveryStatus::Acknowledged) => status,
            (previous, _) => previous,
        };
    }
}

pub(crate) fn launch_failed(state: &mut Projection, failure: Failure) {
    state.stage = Stage::Failed;
    state.terminal = Some(Terminal {
        exit_code: None,
        graceful_requested: false,
        escalated: false,
        job_empty: false,
        drain_complete: false,
        failure: Some(failure),
    });
}

fn settle(state: &mut Projection, worker: &Worker, drained: bool, readers_closed: bool) {
    for delivery in &mut state.deliveries {
        delivery.status = match delivery.status {
            DeliveryStatus::Queued if drained => DeliveryStatus::NotSent,
            DeliveryStatus::Queued | DeliveryStatus::Writing | DeliveryStatus::Written => {
                DeliveryStatus::Uncertain
            }
            status => status,
        };
    }
    let drain_complete = drained && readers_closed;
    let escalated = worker.escalated && worker.exit_code == Some(OWNED_TERMINATION_CODE);
    let failure = worker.failure.or_else(|| {
        if !worker.job_empty || !drained || worker.exit_code.is_none() {
            Some(Failure::DrainTimeout)
        } else {
            worker
                .exit_code
                .filter(|code| *code != 0 && !escalated)
                .map(Failure::ExitCode)
        }
    });
    state.stage = if failure.is_none() {
        Stage::Exited
    } else {
        Stage::Failed
    };
    state.terminal = Some(Terminal {
        exit_code: worker.exit_code,
        graceful_requested: worker.graceful_requested,
        escalated,
        job_empty: worker.job_empty,
        drain_complete,
        failure,
    });
}
