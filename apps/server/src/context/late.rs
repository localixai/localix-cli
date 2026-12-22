//! The context block gathered where an agent is built, not where a session is set up. Gathering
//! it asks git about the repository, tens of milliseconds in a small tree and seconds in a large
//! one, and a session's prompt was drawn only after it (a start of 64 ms against 26). A lane
//! tells the interface it started first; its thread then reads the context, gathered once for
//! every lane and agent that shares it.

use std::path::Path;
use std::sync::{Arc, LazyLock};

use contracts::history::Session;

type Gather = Box<dyn FnOnce() -> String + Send>;

/// A context gathered the first time it is read.
#[derive(Clone)]
pub(crate) struct Late(Arc<LazyLock<String, Gather>>);

impl Late {
    /// What `gather` returns, asked when the context is first read.
    pub(crate) fn new(gather: impl FnOnce() -> String + Send + 'static) -> Self {
        Self(Arc::new(LazyLock::new(Box::new(gather))))
    }

    /// A context already gathered, as a test gives one.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn said(text: String) -> Self {
        Self::new(move || text)
    }

    /// The context: gathered now if no one read it yet (another reader waits for the same one).
    pub(crate) fn get(&self) -> &str {
        self.0.as_str()
    }

    /// This context going on from `session` ([`super::resumed`]): itself for a session that has
    /// done nothing.
    pub(crate) fn resumed(&self, session: &Session, root: &Path) -> Self {
        if session.turns.is_empty() {
            return self.clone();
        }
        let (fresh, session, root) = (self.clone(), session.clone(), root.to_path_buf());
        Self::new(move || super::resumed(fresh.get(), &session, &root))
    }
}

#[cfg(test)]
#[path = "late_tests.rs"]
mod tests;
