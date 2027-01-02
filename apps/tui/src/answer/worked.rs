//! An answer that ended with controls in it, while the person works them. Its rows up to the
//! first block that holds a component are printed into the scrollback; from there it stays in the
//! live area, drawn again after every key, until the person says something next. Then it is
//! frozen: printed as it was left, and what the session showed meanwhile (the task's end) is
//! printed after it, so the scrollback reads in the order things happened.

use std::sync::Arc;

use ratatui::text::{Line, Span};

use super::super::markdown;
use super::super::screen::Block;
use super::super::style;
use super::super::widgets::{Key, Widgets};

/// An answer being worked.
pub(crate) struct Worked {
    text: String,
    widgets: Widgets,
    /// Its rows printed already, and whether it must be drawn again.
    printed: usize,
    changed: bool,
    live: Vec<Line<'static>>,
    /// What the session showed after it, printed once it is frozen.
    after: Vec<Block>,
}

impl Worked {
    /// `said`, an answer whose first `printed` rows were printed as it was written: worked when
    /// it holds a control, `None` when it holds none.
    #[cfg(test)]
    pub(crate) fn of(said: &str, printed: usize, width: usize) -> Option<Self> {
        let mut widgets = Widgets::default();
        markdown::drawn(said, width, &mut widgets);
        Self::from_widgets(said.to_owned(), printed, widgets)
    }

    /// Construct from an already-parsed `widgets` pass so final answers are parsed only once.
    pub(crate) fn from_widgets(said: String, printed: usize, widgets: Widgets) -> Option<Self> {
        widgets.has_controls().then(|| Self {
            text: said,
            widgets,
            printed,
            changed: true,
            live: vec![],
            after: vec![],
        })
    }

    /// Drawn again at `width` when it changed: the rows before its first component, to print.
    pub(crate) fn frame(&mut self, width: usize) -> Option<Block> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        let drawn = markdown::drawn(&self.text, width, &mut self.widgets);
        let held = drawn.held.map_or(drawn.rows.len(), |held| held.row);
        let mut piece = None;
        if held > self.printed {
            let rows = drawn.rows.get(self.printed..held).unwrap_or_default();
            piece = (!rows.is_empty()).then(|| Block::from(rows.to_vec()));
            self.printed = held;
        }
        self.live = drawn.rows.get(self.printed..).unwrap_or_default().to_vec();
        piece
    }

    /// The rows drawn in the live area, `room` of them at most: where it is taller, the part
    /// around the control the keyboard is on (its top when on none), a row above and below
    /// saying what is left out.
    pub(crate) fn shown(&self, room: usize) -> Vec<Line<'static>> {
        let rows = &self.live;
        if rows.len() <= room {
            return rows.clone();
        }
        let marked = |row: &Line<'_>| row.spans.iter().any(|span| style::is_marked(span.style));
        let focus = rows.iter().position(marked);
        // The rows left for the answer once the two that say what is left out are drawn.
        let seen = room.saturating_sub(2).max(1);
        let start = focus.map_or(0, |at| at.saturating_sub(seen / 3));
        let start = start.min(rows.len() - seen);
        let end = start + seen;
        let said = |count: usize, where_: &str| {
            let words = match count {
                0 => String::new(),
                1 => format!("⋯ 1 row {where_}"),
                _ => format!("⋯ {count} rows {where_}"),
            };
            Line::from(Span::styled(words, style::dim()))
        };
        let mut shown = vec![said(start, "above")];
        shown.extend(rows.get(start..end).unwrap_or_default().iter().cloned());
        shown.push(said(rows.len() - end, "below · tab to move"));
        shown
    }

    /// The screen was drawn again from the top: nothing of it is printed now.
    pub(crate) fn replayed(&mut self) {
        self.printed = 0;
        self.changed = true;
    }

    /// The person's keyboard, in it: `Widgets`' own keys go through `key`.
    pub(crate) fn widgets(&mut self) -> &mut Widgets {
        self.changed = true;
        &mut self.widgets
    }

    pub(crate) fn has_focus(&self) -> bool {
        self.widgets.focused()
    }

    /// A key for the control the keyboard is on.
    pub(crate) fn key(&mut self, key: Key) -> bool {
        let changed = self.widgets.key(key);
        self.changed |= changed;
        changed
    }

    /// A block the session showed after it: kept to be printed once it is frozen.
    pub(crate) fn after(&mut self, block: Block) {
        self.after.push(block);
    }

    /// It stops being worked: the block the transcript keeps (drawn again at any width with the
    /// values it was left with), what is left to print of it, and what came after it.
    pub(crate) fn freeze(mut self, width: usize) -> (Block, Option<Block>, Vec<Block>) {
        self.widgets.leave();
        let (text, left) = (Arc::new(self.text), Arc::new(self.widgets));
        let whole = Block::drawn(width, move |width| {
            let mut widgets = Widgets::clone(&left);
            markdown::drawn(&text, width, &mut widgets).rows
        });
        let kept = whole.kept();
        let printed = self.printed.min(whole.lines.len());
        let rest = whole.lines.get(printed..).unwrap_or_default();
        let rest = match printed {
            0 => Some(whole),
            _ => (!rest.is_empty()).then(|| Block::from(rest.to_vec())),
        };
        (kept, rest, self.after)
    }
}

#[cfg(test)]
#[path = "worked_tests.rs"]
mod tests;
