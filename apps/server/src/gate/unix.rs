//! The controlling terminal of macOS and Linux, `/dev/tty`: opened, and a line read from it that a
//! stop ends at once.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};

use crate::interrupt;

/// How often a waiting question checks whether the task was stopped.
const POLL_MS: libc::c_int = 100;
/// The same, as `select` takes it.
const POLL_US: libc::suseconds_t = 100_000;

pub(super) fn available() -> bool {
    open().is_some()
}

fn open() -> Option<(File, File)> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")
        .ok()?;
    Some((file.try_clone().ok()?, file))
}

pub(super) fn ask(question: &str) -> Option<String> {
    let (input, mut output) = open()?;
    discard_typed_ahead(&input);
    output.write_all(question.as_bytes()).ok()?;
    output.flush().ok()?;
    if !typed(&input, &|| interrupt::PROCESS.stopping()) {
        return None;
    }
    let mut line = String::new();
    match BufReader::new(input).read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line),
    }
}

/// Drop what was typed before the question was shown (the next task, typed while this one ran):
/// it must not answer a question the person never saw.
fn discard_typed_ahead(input: &File) {
    use std::os::fd::AsRawFd;
    // SAFETY: tcflush only discards the terminal's pending input; the descriptor is open.
    unsafe { libc::tcflush(input.as_raw_fd(), libc::TCIFLUSH) };
}

/// Wait until a line can be read from `input`; false when the task was stopped first. The signal
/// handler restarts a blocking read (`SA_RESTART`), so a read alone would keep the question open
/// after Ctrl-C until Enter: waiting in short polls lets the stop end it at once. macOS's `poll`
/// cannot wait on `/dev/tty` (it answers `POLLNVAL` at once), so there `select` waits instead.
fn typed(input: &File, stopped: &dyn Fn() -> bool) -> bool {
    use std::os::fd::AsRawFd;
    let fd = input.as_raw_fd();
    let mut polls = true;
    loop {
        if stopped() {
            return false;
        }
        let ready = match polls {
            true => poll_in(fd),
            false => select_in(fd),
        };
        match ready {
            Readiness::Ready => return true,
            Readiness::Quiet => {}
            Readiness::Unsupported => polls = false,
        }
    }
}

/// What one short wait for input found.
#[derive(Debug, PartialEq, Eq)]
enum Readiness {
    /// Input, a hangup or an error: the read that follows says which.
    Ready,
    /// Nothing within the wait, or a signal ended it.
    Quiet,
    /// This wait cannot be used on the descriptor.
    Unsupported,
}

fn poll_in(fd: libc::c_int) -> Readiness {
    let mut wanted = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one valid pollfd, for a descriptor that stays open during the call.
    let ready = unsafe { libc::poll(&mut wanted, 1, POLL_MS) };
    if ready > 0 && wanted.revents & libc::POLLNVAL != 0 {
        return Readiness::Unsupported;
    }
    readiness(ready)
}

fn select_in(fd: libc::c_int) -> Readiness {
    // A descriptor past what a set holds cannot be waited on: the read blocks.
    if usize::try_from(fd).map_or(true, |fd| fd >= libc::FD_SETSIZE) {
        return Readiness::Ready;
    }
    let mut timeout = libc::timeval {
        tv_sec: 0,
        tv_usec: POLL_US,
    };
    // SAFETY: an fd_set is plain bits: all zero is a set.
    let mut wanted: libc::fd_set = unsafe { std::mem::zeroed() };
    // SAFETY: FD_ZERO writes only the set, which lives here.
    unsafe { libc::FD_ZERO(&mut wanted) };
    // SAFETY: `fd` is below FD_SETSIZE, checked above.
    unsafe { libc::FD_SET(fd, &mut wanted) };
    let none = std::ptr::null_mut();
    // SAFETY: select reads and writes only the set and the timeout, both of which outlive the
    // call.
    let ready = unsafe { libc::select(fd + 1, &mut wanted, none, none, &mut timeout) };
    readiness(ready)
}

fn readiness(ready: libc::c_int) -> Readiness {
    let interrupted =
        ready < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted;
    match ready != 0 && !interrupted {
        true => Readiness::Ready,
        false => Readiness::Quiet,
    }
}

#[cfg(test)]
#[path = "unix_tests.rs"]
mod tests;
