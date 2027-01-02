//! A ChatGPT sign-in's tokens as requests use them: refreshed before they lapse and once more
//! when a request is refused, by one thread while the others wait.

use std::sync::{Condvar, Mutex};
use std::time::Instant;

use provider_kit::http::Http;

use crate::auth::{self, NoTokens};
use crate::tokens::{self, Keep, Tokens};

/// Whether the tokens are refreshed when they are not about to lapse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Renew {
    /// Only when they are about to lapse.
    IfStale,
    /// Now: the backend refused them.
    Now,
}

/// The tokens in use, whether a thread is refreshing them, and how many refreshes succeeded.
struct Held {
    tokens: Tokens,
    refreshing: bool,
    generation: u64,
}

/// Clears `refreshing` and wakes waiters even if `renew` unwinds from a panic (W8).
struct Refreshing<'a>(&'a SignIn);

impl Drop for Refreshing<'_> {
    fn drop(&mut self) {
        let mut state = self.0.tokens.lock().unwrap_or_else(|p| p.into_inner());
        state.refreshing = false;
        drop(state);
        self.0.renewed.notify_all();
    }
}

/// The tokens of a sign-in, refreshed at its issuer and kept where it says.
pub(super) struct SignIn {
    /// The token endpoint, on a client of its own: a refresh is short.
    issuer: Box<dyn Http>,
    keep: Box<dyn Keep>,
    tokens: Mutex<Held>,
    /// Rung when a refresh ends.
    renewed: Condvar,
}

impl SignIn {
    pub(super) fn new(issuer: Box<dyn Http>, keep: Box<dyn Keep>, tokens: Tokens) -> Self {
        Self {
            issuer,
            keep,
            tokens: Mutex::new(Held {
                tokens,
                refreshing: false,
                generation: 0,
            }),
            renewed: Condvar::new(),
        }
    }

    /// The tokens to send, refreshed first as `renew` says, by `deadline`. One thread refreshes
    /// while the others wait on the condvar: the lock is never held across the request (R6), and
    /// no two refresh at once (R7).
    pub(super) fn tokens(
        &self,
        renew: Renew,
        deadline: Option<Instant>,
    ) -> Result<Tokens, NoTokens> {
        let mut state = self.tokens.lock().unwrap_or_else(|p| p.into_inner());
        let seen = state.generation;
        while state.refreshing {
            state = match deadline {
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(NoTokens::Unreached("the sign-in refresh timed out".into()));
                    }
                    let (guard, _) = (self.renewed)
                        .wait_timeout(state, left)
                        .unwrap_or_else(|p| p.into_inner());
                    guard
                }
                None => self.renewed.wait(state).unwrap_or_else(|p| p.into_inner()),
            };
        }
        let now = tokens::now();
        // Only a refresh that actually updated the tokens satisfies a `Renew::Now` waiter.
        let updated = state.generation != seen;
        if (updated || renew == Renew::IfStale) && !state.tokens.stale(now) {
            return Ok(state.tokens.clone());
        }
        state.refreshing = true;
        let held = state.tokens.clone();
        drop(state);
        let _guard = Refreshing(self);
        let outcome = self.renew(&held, now, deadline);
        if let Ok(fresh) = &outcome {
            let mut state = self.tokens.lock().unwrap_or_else(|p| p.into_inner());
            state.tokens.clone_from(fresh);
            state.generation += 1;
        }
        outcome
    }

    /// Fresh tokens for `held`: another lane's or llx's, when it refreshed first (ours were
    /// spent), else the issuer's, kept before they are used.
    fn renew(
        &self,
        held: &Tokens,
        now: u64,
        deadline: Option<Instant>,
    ) -> Result<Tokens, NoTokens> {
        let _cross = self.keep.lock(deadline).map_err(NoTokens::Unreached)?;
        if let Some(kept) = self
            .keep
            .load()
            .filter(|kept| kept != held && !kept.stale(now))
        {
            return Ok(kept);
        }
        let fresh = auth::refresh(self.issuer.as_ref(), held, now, deadline)?;
        self.keep.save(&fresh);
        Ok(fresh)
    }
}
