//! The advisor port (C9): a decision model's word as a conversation's first task starts, where a
//! typed question costs less than a model turn. It never writes a call, nor changes the tools, the
//! prompt or the mode; with none, or one that fails or is late, the loop runs as it does without
//! one.

use crate::catalog::Effort;

/// What the loop asks as a conversation starts; whoever composes the run answers.
pub trait Advisor: Send + Sync {
    /// The level a new conversation thinks at, asked as its first task (`goal`) starts, before
    /// its first request; `None`: the level chosen stands. A conversation that goes on (a
    /// follow-up, a fork) is not asked: its level stays, and so its cache. A resumed session opens
    /// a new one, with the earlier session in its context.
    fn level(&self, goal: &str) -> Option<Effort>;
}
