//! An answer as the model writes it, drawn as the finished one is (`cells::agent`, flowdown), and
//! kept smooth: once a later top-level block has begun, the blocks before it are final, so they
//! are printed into the scrollback for good, a piece at a time; only the last block, still
//! growing, is drawn in the live area, at most once a frame. The pieces printed and the rest
//! printed at the end are the rows the whole answer draws, blank rows between blocks among them:
//! the scrollback ends exactly as an answer said whole leaves it. The text drawn while it grows is
//! mended at its end (`answer/mend.rs`), so an unfinished fence, table or `**bold` does not flash
//! its markup.
//!
//! An answer that ended with controls in it stays in the live area until the person says something
//! next (`answer/worked.rs`).

mod mend;
mod references;
mod skeleton;
mod worked;

pub(crate) use worked::Worked;

use std::time::{Duration, Instant};

use ratatui::text::Line;

use super::markdown;
use super::motion::Motion;
use super::pace::Pace;
use super::screen::Block;
use super::widgets::Widgets;

/// How often the growing block is drawn again at most: the interface's frame.
const FRAME: Duration = super::drawing::FRAME;

/// An answer being written.
#[derive(Default)]
pub(crate) struct Answer {
    /// Its words so far.
    text: String,
    /// They changed since they were last drawn, or must be drawn again (another width, a replay).
    changed: bool,
    /// The frame it was last looked at in, counted as the spinner counts them: it is drawn
    /// only in a frame's first look, the one that turns the spinner.
    drawn_at: Option<u128>,
    /// When frames are counted from where no spinner turns: its first frame.
    first: Option<Instant>,
    /// Where the rows not printed yet begin: the first row of the block that grows, or 0.
    printed: usize,
    /// The rows drawn in the live area: the block still growing.
    live: Vec<Line<'static>>,
    /// Its reply is over: words that come now are another reply's.
    over: bool,
    /// The block printed last goes on, printed in parts: its gaps are printed as its rows, not
    /// left to the screen.
    going_on: bool,
    /// Where the part printed up to is, while its block is the last: the block's index and the
    /// part's. A list made loose draws its rows again apart, so what is printed is found anew.
    part: Option<(usize, usize)>,
    /// How far its words are shown, at a pace (`pace.rs`); `None`: as they come.
    pace: Option<Pace>,
    /// When each row drawn came into view, by its index from the first; `None` after a replay,
    /// when every row is drawn as it is.
    born: Option<Vec<Instant>>,
    /// The line held back at its end: where it starts, and since when.
    waiting: Option<(usize, Instant)>,
}

impl Answer {
    /// An answer whose words are shown at a pace, as a session shows them.
    pub(crate) fn paced() -> Self {
        Self {
            pace: Some(Pace::default()),
            born: Some(vec![]),
            ..Self::default()
        }
    }

    /// More of its words.
    pub(crate) fn more(&mut self, text: &str) {
        self.text.push_str(text);
        self.changed = true;
    }

    /// Its words are void: the request is asked again, and what comes is shown as they were, at a
    /// pace or not. Whether some were printed already, which the scrollback keeps.
    pub(crate) fn again(&mut self) -> bool {
        let printed = self.printed > 0;
        *self = match self.pace {
            Some(_) => Self::paced(),
            None => Self::default(),
        };
        printed
    }

    /// Its reply is over.
    pub(crate) fn over(&mut self) {
        self.over = true;
    }

    pub(crate) fn is_over(&self) -> bool {
        self.over
    }

    /// Its words so far.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// The screen was drawn again from the top (a new width, another view shown and back):
    /// nothing of it is printed now.
    pub(crate) fn replayed(&mut self) {
        self.printed = 0;
        self.born = None;
        self.going_on = false;
        self.part = None;
        self.changed = true;
        self.drawn_at = None;
    }

