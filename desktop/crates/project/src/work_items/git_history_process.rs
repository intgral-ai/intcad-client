//! Bounded Git subprocess I/O, not a hard OS I/O timeout.
//!
//! No blocking reader thread or `Child::wait` on the caller. Spawn, local
//! filesystem operations and OS process termination are still best effort.

use std::process::{Command, Output};
use std::time::Instant;

use super::git::{DefinitionRefError, GitError};

#[cfg(any(unix, windows))]
use std::{
    io::{self, Read, Write},
    process::{Child, ChildStdin, ExitStatus, Stdio},
    sync::{atomic::{AtomicUsize, Ordering}, mpsc},
    time::Duration,
};

#[cfg(any(unix, windows))]
static REAPING: AtomicUsize = AtomicUsize::new(0);

/// Run the prepared transaction without moving its authorization callback
/// off the native owner. Neither pipe I/O nor child exit can wait indefinitely.
#[cfg(any(unix, windows))]
pub(super) fn bounded_ref_transaction(
    command: &mut Command, script: &[u8], until: Instant, authorize: impl FnOnce() -> Result<(), GitError>,
) -> Result<(), DefinitionRefError> {
    use DefinitionRefError::{BeforeCommit, PossiblyCommitted};
    if script.len() > 16 * 1024 || REAPING.load(Ordering::Acquire) != 0 {
        return Err(BeforeCommit(GitError::Repository("Git ref transaction is not available within its I/O budget".into())));
    }
    time_left(until).map_err(BeforeCommit)?;
    let containment = platform::Containment::prepare(command).map_err(|error| BeforeCommit(ref_io(error)))?;
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = containment.spawn(command).map_err(|error| BeforeCommit(ref_io(error)))?;
    let mut sending_commit = false;
    let mut exited = false;
    let mut stderr = Vec::new();
    let result = (|| {
        let stdin = child.stdin.take().expect("ref transaction stdin was piped");
        let mut output = RefOutput {
            out: platform::prepare_pipe(child.stdout.take().expect("ref transaction stdout was piped")).map_err(ref_io)?,
            err: platform::prepare_pipe(child.stderr.take().expect("ref transaction stderr was piped")).map_err(ref_io)?,
            stdout: Vec::new(), stderr: &mut stderr,
            out_eof: false, err_eof: false, offset: 0,
        };
        containment.start(&child, until).map_err(ref_io)?;
        let stdin = write_request(stdin, script, until)?;
        output.expect(b"start: ok", until)?;
        output.expect(b"prepare: ok", until)?;
        time_left(until)?;
        if let Err(error) = authorize() {
            // EOF lets Git abort and remove its locks normally on a refusal.
            drop(stdin);
            // Do not trust a stuck child to finish cleanup.
            let _ = output.finish(&mut child, &mut exited, until.min(Instant::now() + Duration::from_millis(50)));
            return Err(error);
        }
        // The same deadline covers validation of the live workspace. If
        // authorization used up the budget, nothing sends the commit.
        time_left(until)?;
        sending_commit = true;
        drop(write_request(stdin, b"commit\n", until)?);
        output.expect(b"commit: ok", until)?;
        let status = output.finish(&mut child, &mut exited, until)?;
        if !status.success() {
            return Err(GitError::Repository(format!("Git ref transaction exited with {status}")));
        }
        Ok(())
    })();
    if !exited {
        containment.terminate(&mut child);
        reap(child);
    }
    result.map_err(|error| {
        let error = if stderr.is_empty() { error } else {
            GitError::Repository(format!("{error}; Git stderr: {}", String::from_utf8_lossy(&stderr).trim_end()))
        };
        if sending_commit { PossiblyCommitted(error) } else { BeforeCommit(error) }
    })
}

#[cfg(not(any(unix, windows)))]
pub(super) fn bounded_ref_transaction(
    _: &mut Command, _: &[u8], _: Instant, _: impl FnOnce() -> Result<(), GitError>,
) -> Result<(), DefinitionRefError> {
    Err(DefinitionRefError::BeforeCommit(GitError::Repository("bounded Git publication is not available on this platform".into())))
}

#[cfg(any(unix, windows))]
fn ref_io(error: io::Error) -> GitError {
    GitError::Repository(format!("Git ref transaction I/O failed: {error}"))
}

