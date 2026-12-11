//! Windows process containment and bounded, single-reader pipe capture for Git history.
#![cfg(windows)]
#![deny(unsafe_code)]

use std::{
    fs::File,
    io::{self, Read},
    mem::{offset_of, size_of},
    os::windows::{io::{AsRawHandle, FromRawHandle, OwnedHandle}, process::CommandExt},
    process::{Child, ChildStderr, ChildStdout, Command},
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_NO_MORE_FILES, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next},
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JobObjectExtendedLimitInformation,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            SetInformationJobObject, TerminateJobObject,
        },
        Pipes::PeekNamedPipe,
        Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED, GetProcessIdOfThread, OpenThread, ResumeThread, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME},
    },
};

pub struct Job(OwnedHandle);

impl Job {
    #[allow(unsafe_code)]
    pub fn new() -> io::Result<Self> {
        // SAFETY: null attributes and name create a private, non-inheritable job.
        let job = unsafe { CreateJobObjectW(null(), null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the newly created handle belongs exclusively to us.
        let job = unsafe { OwnedHandle::from_raw_handle(job) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the private job and correctly sized limit structure are live.
        if unsafe {
            SetInformationJobObject(job.as_raw_handle(), JobObjectExtendedLimitInformation,
                (&raw const limits).cast(), size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32)
        } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(job))
    }

    /// The caller retains the process handle even when subsequent setup fails,
    /// so it can terminate and reap the still-suspended child.
    /// `creation_flags` replaces earlier flags, so this sets `CREATE_NO_WINDOW` again: Git's
    /// `cmd\git.exe` launcher must get a hidden console, or it can be killed with
    /// `0xC000013A` while its own console closes after the real Git has exited (#99).
    pub fn spawn_suspended(&self, command: &mut Command) -> io::Result<Child> {
        command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn()
    }

    pub fn start(&self, child: &Child, until: Instant) -> io::Result<()> {
        self.start_with(child, until, || Ok(()))
    }

    #[allow(unsafe_code)]
    fn start_with(&self, child: &Child, until: Instant, before_resume: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        if Instant::now() >= until {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // SAFETY: live process and job handles are borrowed for the call.
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if !self.contains(child)? {
            return Err(io::Error::other("Git was not assigned to its Windows Job"));
        }
        let primary = primary_thread(child.id(), until)?;
        before_resume()?;
        if Instant::now() >= until {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // SAFETY: the owned handle identifies the sole thread of the process
        // we created suspended. It has the required suspend/resume rights.
        match unsafe { ResumeThread(primary.as_raw_handle()) } {
            1 => Ok(()),
            u32::MAX => Err(io::Error::last_os_error()),
            _ => Err(io::Error::other("unexpected Windows Git primary-thread suspend count")),
        }
    }

    #[allow(unsafe_code)]
    fn contains(&self, child: &Child) -> io::Result<bool> {
        let mut member = 0;
        // SAFETY: both handles and the membership output are valid.
        if unsafe { IsProcessInJob(child.as_raw_handle(), self.0.as_raw_handle(), &mut member) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(member != 0)
    }

    #[allow(unsafe_code)]
    pub fn terminate(&self) {
        // SAFETY: the owned job handle is valid for the call.
        let _ = unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
    }
}

/// The initial thread of a CREATE_SUSPENDED process is its only thread.
/// Select by owner PID, reject ambiguity, and confirm the opened thread's
/// owner again. Don't open or resume arbitrary threads from the snapshot.
#[allow(unsafe_code)]
fn primary_thread(pid: u32, until: Instant) -> io::Result<OwnedHandle> {
    // SAFETY: TH32CS_SNAPTHREAD with zero PID requests a system thread snapshot.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the new snapshot handle is owned by us.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let full_size = size_of::<THREADENTRY32>() as u32;
    let needed = (offset_of!(THREADENTRY32, th32OwnerProcessID) + size_of::<u32>()) as u32;
    let mut entry = THREADENTRY32 { dwSize: full_size, ..Default::default() };
    let mut id = None;
    // SAFETY: the initialized entry is correctly sized and writable.
    let mut found = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
    loop {
        if Instant::now() >= until {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if found == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_NO_MORE_FILES as i32) {
                return Err(error);
            }
            break;
        }
        if entry.dwSize < needed {
            return Err(io::Error::other("incomplete Windows thread snapshot"));
        }
        if entry.th32OwnerProcessID == pid && id.replace(entry.th32ThreadID).is_some() {
            return Err(io::Error::other("suspended Git has more than one thread"));
        }
        entry.dwSize = full_size;
        // SAFETY: the live snapshot and writable entry remain valid.
        found = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
    }
    let id = id.ok_or_else(|| io::Error::other("cannot locate the suspended Git primary thread"))?;
    // SAFETY: the located thread is opened with only query/resume rights.
    let thread = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION | THREAD_SUSPEND_RESUME, 0, id) };
    if thread.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the new thread handle is owned by us.
    let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
    // SAFETY: the thread handle is live and has query rights.
    if unsafe { GetProcessIdOfThread(thread.as_raw_handle()) } != pid {
        return Err(io::Error::other("Windows Git primary-thread owner changed"));
    }
    Ok(thread)
}

/// Takes ownership so the returned reader is the sole consumer of this pipe.
pub struct ReadyPipe(File);

impl From<ChildStdout> for ReadyPipe {
    fn from(pipe: ChildStdout) -> Self {
        Self(File::from(OwnedHandle::from(pipe)))
    }
}

impl From<ChildStderr> for ReadyPipe {
    fn from(pipe: ChildStderr) -> Self {
        Self(File::from(OwnedHandle::from(pipe)))
    }
}

impl Read for ReadyPipe {
    #[allow(unsafe_code)]
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut available = 0;
        // SAFETY: we own the pipe, the counter is valid, and no buffer is requested.
        if unsafe { PeekNamedPipe(self.0.as_raw_handle(), null_mut(), 0, null_mut(), &mut available, null_mut()) } == 0 {
            let error = io::Error::last_os_error();
            return match error.raw_os_error().map(|code| code as u32) {
                Some(ERROR_BROKEN_PIPE | ERROR_NO_DATA) => Ok(0),
                _ => Err(error),
            };
        }
        if available == 0 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        // No competing reader; read at most the number of bytes already available.
        let size = buffer.len().min(available as usize);
        self.0.read(&mut buffer[..size])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{process::Command, time::{Duration, Instant}};

    #[test]
    #[ignore = "spawned suspended by the Job ordering regression"]
    fn wrote_after_resume() {
        let marker = std::env::var_os("INTCAD_TEST_JOB_MARKER").unwrap();
        std::fs::write(marker, b"ran").unwrap();
    }

    #[test]
    fn windows_history_assigns_the_job_before_the_primary_thread_runs() {
        let marker = std::env::temp_dir().join(format!("intcad-job-order-{}", std::process::id()));
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "tests::wrote_after_resume", "--ignored"])
            .env("INTCAD_TEST_JOB_MARKER", &marker);
        let until = Instant::now() + Duration::from_secs(5);
        let job = Job::new().unwrap();
        let mut child = job.spawn_suspended(&mut command).unwrap();
        job.start_with(&child, until, || {
            assert!(job.contains(&child)?);
            assert!(!marker.exists(), "child code ran before containment");
            Ok(())
        }).unwrap();
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(Instant::now() < until, "primary thread was not resumed");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(std::fs::read(&marker).unwrap(), b"ran");
        std::fs::remove_file(marker).unwrap();
    }
}
