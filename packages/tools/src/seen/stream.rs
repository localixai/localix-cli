//! The files among a command's bytes: its text goes on as it comes, and from the first file on all
//! is held until the command ends, when each is told from the text between them.

use std::borrow::Cow;
use std::mem::take;

use super::kind::Kind;

/// The most held for them: past it, it is a dump, shown as any output.
const MOST: usize = 64 << 20;

/// A command's bytes as they come.
#[derive(Debug, Default)]
pub(crate) struct Stream {
    held: Vec<u8>,
    /// Nothing is looked for any more.
    plain: bool,
}

/// What a command's bytes are, in their order.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    Text(Vec<u8>),
    File(Kind, Vec<u8>),
}

impl Stream {
    /// What of `bytes`, which come next, is text and goes on now, with what was held and is text.
    pub(crate) fn push<'b>(&mut self, bytes: &'b [u8]) -> Cow<'b, [u8]> {
        if self.plain {
            return Cow::Borrowed(bytes);
        }
        if self.held.is_empty() {
            let from = begins(bytes).unwrap_or(bytes.len());
            let (text, rest) = bytes.split_at(from);
            self.held.extend_from_slice(rest);
            return Cow::Borrowed(text);
        }
        self.held.extend_from_slice(bytes);
        if self.held.len() > MOST {
            return Cow::Owned(self.stop());
        }
        match begins(&self.held) {
            Some(0) => Cow::Borrowed(&[]),
            // It began as one does, and is none.
            Some(from) => {
                let rest = self.held.split_off(from);
                Cow::Owned(std::mem::replace(&mut self.held, rest))
            }
            None => Cow::Owned(take(&mut self.held)),
        }
    }

    /// Nothing is held from now on: what was.
    pub(crate) fn stop(&mut self) -> Vec<u8> {
        self.plain = true;
        take(&mut self.held)
    }

    /// The pieces of all that was held, the command over.
    pub(crate) fn pieces(&mut self) -> Vec<Piece> {
        let mut rest = self.stop();
        let mut pieces = vec![];
        while !rest.is_empty() {
            let from = begins(&rest).unwrap_or(rest.len());
            let after = rest.split_off(from);
            if !rest.is_empty() {
                pieces.push(Piece::Text(take(&mut rest)));
            }
            rest = after;
            let kind = Kind::of(&rest).map(|kind| (kind, kind.end(&rest)));
            // One with no end was cut off, and is all there is; no PDF, but a text that names one.
            if let Some((kind, end)) = kind.filter(|it| *it != (Kind::Pdf, None)) {
                let after = rest.split_off(end.unwrap_or(rest.len()));
                pieces.push(Piece::File(kind, std::mem::replace(&mut rest, after)));
            } else if !rest.is_empty() {
                pieces.push(Piece::Text(take(&mut rest)));
            }
        }
        pieces
    }
}

/// Where a file a model sees begins in `bytes`, or may, when they end before it is known. One whose
/// first bytes are letters begins where a word does, and has bytes after them that no text has.
fn begins(bytes: &[u8]) -> Option<usize> {
    let first = |byte: &u8| matches!(byte, 0x89 | 0xff | b'G' | b'R' | b'%');
    let mut from = 0;
    loop {
        from += bytes.get(from..)?.iter().position(first)?;
        let rest = bytes.get(from..)?;
        let word = from.checked_sub(1).and_then(|at| bytes.get(at));
        let starts = !word.is_some_and(u8::is_ascii_graphic);
        if (starts || rest.first() > Some(&0x7f)) && Kind::opens(rest) {
            return Some(from);
        }
        from += 1;
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
