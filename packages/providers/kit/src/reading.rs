//! A streamed reply's text handed on as it arrives, for the person to read while the model
//! writes: each event's text as the provider's wire puts it, gathered so that a burst of small
//! pieces goes on as one (a piece at most every [`EVERY`], the first at once, what is held sent
//! with the next event of any kind, or at the body's end), and a request asked again after some
//! of its text went on says so first, so nothing is shown twice.

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::sse::Feed;

/// How often text goes on at most: half the interface's frame, so each frame has what came.
pub const EVERY: Duration = Duration::from_millis(40);

/// What goes on to whoever reads the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    /// More of the text, after what came before.
    More(&'a str),
    /// What went on of this request's reply is void: it is asked again.
    Again,
}

/// A request's reply read as it arrives, across its attempts.
pub struct Reading<'a> {
    /// An event's text, as the provider's wire carries it; `None` for any other event.
    text: fn(&Value) -> Option<&str>,
    /// Where it goes; `None`: nobody reads it, and no event is parsed.
    to: Option<&'a dyn Fn(Piece<'_>)>,
    every: Duration,
    feed: Feed,
    /// Text come and not yet gone on.
    held: String,
    /// When text last went on.
    last: Option<Instant>,
    /// Some text of this attempt went on.
    gave: bool,
}

impl<'a> Reading<'a> {
    /// Each event's `text` handed on `to` its reader.
    pub fn new(text: fn(&Value) -> Option<&str>, to: &'a dyn Fn(Piece<'_>)) -> Self {
        Self {
            text,
            to: Some(to),
            ..Self::none()
        }
    }

    /// A reply nobody reads as it arrives: a decision, a key's exchange.
    #[must_use]
    pub fn none() -> Self {
        Self {
            text: |_| None,
            to: None,
            every: EVERY,
            feed: Feed::default(),
            held: String::new(),
            last: None,
            gave: false,
        }
    }

    /// The same, text going on at most every `every` (C2: a test's own).
    #[must_use]
    pub fn every(self, every: Duration) -> Self {
        Self { every, ..self }
    }

    /// An attempt begins: what an earlier one handed on is void, and said so.
    pub fn attempt(&mut self) {
        if let (Some(to), true) = (self.to, self.gave) {
            to(Piece::Again);
        }
        self.gave = false;
        self.held.clear();
        self.feed = Feed::default();
    }

    /// Bytes of the body, as they came.
    pub fn arrived(&mut self, bytes: &[u8]) {
        let Some(to) = self.to else {
            return;
        };
        let (text, every) = (self.text, self.every);
        let (held, last, gave) = (&mut self.held, &mut self.last, &mut self.gave);
        self.feed.push(bytes, |event| {
            if let Some(more) = text(&event) {
                held.push_str(more);
            }
            let now = Instant::now();
            let due = last.is_none_or(|last| now.duration_since(last) >= every);
            if !held.is_empty() && due {
                to(Piece::More(held));
                held.clear();
                *last = Some(now);
                *gave = true;
            }
        });
    }

    /// The body ended: what is held goes on.
    pub fn ended(&mut self) {
        if let (Some(to), false) = (self.to, self.held.is_empty()) {
            to(Piece::More(&self.held));
            self.held.clear();
            self.last = Some(Instant::now());
            self.gave = true;
        }
    }
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
