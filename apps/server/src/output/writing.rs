//! A reply's words as the model writes them, for the interface to draw while it writes
//! (`Event::Writing`): each piece the provider hands on, a request asked again, and the reply's
//! end once its turn is counted, so the `Answer` that follows names the words already shown.
//! Only a run shown in an interface sends them: the trace, stdout and `--json` keep the answer
//! whole, as their contract has it (K6).

use std::sync::atomic::{AtomicBool, Ordering};

use protocol::{Event, Writing};

/// Whether the reply of the turn running has sent words.
#[derive(Default)]
pub(crate) struct Written(AtomicBool);

impl Written {
    /// More of the reply's words, sent where `send` sends.
    pub(crate) fn more(&self, text: &str, send: impl Fn(Event)) {
        self.0.store(true, Ordering::Relaxed);
        send(Event::Writing(Writing::More(text.to_string())));
    }

    /// More of what the model says of its reasoning, sent where `send` sends.
    pub(crate) fn thought(&self, text: &str, send: impl Fn(Event)) {
        self.0.store(true, Ordering::Relaxed);
        send(Event::Writing(Writing::Thought(text.to_string())));
    }

    /// The request is asked again: the words it sent are void.
    pub(crate) fn again(&self, send: impl Fn(Event)) {
        if self.0.swap(false, Ordering::Relaxed) {
            send(Event::Writing(Writing::Again));
        }
    }

    /// The turn ended: its reply, when it sent words, is over.
    pub(crate) fn over(&self, send: impl Fn(Event)) {
        if self.0.swap(false, Ordering::Relaxed) {
            send(Event::Writing(Writing::Over));
        }
    }
}
