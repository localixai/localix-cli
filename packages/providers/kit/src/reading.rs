//! A streamed reply's text handed on as it arrives, for the person to read while the model
//! writes: each event's text as the provider's wire puts it, its answer's words or the summary of
//! its reasoning, gathered so that a burst of small pieces goes on as one (a piece at most every
//! [`EVERY`], the first at once, what is held sent with the next event of any kind, at once when
//! the other kind begins, or at the body's end), and a request asked again after some of its text
//! went on says so first, so nothing is shown twice.

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::sse::Feed;

/// How often text goes on at most: half the interface's frame, so each frame has what came.
pub const EVERY: Duration = Duration::from_millis(40);

/// What an event of the wire says, as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said<'a> {
    /// More of the answer's words.
    Words(&'a str),
    /// More of what the model says of its reasoning: a summary the host gives, never sealed.
    Thought(&'a str),
}

/// What goes on to whoever reads the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    /// More of the text, after what came before.
    More(&'a str),
    /// More of the reasoning's summary, after what came before.
    Thought(&'a str),
    /// What went on of this request's reply is void: it is asked again.
    Again,
}

/// A request's reply read as it arrives, across its attempts.
pub struct Reading<'a> {
    /// An event's text, as the provider's wire carries it; `None` for any other event.
    text: fn(&Value) -> Option<Said<'_>>,
    /// Where it goes; `None`: nobody reads it, and no event is parsed.
    to: Option<&'a dyn Fn(Piece<'_>)>,
    every: Duration,
    feed: Feed,
    /// Text come and not yet gone on, and whether it is the reasoning's.
    held: String,
    thought: bool,
    /// When text last went on.
    last: Option<Instant>,
    /// Some text of this attempt went on.
    gave: bool,
}

impl<'a> Reading<'a> {
    /// Each event's `text` handed on `to` its reader.
    pub fn new(text: fn(&Value) -> Option<Said<'_>>, to: &'a dyn Fn(Piece<'_>)) -> Self {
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
            thought: false,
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
        let (held, thought) = (&mut self.held, &mut self.thought);
        let (last, gave) = (&mut self.last, &mut self.gave);
        self.feed.push(bytes, |event| {
            let said = text(&event);
            let now = Instant::now();
            let mut due = last.is_none_or(|last| now.duration_since(last) >= every);
            if let Some(said) = said {
                let (more, of_thought) = match said {
                    Said::Words(more) => (more, false),
                    Said::Thought(more) => (more, true),
                };
                // The other kind begins: what is held of the one before goes on first.
                if of_thought != *thought && !held.is_empty() {
                    to(piece(held, *thought));
                    held.clear();
                    due = true;
                }
                *thought = of_thought;
                held.push_str(more);
            }
            if !held.is_empty() && due {
                to(piece(held, *thought));
                held.clear();
                *last = Some(now);
                *gave = true;
            }
        });
    }

    /// The body ended: what is held goes on.
    pub fn ended(&mut self) {
        if let (Some(to), false) = (self.to, self.held.is_empty()) {
            to(piece(&self.held, self.thought));
            self.held.clear();
            self.last = Some(Instant::now());
            self.gave = true;
        }
    }
}

/// `text` as the piece of its kind.
fn piece(text: &str, thought: bool) -> Piece<'_> {
    if thought {
        Piece::Thought(text)
    } else {
        Piece::More(text)
    }
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
