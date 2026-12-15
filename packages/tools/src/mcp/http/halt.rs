//! What one exchange and the session say to each other while it runs: whether it should stop (the
//! request given up), whether its request reached the server, went nowhere, or is still on its
//! way, and how many of its messages (a resumption, an answer to the server) are on their way now.
//! One lock, one condition: the check that the exchange may still send and the mark that it does
//! are one critical section (R7), and every wait is on a change, never on time alone (R9).

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Halt {
    stage: Mutex<Stage>,
    change: Condvar,
}

/// Whether an exchange's message reached the server.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Went {
    /// Not yet known: it may still be on its way, or not have left.
    #[default]
    Pending,
    /// The server has it (its answer began), or may (the exchange broke after it left).
    Out,
    /// It never left: given up first, or the server could not be reached.
    Never,
}

#[derive(Default)]
struct Stage {
    halted: bool,
    went: Went,
    /// The messages sent and not yet arrived.
    sending: usize,
}

/// A message on its way: it arrives when the server took it whole or began its answer, or when
/// its exchange ended.
pub(super) struct Sending<'h> {
    halt: &'h Halt,
    arrived: bool,
}

impl Sending<'_> {
    pub(super) fn arrived(&mut self) {
        if !std::mem::replace(&mut self.arrived, true) {
            self.halt.stage().sending -= 1;
            self.halt.change.notify_all();
        }
    }
}

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        self.arrived();
    }
}

impl Halt {
    /// The exchange should stop: it reads, resumes and sends nothing more.
    pub(super) fn halt(&self) {
        self.stage().halted = true;
        self.change.notify_all();
    }

    pub(super) fn halted(&self) -> bool {
        self.stage().halted
    }

    /// A message on its way, if the exchange may still send: once it was told to stop it never
    /// does, and its request then never went, checked and marked in one critical section (R7).
    pub(super) fn dispatch(&self) -> Option<Sending<'_>> {
        let mut stage = self.stage();
        if stage.halted {
            if stage.went == Went::Pending {
                stage.went = Went::Never;
                self.change.notify_all();
            }
            return None;
        }
        stage.sending += 1;
        Some(Sending {
            halt: self,
            arrived: false,
        })
    }

    /// Waited for, until `deadline`: no message of the exchange is on its way (told to stop
    /// first, it sends no other).
    pub(super) fn quiet(&self, deadline: Instant) {
        let mut stage = self.stage();
        while stage.sending > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            stage = match self.change.wait_timeout(stage, left) {
                Ok((stage, _)) => stage,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    /// Where the message went, once known; the first word on it stands.
    pub(super) fn went(&self, went: Went) {
        let mut stage = self.stage();
        if stage.went == Went::Pending {
            stage.went = went;
            self.change.notify_all();
        }
    }

    /// Where the message went, waited for until it is known or `deadline`.
    pub(super) fn settled(&self, deadline: Instant) -> Went {
        let mut stage = self.stage();
        while stage.went == Went::Pending {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            stage = match self.change.wait_timeout(stage, left) {
                Ok((stage, _)) => stage,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
        stage.went
    }

    /// A pause until `until`, the wait a stream asked for before it is resumed: false once the
    /// exchange should stop, which ends the pause at once.
    pub(super) fn pause(&self, until: Instant) -> bool {
        let mut stage = self.stage();
        loop {
            if stage.halted {
                return false;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            stage = match self.change.wait_timeout(stage, left) {
                Ok((stage, _)) => stage,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
    }

    fn stage(&self) -> MutexGuard<'_, Stage> {
        self.stage.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "halt_tests.rs"]
mod tests;
