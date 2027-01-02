//! A catalog as a refresh keeps it: one JSON document with a provider on each line, so a start
//! finds the one provider it asks for without reading the others. A refreshed catalog holds
//! hundreds of providers and megabytes of models, and reading all of it was most of a start
//! (26 ms against 9 with nothing kept). The lines are an index: a provider is read from the file,
//! as the document has it, the first time it is asked for, and one whose line does not read is
//! left out alone. The document itself is never held: it was more than half of what a resting
//! session took.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufRead};
use std::ops::Range;
use std::sync::OnceLock;

use crate::provider::Provider;

/// Where the document has a provider, and what it reads as once asked.
#[derive(Debug)]
pub(crate) struct Entry {
    at: Range<usize>,
    provider: OnceLock<Option<Box<Provider>>>,
}

impl Entry {
    /// A provider already read, from a document parsed whole.
    pub(crate) fn of(provider: Provider) -> Self {
        Self {
            at: 0..0,
            provider: OnceLock::from(Some(Box::new(provider))),
        }
    }

    /// The provider, when its line in `document`, the file [`index`] read, reads as one.
    pub(crate) fn get(&self, document: Option<&File>) -> Option<&Provider> {
        let read = || {
            let mut line = vec![0; self.at.len()];
            read_at(document?, &mut line, u64::try_from(self.at.start).ok()?).ok()?;
            serde_json::from_str(std::str::from_utf8(&line).ok()?).ok()
        };
        self.provider.get_or_init(read).as_deref()
    }
}

/// Fill `bytes` from `file` at `at`, wherever another thread is reading it.
#[cfg(unix)]
fn read_at(file: &File, bytes: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, bytes, at)
}

/// As above: a file on a disk gives all it is asked for, but past its end.
#[cfg(windows)]
fn read_at(file: &File, bytes: &mut [u8], at: u64) -> io::Result<()> {
    match std::os::windows::fs::FileExt::seek_read(file, bytes, at)? {
        read if read == bytes.len() => Ok(()),
        _ => Err(io::ErrorKind::UnexpectedEof.into()),
    }
}

/// The providers of a document written by [`write`], by id, none of them read. `None` when it is
/// not those lines from the first to the last (another shape, or cut short): the caller parses it
/// whole, which refuses a cut one.
pub(crate) fn index(mut document: impl BufRead) -> Option<BTreeMap<String, Entry>> {
    let mut providers = BTreeMap::new();
    let mut line = String::new();
    let mut next = document.read_line(&mut line).ok()?;
    if line != "{\n" {
        return None;
    }
    loop {
        line.clear();
        let read = document.read_line(&mut line).ok()?;
        let text = line.strip_suffix('\n').unwrap_or(&line);
        if text == "}" {
            line.clear();
            let last = document.read_line(&mut line).ok()? == 0;
            return last.then_some(providers);
        }
        let (id, raw) = text.strip_prefix('"')?.split_once("\":")?;
        // An id that needed escaping is not found by its text: the document is parsed whole.
        if id.contains('\\') {
            return None;
        }
        let end = next + text.len();
        let entry = Entry {
            at: end - raw.len()..end - usize::from(raw.ends_with(',')),
            provider: OnceLock::new(),
        };
        providers.insert(id.to_string(), entry);
        next += read;
    }
}

/// `providers`, each an id and its JSON (which holds no line break), as one JSON document with a
/// provider on each line.
pub(crate) fn write(providers: impl Iterator<Item = (String, String)>) -> String {
    let mut text = String::from("{");
    for (at, (id, json)) in providers.enumerate() {
        let key = serde_json::to_string(&id).unwrap_or_default();
        let between = if at > 0 { "," } else { "" };
        let _ = write!(text, "{between}\n{key}:{json}");
    }
    text.push_str("\n}\n");
    text
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
