//! What the model reads of a window once its command ended: the start, where the cut is and the
//! command that reads it, then the end.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::path::Path;

use super::{Captured, Cut, Entry, LINE, REPEAT_NOTE, Spill, Window};
use crate::workspace::written;

impl Window {
    pub(super) fn finish(&mut self) -> Captured {
        let spill = self.spill.as_mut().map(Spill::finish);
        let mut text = self.shown(spill.as_deref());
        if let (None, Some(path)) = (self.cut, &spill) {
            let _ = writeln!(
                text,
                "... the whole output, long lines too, is in {} ...",
                written(path)
            );
        }
        text.truncate(text.trim_end().len());
        Captured {
            text,
            lines: self.lines,
            cut: self.cut.is_some() || self.shortened,
            seen: vec![],
        }
    }

    /// The window as the model reads it while its command still runs: what it holds so far.
    pub(super) fn so_far(&self) -> String {
        let mut text = self.shown(self.spill.as_ref().map(Spill::path));
        text.truncate(text.trim_end().len());
        text
    }

    /// The start, the cut with where `spill` keeps it, and the end.
    fn shown(&self, spill: Option<&Path>) -> String {
        let mut text = String::new();
        for entry in &self.head {
            show(&mut text, entry);
        }
        if let Some(cut) = self.cut {
            self.say_cut(&mut text, cut, spill);
        }
        for entry in &self.tail {
            show(&mut text, entry);
        }
        text
    }

    fn say_cut(&self, text: &mut String, cut: Cut, spill: Option<&Path>) {
        let Cut { first, last, chars } = cut;
        let lines = self.lines;
        let _ = write!(
            text,
            "... lines {first}-{last} of {lines} cut ({chars} characters)"
        );
        let _ = match spill {
            Some(path) => writeln!(
                text,
                "; read them with `sed -n '{first},{last}p' {}` (the whole output is in that \
                 file) ...",
                written(path)
            ),
            None => writeln!(
                text,
                "; run the command again with its output redirected to a file to read them ..."
            ),
        };
    }
}

/// An entry as the model reads it: its line, shortened when long, and its repeats.
fn show(text: &mut String, entry: &Entry) {
    let line = shortened(entry);
    let _ = writeln!(text, "{line}");
    if entry.repeats * (line.len() + 1) <= REPEAT_NOTE {
        for _ in 0..entry.repeats {
            let _ = writeln!(text, "{line}");
        }
    } else {
        let _ = writeln!(text, "... the same line {} more times ...", entry.repeats);
    }
}

/// The line of `entry`, cut to [`LINE`] characters when longer, saying how many more it had.
fn shortened(entry: &Entry) -> Cow<'_, str> {
    let text = &entry.text;
    let more = entry.chars.saturating_sub(LINE) + entry.beyond;
    if more == 0 {
        return Cow::Borrowed(text);
    }
    let end = text
        .char_indices()
        .nth(LINE)
        .map_or(text.len(), |(end, _)| end);
    Cow::Owned(format!(
        "{} ... ({more} more characters on this line)",
        text.get(..end).unwrap_or(text)
    ))
}
