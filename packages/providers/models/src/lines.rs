//! A catalog as a refresh keeps it: one JSON document with a provider on each line, so a start
//! finds the one provider it asks for without reading the others. A refreshed catalog holds
//! hundreds of providers and megabytes of models, and reading all of it was most of a start
//! (26 ms against 9 with nothing kept). The lines are an index: a provider is read, as the
//! document has it, the first time it is asked for, and one whose line does not read is left
//! out alone.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::OnceLock;

use crate::provider::Provider;

/// A provider as the document has it, and what it reads as once asked.
#[derive(Debug)]
pub(crate) struct Entry {
    raw: Box<str>,
    provider: OnceLock<Option<Box<Provider>>>,
}

impl Entry {
    /// A provider already read, from a document parsed whole.
    pub(crate) fn of(provider: Provider) -> Self {
        Self {
            raw: "".into(),
            provider: OnceLock::from(Some(Box::new(provider))),
        }
    }

    /// The provider, when its line reads as one.
    pub(crate) fn get(&self) -> Option<&Provider> {
        let read = || serde_json::from_str(&self.raw).ok().map(Box::new);
        self.provider.get_or_init(read).as_deref()
    }
}

/// The providers of a document written by [`write`], by id, none of them read. `None` when the
/// text is not those lines from the first to the last (another shape, or cut short): the caller
/// parses it whole, which refuses a cut one.
pub(crate) fn index(text: &str) -> Option<BTreeMap<String, Entry>> {
    let mut lines = text.lines();
    if lines.next()? != "{" {
        return None;
    }
    let mut providers = BTreeMap::new();
    let mut closed = false;
    for line in lines {
        if closed {
            return None;
        }
        if line == "}" {
            closed = true;
            continue;
        }
        let (id, raw) = line.strip_prefix('"')?.split_once("\":")?;
        // An id that needed escaping is not found by its text: the document is parsed whole.
        if id.contains('\\') {
            return None;
        }
        let entry = Entry {
            raw: raw.strip_suffix(',').unwrap_or(raw).into(),
            provider: OnceLock::new(),
        };
        providers.insert(id.to_string(), entry);
    }
    closed.then_some(providers)
}

/// `providers`, each an id and its JSON (which holds no line break), as one JSON document with a
/// provider on each line.
pub(crate) fn write<'a>(providers: impl Iterator<Item = (&'a str, String)>) -> String {
    let mut text = String::from("{");
    for (at, (id, json)) in providers.enumerate() {
        let key = serde_json::to_string(id).unwrap_or_default();
        let between = if at > 0 { "," } else { "" };
        let _ = write!(text, "{between}\n{key}:{json}");
    }
    text.push_str("\n}\n");
    text
}

#[cfg(test)]
#[path = "lines_tests.rs"]
mod tests;
