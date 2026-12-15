//! An HTTP exchange read as it arrives, for a caller that acts on each part of an answer (an MCP
//! server's endpoint, through the app's port): any method, never redirected (a redirect is an
//! answer to judge, not a place to go), its time the deadline's. The status and headers are
//! handed on first, then each piece of the body as it is read, until the reader stops.

use std::time::Instant;

use crate::http::{BODY_LIMIT, HttpError, OUT_OF_TIME, Web, sent_or_not};

/// What a request asks of its address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Get,
    Post,
    Delete,
}

/// A part of an answer, in the order it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    /// The request's body went out whole, before any answer.
    Sent,
    /// The status and the headers (names in lower case).
    Head {
        status: u16,
        headers: &'a [(String, String)],
    },
    /// What the body holds next.
    Bytes(&'a [u8]),
}

impl Web {
    /// `verb` to `address` with `headers` (and `body`, for a POST), given up at `deadline`; each
    /// part of the answer handed to `each` as it is read, while `each` returns true. `Ok` once the
    /// answer ended or `each` stopped reading it.
    pub fn exchange(
        &self,
        verb: Verb,
        address: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        deadline: Instant,
        each: &mut dyn FnMut(Piece<'_>) -> bool,
    ) -> Result<(), HttpError> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(HttpError::Unsent(OUT_OF_TIME.into()));
        }
        let timeout = Some(left.min(self.timeout));
        let sent = match verb {
            Verb::Post => {
                // Its length said, the body is framed as it is, read from what tells when it went.
                let length = body.len().to_string();
                let request =
                    with(self.agent.post(address), headers).header("Content-Length", &length);
                let request = (request.config())
                    .timeout_global(timeout)
                    .max_redirects(0)
                    .build();
                let mut telling = Telling {
                    body,
                    at: 0,
                    each: &mut *each,
                };
                if body.is_empty() {
                    (telling.each)(Piece::Sent);
                }
                request.send(ureq::SendBody::from_reader(&mut telling))
            }
            Verb::Get | Verb::Delete => {
                let request = match verb {
                    Verb::Delete => self.agent.delete(address),
                    Verb::Get | Verb::Post => self.agent.get(address),
                };
                let request = with(request, headers);
                let request = (request.config())
                    .timeout_global(timeout)
                    .max_redirects(0)
                    .build();
                request.call()
            }
        };
        let mut response = sent.map_err(|error| sent_or_not(&error))?;
        let headers: Vec<_> = (response.headers().iter())
            // A value that is not visible ASCII is handed on as it reads, for the reader to judge:
            // dropped, a header the reader must check could slip past it.
            .map(|(name, value)| {
                let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                (name.as_str().to_ascii_lowercase(), value)
            })
            .collect();
        let status = response.status().as_u16();
        if !each(Piece::Head {
            status,
            headers: &headers,
        }) {
            return Ok(());
        }
        let mut reader = (response.body_mut().with_config().limit(BODY_LIMIT)).reader();
        let mut piece = [0_u8; 16 << 10];
        loop {
            // A read returns what has come, so each piece is handed on as the server writes it.
            let read = match std::io::Read::read(&mut reader, &mut piece) {
                Ok(0) => return Ok(()),
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    let why = format!("the answer was not read: {error}");
                    return Err(HttpError::Unanswered(why));
                }
            };
            if !each(Piece::Bytes(piece.get(..read).unwrap_or_default())) {
                return Ok(());
            }
        }
    }
}

/// `request` with `headers`, each as it is given.
/// A request's body handed to the client a piece at a time, which tells the reader once the last
/// piece is handed: the client writes each at once, so the request is then out whole, or will be
/// in a moment, before any answer.
struct Telling<'b, 'e> {
    body: &'b [u8],
    at: usize,
    each: &'e mut dyn FnMut(Piece<'_>) -> bool,
}

impl std::io::Read for Telling<'_, '_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let rest = self.body.get(self.at..).unwrap_or_default();
        let size = rest.len().min(into.len());
        if let (Some(into), Some(from)) = (into.get_mut(..size), rest.get(..size)) {
            into.copy_from_slice(from);
        }
        self.at += size;
        if size > 0 && self.at == self.body.len() {
            (self.each)(Piece::Sent);
        }
        Ok(size)
    }
}

fn with<B>(request: ureq::RequestBuilder<B>, headers: &[(&str, &str)]) -> ureq::RequestBuilder<B> {
    (headers.iter()).fold(request, |request, (name, value)| {
        request.header(*name, *value)
    })
}

#[cfg(test)]
#[path = "exchange_tests.rs"]
mod tests;
