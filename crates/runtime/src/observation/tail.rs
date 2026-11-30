use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Seek, SeekFrom};
use std::time::SystemTime;

use super::local::Identity;

pub(super) const CHUNK: usize = 64 * 1024;
pub(super) const MAX_RECORD: usize = 16 * 1024 * 1024;
const PAGE_BYTES: usize = 1024 * 1024;
const PAGE_LINES: usize = 128;
const OVERLAP: u64 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Stamp {
    pub identity: Identity,
    pub length: u64,
    pub modified: Option<SystemTime>,
}

impl Stamp {
    pub fn new(file: &File, identity: Identity) -> io::Result<Self> {
        let meta = file.metadata()?;
        Ok(Self {
            identity,
            length: meta.len(),
            modified: meta.modified().ok(),
        })
    }
}

#[derive(Default)]
pub(super) struct Overlap(Vec<(u64, usize, u64)>);

impl Overlap {
    pub fn record(&mut self, file: &mut File, length: u64) -> io::Result<()> {
        let positions = [
            0,
            length.saturating_sub(OVERLAP) / 2,
            length.saturating_sub(OVERLAP),
        ];
        let mut samples = Vec::new();
        for offset in positions {
            let count = (length - offset).min(OVERLAP) as usize;
            if count != 0 && samples.last().is_none_or(|(last, _, _)| *last != offset) {
                samples.push((offset, count, sample(file, offset, count)?));
            }
        }
        self.0 = samples;
        Ok(())
    }

    pub fn matches(&self, file: &mut File) -> io::Result<bool> {
        for (offset, count, expected) in &self.0 {
            if sample(file, *offset, *count)? != *expected {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

fn sample(file: &mut File, offset: u64, length: usize) -> io::Result<u64> {
    let mut hash = DefaultHasher::new();
    read_exact_at(file, offset, length)?.hash(&mut hash);
    Ok(hash.finish())
}

fn read_exact_at(file: &mut File, offset: u64, length: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; length];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn prefix(file: &mut File, limit: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    file.take(limit as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn recent_start(file: &mut File, length: u64, window: u64) -> io::Result<u64> {
    let start = length.saturating_sub(window);
    if start == 0 || read_exact_at(file, start - 1, 1)? == b"\n" {
        return Ok(start);
    }
    let prefix = read_exact_at(file, start, window.min(CHUNK as u64) as usize)?;
    Ok(prefix
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(length, |index| start + index as u64 + 1))
}

#[derive(Default)]
pub(super) struct Tail {
    committed: u64,
    physical: u64,
    pending: Vec<u8>,
    skipping: bool,
}

pub(super) enum Frame {
    Line(Vec<u8>),
    Oversized,
}

pub(super) struct Framed {
    pub start: u64,
    pub end: u64,
    pub frame: Frame,
}

impl Tail {
    pub fn from_offset(committed: u64) -> Self {
        Self {
            committed,
            physical: committed,
            ..Self::default()
        }
    }

    pub fn position(&self) -> u64 {
        self.committed
    }

    pub fn physical(&self) -> u64 {
        self.physical
    }

    pub fn read(&mut self, file: &mut File, length: u64, budget: usize) -> io::Result<Vec<Framed>> {
        if self.physical > length
            || (self.physical == self.committed
                && self.committed > 0
                && read_exact_at(file, self.committed - 1, 1)? != b"\n")
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let limit = self
            .physical
            .saturating_add(budget.min(PAGE_BYTES) as u64)
            .min(length);
        file.seek(SeekFrom::Start(self.physical))?;
        let mut bytes = vec![0; CHUNK];
        let mut lines = Vec::new();
        while self.physical < limit && lines.len() < PAGE_LINES {
            let count = (limit - self.physical).min(CHUNK as u64) as usize;
            let n = file.read(&mut bytes[..count])?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            for part in bytes[..n].split_inclusive(|byte| *byte == b'\n') {
                let terminated = part.last() == Some(&b'\n');
                let body = if terminated {
                    &part[..part.len() - 1]
                } else {
                    part
                };
                self.physical += part.len() as u64;
                if !self.skipping {
                    if self.pending.len() + body.len() > MAX_RECORD {
                        self.pending = Vec::new();
                        self.skipping = true;
                    } else {
                        self.pending.extend_from_slice(body);
                    }
                }
                if terminated {
                    let frame = if self.skipping {
                        Frame::Oversized
                    } else {
                        let mut line = std::mem::take(&mut self.pending);
                        if line.last() == Some(&b'\r') {
                            line.pop();
                        }
                        if self.committed == 0 && line.starts_with(b"\xef\xbb\xbf") {
                            line.drain(..3);
                        }
                        Frame::Line(line)
                    };
                    lines.push(Framed {
                        start: self.committed,
                        end: self.physical,
                        frame,
                    });
                    self.committed = self.physical;
                    self.skipping = false;
                    if lines.len() == PAGE_LINES {
                        break;
                    }
                }
            }
        }
        Ok(lines)
    }
}
