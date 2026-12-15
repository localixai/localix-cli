//! A child asked to end before it is killed, as a protocol's own shutdown does: SIGTERM to its
//! process group, and its exit seen without reaping it, so its pid still names its group and
//! session for [`super::kill`].

use std::process::Child;
use std::thread;
use std::time::{Duration, Instant};

/// Ask the command and everything in its process group to end (SIGTERM), as a protocol's own
/// shutdown does before [`super::kill`]. `child` must not be reaped yet: its pid names the group.
pub(crate) fn terminate(child: &Child) {
    let leader = child.id().cast_signed();
    // SAFETY: kill only sends a signal; it touches nothing in this process.
    unsafe { libc::kill(-leader, libc::SIGTERM) };
}

/// Whether `child` exited by `deadline`, left unreaped: its pid still names its group and session
/// for [`super::kill`], which reaps it.
pub(crate) fn exits_by(child: &Child, deadline: Instant) -> bool {
    watched(deadline, || Some(exited(child)))
}

/// Whether `exited` says yes by `deadline`; `None` is a child whose state cannot be read.
#[expect(
    clippy::disallowed_methods,
    reason = "a child's exit has no event in std: it is looked at every 10 ms, until the deadline"
)]
pub(super) fn watched(deadline: Instant, mut exited: impl FnMut() -> Option<bool>) -> bool {
    loop {
        match exited() {
            Some(true) => return true,
            Some(false) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Some(false) | None => return false,
        }
    }
}

/// Whether `child` has exited, without reaping it.
fn exited(child: &Child) -> bool {
    // SAFETY: siginfo_t is a plain C struct, and all zeroes is a valid value of it.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let options = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
    // SAFETY: waitid writes only into `info`, which outlives the call; WNOWAIT leaves the child
    // unreaped.
    let found = unsafe { libc::waitid(libc::P_PID, child.id(), &raw mut info, options) };
    // With WNOHANG and no exit yet, the call succeeds and leaves the zeroes as they were.
    found == 0 && info.si_signo != 0
}

#[cfg(test)]
#[path = "ending_tests.rs"]
mod tests;
