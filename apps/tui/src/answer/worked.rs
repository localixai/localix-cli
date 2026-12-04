//! An answer that ended with controls in it, while the person works them. Its rows up to the
//! first block that holds a component are printed into the scrollback; from there it stays in the
//! live area, drawn again after every key, until the person says something next. Then it is
//! frozen: printed as it was left, and what the session showed meanwhile (the task's end) is
//! printed after it, so the scrollback reads in the order things happened.

use std::sync::Arc;

use ratatui::text::Line;

use super::super::markdown;
use super::super::screen::Block;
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
    pub(crate) fn of(said: &str, printed: usize, width: usize) -> Option<Self> {
        let mut widgets = Widgets::default();
        markdown::drawn(said, width, &mut widgets);
        widgets.has_controls().then(|| Self {
            text: said.to_owned(),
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

    /// The rows drawn in the live area.
    pub(crate) fn live(&self) -> &[Line<'static>] {
        &self.live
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
        let rest = whole.lines.get(self.printed..).unwrap_or_default();
        let rest = match self.printed {
            0 => Some(whole.clone()),
            _ => (!rest.is_empty()).then(|| Block::from(rest.to_vec())),
        };
        (whole, rest, self.after)
    }
}
