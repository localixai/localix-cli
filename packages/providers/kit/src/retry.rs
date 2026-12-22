//! A request asked again when the answer says a moment's wait may mend it: at most [`ATTEMPTS`]
//! times, the pause doubling between them to half a minute, over two minutes in all: a provider's
//! bad spell lasts that long, and a task given up in it is lost whole. Which answers those are is
//! the caller's to say ([`crate::failure::refused`] for a host called with a key); a request that
//! went out and got no whole answer (`HttpError::Unanswered`) may have been acted on and billed,
//! and is sent again only as often as the caller says.

use std::time::Duration;

use crate::waiting::Wait;

/// Attempts at most, the first among them.
const ATTEMPTS: u32 = 10;
/// The first pause; each next one is twice as long.
pub const PAUSE: Duration = Duration::from_millis(800);
/// How often a reply that broke off is asked for again: what was written of it is billed, and
/// nothing of it was acted on, where a task given up for it is lost with all it cost.
pub const RESENDS: u32 = 3;

/// What one attempt came to.
pub enum Attempt<T, E> {
    /// The answer, or a failure no wait mends.
    Done(Result<T, E>),
    /// A failure another attempt may mend.
    Again(E),
    /// The same, after the wait the host asked for (`Retry-After`), when it is longer than the
    /// pause; never past the deadline.
    After(E, Duration),
    /// The request went out and no whole answer came back: sent again a few times at most.
    Unanswered(E),
}

impl<T, E> Attempt<T, E> {
    /// The same, its failure said as `said` puts it.
    #[must_use]
    pub fn map_err<F>(self, said: impl FnOnce(E) -> F) -> Attempt<T, F> {
        match self {
            Self::Done(result) => Attempt::Done(result.map_err(said)),
            Self::Again(error) => Attempt::Again(said(error)),
            Self::After(error, wait) => Attempt::After(said(error), wait),
            Self::Unanswered(error) => Attempt::Unanswered(said(error)),
        }
    }
}

/// `attempt` until it is done, or its last failure after [`ATTEMPTS`]; `pause` before the second.
/// One that went out unanswered is sent again `resends` times at most. No pause runs past what
/// `wait` allows: the failure is returned instead.
pub fn retried<T, E: std::fmt::Display>(
    mut pause: Duration,
    wait: Wait<'_>,
    mut resends: u32,
    mut attempt: impl FnMut() -> Attempt<T, E>,
) -> Result<T, E> {
    let mut made = 0;
    loop {
        made += 1;
        let (error, asked) = match attempt() {
            Attempt::Done(result) => return result,
            Attempt::Again(error) => (error, Duration::ZERO),
            // A limit of hours: said at once, not waited through.
            Attempt::After(error, asked) if asked > LONGEST => return Err(error),
            Attempt::After(error, asked) => (error, asked),
            Attempt::Unanswered(error) if resends == 0 => return Err(error),
            Attempt::Unanswered(error) => {
                resends -= 1;
                (error, Duration::ZERO)
            }
        };
        if made == ATTEMPTS || !wait.pause(pause.max(asked), &error) {
            return Err(error);
        }
        pause = grown(pause);
    }
}

/// The longest wait a host's `Retry-After` is kept to: minutes are cheaper than a task given up,
/// and whoever waits is told how long; a longer one is a limit of hours, better said at once.
const LONGEST: Duration = Duration::from_secs(300);

/// The pause after `pause`: twice it, never past half a minute.
fn grown(pause: Duration) -> Duration {
    pause.saturating_mul(2).min(Duration::from_secs(30))
}

/// A `Retry-After` header's wait, in seconds (a date is not read).
pub fn after(header: Option<&str>) -> Option<Duration> {
    let seconds: f64 = header?.trim().parse().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;
