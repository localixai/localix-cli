//! A request's answer as it is read: its status and type judged by what was sent (a POST is
//! answered with JSON or an event stream, a resumed stream with a stream), its one message read,
//! the server's own requests in a stream answered, and the session's id taken from the handshake's
//! answer alone, once its result is.

use std::sync::mpsc::SyncSender;

use contracts::web::{Method, Part};
use serde_json::Value;

use super::Agreed;
use super::halt::{Sending, Went};
use super::worker::Job;
use crate::mcp::peer::{BUSY, In};
use crate::mcp::process::MAX_FRAME;
use crate::mcp::spec;

pub(super) struct Reading<'j> {
    job: &'j Job,
    agreed: &'j Agreed,
    id: u64,
    answer: &'j SyncSender<In>,
    opening: bool,
    method: Method,
    /// The request on its way, until the server took it or began its answer.
    sending: Sending<'j>,
    pub(super) failure: Option<&'static str>,
    pub(super) answered: bool,
    form: Form,
    /// Where the stream stopped, once it did.
    pub(super) closed: Option<Closed>,
    /// The session's id the handshake's answer offered, taken once its result is.
    offered: Option<String>,
}

/// How the answer comes, once its head said.
enum Form {
    Unread,
    /// One JSON body, read whole.
    Body(Vec<u8>),
    Stream,
}

/// Where a stream stopped: the event to resume it from, and the wait it asked for first.
pub(super) struct Closed {
    pub(super) last_id: Option<String>,
    pub(super) retry: Option<u64>,
}

impl<'j> Reading<'j> {
    pub(super) const fn new(
        job: &'j Job,
        agreed: &'j Agreed,
        id: u64,
        answer: &'j SyncSender<In>,
        opening: bool,
        method: Method,
        sending: Sending<'j>,
    ) -> Self {
        Self {
            job,
            agreed,
            id,
            answer,
            opening,
            method,
            sending,
            failure: None,
            answered: false,
            form: Form::Unread,
            closed: None,
            offered: None,
        }
    }

    /// `part` taken in; whether to read on.
    pub(super) fn take(&mut self, part: Part<'_>) -> bool {
        match part {
            // The request went out whole: a cancellation may follow it now.
            Part::Sent => {
                self.sending.arrived();
                self.job.halt.went(Went::Out);
            }
            Part::Head { status, headers } => {
                self.sending.arrived();
                self.job.halt.went(Went::Out);
                self.head(status, headers);
            }
            Part::Body(bytes) => match &mut self.form {
                Form::Body(body) if body.len() + bytes.len() <= MAX_FRAME => {
                    body.extend_from_slice(bytes);
                }
                Form::Body(_) => self.failure = Some("MCP answer is too large"),
                Form::Unread | Form::Stream => self.failure = Some("invalid MCP answer"),
            },
            Part::Event(text) => match serde_json::from_str(text) {
                Ok(message) => self.message(message),
                Err(_) => self.failure = Some("invalid MCP event"),
            },
            Part::Closed { last_id, retry_ms } => {
                self.closed = Some(Closed {
                    last_id: last_id.map(str::to_owned),
                    retry: retry_ms,
                });
            }
        }
        self.failure.is_none() && !self.answered && !self.job.halt.halted()
    }

    fn head(&mut self, status: u16, headers: &[(String, String)]) {
        // A head that names two types says no one thing.
        let mut kinds = (headers.iter()).filter(|(name, _)| name == "content-type");
        let kind = match (kinds.next(), kinds.next()) {
            (Some((_, value)), None) => {
                let kind = value.split(';').next().unwrap_or_default();
                kind.trim().to_ascii_lowercase()
            }
            (None, _) | (Some(_), Some(_)) => String::new(),
        };
        let post = self.method == Method::Post;
        self.failure = match (status, kind.as_str()) {
            (200, "text/event-stream") => {
                self.form = Form::Stream;
                None
            }
            (200, "application/json") if post => {
                self.form = Form::Body(Vec::new());
                None
            }
            (202, _) if post => Some("MCP server took a request without answering it"),
            (405, _) if !post => Some("MCP server does not let its stream be resumed"),
            (404, _) if self.agreed.session.is_some() => {
                self.job.shared.expire();
                Some("MCP session expired")
            }
            (401 | 403, _) => Some("MCP server refused access"),
            (429, _) => Some(BUSY),
            (400..=499, _) => Some("MCP server refused the request"),
            (500..=599, _) => Some("MCP server failed the request"),
            (200, _) => Some("MCP server answered in a type it may not"),
            _ => Some("MCP server answered with an unexpected status"),
        };
        if self.failure.is_some() || !self.opening {
            return;
        }
        // The session's id comes with the handshake's answer, once, and is all visible ASCII.
        let mut offered = (headers.iter()).filter(|(name, _)| name == "mcp-session-id");
        match (offered.next(), offered.next()) {
            (None, _) => {}
            (Some(_), Some(_)) => self.failure = Some("ambiguous MCP session id"),
            (Some((_, id)), None) => {
                if id.is_empty() || !id.bytes().all(|byte| (0x21..=0x7e).contains(&byte)) {
                    self.failure = Some("invalid MCP session id");
                } else {
                    self.offered = Some(id.clone());
                }
            }
        }
    }

    /// Whether the answer is an event stream.
    pub(super) const fn streamed(&self) -> bool {
        matches!(self.form, Form::Stream)
    }

    /// A JSON body read whole, once the answer ended: the one message it holds.
    pub(super) fn finish(&mut self) {
        let Form::Body(body) = &mut self.form else {
            return;
        };
        if self.failure.is_some() || self.answered {
            return;
        }
        let body = String::from_utf8(std::mem::take(body)).unwrap_or_default();
        match serde_json::from_str(&body) {
            Ok(message) => self.message(message),
            Err(_) => self.failure = Some("invalid MCP answer"),
        }
    }

    fn message(&mut self, message: Value) {
        if message["jsonrpc"] != "2.0" {
            self.failure = Some("invalid MCP message");
            return;
        }
        match (message.get("method"), message.get("id")) {
            (Some(method), Some(id)) => {
                if let Some(frame) = spec::reply(method, id) {
                    self.failure = self.job.reply(&frame).err();
                }
            }
            // A notification: none is used yet.
            (Some(_), None) => {}
            (None, _) if message["id"] == self.id => {
                self.answered = true;
                if let (Some(id), true) = (self.offered.take(), message.get("result").is_some()) {
                    crate::lock(&self.job.shared.agreed).session = Some(id);
                }
                let _ = self.answer.try_send(In::Answer(message));
            }
            // An answer to no request of this exchange's.
            (None, _) => {}
        }
    }
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
