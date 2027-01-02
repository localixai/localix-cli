//! The one message that stands for all that went out of a conversation (C10): the model's own account
//! of it where it gave one, how much went and where its whole text is, the files changed, the long
//! outputs by their commands with the lines each is at, and the names met in it.

use std::collections::HashSet;
use std::fmt::Write as _;

use contracts::chat::Message;

use super::gone::Gone;
use super::{Conversation, cut};
use crate::history::names::names;

/// Of the room there is to say what went, one part in so many is the most its files take, and its
/// outputs; the names have the rest.
const PART: u64 = 5;

/// Maximum restored long-output index lines kept across restarts (further bounded by `most / PART`).
const MAX_PRIOR_OUTPUTS: usize = 16;

impl Gone {
    /// Whether any folded history or restored summary/shelf metadata exists to report.
    pub(super) fn has_any(&self) -> bool {
        let (pc, po, ps) = self.prior_counts;
        self.calls.len() + self.outputs.len() + self.said + pc + po + ps > 0
            || !self.account.is_empty()
            || self.prior_shelf.is_some()
            || !self.changed.is_empty()
    }

    /// Reconstruct bounded `Gone` metadata from a persisted `<summary>` / `<taken_out>` note on
    /// resume so later compactions merge into a single budget-bounded note (P2-A, P2-1).
    pub(super) fn restore_from_note(&mut self, text: &str) {
        if let Some(start) = text.find("<summary>\n")
            && let Some(body) = text.get(start + "<summary>\n".len()..)
            && let Some(end) = body.find("\n</summary>")
            && let Some(summary) = body.get(..end)
        {
            self.account = summary.trim().to_string();
        }
        let Some(taken_start) = text.find("<taken_out>\n") else {
            return;
        };
        let Some(rest) = text.get(taken_start + "<taken_out>\n".len()..) else {
            return;
        };
        let body = rest
            .find("\n</taken_out>")
            .and_then(|end| rest.get(..end))
            .unwrap_or(rest);
        let mut in_outputs = false;
        for line in body.lines() {
            if let Some(intro) = line.strip_prefix("To save context, ") {
                parse_intro(intro, self);
                in_outputs = false;
            } else if let Some(files) = line.strip_prefix("Files changed in it: ") {
                parse_files(files, &mut self.changed, &mut self.prior_changed_more);
                in_outputs = false;
            } else if line.starts_with("Long outputs in it,") {
                in_outputs = true;
            } else if let Some(met) = line.strip_prefix("Names met in it: ") {
                self.names.meet(met, 0, 1);
                in_outputs = false;
            } else if in_outputs
                && line.starts_with("- ")
                && !line.contains(" before them: `rg -n")
                && self.prior_outputs.len() < MAX_PRIOR_OUTPUTS
            {
                // Keep only ranges whose source shelf is still `self.prior_shelf` so evicted
                // shelves never leave dangling line numbers pointing at the wrong file (Round 5 P2).
                if let Some((entry, shelf)) = parse_output_entry(line, self.prior_shelf.as_deref())
                {
                    self.prior_outputs.push((entry, shelf));
                }
            }
        }
    }

    /// What is said of all that went, with at most `most` tokens of its files, its outputs and those of
    /// its names that are not `held`.
    fn told(&self, held: &HashSet<&str>, now: usize, most: u64) -> String {
        let mut told = String::new();
        if !self.account.is_empty() {
            let _ = writeln!(
                told,
                "<summary>\n{}\n</summary>\nThe summary is your own, written as what it covers was \
                 taken out. It says what you held true then: check what you rely on.",
                self.account
            );
        }
        let went = self.went();
        let subject = if went.is_empty() {
            "earlier context"
        } else {
            went.as_str()
        };
        let _ = write!(
            told,
            "<taken_out>\nTo save context, {subject} went out of this conversation up to here."
        );
        let active_shelf = self
            .shelf
            .as_ref()
            .map(|s| s.file.as_str())
            .or(self.prior_shelf.as_deref());
        if let Some(file) = active_shelf {
            let lead = if self.prior_evicted {
                "The recent text is in"
            } else {
                "None of it is lost: the whole text is in"
            };
            let _ = write!(
                told,
                " {lead} {file}. What you do not find here, search for there (`rg -n`) before you \
                 run a command for it again, guess it or answer that it is not known."
            );
        }
        if let (Some(curr), Some(prev)) = (&self.shelf, &self.prior_shelf)
            && curr.file != *prev
        {
            let _ = write!(told, " Earlier shelf: {prev}.");
        }
        let (mut held, mut left) = (held.clone(), most);
        held.extend(names(&self.account));
        let files = self.files(most / PART);
        let outputs = self.outputs(most / PART);
        for (what, said) in [
            ("Files changed in it: ", &files),
            (
                "Long outputs in it, the latest first, each with its lines there:",
                &outputs,
            ),
        ] {
            if !said.is_empty() {
                let _ = write!(told, "\n{what}{said}");
                held.extend(names(said));
                left = left.saturating_sub(said.len() as u64 / 4);
            }
        }
        let names = self.names.told(&held, now, left);
        if !names.is_empty() {
            let _ = write!(told, "\nNames met in it: {names}");
        }
        told.push_str("\n</taken_out>");
        told
    }

    /// How much went, in words.
    fn went(&self) -> String {
        let went = [
            (
                self.calls.len() + self.prior_counts.0,
                "calls with what they returned",
            ),
            (self.outputs.len() + self.prior_counts.1, "outputs of calls"),
            (self.said + self.prior_counts.2, "messages of the user's"),
        ];
        let went = went.iter().filter(|(count, _)| *count > 0);
        let went: Vec<String> = went
            .map(|(count, what)| format!("{count} {what}"))
            .collect();
        went.join(" and ")
    }

