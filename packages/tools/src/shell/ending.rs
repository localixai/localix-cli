//! A child asked to end before it is killed, as a protocol's own shutdown does (SIGTERM to its
//! process group; Windows has nothing to ask with, and ends it), and its exit seen without reaping
//! it, so its pid still names its group and session for [`super::kill`].

use std::process::Child;
use std::thread;
use std::time::{Duration, Instant};

/// Ask the command and everything it started to end (SIGTERM), as a protocol's own shutdown does
/// before [`super::kill`]. `child` must not be reaped yet: its pid names its group.
pub(crate) fn terminate(child: &Child) {
    if let Some(tree) = super::leaders::tree(child) {
        tree.ask();
    }
}

/// Whether `child` exited by `deadline`, left unreaped: its pid still names its group and session
/// for [`super::kill`], which reaps it.
pub(crate) fn exits_by(child: &Child, deadline: Instant) -> bool {
    watched(deadline, || Some(super::os::exited(child)))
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

#[cfg(test)]
#[path = "ending_tests.rs"]
mod tests;
