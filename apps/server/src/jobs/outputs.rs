//! What each command in the background printed, known by its job's key (`interrupt::job_key`)
//! for as long as its job is listed: the interface asks for it to show the person
//! (`Command::JobOutput`), as the stops of `interrupt.rs` are known for the person's keys.

use std::sync::Arc;

use crate::sync::{Kept, Named};

type Read = Arc<dyn Fn() -> String + Send + Sync>;

static OUTPUTS: Named<Read> = Named::new();

/// An output known by its key until this is dropped, as its job leaves the list.
pub(crate) type Shown = Kept<Read>;

/// Know `read` as what the job of `key` printed so far.
pub(crate) fn register(key: &str, read: impl Fn() -> String + Send + Sync + 'static) -> Shown {
    OUTPUTS.keep(key, Arc::new(read))
}

/// What the job of `key` printed so far; `None` when no job of that key is listed.
pub(crate) fn of(key: &str) -> Option<String> {
    // Read outside the lock: it takes the command's own.
    OUTPUTS.find(key).map(|read| read())
}

#[cfg(test)]
#[path = "outputs_tests.rs"]
mod tests;
