//! A short command the app runs for itself (`/diff`'s `git`, the shell `doctor` checks), with a deadline (R10): what it printed on stdout once it exited well; past
//! the deadline it is killed, with everything it started, as a `bash` command is. Its stderr is
//! dropped, and nothing of what it prints is rendered or cut for a model.

use std::fmt;
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::process::{self, Ending};

/// What is kept of what a query prints at most: an answer, not a stream.
const MOST: usize = 64 << 20;
/// How long the input's writer waits for room in the pipe before it looks again whether the
/// command ended.
const ROOM_WAIT_MS: libc::c_int = 100;

/// Why a query gave no answer.
#[derive(Debug)]
pub enum Unanswered {
    /// It could not be started.
    Start(io::Error),
    /// It could not be waited for; it was killed.
    Lost(io::Error),
    /// It ended, not well: how, as a person reads it.
    Ended(String),
    /// Its deadline passed: it was killed, with everything it started.
    Late(Duration),
}

impl fmt::Display for Unanswered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Start(error) => write!(f, "did not start: {error}"),
            Self::Lost(error) => write!(f, "could not be waited for: {error}"),
            Self::Ended(how) => f.write_str(how),
            Self::Late(wait) => write!(f, "did not end within {} s", wait.as_secs()),
        }
    }
}

/// What `command` printed on stdout, once it exited with 0 within `wait`. `command` is as
/// [`super::shell`] makes it, the leader of a session of its own, so the kill at the deadline
/// reaches everything it started.
pub fn query(command: Command, wait: Duration) -> Result<Vec<u8>, Unanswered> {
    run(command, None, (wait, &|| false), Past::Cut)
}

/// What a query does with what it prints past [`MOST`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Past {
    /// Kept up to it, the rest read and dropped: a `git` the app shows.
    Cut,
    /// No answer: a plugin's handler whose output is past the client's limit failed (Agent
    /// Plugins §7.3.2-3), whatever its first part says.
    Fails,
}

/// [`query`], with `input` written to its stdin, which is then closed, and stopped with all it
/// started once `stop` says so: a program of a plugin's, [`led`] (ARCHITECTURE.md G6). The input
/// is written on a thread of its own, so a command that prints before it reads all of it never
/// waits on llx; the thread is joined once the command ends (R8).
pub fn fed(
    command: Command,
    input: Option<&[u8]>,
    wait: Duration,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<u8>, Unanswered> {
    run(command, input, (wait, stop), Past::Fails)
}

fn run(
    mut command: Command,
    input: Option<&[u8]>,
    (wait, stop): (Duration, &dyn Fn() -> bool),
    past: Past,
) -> Result<Vec<u8>, Unanswered> {
    let (reader, writer) = io::pipe().map_err(Unanswered::Start)?;
    let stdin = match input {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    };
    let mut child = (command.stdin(stdin).stdout(writer))
        .stderr(Stdio::null())
        .spawn()
        .map_err(Unanswered::Start)?;
    // The session's id is the leader's pid: what it leaves behind is found by it (R10).
    let leader = child.id().cast_signed();
    let done = Arc::new(AtomicBool::new(false));
    let writer = match (input, child.stdin.take()) {
        (Some(input), Some(stdin)) => {
            let (input, ended) = (input.to_vec(), Arc::clone(&done));
            let writing = std::thread::Builder::new().name("llx-query-input".into());
            // With no thread, the pipe goes with the closure: the command reads an empty input.
            writing.spawn(move || feed(stdin, &input, &ended)).ok()
        }
        (Some(_) | None, _) => None,
    };
    // The command holds the pipe's writing end now: ours goes, so its end is the output's end.
    drop(command);
    // Listed until it is reaped, for a quit that cannot wait for it (`leaders`).
    let _listed = super::leaders::track(&child);
    let started = Instant::now();
    let printed = Arc::new(Mutex::new(vec![]));
    let shared = Arc::clone(&printed);
    let over = Arc::new(AtomicBool::new(false));
    let past_it = Arc::clone(&over);
    // Kept as it comes, [`MOST`] of it: what an exit left to a background process is what was
    // read. The rest is read and dropped: a pipe closed under the command would kill it.
    let reader_ended = process::pump(reader, "llx-query", move |bytes| {
        let mut kept = crate::lock(&shared);
        let room = MOST.saturating_sub(kept.len());
        if bytes.len() > room {
            past_it.store(true, Ordering::SeqCst);
        }
        kept.extend(bytes.get(..bytes.len().min(room)).unwrap_or_default());
    });
    let bounds = (started + wait, stop);
    let watched = process::watch(&mut child, bounds, started, &reader_ended);
    // The command ended: what still holds its stdin without reading it is not written to.
    done.store(true, Ordering::SeqCst);
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let (ending, _, closed) = watched.map_err(Unanswered::Lost)?;
    let how = match ending {
        Ending::Exit(0) => {
            // What a background process it started still holds is not waited for past a grace.
            let drained = closed || reader_ended.recv_timeout(process::DRAIN_GRACE).is_ok();
            if past == Past::Fails && !drained {
                // A plugin's handler (G6): what it left holds its output, so what was read may
                // not be all of it; that is stopped with all it started, and there is no answer.
                super::sweep::end_session(leader, process::KILL_WAIT);
                let why = "left a process that still holds its output";
                return Err(Unanswered::Ended(why.into()));
            }
            if past == Past::Fails && over.load(Ordering::SeqCst) {
                return Err(Unanswered::Ended(format!(
                    "printed more than {} MiB",
                    MOST >> 20
                )));
            }
            return Ok(std::mem::take(&mut *crate::lock(&printed)));
        }
        Ending::Exit(code) => format!("exited {code}"),
        Ending::Signal(signal) => format!("was killed by signal {signal}"),
        Ending::TimedOut { .. } => return Err(Unanswered::Late(wait)),
        Ending::Stopped { .. } => "was stopped".into(),
    };
    Err(Unanswered::Ended(how))
}

/// Writes `input` to `stdin` until it is all written, the command closes it, or `done` says the
/// command ended. Its end of the pipe is made non-blocking, so a write never holds the thread
/// past the command's end, whatever the command left holding the pipe.
fn feed(mut stdin: ChildStdin, input: &[u8], done: &AtomicBool) {
    let fd = stdin.as_raw_fd();
    // SAFETY: `fd` is open, owned by `stdin` for the whole call; reading its flags changes nothing.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    // SAFETY: as above; only our own end of the pipe is made non-blocking.
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        // Unlikely on a pipe; written as it is, the input could hold the thread forever.
        return;
    }
    let mut at = 0;
    while let Some(rest) = input.get(at..).filter(|rest| !rest.is_empty()) {
        match stdin.write(rest) {
            Ok(0) => return,
            Ok(written) => at += written,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if done.load(Ordering::SeqCst) {
                    return;
                }
                let mut room = libc::pollfd {
                    fd,
                    events: libc::POLLOUT,
                    revents: 0,
                };
                // SAFETY: one `pollfd` that lives through the call; a wait bounded by its timeout.
                unsafe { libc::poll(&raw mut room, 1, ROOM_WAIT_MS) };
            }
            // A command that ends without reading it all closes the pipe: that is its business.
            Err(_) => return,
        }
    }
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod tests;