    /// Drawn again at `width` if its words changed and another frame began since it last was,
    /// frames counted from `beat`, the spinner's start, so it is drawn in the update that turns
    /// the spinner and adds none of its own: the rows of the blocks that became final, to print.
    pub(crate) fn frame(
        &mut self,
        width: usize,
        room: usize,
        now: Instant,
        beat: Option<Instant>,
    ) -> Option<Block> {
        let beat = beat.unwrap_or_else(|| *self.first.get_or_insert(now));
        let frame = now.saturating_duration_since(beat).as_millis() / FRAME.as_millis();
        if self.drawn_at.is_some_and(|at| frame <= at) {
            return None;
        }
        self.drawn_at = Some(frame);
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        let shown = match &mut self.pace {
            Some(pace) => pace.step(&self.text),
            None => self.text.len(),
        };
        // Its words are read while what is kept of the frame is written.
        let text = std::mem::take(&mut self.text);
        let written = references::written(text.get(..shown).unwrap_or_default());
        let drawn = markdown::drawn(&self.mended(written, now), width, &mut Widgets::default());
        let waiting = references::waiting(written);
        // Behind its words, or a line held back whose stand-in may show: drawn again next frame.
        self.changed |= self.pace.is_some_and(|pace| pace.behind(&text)) || self.waiting.is_some();
        self.text = text;
        self.note_born(drawn.rows.len(), now);
        self.printed = self.found(&drawn);
        let last = final_until(&drawn, self.printed, &waiting, room);
        let rows = drawn.rows;
        let mut piece = None;
        if let Some((last, goes_on)) = last.filter(|(last, _)| last.row > self.printed) {
            // After a part, the gap before the next block is the answer's to print.
            let gap = last.parted && self.going_on;
            let end = last.row - usize::from(last.parted && !gap);
            let rows = rows.get(self.printed..end).unwrap_or_default();
            self.going_on = goes_on || gap;
            self.part = goes_on.then(|| (drawn.starts.len() - 1, drawn.parts.len() - 1));
            let going_on = self.going_on;
            piece = (!rows.is_empty()).then(|| Block::from(rows.to_vec()).going_on(going_on));
            self.printed = last.row;
        }
        self.live = rows.get(self.printed..).unwrap_or_default().to_vec();
        piece
    }

    /// Where the rows not printed yet begin in `drawn`: a part found again in the block it was
    /// printed up to, if that is still the last; else where they began.
    fn found(&self, drawn: &markdown::Drawn) -> usize {
        match self.part {
            Some((block, part)) if drawn.starts.len() == block + 1 => {
                drawn.parts.get(part).copied().unwrap_or(self.printed)
            }
            Some(_) | None => self.printed,
        }
    }

    /// `written` mended to be drawn, with a stand-in for a line held back a while (or a
    /// container with nothing in it yet) after it.
    fn mended(&mut self, written: &str, now: Instant) -> String {
        let (mended, held_line) = mend::mend_and_held(written);
        let held = held_line.and_then(|line| {
            let at = written.len() - line.len();
            let before = written.get(..at).unwrap_or_default();
            let kind = skeleton::kind(line).filter(|_| skeleton::apart(before))?;
            Some((at, kind))
        });
        self.waiting = held.map(|(at, _)| match self.waiting {
            Some((was, since)) if was == at => (at, since),
            Some(_) | None => (at, now),
        });
        let late = |since: Instant| now.saturating_duration_since(since) >= skeleton::AFTER;
        match (held, self.waiting) {
            (Some((_, kind)), Some((_, since))) if late(since) => skeleton::marked(&mended, kind),
            _ if skeleton::empty_container(&mended) => skeleton::marked(&mended, ""),
            _ => mended.trim().to_owned(),
        }
    }

    /// The rows drawn are `count`: those new since the last frame came into view `now`.
    fn note_born(&mut self, count: usize, now: Instant) {
        match &mut self.born {
            Some(born) => {
                born.truncate(count);
                born.resize(count, now);
            }
            // Drawn again from the top: nothing came into view.
            None => {
                let before = now.checked_sub(super::motion::FADE).unwrap_or(now);
                self.born = Some(vec![before; count]);
            }
        }
    }

    /// How many of its rows are printed.
    pub(crate) fn printed(&self) -> usize {
        self.printed
    }

    /// The rows drawn in the live area.
    #[cfg(test)]
    pub(crate) fn live(&self) -> &[Line<'static>] {
        &self.live
    }

