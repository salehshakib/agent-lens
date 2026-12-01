//! Native launch policy and process ownership primitives.

#![deny(unsafe_code)]

use std::ffi::OsString;
#[cfg(not(windows))]
use std::io;
#[cfg(not(windows))]
use std::path::Path;
use std::path::PathBuf;
use std::pin::Pin;

use tokio::io::{AsyncRead, AsyncWrite};

/// Exact local paths approved by the caller, with a complete child environment.
pub struct LaunchSpec {
    pub executable: PathBuf,
    pub cwd: PathBuf,
    pub args: Vec<OsString>,
    pub environment: Vec<(OsString, OsString)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub creation_time: u64,
}

pub struct ProcessIo {
    pub stdin: Pin<Box<dyn AsyncWrite + Send>>,
    pub stdout: Pin<Box<dyn AsyncRead + Send>>,
    pub stderr: Pin<Box<dyn AsyncRead + Send>>,
}

/// Exit code supplied to the operating system when the owned job is escalated.
pub const OWNED_TERMINATION_CODE: u32 = 0xE000_0001;

#[cfg(windows)]
#[allow(unsafe_code)]
mod launch;
#[cfg(windows)]
#[allow(unsafe_code)]
mod windows;

#[cfg(windows)]
pub use launch::canonical_local_directory;
#[cfg(windows)]
pub use windows::{OwnedProcess, open_scoped_terminal, spawn, validate_launch};

#[cfg(not(windows))]
pub fn canonical_local_directory(path: &Path) -> io::Result<PathBuf> {
    std::fs::canonicalize(path)
}

#[cfg(not(windows))]
pub fn validate_launch(_: &LaunchSpec) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "owned worker launch is unverified on this platform",
    ))
}

#[cfg(not(windows))]
pub fn open_scoped_terminal(_: &LaunchSpec) -> io::Result<ProcessIdentity> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "scoped terminal launch is unverified on this platform",
    ))
}

#[cfg(not(windows))]
pub fn spawn(_: &LaunchSpec) -> io::Result<(OwnedProcess, ProcessIo)> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "owned worker launch is unverified on this platform",
    ))
}

#[cfg(not(windows))]
pub enum OwnedProcess {}

#[cfg(not(windows))]
impl OwnedProcess {
    pub fn identity(&self) -> ProcessIdentity {
        match *self {}
    }

    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        match *self {}
    }

    pub fn active_processes(&self) -> io::Result<u32> {
        match *self {}
    }

    pub fn terminate(&self) -> io::Result<()> {
        match *self {}
    }
}
