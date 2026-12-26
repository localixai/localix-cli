//! What goes on from a program to the model: what it prints, and why it failed, each file in it taken
//! out for the model to see (B13), and of one that came among others in a server's answer, which.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::Mutex;

use contracts::tool::Seen;
use serde_json::Value;

use crate::mcp::tool::Mcp;
use crate::seen::{self, Eye};
use crate::shell::{Output, Span};

/// The files whose places are known at most: past it, all are let go.
const PLACES: usize = 4_096;

pub(super) struct Told<'m> {
    printed: Output,
    eye: Eye,
    /// Whether the model sees pictures.
    sees: bool,
    places: &'m Mutex<Places>,
}

impl<'m> Told<'m> {
    pub(super) fn new(mcp: &'m Mcp<'_>) -> Self {
        let sight = (mcp.shell.sight)();
        Self {
            printed: Output::new(std::env::temp_dir()),
            eye: Eye::new(sight),
            sees: sight.is_some(),
            places: &mcp.places,
        }
    }

    pub(super) fn print(&mut self, text: &str) {
        let text = self.read(text);
        self.printed.push(format!("{text}\n").as_bytes());
    }

    /// The program over, for `why` where it failed: that as the model reads it, no longer than what a
    /// command that failed prints, all the program printed, and what the model sees of both.
    pub(super) fn end(mut self, why: Option<&str>) -> (Option<String>, String, Vec<Seen>) {
        let why = why.map(|why| {
            let mut held = Output::new(std::env::temp_dir());
            held.push(self.read(why).as_bytes());
            held.finish(Span::Narrow).text
        });
        let span = match why {
            None => Span::Wide,
            Some(_) => Span::Narrow,
        };
        let (mut printed, seen) = (self.printed.finish(span).text, self.eye.seen());
        if self.sees
            && let Some(unseen) = crate::lock(self.places).unseen(!seen.is_empty())
        {
            let _ = write!(
                printed,
                "\n({unseen} pictures came that you have not looked at: print one, or what holds it, \
                 and you see it)"
            );
        }
        (why, printed, seen)
    }

    fn read(&mut self, text: &str) -> String {
        let places = self.places;
        (self.eye).read(text, |written| crate::lock(places).of(written))
    }
}

/// Which of the files its answer held each is, known by its base64: a program takes one out of a
/// list, where the first is often the words before them, and prints it alone.
#[derive(Default)]
pub(in crate::mcp) struct Places {
    each: BTreeMap<u64, (usize, String)>,
    /// How many came since the program before ended; none once the model knows that it sees them.
    came: usize,
    known: bool,
}

impl Places {
    /// `tool` answered `result`.
    pub(super) fn came(&mut self, tool: &str, result: &Value) {
        let mut files = vec![];
        gather(result, &mut files);
        self.came += files.len();
        if files.len() < 2 {
            return;
        }
        if self.each.len() > PLACES {
            self.each.clear();
        }
        for (number, file) in (1..).zip(&files) {
            let place = format!("number {number} of the {} {tool} gave", files.len());
            self.each.insert(known(file), (number, place));
        }
    }

    /// A program ended, and showed some or not: how many came with it, told once to a model that may
    /// not know that it can see them, and would have a program read them.
    fn unseen(&mut self, shown: bool) -> Option<usize> {
        let came = std::mem::take(&mut self.came);
        let told = came > 0 && !shown && !self.known;
        self.known |= shown || told;
        told.then_some(came)
    }

    fn of(&self, written: &str) -> Option<(usize, String)> {
        self.each.get(&known(written)).cloned()
    }
}

/// The files a model sees in `value`, in base64, in their order.
fn gather<'v>(value: &'v Value, files: &mut Vec<&'v str>) {
    match value {
        Value::String(text) if seen::visible(text).is_some() => files.push(text),
        Value::Array(items) => items.iter().for_each(|item| gather(item, files)),
        Value::Object(fields) => fields.values().for_each(|field| gather(field, files)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

fn known(file: &str) -> u64 {
    let data = file.split_once(";base64,").map_or(file, |(_, data)| data);
    let mut hasher = DefaultHasher::new();
    data.trim_end_matches('=').hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
#[path = "told_tests.rs"]
mod tests;
