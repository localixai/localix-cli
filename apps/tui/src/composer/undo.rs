//! Ctrl-_ in the composer: the last edit undone. What is typed goes back a word at a time, a
//! deletion or a paste whole; what was sent is not an edit, and Up brings it back.

use super::Composer;

/// Edits kept to go back over, and total character budget across all snapshots.
const KEPT: usize = 100;
const MAX_CHARS: usize = 512 * 1024;

/// The text and the cursor before each edit, the latest last.
#[derive(Default)]
pub(super) struct Undo {
    before: Vec<(Vec<char>, usize)>,
    chars: usize,
    /// The last edit typed a character that the next one goes on from.
    typing: bool,
}

impl Undo {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}

impl Composer {
    /// The text as it is now, kept before it is changed.
    pub(super) fn keep(&mut self) {
        self.undo.typing = false;
        while self.undo.before.len() >= KEPT
            || (!self.undo.before.is_empty() && self.undo.chars + self.text.len() > MAX_CHARS)
        {
            let dropped = self.undo.before.remove(0);
            self.undo.chars = self.undo.chars.saturating_sub(dropped.0.len());
        }
        self.undo.chars += self.text.len();
        self.undo.before.push((self.text.clone(), self.at));
    }

    /// As [`Self::keep`], for a character typed: a word is one edit, its space before it.
    pub(super) fn keep_typing(&mut self, c: char) {
        if !self.undo.typing || c.is_whitespace() {
            self.keep();
        }
        self.undo.typing = true;
    }

    pub(super) fn undo(&mut self) {
        self.undo.typing = false;
        self.anchor = None;
        if let Some((text, at)) = self.undo.before.pop() {
            self.undo.chars = self.undo.chars.saturating_sub(text.len());
            (self.text, self.at) = (text, at);
        }
    }
}
