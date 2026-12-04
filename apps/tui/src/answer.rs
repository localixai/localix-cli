//! An answer as the model writes it, drawn as the finished one is (`cells::agent`, flowdown), and
//! kept smooth: once a later top-level block has begun, the blocks before it are final, so they
//! are printed into the scrollback for good, a piece at a time; only the last block, still
//! growing, is drawn in the live area, at most once a frame. The pieces printed and the rest
//! printed at the end are the rows the whole answer draws, blank rows between blocks among them:
//! the scrollback ends exactly as an answer said whole leaves it. The text drawn while it grows is
//! mended at its end (`answer/mend.rs`), so an unfinished fence, table or `**bold` does not flash
//! its markup.
//!
//! What it draws in the live area is its own: a later change may draw an answer's interactive
//! forms there while it grows and after it ends.

mod mend;
mod worked;

pub(crate) use worked::Worked;

use std::time::{Duration, Instant};

use ratatui::text::Line;

use super::markdown;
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
}

impl Answer {
    /// More of its words.
    pub(crate) fn more(&mut self, text: &str) {
        self.text.push_str(text);
        self.changed = true;
    }

    /// Its words are void: the request is asked again. Whether some were printed already, which
    /// the scrollback keeps.
    pub(crate) fn again(&mut self) -> bool {
        let printed = self.printed > 0;
        *self = Self::default();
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
        self.changed = true;
        self.drawn_at = None;
    }

    /// Drawn again at `width` if its words changed and another frame began since it last was,
    /// frames counted from `beat`, the spinner's start, so it is drawn in the update that turns
    /// the spinner and adds none of its own: the rows of the blocks that became final, to print.
    pub(crate) fn frame(
        &mut self,
        width: usize,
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
        let mended = mend::mended(&self.text);
        let drawn = markdown::drawn(mended.trim(), width, &mut Widgets::default());
        let rows = drawn.rows;
        let mut piece = None;
        // The last block may grow and change; those before it are final. A component's values
        // may change too, once the person works its controls: from the first, nothing is final.
        let last = growing(&rows, &drawn.starts);
        let last = match (last, drawn.held) {
            (Some(last), Some(held)) if held.row < last.row => Some(held),
            (last, held) => last.or(held),
        };
        if let Some(last) = last.filter(|last| last.row > self.printed) {
            let end = last.row - usize::from(last.parted);
            let rows = rows.get(self.printed..end).unwrap_or_default();
            piece = (!rows.is_empty()).then(|| Block::from(rows.to_vec()));
            self.printed = last.row;
        }
        self.live = rows.get(self.printed..).unwrap_or_default().to_vec();
        piece
    }

    /// How many of its rows are printed.
    pub(crate) fn printed(&self) -> usize {
        self.printed
    }

    /// The rows drawn in the live area.
    pub(crate) fn live(&self) -> &[Line<'static>] {
        &self.live
    }

    /// It ended as `said`, at `width`: the block the transcript keeps (drawn again at any width),
    /// and what is left to print of it, after what was printed as it grew.
    pub(crate) fn end(self, said: String, width: usize) -> (Block, Option<Block>) {
        let whole = Block::text(width, said, super::cells::agent);
        let rest = whole.lines.get(self.printed..).unwrap_or_default();
        let rest = match self.printed {
            0 => Some(whole.clone()),
            _ => (!rest.is_empty()).then(|| Block::from(rest.to_vec())),
        };
        (whole, rest)
    }
}

/// Where the block that may still change begins: the last, or an earlier one that names a
/// footnote not written yet, which reads otherwise once it is.
fn growing(rows: &[Line<'_>], starts: &[markdown::Start]) -> Option<markdown::Start> {
    let named = |row: &Line<'_>| row.spans.iter().any(|span| span.content.contains("[^"));
    match rows.iter().position(named) {
        Some(at) => starts.iter().rev().find(|start| start.row <= at).copied(),
        None => starts.last().copied(),
    }
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