    /// The rows drawn in the live area as they show `now`: a row new in view coming up from dim,
    /// a stand-in with its light where it moves.
    pub(crate) fn live_at(&self, now: Instant, motion: Motion) -> Vec<Line<'static>> {
        let born = self.born.as_deref().unwrap_or_default();
        let mut rows: Vec<Line<'static>> = (self.live.iter().enumerate())
            .map(|(at, row)| {
                let age = born
                    .get(self.printed + at)
                    .map_or(super::motion::FADE, |born| {
                        now.saturating_duration_since(*born)
                    });
                motion.faded(row.clone(), age)
            })
            .collect();
        let first = born.first().copied().unwrap_or(now);
        let since = self.waiting.map_or(first, |(_, since)| since);
        skeleton::drawn(&mut rows, since, now, motion);
        rows
    }

    /// It ended as `said`, at `width`: the block the transcript keeps ([`Block::kept`]), and what
    /// is left to print of it, after what was printed as it grew.
    #[cfg(test)]
    pub(crate) fn end(self, said: String, width: usize) -> (Block, Option<Block>) {
        let drawn = markdown::drawn(said.trim(), width, &mut Widgets::default());
        self.end_with(said, drawn)
    }

    /// Like [`Self::end`], reusing an already-rendered `drawn` pass so final answers are parsed
    /// once instead of three times.
    pub(crate) fn end_with(self, said: String, drawn: markdown::Drawn) -> (Block, Option<Block>) {
        let printed = self.found(&drawn);
        let lines = drawn.rows;
        let rest = lines.get(printed..).unwrap_or_default();
        let whole = Block {
            lines: vec![],
            chain: None,
            draw: Some(std::sync::Arc::new(move |width| {
                super::cells::agent(&said, width)
            })),
            goes_on: false,
        };
        let rest = match printed {
            0 => Some(Block::from(lines)),
            // A block printed in parts ends here, and the gap after it with it.
            _ => (!rest.is_empty() || self.going_on).then(|| Block::from(rest.to_vec())),
        };
        (whole, rest)
    }
}

/// Where the rows that may still change begin. Scans only from `from` onward and inspects span
/// contents directly without allocating a `String` per row when no waiting marker spans across
/// styled boundaries.
fn final_until(
    drawn: &markdown::Drawn,
    from: usize,
    waiting: &[String],
    room: usize,
) -> Option<(markdown::Start, bool)> {
    let (rows, starts) = (&drawn.rows, &drawn.starts);
    let named = |row: &Line<'_>| {
        if row.spans.len() == 1 {
            let text = row.spans[0].content.as_ref();
            return text.contains("[^")
                || waiting.iter().any(|shown| text.contains(shown.as_str()));
        }
        if row.spans.iter().any(|span| {
            let text = span.content.as_ref();
            text.contains("[^") || waiting.iter().any(|shown| text.contains(shown.as_str()))
        }) {
            return true;
        }
        // Only join multi-span rows if a `[` character is present at all.
        if !row.spans.iter().any(|span| span.content.contains('[')) {
            return false;
        }
        let text: String = row.spans.iter().map(|span| span.content.as_ref()).collect();
        text.contains("[^") || waiting.iter().any(|shown| text.contains(shown.as_str()))
    };
    let last = starts.last().copied();
    let start_at = from.min(rows.len());
    let held = rows
        .get(start_at..)
        .and_then(|slice| slice.iter().position(named))
        .map(|offset| start_at + offset);
    let held = held.and_then(|at| starts.iter().rev().find(|start| start.row <= at).copied());
    // Held, but no more than the live area holds: past it, the rows would be cut off unseen.
    let until = held.filter(|held| rows.len() - held.row <= room).or(last);
    if let Some(component) = drawn.held {
        let until = until.filter(|until| until.row < component.row);
        return Some((until.unwrap_or(component), false));
    }
    let until = until?;
    let tall = Some(until) == last && rows.len() - until.row > room;
    match drawn.parts.last() {
        Some(&part) if tall && part > until.row && part < rows.len() => Some((
            markdown::Start {
                row: part,
                parted: false,
            },
            true,
        )),
        _ => Some((until, false)),
    }
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