    /// The files changed, in at most `most` tokens: those changed last, and how many more there were.
    fn files(&self, most: u64) -> String {
        let told = fitting(self.changed.iter().rev().cloned(), most);
        let more = self.changed.len() - told.len() + self.prior_changed_more;
        match (told.is_empty(), more) {
            (_, 0) => told.join(", "),
            (true, more) => format!("{more} files"),
            (false, more) => format!("{} and {more} more", told.join(", ")),
        }
    }

    /// The long outputs, in at most `most` tokens: the latest, and how to find those before them.
    fn outputs(&self, most: u64) -> String {
        let primary = self
            .shelf
            .as_ref()
            .map(|s| s.file.as_str())
            .or(self.prior_shelf.as_deref());
        let secondary = self
            .shelf
            .as_ref()
            .and(self.prior_shelf.as_deref())
            .filter(|prev| Some(*prev) != primary);
        let current = (self.calls.iter().rev())
            .filter_map(|went| went.returned.map(|lines| (went, lines)))
            .map(|(went, (first, last))| format!("\n- {}: {first}-{last}", went.title));
        let prior = self.prior_outputs.iter().filter_map(|(line, src)| {
            if Some(src.as_str()) == primary {
                Some(format!("\n{line}"))
            } else if Some(src.as_str()) == secondary {
                Some(format!("\n{line} (in {src})"))
            } else {
                None
            }
        });
        let all: Vec<String> = current.chain(prior).collect();
        let total = all.len();
        let told = fitting(all.into_iter(), most);
        let more = total - told.len();
        let mut told = told.concat();
        if more > 0 {
            let _ = write!(
                told,
                "\n- {more} before them: `rg -n '^#### returned'` lists all"
            );
        }
        told
    }
}

fn parse_output_entry(line: &str, current_shelf: Option<&str>) -> Option<(String, String)> {
    // Entries tagged `(in <path>)` came from an older shelf that is dropped on the next restart.
    if line.ends_with(')')
        && let Some((head, tail)) = line.rsplit_once(" (in ")
    {
        let src = tail.strip_suffix(')')?;
        return (Some(src) == current_shelf).then(|| (head.to_string(), src.to_string()));
    }
    current_shelf.map(|shelf| (line.to_string(), shelf.to_string()))
}

fn parse_intro(intro: &str, gone: &mut Gone) {
    if let Some((counts, rest)) = intro.split_once(" went out of this conversation up to here.") {
        for part in counts.split(" and ") {
            let mut words = part.trim().splitn(2, ' ');
            let Some(n) = words.next().and_then(|s| s.parse::<usize>().ok()) else {
                continue;
            };
            match words.next().unwrap_or_default() {
                "calls with what they returned" => gone.prior_counts.0 += n,
                "outputs of calls" => gone.prior_counts.1 += n,
                "messages of the user's" => gone.prior_counts.2 += n,
                _ => {}
            }
        }
        if rest.contains("Earlier shelf: ") || rest.contains("The recent text is in ") {
            gone.prior_evicted = true;
        }
        let after = rest
            .split("the whole text is in ")
            .nth(1)
            .or_else(|| rest.split("The recent text is in ").nth(1));
        if let Some(after) = after
            && let Some(path) = after.split(". What you do not").next()
            && !path.is_empty()
        {
            gone.prior_shelf = Some(path.to_string());
        }
    }
}

fn parse_files(files: &str, changed: &mut Vec<String>, extra: &mut usize) {
    let trimmed = if let Some((head, tail)) = files.rsplit_once(" and ")
        && let Some(n) = tail
            .strip_suffix(" more")
            .and_then(|s| s.parse::<usize>().ok())
    {
        *extra = extra.saturating_add(n);
        head
    } else if let Some(n) = files
        .strip_suffix(" files")
        .and_then(|s| s.parse::<usize>().ok())
    {
        *extra = extra.saturating_add(n);
        return;
    } else {
        files
    };
    // `files()` lists newest first; reverse so `changed` stays oldest-to-newest.
    for file in trimmed.rsplit(", ") {
        let file = file.trim();
        if !file.is_empty() && !changed.iter().any(|c| c == file) {
            changed.push(file.to_string());
        }
    }
}

/// The first of `texts` that `most` tokens hold.
fn fitting(texts: impl Iterator<Item = String>, most: u64) -> Vec<String> {
    let mut room = usize::try_from(most * 4).unwrap_or(usize::MAX);
    let fits = |text: &String| {
        let fits = text.len() + 2 <= room;
        room = room.saturating_sub(text.len() + 2);
        fits
    };
    texts.take_while(fits).collect()
}

impl Conversation {
    /// What is said of what went, if anything.
    pub(crate) fn told(&self) -> &str {
        let note = self.messages.note();
        note.and_then(|note| cut::read(note).pop())
            .unwrap_or_default()
    }

    /// Take back what was said of what went.
    pub(crate) fn untell(&mut self) {
        self.messages.drop_note();
    }

    /// Say what went, in one message before the step at place `upto`, with at most `most` tokens of
    /// files, outputs and names; what was said of it before goes. Nothing is said while nothing went.
    pub(crate) fn tell_gone(&mut self, upto: usize, most: u64) {
        self.untell();
        if !self.gone.has_any() {
            return;
        }
        let held: HashSet<&str> = (self.messages().iter())
            .flat_map(cut::read)
            .flat_map(names)
            .collect();
        let told = self.gone.told(&held, self.place(), most);
        self.messages.set_note(Message::User(told), upto);
    }
}
