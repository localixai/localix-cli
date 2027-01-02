//! A child process the interface waits for, with a deadline (R10): started in its own session on
//! Unix or assigned to a `KILL_ON_JOB_CLOSE` Job Object on Windows so the whole process tree is
//! terminated on timeout or drop, with its I/O threads joined cleanly (R2, R8, P2-12).

use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Make `command` lead its own session on Unix so `kill_tree` ends every descendant it spawns.
fn lead(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: `setsid` takes no arguments and only starts a new session in the forked child.
        let new_session = || match unsafe { libc::setsid() } {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        };
        // SAFETY: `new_session` calls only async-signal-safe `setsid`.
        unsafe { command.pre_exec(new_session) };
    }
    #[cfg(not(unix))]
    let _ = command;
}

/// Optional Windows Job Object guarding the child and every descendant it spawns (`KILL_ON_JOB_CLOSE`).
#[cfg(windows)]
struct Job(std::os::windows::io::OwnedHandle);

#[cfg(windows)]
impl Job {
    fn attach(child: &Child) -> Option<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use std::ptr;
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        // SAFETY: creates an unnamed job object owned solely by `handle`.
        let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            return None;
        }
        // SAFETY: `raw` is a freshly created valid handle with no other owner.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = u32::try_from(size_of_val(&limits)).unwrap_or(0);
        // SAFETY: `limits` lives through the call and `handle` is open.
        let configured = unsafe {
            SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size,
            )
        };
        if configured == 0 {
            return None;
        }
        // SAFETY: both handles are open for the duration of the call.
        let assigned =
            unsafe { AssignProcessToJobObject(handle.as_raw_handle(), child.as_raw_handle()) };
        (assigned != 0).then_some(Self(handle))
    }

    fn terminate(&self) {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::TerminateJobObject;
        // SAFETY: `self.0` is a live job handle; terminating it ends child descendants only.
        unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
    }
}

#[cfg(not(windows))]
struct Job;

#[cfg(not(windows))]
impl Job {
    fn attach(_child: &Child) -> Option<Self> {
        None
    }
}

/// Kill `child` and its entire process group (Unix) or Job Object (Windows), then reap it.
fn kill_tree(child: &mut Child, job: &Option<Job>) {
    #[cfg(unix)]
    {
        let _ = job;
        let pgid = child.id().cast_signed();
        if pgid > 0 {
            // SAFETY: signals the process group created by `setsid` in `lead`.
            unsafe { libc::kill(-pgid, libc::SIGKILL) };
        }
    }
    #[cfg(windows)]
    if let Some(job) = job {
        job.terminate();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Wait for `child` to exit by `deadline`, killing its process tree if it outlives the deadline.
fn wait_until(child: &mut Child, job: &Option<Job>, deadline: Instant) -> Option<ExitStatus> {
    let mut pause = Duration::from_millis(1);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => {}
            Ok(None) | Err(_) => {
                kill_tree(child, job);
                return None;
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        #[expect(
            clippy::disallowed_methods,
            reason = "a poll's backoff, bounded by the deadline: std has no wait with a timeout"
        )]
        thread::sleep(pause.min(left));
        pause = (pause * 2).min(Duration::from_millis(50));
    }
}

/// What `command` printed, given nothing to read, if it ended well within `wait`; past it, its
/// process tree is killed and its reader thread is joined cleanly.
pub(super) fn within(mut command: Command, wait: Duration) -> Option<Vec<u8>> {
    lead(&mut command);
    let deadline = Instant::now() + wait;
    let mut child = (command.stdin(Stdio::null()))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let job = Job::attach(&child);
    let (printed, handle): (Option<Vec<u8>>, Option<JoinHandle<()>>) =
        if let Some(out) = child.stdout.take() {
            let (read, done) = mpsc::sync_channel(1);
            let reader = thread::Builder::new().name("llx-child-out".into());
            match reader.spawn(move || {
                let mut bytes = vec![];
                let _ = out.take(64 << 20).read_to_end(&mut bytes);
                let _ = read.send(bytes);
            }) {
                Ok(handle) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    (done.recv_timeout(left).ok(), Some(handle))
                }
                Err(_) => (None, None),
            }
        } else {
            (None, None)
        };
    let Some(printed) = printed else {
        kill_tree(&mut child, &job);
        if let Some(handle) = handle {
            let _ = handle.join();
        }
        return None;
    };
    let ended = wait_until(&mut child, &job, deadline);
    if let Some(handle) = handle {
        let _ = handle.join();
    }
    ended?.success().then_some(printed)
}

/// Whether `command` took `input` and exited well within `wait`; past it, its process tree is
/// killed and its writer thread is joined cleanly. Its output goes nowhere and is not waited for:
/// a clipboard tool may leave a child behind that keeps it open (xclip's, serving the selection),
/// so only the exit says it is done.
pub(super) fn exits_within(mut command: Command, input: Vec<u8>, wait: Duration) -> bool {
    lead(&mut command);
    let deadline = Instant::now() + wait;
    let spawned = (command.stdin(Stdio::piped()))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = spawned else {
        return false;
    };
    let job = Job::attach(&child);
    let handle = give(&mut child, input);
    let ok = wait_until(&mut child, &job, deadline).is_some_and(|status| status.success());
    if !ok {
        kill_tree(&mut child, &job);
    }
    if let Some(handle) = handle {
        let _ = handle.join();
    }
    ok
}

/// `input` written to the child on a thread of its own: a child that never reads must not hold
/// the caller.
fn give(child: &mut Child, input: Vec<u8>) -> Option<JoinHandle<()>> {
    let mut stdin = child.stdin.take()?;
    let writer = thread::Builder::new().name("llx-child-in".into());
    writer
        .spawn(move || {
            let _ = stdin.write_all(&input);
        })
        .ok()
}

#[cfg(test)]
#[path = "within_tests.rs"]
mod tests;
