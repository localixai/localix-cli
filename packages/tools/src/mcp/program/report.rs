//! What is kept of a program as it runs, and what the model and the person read of it once it ended.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use contracts::tool::{Seen, ToolError, ToolOutput};
use serde::Deserialize;

/// The most of them told one by one: calls with no answer, commands with something on their stderr.
const SHOWN: usize = 5;
/// The most characters told of a call's arguments, a command, and what one said on its stderr.
const WORDS: usize = 200;

/// A program ended: what it failed with if it did, and the names of its variables, which the engine
/// keeps for the next; none where the engine went with it.
#[derive(Debug, Default, Deserialize)]
pub(super) struct End {
    pub(super) why: Option<String>,
    pub(super) left: Option<Vec<String>>,
}

/// What came of what a program asked for.
#[derive(Default)]
pub(super) struct Made {
    /// The calls that were answered, by what they called.
    done: BTreeMap<String, usize>,
    /// Those nothing says the outcome of, as they were asked.
    unknown: Vec<String>,
    /// What commands that did well said on their stderr.
    aside: Vec<String>,
    /// What hooks add for the model (G5).
    added: Vec<String>,
    /// A server's own values were taken out of what it gave.
    redacted: bool,
    /// The calls made ahead of the program that it did not come to.
    spare: usize,
}

impl Made {
    pub(super) fn done(&mut self, called: String) {
        *self.done.entry(called).or_default() += 1;
    }

    pub(super) fn unknown(&mut self, called: &str, asked: &str) {
        self.unknown.push(format!("{called}({})", cut(asked)));
    }

    /// The command `command` did well, and said `said` on its stderr: as a terminal shows both, the
    /// model is to know of it, though the program reads the other.
    pub(super) fn aside(&mut self, command: &str, said: &str) {
        let said = said.trim();
        if !said.is_empty() {
            let end = said.char_indices().rev().nth(WORDS).map_or(0, |(at, _)| at);
            let said = said.get(end..).unwrap_or(said);
            self.aside.push(format!("`{}`: {said}", cut(command)));
        }
    }

    pub(super) fn added(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.added.push(text.to_owned());
        }
    }

    pub(super) const fn redacted(&mut self) {
        self.redacted = true;
    }

    pub(super) const fn spare(&mut self, calls: usize) {
        self.spare = calls;
    }

    /// What the model reads of the program that `ended` so, having printed `printed`, and what the
    /// person does; `seen`, what both speak of that the model sees.
    pub(super) fn report(
        self,
        ended: End,
        printed: String,
        seen: Vec<Seen>,
    ) -> Result<ToolOutput, ToolError> {
        let End { why, left } = ended;
        let calls: Vec<String> = (self.done.iter())
            .map(|(what, times)| match times {
                1 => what.clone(),
                times => format!("{what} ×{times}"),
            })
            .collect();
        let mut calls = calls.join(", ");
        if self.spare > 0 {
            let _ = write!(calls, ", and {} ahead that it did not need", self.spare);
        }
        let unknown = listed(
            "No answer came to these, so each may have been done or not: ",
            &self.unknown,
            ", ",
        );
        let aside = listed("Said on stderr by ", &self.aside, "\nand by ");
        let redacted = match self.redacted {
            true => {
                "`[REDACTED]` stands in what a server gave for a value of its own configuration."
            }
            false => "",
        };
        // Told by their names, or the model fetches again what it has.
        let variables = match left {
            None => "The variables are gone, those of the programs before it too.".to_owned(),
            Some(left) if left.is_empty() => String::new(),
            Some(left) => format!(
                "Its variables are there for the next program: {}",
                left.join(", ")
            ),
        };
        let mut parts = vec![];
        let Some(why) = why else {
            parts.extend([printed, unknown, aside, redacted.to_owned()]);
            parts.extend(self.added);
            let mut said = joined(parts);
            if said.is_empty() {
                NOTHING.clone_into(&mut said);
            }
            let shown = match calls.as_str() {
                "" => said.clone(),
                calls => format!("{said}\nCalls: {calls}"),
            };
            let report = joined(vec![said, variables]);
            let output = ToolOutput::showing(report, shown);
            return Ok(ToolOutput { seen, ..output });
        };
        parts.push(format!("The program failed: {why}"));
        if !calls.is_empty() {
            let done = "The calls it had made are done, so do not repeat what they changed: ";
            parts.push(format!("{done}{calls}"));
        }
        parts.extend([unknown, variables]);
        if !printed.is_empty() {
            parts.push(format!("It had printed:\n{printed}"));
        }
        parts.extend([aside, redacted.to_owned()]);
        parts.extend(self.added);
        let why = joined(parts);
        Err(match seen.is_empty() {
            true => ToolError::Failed(why),
            false => ToolError::Pictured(why, seen),
        })
    }
}

const NOTHING: &str = "(the program ended and printed nothing: only what it prints comes back)";

/// The `parts` that say something, an empty line between them.
fn joined(mut parts: Vec<String>) -> String {
    parts.retain(|part| !part.is_empty());
    parts.join("\n\n")
}

/// `items` after `head`, the first of them told and the rest counted; nothing for none.
fn listed(head: &str, items: &[String], between: &str) -> String {
    let shown = items.get(..SHOWN).unwrap_or(items);
    match items.len() - shown.len() {
        _ if items.is_empty() => String::new(),
        0 => format!("{head}{}", shown.join(between)),
        more => format!("{head}{} and {more} more", shown.join(between)),
    }
}

/// `text`, its first [`WORDS`] characters when it has more.
fn cut(text: &str) -> String {
    match text.char_indices().nth(WORDS) {
        Some((end, _)) => format!("{}…", text.get(..end).unwrap_or(text)),
        None => text.to_owned(),
    }
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
