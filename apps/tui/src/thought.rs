//! What the model says of its reasoning (`Writing::Thought`), shown while it thinks and kept in
//! the transcript after: a heading, `Thinking` with a light passing over it and how long, then
//! its words, dim and slanted, set in under the heading. Folded (the default), the live area shows
//! its latest rows and the transcript only the heading with its first line; open, both show all of
//! it. Ctrl+O folds or opens every thought at once, and what every call printed (`tool_cell.rs`),
//! the transcript printed again to match. Its words come at the answer's pace (`pace.rs`). It is
//! never kept with the session.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::cells::clock;
use super::markdown;
use super::motion::Motion;
use super::pace::Pace;
use super::screen::Block;
use super::style;
use super::tool_cell::Fold;
use super::wrap::{cut, is_blank};

/// How the thoughts show, and what the calls printed: folded or open, shared with the blocks the
/// transcript keeps.
#[derive(Clone, Debug, Default)]
pub(crate) struct Open(Arc<AtomicBool>);

impl Open {
    pub(crate) fn is_open(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// The same, of what a call printed.
    pub(crate) fn fold(&self) -> Fold {
        match self.is_open() {
            true => Fold::Open,
            false => Fold::Folded,
        }
    }

    /// Folded becomes open and open folded.
    pub(crate) fn toggle(&self) {
        self.0.fetch_xor(true, Ordering::Relaxed);
    }
}

/// The rows a folded thought shows in the live area.
const FOLDED: usize = 2;
/// The columns its words are set in by.
const INDENT: usize = 2;

/// A thought as the model writes it.
pub(crate) struct Thought {
    text: String,
    began: Instant,
    pace: Pace,
    /// The part of the text shown, and the frame it was last moved on in.
    shown: usize,
    stepped: Option<u128>,
    /// The last rows of that part drawn, and for which width, room and open state: kept, as the
    /// interface looks far more often than it moves on.
    words: Vec<Line<'static>>,
    size: (usize, usize, bool),
}

impl Thought {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            text: String::new(),
            began: now,
            pace: Pace::default(),
            shown: 0,
            stepped: None,
            words: vec![],
            size: (0, 0, false),
        }
    }

    /// More of its words.
    pub(crate) fn more(&mut self, text: &str) {
        self.text.push_str(text);
    }

    /// Its words shown a frame further, once a frame at most, drawn at `width`: when folded, only
    /// the last `FOLDED` rows of a bounded tail are rendered.
    pub(crate) fn frame(&mut self, now: Instant, width: usize, room: usize, open: bool) {
        let was = (self.shown, self.size);
        let frame = now.saturating_duration_since(self.began).as_millis()
            / super::drawing::FRAME.as_millis();
        if self.stepped.is_none_or(|at| frame > at) {
            self.stepped = Some(frame);
            self.shown = self.pace.step(&self.text);
        }
        let least = if open { room } else { FOLDED };
        self.size = (width, least, open);
        if was != (self.shown, self.size) {
            let shown = self.text.get(..self.shown).unwrap_or_default();
            let slice = if !open
                && shown.len() > 8192
                && !shown.contains("```")
                && !shown.contains("~~~")
            {
                let mut start = shown.len() - 8192;
                while start < shown.len() && !shown.is_char_boundary(start) {
                    start += 1;
                }
                let tail = shown.get(start..).unwrap_or(shown);
                tail.find("\n\n")
                    .and_then(|at| tail.get(at + 2..))
                    .unwrap_or(tail)
            } else {
                shown
            };
            self.words = said(slice, width, least);
        }
    }

    /// The rows the live area draws of it, at most `room`: its words as the last frame left them.
    pub(crate) fn live(
        &self,
        open: &Open,
        room: usize,
        now: Instant,
        motion: Motion,
    ) -> Vec<Line<'static>> {
        let took = clock(now.saturating_duration_since(self.began).as_secs());
        let toggle = if open.is_open() { "fold" } else { "open" };
        let mut head = vec![Span::styled("✻ ", style::dim())];
        head.extend(motion.shimmer("Thinking", Style::new(), self.began, now));
        head.push(Span::styled(
            format!(" ({took} · ctrl+o to {toggle})"),
            style::dim(),
        ));
        let words = &self.words;
        let mut rows = vec![Line::from(head)];
        if open.is_open() {
            let keep = room.saturating_sub(1);
            rows.extend(words.iter().skip(words.len().saturating_sub(keep)).cloned());
            return rows;
        }
        // Folded: its latest rows of words, the blank ones between paragraphs left out.
        let worded = words.iter().filter(|row| !is_blank(row));
        let mut latest: Vec<Line<'static>> = worded.rev().take(FOLDED).cloned().collect();
        latest.reverse();
        rows.extend(latest);
        rows
    }

    /// The block the transcript keeps of it, ended at `now`; none when it said nothing.
    pub(crate) fn block(self, now: Instant, width: usize, open: Open) -> Option<Block> {
        if self.text.trim().is_empty() {
            return None;
        }
        let took = now
            .saturating_duration_since(self.began)
            .max(Duration::from_secs(1));
        let (text, took) = (Arc::<str>::from(self.text), clock(took.as_secs()));
        Some(Block::drawn(width, move |width| {
            kept(&text, &took, width, &open)
        }))
    }
}

/// The rows of a thought kept in the transcript: its heading, and its words when open.
fn kept(text: &str, took: &str, width: usize, open: &Open) -> Vec<Line<'static>> {
    let heading = format!("✻ Thought for {took}");
    if open.is_open() {
        let mut rows = vec![Line::from(Span::styled(heading, style::dim()))];
        rows.extend(said(text, width, usize::MAX));
        return rows;
    }
    let first = text
        .lines()
        .map(plain)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let first = crate::printable::printable(&first);
    let room = width.saturating_sub(super::wrap::width(&heading) + 3);
    let line = format!("{heading} · {}", cut(&first, room));
    vec![Line::from(Span::styled(line, style::dim()))]
}

/// Its words drawn as an answer's are, dim and slanted, set in under the heading: `least` rows of
/// them from the end, or more.
fn said(text: &str, width: usize, least: usize) -> Vec<Line<'static>> {
    let quiet = Style::new().add_modifier(Modifier::DIM | Modifier::ITALIC);
    let rows = markdown::latest(text.trim(), width.saturating_sub(INDENT).max(8), least);
    rows.into_iter()
        .map(|row| {
            let mut spans = vec![Span::raw(" ".repeat(INDENT))];
            spans.extend(row.spans.into_iter().map(|span| {
                let style = span.style.patch(quiet);
                span.style(style)
            }));
            Line::from(spans)
        })
        .collect()
}

/// A line of the words without the marks that make it a heading or strong.
fn plain(line: &str) -> String {
    line.trim()
        .trim_start_matches('#')
        .replace("**", "")
        .trim()
        .to_owned()
}

#[cfg(test)]
#[path = "thought_tests.rs"]
mod tests;
