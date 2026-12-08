//! Bounded pipe capture for the read-only history worker, not a hard OS I/O timeout.
//!
//! No blocking reader thread or `Child::wait` on the caller. Spawn, local
//! filesystem operations and OS process termination are still best effort.

use std::process::{Command, Output};
use std::time::Instant;

use super::git::GitError;

#[cfg(any(unix, windows))]
use std::{
    io::{self, Read},
    process::{Child, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

#[cfg(any(unix, windows))]
static REAPING: AtomicUsize = AtomicUsize::new(0);

#[cfg(any(unix, windows))]
pub(super) fn capture_history_output(command: &mut Command, cap: usize, until: Instant) -> Result<Output, GitError> {
    let io_error = |error| GitError::Repository(format!("could not read local Git history: {error}"));
    if Instant::now() >= until || REAPING.load(Ordering::Acquire) != 0 {
        return Err(GitError::ReadLimited);
    }
    let containment = platform::Containment::prepare(command).map_err(io_error)?;
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = containment.spawn(command).map_err(io_error)?;
    let result = (|| {
        let mut out_pipe = platform::prepare_pipe(child.stdout.take().expect("history stdout was piped")).map_err(io_error)?;
        let mut err_pipe = platform::prepare_pipe(child.stderr.take().expect("history stderr was piped")).map_err(io_error)?;
        containment.start(&child, until).map_err(|error| match error.kind() {
            io::ErrorKind::TimedOut => GitError::ReadLimited,
            _ => io_error(error),
        })?;
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let (mut out_eof, mut err_eof) = (false, false);
        loop {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(GitError::ReadLimited);
            }
            // Alternate reads so neither pipe can starve the other. They
            // share one capture cap, including successful Git diagnostics.
            let out = drain(&mut out_pipe, &mut stdout, &mut out_eof, cap - stderr.len())?;
            let err = drain(&mut err_pipe, &mut stderr, &mut err_eof, cap - stdout.len())?;
            // Keep the Unix leader's process-group ID reserved while a
            // descendant can still hold either pipe.
            if out_eof && err_eof {
                if let Some(status) = child.try_wait().map_err(io_error)? {
                    return Ok(Output { status, stdout, stderr });
                }
            }
            if !out && !err {
                std::thread::sleep(remaining.min(Duration::from_millis(2)));
            }
        }
    })();
    if result.is_err() {
        containment.terminate(&mut child);
        reap(child);
    }
    result
}

#[cfg(any(unix, windows))]
fn drain(pipe: &mut impl Read, bytes: &mut Vec<u8>, eof: &mut bool, cap: usize) -> Result<bool, GitError> {
    if *eof {
        return Ok(false);
    }
    let mut buffer = [0; 8192];
    let size = buffer.len().min(cap - bytes.len() + 1);
    match pipe.read(&mut buffer[..size]) {
        Ok(0) => {
            *eof = true;
            Ok(false)
        }
        Ok(read) if read > cap - bytes.len() => Err(GitError::ReadLimited),
        Ok(read) => {
            bytes.extend_from_slice(&buffer[..read]);
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(true),
        Err(error) => Err(GitError::Repository(format!("could not read local Git history: {error}"))),
    }
}

#[cfg(any(unix, windows))]
fn reap(mut child: Child) {
    let cleanup = Instant::now() + Duration::from_millis(20);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < cleanup => std::thread::sleep(Duration::from_millis(1)),
            _ => break,
        }
    }
    // A child stuck in kernel I/O may not heed termination immediately. Reap
    // it outside the worker with no open read pipe. Refuse further bounded Git
    // launches while such cleanup is outstanding rather than piling up children.
    REAPING.fetch_add(1, Ordering::AcqRel);
    if std::thread::Builder::new().name("work-item-git-reap".into()).spawn(move || {
        let _ = child.wait();
        REAPING.fetch_sub(1, Ordering::AcqRel);
    }).is_err() {
        REAPING.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::{fd::AsFd, unix::process::CommandExt};
    use rustix::{fs::{fcntl_getfl, fcntl_setfl, OFlags}, process::{kill_process_group, Pid, Signal}};

    pub(super) struct Containment;

    impl Containment {
        pub(super) fn prepare(command: &mut Command) -> io::Result<Self> {
            command.process_group(0);
            Ok(Self)
        }

        pub(super) fn spawn(&self, command: &mut Command) -> io::Result<Child> {
            command.spawn()
        }

        pub(super) fn start(&self, _: &Child, _: Instant) -> io::Result<()> {
            Ok(())
        }

        pub(super) fn terminate(&self, child: &mut Child) {
            if let Some(group) = Pid::from_raw(child.id() as i32) {
                let _ = kill_process_group(group, Signal::KILL);
            }
        }
    }

    pub(super) fn prepare_pipe<P: AsFd + Read>(pipe: P) -> io::Result<P> {
        fcntl_setfl(&pipe, fcntl_getfl(&pipe)? | OFlags::NONBLOCK)?;
        Ok(pipe)
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use intcad_windows_history_process::{Job, ReadyPipe};

    pub(super) struct Containment(Job);

    impl Containment {
        pub(super) fn prepare(_: &mut Command) -> io::Result<Self> {
            Job::new().map(Self)
        }

        pub(super) fn spawn(&self, command: &mut Command) -> io::Result<Child> {
            self.0.spawn_suspended(command)
        }

        pub(super) fn start(&self, child: &Child, until: Instant) -> io::Result<()> {
            self.0.start(child, until)
        }

        pub(super) fn terminate(&self, child: &mut Child) {
            self.0.terminate();
            let _ = child.kill(); // also covers a failed job assignment
        }
    }

    pub(super) fn prepare_pipe<P: Into<ReadyPipe>>(pipe: P) -> io::Result<ReadyPipe> {
        Ok(pipe.into())
    }
}

#[cfg(not(any(unix, windows)))]
pub(super) fn capture_history_output(_: &mut Command, _: usize, _: Instant) -> Result<Output, GitError> {
    Err(GitError::Repository("bounded Git history is not available on this platform".into()))
}
