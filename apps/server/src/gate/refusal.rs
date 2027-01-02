//! One no for a whole program (B12): the calls a program makes, many at once, are each asked of the
//! gate, and a person who declined one of them is asked of no other: each gets their words.

use std::sync::{Arc, Mutex};

use crate::sync::lock;

thread_local! {
    /// The refusal the calls of a program share, while one of them runs on this thread.
    static SHARED: Mutex<Option<Refusal>> = const { Mutex::new(None) };
}

/// What the person said as they declined a call of one program, once they did.
#[derive(Clone, Default)]
pub(crate) struct Refusal(Arc<Mutex<Option<String>>>);

impl Refusal {
    pub(crate) fn given(&self) -> Option<String> {
        lock(&self.0).clone()
    }

    /// `run`, a call of the program it is of, made on this thread. Always clears the TLS slot on
    /// exit, even if `run` unwinds.
    pub(crate) fn over<T>(&self, run: impl FnOnce() -> T) -> T {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                SHARED.with(|shared| *lock(shared) = None);
            }
        }
        SHARED.with(|shared| *lock(shared) = Some(self.clone()));
        let _reset = Reset;
        run()
    }
}

/// What the person said to another call of the program whose call runs on this thread, if they
/// declined it.
pub(crate) fn refused_before() -> Option<String> {
    SHARED.with(|shared| lock(shared).as_ref().and_then(Refusal::given))
}

/// The person declined the call that runs on this thread, with the words `why`.
pub(crate) fn refused_now(why: &str) {
    SHARED.with(|shared| {
        if let Some(refusal) = &*lock(shared) {
            *lock(&refusal.0) = Some(why.to_owned());
        }
    });
}
