//! The web port: one HTTP exchange a tool makes (an editor's MCP server over Streamable HTTP,
//! ARCHITECTURE.md B1), carried by whoever composes the tools on its own client, so a tool holds
//! no network stack (A7) and its tests fake the network. The answer reaches the tool in parts as
//! it is read, and the tool may stop reading after any of them.

use std::time::Instant;

/// What a request asks of its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Delete,
}

/// One request: sent once, never redirected, given up at `deadline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request<'a> {
    pub method: Method,
    pub address: &'a str,
    pub headers: &'a [(&'a str, &'a str)],
    /// Sent as it is; empty for none.
    pub body: &'a [u8],
    pub deadline: Instant,
    /// The longest event of an event stream the caller takes, in bytes: one past it (or a line
    /// of the stream past it) breaks the answer off, before it is held whole.
    pub limit: usize,
}

/// A part of an answer, in the order it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part<'a> {
    /// The request went out whole, before any answer: the server has it, or will in a moment.
    Sent,
    /// Its status and headers (names in lower case), before any of its body.
    Head {
        status: u16,
        headers: &'a [(String, String)],
    },
    /// A piece of a body that is not an event stream.
    Body(&'a [u8]),
    /// The data of one event of an event stream (`text/event-stream`), once the event ended; an
    /// event with no data is not handed on, though its id counts.
    Event(&'a str),
    /// The event stream's end, as the server closed it: the id of its last event and the time it
    /// asked a client to wait before it reconnects, to resume it from.
    Closed {
        last_id: Option<&'a str>,
        retry_ms: Option<u64>,
    },
}

/// Why an exchange came to nothing, as the tool acts on it: whether the server may have read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebError {
    /// It did not go out (no such host, refused, an address that is not one, its time gone
    /// before it): the server never read it.
    Unsent(String),
    /// It went out and its answer broke off (the time ran out, the connection broke, a body past
    /// its bound): the server may have acted on it.
    Unanswered(String),
}

impl std::fmt::Display for WebError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsent(why) | Self::Unanswered(why) => f.write_str(why),
        }
    }
}

pub trait Web: Send + Sync {
    /// Sends `request` and hands each part of its answer to `sink` as it is read, for as long as
    /// `sink` returns true; `Ok` once the answer ended or `sink` stopped reading it.
    fn exchange(
        &self,
        request: &Request<'_>,
        sink: &mut dyn FnMut(Part<'_>) -> bool,
    ) -> Result<(), WebError>;
}
