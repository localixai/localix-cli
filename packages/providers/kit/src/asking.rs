//! A reply asked of a host that speaks JSON over HTTP: posted, its text handed on as it arrives,
//! judged (the reply, or why there is none), and asked for again where a wait may mend it. What a
//! wire says of itself is how its stream is put together ([`Streamed`]).

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::failure::{ApiError, code_of, message_of, refused, reported, transient};
use crate::http::{Http, HttpError, Reply};
use crate::reading::Reading;
use crate::retry::{Attempt, after, retried};
use crate::waiting::Wait;

/// What a streamed body comes to, put back together.
#[derive(Debug, Clone, PartialEq)]
pub enum Streamed {
    /// The reply, as the host sends one whole.
    Whole(Value),
    /// The error the host reported midway, and whether words or calls came before it: those were
    /// billed.
    Failed { error: Value, written: bool },
    /// It stopped before it was complete: the connection closed on the way, and this is no reply.
    Cut,
}

/// Where a reply is asked for, and how.
pub struct Asking<'a> {
    pub http: &'a dyn Http,
    pub address: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    /// A streamed body put back together; `None` when it holds no event (it is not a stream).
    pub assembled: fn(&str) -> Option<Streamed>,
    /// Whether a host that is not reached is asked again: a server on the person's own machine is
    /// not, for them to start it.
    pub patient: bool,
    /// How often a request sent and not answered is sent again.
    pub resends: u32,
    /// The first pause before it is asked again (C2: a test's is zero).
    pub pause: Duration,
}

impl Asking<'_> {
    /// The reply to `body` and how long it took, in milliseconds, its text handed to `reading` as
    /// it arrives.
    pub fn answer(
        &self,
        body: &str,
        wait: Wait<'_>,
        reading: &mut Reading<'_>,
    ) -> Result<(Value, u64), ApiError> {
        let started = Instant::now();
        let answer = retried(self.pause, wait, self.resends, || {
            reading.attempt();
            let arrived = &mut |piece: &[u8]| reading.arrived(piece);
            let posted = (self.http).post_reading(self.address, self.headers, body, wait, arrived);
            reading.ended();
            match posted {
                Ok(reply) => self.judged(&reply),
                Err(HttpError::Unanswered(why)) => Attempt::Unanswered(ApiError::Network(why)),
                Err(HttpError::Unsent(why)) => match self.patient {
                    true => Attempt::Again(ApiError::Network(why)),
                    false => Attempt::Done(Err(ApiError::Network(why))),
                },
            }
        })?;
        let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok((answer, millis))
    }

    /// What `reply` is worth: the value in it, a failure said at once, or another try.
    fn judged(&self, reply: &Reply) -> Attempt<Value, ApiError> {
        let body = reply.body.as_str();
        // Streamed, or sent whole (a decision, a refusal, a host that does not stream).
        let whole = serde_json::from_str(body).ok().map(Streamed::Whole);
        let read = whole.or_else(|| (self.assembled)(body));
        // The wait a rate limit or an overload asks for.
        let asked = after(reply.header("retry-after"));
        match (reply.status, read) {
            (200, Some(Streamed::Whole(value))) => match reported(&value) {
                // Some report an upstream's failure inside a 200.
                Some(error) => refused(code_of(error), message_of(error), asked),
                None => Attempt::Done(Ok(value)),
            },
            (200, Some(Streamed::Failed { error, written })) => {
                let (code, message) = (code_of(&error), message_of(&error));
                match written && transient(code) {
                    true => Attempt::Unanswered(ApiError::Http(code, message)),
                    false => refused(code, message, asked),
                }
            }
            (200, Some(Streamed::Cut)) => {
                let why = "the reply ended before it was complete";
                Attempt::Unanswered(ApiError::Network(why.into()))
            }
            // Nothing in it, or a page of a proxy's: no reply, whatever its status says.
            (200, None) => Attempt::Unanswered(ApiError::Invalid("not JSON".into())),
            (status, read) => {
                let error = match &read {
                    Some(Streamed::Whole(value)) => reported(value),
                    Some(Streamed::Failed { error, .. }) => Some(error),
                    Some(Streamed::Cut) | None => None,
                };
                let said = || body.chars().take(300).collect();
                let message = error.map_or_else(said, message_of);
                match status {
                    // 403 is a permission, a guardrail or a moderation flag, not a key refused.
                    401 => Attempt::Done(Err(ApiError::Auth(message))),
                    _ => refused(status, message, asked),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "asking_tests.rs"]
mod tests;
