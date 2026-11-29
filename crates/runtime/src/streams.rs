use std::io::{self, Write};

use serde_json::{Map, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};

use crate::WorkerReady;

/// Maximum JSON bytes in a frame, excluding its line ending.
pub(crate) const MAX_FRAME_BYTES: usize = 64 * 1024;
const READ_BYTES: usize = 8 * 1024;

pub(crate) struct WriteRequest {
    pub id: u64,
    pub bytes: Vec<u8>,
}

pub(crate) enum StreamEvent {
    Frame(Frame),
    Malformed,
    Oversized,
    Truncated,
    StderrBytes(u64),
    StdoutClosed,
    StderrClosed,
    StdinClosed,
    WriteStarted(u64),
    Written(u64),
    StdinFailed,
    StdoutFailed,
    StderrFailed,
}

pub(crate) enum Frame {
    Ready(WorkerReady),
    Ack(u64),
    GracefulReceipt,
    Tail,
    Other,
}

pub(crate) async fn read_stdout<R: AsyncRead + Unpin>(
    mut pipe: R,
    events: mpsc::Sender<StreamEvent>,
) {
    let mut buffer = [0; READ_BYTES];
    let mut pending = Vec::new();
    let mut discarding = false;
    loop {
        let count = match pipe.read(&mut buffer).await {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                drop(pipe);
                let _ = events.send(StreamEvent::StdoutFailed).await;
                return;
            }
        };

        for piece in buffer[..count].split_inclusive(|byte| *byte == b'\n') {
            let line_end = piece.strip_suffix(b"\n");
            if discarding {
                discarding = line_end.is_none();
                continue;
            }

            let bytes = line_end.unwrap_or(piece);
            let trailing_cr = bytes.last().or_else(|| pending.last()) == Some(&b'\r');
            let event = if pending.len() + bytes.len() > MAX_FRAME_BYTES + usize::from(trailing_cr)
            {
                pending.clear();
                discarding = line_end.is_none();
                StreamEvent::Oversized
            } else {
                pending.extend_from_slice(bytes);
                if line_end.is_none() {
                    continue;
                }
                let record = pending.strip_suffix(b"\r").unwrap_or(&pending);
                let event = decode(record).map_or(StreamEvent::Malformed, StreamEvent::Frame);
                pending.clear();
                event
            };
            if events.send(event).await.is_err() {
                return;
            }
        }
    }

    drop(pipe);
    if !pending.is_empty() && events.send(StreamEvent::Truncated).await.is_err() {
        return;
    }
    let _ = events.send(StreamEvent::StdoutClosed).await;
}

fn decode(record: &[u8]) -> Option<Frame> {
    let record = std::str::from_utf8(record).ok()?;
    let record: Value = serde_json::from_str(record).ok()?;
    Some(match record.get("kind").and_then(Value::as_str) {
        Some("ready") => Frame::Ready(WorkerReady {
            argv_ok: record.get("argv_ok")?.as_bool()?,
            cwd_ok: record.get("cwd_ok")?.as_bool()?,
            env_ok: record.get("env_ok")?.as_bool()?,
            child_pid: u32::try_from(record.get("child_pid")?.as_u64()?).ok()?,
        }),
        Some("ack") => Frame::Ack(record.get("id")?.as_u64()?),
        Some("stopping") => Frame::GracefulReceipt,
        Some("tail") => Frame::Tail,
        _ => Frame::Other,
    })
}

pub(crate) async fn read_stderr<R: AsyncRead + Unpin>(
    mut pipe: R,
    events: mpsc::Sender<StreamEvent>,
) {
    let mut buffer = [0; READ_BYTES];
    loop {
        let event = match pipe.read(&mut buffer).await {
            Ok(0) => break,
            Ok(count) => StreamEvent::StderrBytes(count as u64),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                drop(pipe);
                let _ = events.send(StreamEvent::StderrFailed).await;
                return;
            }
        };
        if events.send(event).await.is_err() {
            return;
        }
    }
    drop(pipe);
    let _ = events.send(StreamEvent::StderrClosed).await;
}

pub(crate) async fn write_stdin<W: AsyncWrite + Unpin>(
    mut pipe: W,
    mut requests: mpsc::Receiver<WriteRequest>,
    mut shutdown: oneshot::Receiver<Vec<u8>>,
    events: mpsc::Sender<StreamEvent>,
) {
    let result = loop {
        let request = tokio::select! {
            biased;
            request = &mut shutdown => {
                break match request {
                    Ok(bytes) => write_frame(&mut pipe, &bytes).await,
                    Err(_) => Ok(()),
                };
            }
            Some(request) = requests.recv() => request,
        };
        if events
            .send(StreamEvent::WriteStarted(request.id))
            .await
            .is_err()
        {
            return;
        }
        if let Err(error) = write_frame(&mut pipe, &request.bytes).await {
            break Err(error);
        }
        if events.send(StreamEvent::Written(request.id)).await.is_err() {
            return;
        }
    };
    let event = if result.is_ok() && pipe.shutdown().await.is_ok() {
        StreamEvent::StdinClosed
    } else {
        StreamEvent::StdinFailed
    };
    drop(pipe);
    let _ = events.send(event).await;
}

async fn write_frame(pipe: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> io::Result<()> {
    pipe.write_all(bytes).await?;
    pipe.flush().await
}

pub(crate) fn encode(kind: &str, id: Option<u64>, payload: Option<Value>) -> Option<Vec<u8>> {
    let mut record = Map::new();
    record.insert("kind".into(), kind.into());
    if let Some(id) = id {
        record.insert("id".into(), id.into());
    }
    if let Some(payload) = payload {
        record.insert("payload".into(), payload);
    }

    let mut output = FrameBytes(Vec::new());
    serde_json::to_writer(&mut output, &record).ok()?;
    output.0.push(b'\n');
    Some(output.0)
}

struct FrameBytes(Vec<u8>);

impl Write for FrameBytes {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_FRAME_BYTES - self.0.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
