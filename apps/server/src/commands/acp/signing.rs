//! The browser sign-ins under way on a connection (`auth/login`, v1's `authenticate`), each held
//! by a number of its own, with the request it answers, until it ends. A cancel and the sign-in's
//! keeping of the key it got exclude each other on one lock (R7): a cancel that comes first signs
//! nothing in, and one that comes once the key is being kept lets the sign-in answer as it ends.
//! A sign-in still held when the connection goes is abandoned and its thread joined (R8).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use provider_kit::loopback::Abandon;
use serde_json::Value;

use crate::sync::lock;

/// The numbers sign-ins are held by: a client may use a cancelled request's id again, so the id
/// alone cannot tell an old sign-in's end from a new one's.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A new sign-in's number.
pub(super) fn number() -> u64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Where a sign-in stands, on the lock its thread and the connection share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// Its browser has not come back.
    Waiting,
    /// The client cancelled it: nothing it gets is kept.
    Cancelled,
    /// It got a code and keeps the key: it answers as it ends.
    Keeping,
}

/// One browser sign-in under way.
pub(super) struct SignIn {
    pub(super) number: u64,
    /// The request it answers; `None` once the client was answered (`-32800`).
    pub(super) id: Option<Value>,
    pub(super) stage: Arc<Mutex<Stage>>,
    pub(super) abandon: Abandon,
    pub(super) worker: Option<JoinHandle<()>>,
}

impl SignIn {
    /// Cancelled while it still waits for its browser: whether it was.
    pub(super) fn cancel(&self) -> bool {
        let cancelled = {
            let mut stage = lock(&self.stage);
            let waiting = *stage == Stage::Waiting;
            if waiting {
                *stage = Stage::Cancelled;
            }
            waiting
        };
        // Outside the lock (R6): the wait it ends reads the stage again.
        if cancelled {
            self.abandon.now();
        }
        cancelled
    }
}

impl Drop for SignIn {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// The sign-in's side, once its browser came back with a code: whether it may keep the key, the
/// stage marked so no cancel takes it from now.
pub(super) fn keeping(stage: &Mutex<Stage>) -> bool {
    let mut stage = lock(stage);
    match *stage {
        Stage::Waiting => {
            *stage = Stage::Keeping;
            true
        }
        Stage::Cancelled | Stage::Keeping => false,
    }
}

#[cfg(test)]
#[path = "signing_tests.rs"]
mod tests;