#[cfg(any(unix, windows))]
fn time_left(until: Instant) -> Result<Duration, GitError> {
    let remaining = until.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(GitError::Repository("Git ref transaction timed out".into()));
    }
    Ok(remaining)
}

/// Windows' anonymous write pipes need not be nonblocking. Move only the
/// finite write to a helper, never the live authorization or any retry. Cap
/// helpers even if a process stuck in kernel I/O delays pipe teardown.
#[cfg(any(unix, windows))]
fn start_write_request<T: Send + 'static>(
    mut stdin: ChildStdin, bytes: &[u8], until: Instant,
    finish: impl FnOnce(ChildStdin) -> T + Send + 'static,
) -> Result<mpsc::Receiver<io::Result<T>>, GitError> {
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) { ACTIVE.fetch_sub(1, Ordering::AcqRel); }
    }
    time_left(until)?;
    let mut active = ACTIVE.load(Ordering::Acquire);
    loop {
        time_left(until)?;
        if active >= 16 {
            return Err(GitError::Repository("too many outstanding Git ref transaction writes".into()));
        }
        match ACTIVE.compare_exchange_weak(active, active + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(observed) => active = observed,
        }
    }
    let slot = Slot;
    let bytes = bytes.to_vec();
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new().name("work-item-git-write".into()).spawn(move || {
        let _slot = slot;
        let result = if Instant::now() >= until {
            Err(io::ErrorKind::TimedOut.into())
        } else {
            stdin.write_all(&bytes).map(|()| finish(stdin))
        };
        let _ = sender.send(result);
    }).map_err(ref_io)?;
    Ok(receiver)
}

#[cfg(any(unix, windows))]
fn write_request(stdin: ChildStdin, bytes: &[u8], until: Instant) -> Result<ChildStdin, GitError> {
    let receiver = start_write_request(stdin, bytes, until, |stdin| stdin)?;
    match receiver.recv_timeout(time_left(until)?) {
        Ok(result) => result.map_err(|error| match error.kind() {
            io::ErrorKind::TimedOut => GitError::Repository("Git ref transaction timed out".into()),
            _ => ref_io(error),
        }),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(GitError::Repository("Git ref transaction timed out sending a command".into())),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(GitError::Repository("Git ref transaction writer stopped".into())),
    }
}

#[cfg(any(unix, windows))]
struct RefOutput<'a, Out, Err> {
    out: Out,
    err: Err,
    stdout: Vec<u8>,
    stderr: &'a mut Vec<u8>,
    out_eof: bool,
    err_eof: bool,
    offset: usize,
}

#[cfg(any(unix, windows))]
impl<Out: Read, Err: Read> RefOutput<'_, Out, Err> {
    fn pump(&mut self) -> Result<bool, GitError> {
        const CAP: usize = 8 * 1024;
        let limited = |error| match error {
            GitError::ReadLimited => GitError::Repository("Git ref transaction exceeded its output limit".into()),
            other => other,
        };
        // Drain both pipes while looking for acknowledgements. A child must
        // not be able to deadlock the protocol by filling stderr.
        let err = drain(&mut self.err, self.stderr, &mut self.err_eof, CAP).map_err(limited)?;
        let out = drain(&mut self.out, &mut self.stdout, &mut self.out_eof, CAP).map_err(limited)?;
        Ok(out || err)
    }

    fn expect(&mut self, expected: &[u8], until: Instant) -> Result<(), GitError> {
        loop {
            let remaining = time_left(until)?;
            let progress = self.pump()?;
            let pending = &self.stdout[self.offset..];
            if let Some(end) = pending.iter().position(|&byte| byte == b'\n') {
                let line = &pending[..end];
                if line.strip_suffix(b"\r").unwrap_or(line) == expected {
                    self.offset += end + 1;
                    return Ok(());
                }
                break;
            }
            if self.out_eof { break }
            if !progress { std::thread::sleep(remaining.min(Duration::from_millis(2))) }
        }
        Err(GitError::Repository(format!("Git did not acknowledge `{}` in the ref transaction", String::from_utf8_lossy(expected))))
    }

    fn finish(&mut self, child: &mut Child, exited: &mut bool, until: Instant) -> Result<ExitStatus, GitError> {
        loop {
            let remaining = time_left(until)?;
            let progress = self.pump()?;
            // Like bounded history, do not reap a group leader while another
            // member could still hold a pipe and keep us waiting.
            if self.err_eof && self.out_eof && let Some(status) = child.try_wait().map_err(ref_io)? {
                *exited = true;
                return Ok(status);
            }
            if !progress { std::thread::sleep(remaining.min(Duration::from_millis(2))) }
        }
    }
}

