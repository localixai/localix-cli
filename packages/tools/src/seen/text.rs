//! The files in a text, in base64 as JSON, a data address or a command writes them.

use std::ops::Range;

use base64::Engine as _;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

use super::kind::Kind;

/// The least base64 looked at: under it, it is a word.
const LEAST: usize = 64;
/// The least a line of it holds where it is broken into lines.
const LINE: usize = 60;

/// A file found in a text.
#[derive(Debug)]
pub(super) struct File<'t> {
    /// As it was written, without the `=` at its end.
    pub written: &'t str,
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

/// `text` with what `put` says in the place of each file in it.
pub(super) fn files(text: &str, mut put: impl FnMut(&File<'_>) -> String) -> String {
    let (mut out, mut kept, mut at) = (String::new(), 0, 0);
    while let Some(run) = run(text.as_bytes(), at) {
        at = run.end;
        let Some(found) = text.get(run.clone()).and_then(read) else {
            continue;
        };
        let before = text.get(kept..run.start).unwrap_or_default();
        // The address that opens with what it is says nothing more.
        let before = match before.rfind("data:") {
            Some(from) if before.ends_with(";base64,") && before.len() - from < LEAST => {
                before.get(..from).unwrap_or(before)
            }
            Some(_) | None => before,
        };
        out.push_str(before);
        out.push_str(&put(&found));
        kept = run.end
            + text
                .get(run.end..)
                .map_or(0, |rest| rest.len() - rest.trim_start_matches('=').len());
    }
    out.push_str(text.get(kept..).unwrap_or_default());
    out
}

/// The file `text` is, where it is nothing else (either raw base64 or a valid
/// `data:<media-type>;base64,<payload>` URI whose payload decodes to a valid picture or PDF).
pub(super) fn file(text: &str) -> Option<Kind> {
    let data = match text.strip_prefix("data:") {
        Some(rest) => {
            let (meta, payload) = rest.split_once(";base64,")?;
            let valid_meta = meta.len() < LEAST
                && meta
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/+-.;= ".contains(&b));
            if !valid_meta {
                return None;
            }
            payload
        }
        None => text,
    };
    let run = run(data.as_bytes(), 0)?;
    let whole = run.start == 0 && data.get(run.end..)?.trim_matches('=').is_empty();
    if !whole {
        return None;
    }
    let kind = head(data)?;
    let bytes = decoded(data)?;
    let valid = match kind {
        // Use the bounded picture decoder so MCP base64 probes enforce the 320 MiB memory cap
        // (B13, P2-14).
        Kind::Picture(format) => super::picture::decoded(&bytes, format).is_some(),
        Kind::Pdf => {
            let tail = bytes
                .get(bytes.len().saturating_sub(1024)..)
                .unwrap_or(&bytes);
            tail.windows(5).any(|w| w == b"%%EOF")
        }
        Kind::Other(_) => false,
    };
    valid.then_some(kind)
}

fn letter(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'-' | b'_')
}

/// The next run of base64 from `from` on, long enough to be a file: with what JSON writes before a
/// slash or for the end of a line, and over the ends of its lines where it is broken into lines.
fn run(bytes: &[u8], mut from: usize) -> Option<Range<usize>> {
    loop {
        from += bytes.get(from..)?.iter().position(|byte| letter(*byte))?;
        let (mut at, mut line) = (from, 0);
        loop {
            let next = |ahead: usize| bytes.get(at + ahead).copied();
            let step = match (next(0), next(1), next(2)) {
                (Some(byte), ..) if letter(byte) => 1,
                (Some(b'\\'), Some(b'/'), _) => 2,
                (Some(b'\n'), Some(byte), _) if line >= LINE && letter(byte) => 1,
                (Some(b'\\'), Some(b'n'), Some(byte)) if line >= LINE && letter(byte) => 2,
                _ => break,
            };
            line = if next(step - 1) == Some(b'\n') || next(step - 1) == Some(b'n') && step == 2 {
                0
            } else {
                line + 1
            };
            at += step;
        }
        if at - from >= LEAST {
            return Some(from..at);
        }
        from = at;
    }
}

/// What kind of file `written` begins as.
fn head(written: &str) -> Option<Kind> {
    Kind::of(&decoded(written.get(..LEAST.min(written.len()))?)?)
}

fn read(written: &str) -> Option<File<'_>> {
    let kind = head(written)?;
    let bytes = decoded(written)?;
    Some(File {
        written,
        kind,
        bytes,
    })
}

/// The bytes `written` stands for, in either alphabet, whatever is left over at its end.
fn decoded(written: &str) -> Option<Vec<u8>> {
    let mut plain = Vec::with_capacity(written.len());
    let mut bytes = written.bytes().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' => {
                bytes.next_if_eq(&b'n');
            }
            b'\n' => {}
            b'-' => plain.push(b'+'),
            b'_' => plain.push(b'/'),
            byte => plain.push(byte),
        }
    }
    plain.truncate(plain.len() - usize::from(plain.len() % 4 == 1));
    let loose = GeneralPurposeConfig::new()
        .with_decode_allow_trailing_bits(true)
        .with_decode_padding_mode(DecodePaddingMode::Indifferent);
    GeneralPurpose::new(&STANDARD, loose).decode(plain).ok()
}

#[cfg(test)]
#[path = "text_tests.rs"]
mod tests;
