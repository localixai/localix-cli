//! The web port (`contracts::web`) on the provider kit's client, for an editor's MCP server over
//! Streamable HTTP (ARCHITECTURE.md B1): the OS's own TLS (A7), no redirect followed, each
//! request given its deadline. An event stream's body is read into its events here, by the kit's
//! reader of server-sent events, held to the caller's limit and resumed from the event its
//! request names (`Last-Event-ID`); any other body is handed on as it comes.

use std::time::Duration;

use contracts::web::{Method, Part, Request, Web, WebError};
use provider_kit::exchange::{Piece, Verb};
use provider_kit::http::HttpError;
use provider_kit::sse::Feed;

use crate::compose::APP;

/// The longest any one request may take, whatever its deadline: each is held to its own.
const LONGEST: Duration = Duration::from_secs(600);

/// [`Web`] for the MCP servers a session reaches over HTTP: one client, its connections kept.
pub struct Mcp(provider_kit::http::Web);

impl Mcp {
    #[must_use]
    pub fn new() -> Self {
        Self(provider_kit::http::Web::new(APP, LONGEST))
    }
}

impl Default for Mcp {
    fn default() -> Self {
        Self::new()
    }
}

impl Web for Mcp {
    fn exchange(
        &self,
        request: &Request<'_>,
        sink: &mut dyn FnMut(Part<'_>) -> bool,
    ) -> Result<(), WebError> {
        let verb = match request.method {
            Method::Get => Verb::Get,
            Method::Post => Verb::Post,
            Method::Delete => Verb::Delete,
        };
        // The events of a body the server says is an event stream; none for any other. A stream
        // resumed keeps the id it resumed from until it names another.
        let resumed = (request.headers.iter())
            .find(|(name, _)| name.eq_ignore_ascii_case("last-event-id"))
            .map(|(_, id)| *id);
        let mut feed: Option<Feed> = None;
        let mut reading = true;
        let read = self.0.exchange(
            verb,
            request.address,
            request.headers,
            request.body,
            request.deadline,
            &mut |piece| {
                match piece {
                    Piece::Sent => reading = sink(Part::Sent),
                    Piece::Head { status, headers } => {
                        let bounded = || Feed::bounded(request.limit);
                        let opened = || resumed.map_or_else(bounded, |id| bounded().resuming(id));
                        // An answer's event stream comes with 200 alone: any other body is
                        // handed on as it is, for the caller to judge.
                        feed = (status == 200 && streamed(headers)).then(opened);
                        reading = sink(Part::Head { status, headers });
                    }
                    Piece::Bytes(bytes) => match feed.as_mut() {
                        Some(feed) => {
                            feed.push_text(bytes, |text| {
                                reading = reading && sink(Part::Event(text));
                            });
                            reading = reading && !feed.overflowed();
                        }
                        None => reading = sink(Part::Body(bytes)),
                    },
                }
                reading
            },
        );
        if feed.as_ref().is_some_and(Feed::overflowed) {
            return Err(WebError::Unanswered(format!(
                "an event of the stream went past {} bytes",
                request.limit
            )));
        }
        // A stream stopped, cleanly or broken off, says where it stopped: a client resumes it
        // from there.
        if let (Some(feed), true) = (&feed, reading) {
            sink(Part::Closed {
                last_id: feed.last_id(),
                retry_ms: feed.retry(),
            });
        }
        read.map_err(|error| match error {
            HttpError::Unsent(why) => WebError::Unsent(why),
            HttpError::Unanswered(why) => WebError::Unanswered(why),
        })
    }
}

/// Whether the head says the body is an event stream (`text/event-stream`, its parameters aside),
/// and says nothing else: a head that names two types says no one thing.
fn streamed(headers: &[(String, String)]) -> bool {
    let mut kinds = (headers.iter()).filter(|(name, _)| name == "content-type");
    match (kinds.next(), kinds.next()) {
        (Some((_, value)), None) => {
            let kind = value.split(';').next().unwrap_or_default().trim();
            kind.eq_ignore_ascii_case("text/event-stream")
        }
        (None, _) | (Some(_), Some(_)) => false,
    }
}

#[cfg(test)]
#[path = "web_tests.rs"]
mod tests;