#[cfg(any(unix, windows))]
pub(super) fn capture_history_output(command: &mut Command, cap: usize, until: Instant) -> Result<Output, GitError> {
    capture_history_io(command, None, cap, until)
}

#[cfg(any(unix, windows))]
pub(super) fn capture_history_output_stdin(
    command: &mut Command, input: &[u8], cap: usize, until: Instant,
) -> Result<Output, GitError> {
    capture_history_io(command, Some(input), cap, until)
}

#[cfg(any(unix, windows))]
fn capture_history_io(
    command: &mut Command, input: Option<&[u8]>, cap: usize, until: Instant,
) -> Result<Output, GitError> {
    let io_error = |error| GitError::Repository(format!("could not read local Git history: {error}"));
    if Instant::now() >= until || REAPING.load(Ordering::Acquire) != 0 {
        return Err(GitError::ReadLimited);
    }
    let containment = platform::Containment::prepare(command).map_err(io_error)?;
    command
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = containment.spawn(command).map_err(io_error)?;
    let mut exited = false;
    let result = (|| {
        let mut out_pipe = platform::prepare_pipe(child.stdout.take().expect("history stdout was piped")).map_err(io_error)?;
        let mut err_pipe = platform::prepare_pipe(child.stderr.take().expect("history stderr was piped")).map_err(io_error)?;
        containment.start(&child, until).map_err(|error| match error.kind() {
            io::ErrorKind::TimedOut => GitError::ReadLimited,
            _ => io_error(error),
        })?;
        // Batch commands can emit a response before reading the rest of the
        // request. Drain both output pipes while the shared writer sends input.
        let mut writer = if let Some(input) = input {
            let stdin = child.stdin.take().expect("history stdin was piped");
            Some(start_write_request(stdin, input, until, drop)?)
        } else {
            None
        };
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut write_result = Ok(());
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
            // descendant can still hold a pipe and block this capture.
            if out_eof && err_eof {
                if let Some(writer) = writer.take() {
                    let remaining = until.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        return Err(GitError::ReadLimited);
                    }
                    write_result = match writer.recv_timeout(remaining) {
                        Ok(result) => result,
                        Err(mpsc::RecvTimeoutError::Timeout) => return Err(GitError::ReadLimited),
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            return Err(GitError::Repository("Git history stdin writer stopped".into()));
                        }
                    };
                    if Instant::now() >= until {
                        return Err(GitError::ReadLimited);
                    }
                }
                if let Some(status) = child.try_wait().map_err(io_error)? {
                    exited = true;
                    match write_result {
                        Ok(()) => {}
                        // Git can exit on invalid input before reading the
                        // whole request. Its status and stderr explain why.
                        Err(error) if error.kind() == io::ErrorKind::BrokenPipe && !status.success() => {}
                        Err(error) if error.kind() == io::ErrorKind::TimedOut => return Err(GitError::ReadLimited),
                        Err(error) => return Err(io_error(error)),
                    }
                    return Ok(Output { status, stdout, stderr });
                }
            }
            if !out && !err {
                std::thread::sleep(remaining.min(Duration::from_millis(2)));
            }
        }
    })();
    if !exited {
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

#[cfg(not(any(unix, windows)))]
pub(super) fn capture_history_output_stdin(
    _: &mut Command, _: &[u8], _: usize, _: Instant,
) -> Result<Output, GitError> {
    Err(GitError::Repository("bounded Git history is not available on this platform".into()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use super::super::git::DefinitionRefError;
    use std::cell::Cell;

    #[test]
    fn bounded_history_drains_output_while_writing_stdin() {
        // Like a Git batch command, emit a response before reading the next
        // record. Both the response and the remaining request exceed 64 KiB.
        const WIDE: usize = 128 * 1024;
        let mut input = b"first record\n".to_vec();
        input.extend(std::iter::repeat_n(b'x', WIDE));
        let mut command = Command::new("sh");
        command.args(["-c", "IFS= read -r _ && head -c 131072 /dev/zero && exec cat"]);
        let output = capture_history_output_stdin(
            &mut command, &input, 512 * 1024, Instant::now() + Duration::from_secs(2),
        ).unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.len(), WIDE * 2);
        assert!(output.stdout[..WIDE].iter().all(|&byte| byte == 0));
        assert_eq!(&output.stdout[WIDE..], &input[b"first record\n".len()..]);
    }

    #[test]
    fn bounded_history_keeps_failed_status_when_git_closes_stdin_early() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf 'invalid Git input' >&2; exit 7"]);
        let output = capture_history_output_stdin(
            &mut command, &vec![b'x'; 128 * 1024], 1024, Instant::now() + Duration::from_secs(2),
        ).unwrap();
        assert_eq!(output.status.code(), Some(7));
        assert_eq!(output.stderr, b"invalid Git input");
    }

    #[test]
    fn bounded_git_publication_hangs_before_prepare_without_commit_authority() {
        let mut fixture = Command::new("sh");
        fixture.args(["-c", "IFS= read -r _; printf 'start: ok\\n'; printf 'waiting for prepare' >&2; exec sleep 60"]);
        let authorized = Cell::new(false);
        let start = Instant::now();
        let result = bounded_ref_transaction(&mut fixture, b"start\nprepare\n", start + Duration::from_millis(350), || {
            authorized.set(true);
            Ok(())
        });
        let Err(DefinitionRefError::BeforeCommit(error)) = result else { panic!("{result:?}") };
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(error.to_string().contains("waiting for prepare"), "{error}");
        assert!(!authorized.get());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn bounded_git_publication_hangs_after_commit_send_and_is_uncertain() {
        let mut fixture = Command::new("sh");
        fixture.args(["-c", "IFS= read -r _; IFS= read -r _; printf 'start: ok\\nprepare: ok\\n'; \
            IFS= read -r request && [ \"$request\" = commit ] || exit 41; \
            printf 'commit command received' >&2; exec sleep 60"]);
        let owner = std::thread::current().id();
        let authorized = Cell::new(false);
        let start = Instant::now();
        let result = bounded_ref_transaction(&mut fixture, b"start\nprepare\n", start + Duration::from_millis(350), || {
            assert_eq!(std::thread::current().id(), owner);
            authorized.set(true);
            Ok(())
        });
        let Err(DefinitionRefError::PossiblyCommitted(error)) = result else { panic!("{result:?}") };
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(error.to_string().contains("commit command received"), "{error}");
        assert!(authorized.get());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn bounded_git_publication_requires_exit_even_after_commit_ack() {
        let mut fixture = Command::new("sh");
        fixture.args(["-c", "IFS= read -r _; IFS= read -r _; printf 'start: ok\\nprepare: ok\\n'; \
            IFS= read -r request && [ \"$request\" = commit ] || exit 41; \
            printf 'commit: ok\\n'; printf 'acknowledged but still running' >&2; exec sleep 60"]);
        let start = Instant::now();
        let result = bounded_ref_transaction(&mut fixture, b"start\nprepare\n", start + Duration::from_millis(350), || Ok(()));
        let Err(DefinitionRefError::PossiblyCommitted(error)) = result else { panic!("{result:?}") };
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(error.to_string().contains("acknowledged but still running"), "{error}");
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn bounded_git_publication_caps_stderr_without_authorizing_commit() {
        let mut fixture = Command::new("sh");
        fixture.args(["-c", "IFS= read -r _; \
            i=0; while [ \"$i\" -lt 512 ]; do printf '%s' 01234567890123456789012345678901; i=$((i+1)); done >&2; \
            exec sleep 60"]);
        let result = bounded_ref_transaction(&mut fixture, b"start\nprepare\n", Instant::now() + Duration::from_secs(2), || {
            panic!("must not authorize a flooded transaction")
        });
        let Err(DefinitionRefError::BeforeCommit(error)) = result else { panic!("{result:?}") };
        let message = error.to_string();
        assert!(message.contains("output limit") && message.contains("Git stderr:"));
        assert!(message.len() < 9 * 1024);
    }
}
