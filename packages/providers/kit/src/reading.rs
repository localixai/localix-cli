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
const EVERY: Duration = Duration::from_millis(40);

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
    held: Held<'a>,
    feed: Feed,
}

/// Text come and not yet gone on.
struct Held<'a> {
    /// Where it goes; `None`: nobody reads it, and no event is parsed.
    to: Option<&'a dyn Fn(Piece<'_>)>,
    /// How often it goes on at most.
    every: Duration,
    text: String,
    /// Whether it is the reasoning's.
    thought: bool,
    /// When text last went on.
    last: Option<Instant>,
    /// Some text of this attempt went on.
    gave: bool,
}

impl Held<'_> {
    /// What is held goes on, if anything is.
    fn send(&mut self) {
        let Some(to) = self.to.filter(|_| !self.text.is_empty()) else {
            return;
        };
        to(match self.thought {
            true => Piece::Thought(&self.text),
            false => Piece::More(&self.text),
        });
        self.text.clear();
        self.last = Some(Instant::now());
        self.gave = true;
    }
}

impl<'a> Reading<'a> {
    /// Each event's `text` handed on `to` its reader.
    pub fn new(text: fn(&Value) -> Option<Said<'_>>, to: &'a dyn Fn(Piece<'_>)) -> Self {
        let mut reading = Reading::none();
        reading.text = text;
        reading.held.to = Some(to);
        reading
    }

    /// A reply nobody reads as it arrives: a decision, a key's exchange.
    #[must_use]
    pub fn none() -> Self {
        Self {
            text: |_| None,
            held: Held {
                to: None,
                every: EVERY,
                text: String::new(),
                thought: false,
                last: None,
                gave: false,
            },
            feed: Feed::default(),
        }
    }

    /// An attempt begins: what an earlier one handed on is void, and said so.
    pub fn attempt(&mut self) {
        if let (Some(to), true) = (self.held.to, self.held.gave) {
            to(Piece::Again);
        }
        self.held.gave = false;
        self.held.text.clear();
        self.feed = Feed::default();
    }

    /// Bytes of the body, as they came.
    pub fn arrived(&mut self, bytes: &[u8]) {
        if self.held.to.is_none() {
            return;
        }
        let held = &mut self.held;
        self.feed.push(bytes, |event| {
            let mut due = held.last.is_none_or(|last| last.elapsed() >= held.every);
            if let Some(said) = (self.text)(&event) {
                let (more, thought) = match said {
                    Said::Words(more) => (more, false),
                    Said::Thought(more) => (more, true),
                };
                // The other kind begins: what is held of the one before goes on first.
                if thought != held.thought && !held.text.is_empty() {
                    held.send();
                    due = true;
                }
                held.thought = thought;
                held.text.push_str(more);
            }
            if due {
                held.send();
            }
        });
    }

    /// The body ended: what is held goes on.
    pub fn ended(&mut self) {
        self.held.send();
    }
}

#[cfg(test)]
#[path = "reading_tests.rs"]
mod tests;
