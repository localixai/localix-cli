//! A part of a split at work. It begins with the text of its files and with what its check says, so
//! its first turn is the work itself. The check is run again once a turn has changed its files, and
//! when it passes, having failed before, the part is done: no turn goes on reading, on running the
//! check or on saying so.

use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Mutex;

use tools::shell::exit_code;
use tools::workspace::{Stamp, Workspace};

use super::asked::Part;
use super::kit::LONGEST_MS;
use crate::sync::lock;

/// How long a part waits for its check before it begins, in ms: what a turn that ran it instead would
/// cost. One that takes longer (a build, others waiting for the same lock) is run once there is
/// something to check.
const PATIENCE_MS: u64 = 2_000;
/// Files a part is given whole: the rest are named, for it to read what it needs of them.
const MOST_FILES: usize = 12;
/// Lines the conversation has read that are worth leaving out of a file.
const WORTH: usize = 20;
/// Characters of a file other parts name too that each is still given: past them, every part would
/// pay for the whole of what it needs a page of.
const SHORT: usize = 8_000;
/// Characters of a check's report a part is told, two thirds of them its end, where the failures are
/// counted: a check of what is not written yet fails at every step, and says little by it.
const MOST_TOLD: usize = 12_000;
/// How the report of a command ended at its limit begins.
const TIMED_OUT: &str = "Timed out";

/// What a part has llx do, and asks of what its agent did.
#[derive(Clone, Copy)]
pub(super) struct Does<'a> {
    /// Runs a command as the part's own, for as many ms at most, and gives what the model reads of
    /// it.
    pub(super) run: &'a (dyn Fn(&str, u64) -> String + Sync),
    /// How many patches the agent has made: a file it changes may be one the part did not name.
    pub(super) patches: &'a (dyn Fn() -> usize + Sync),
}

pub(super) struct Own<'a> {
    part: Part,
    /// What the conversation it was copied from has read.
    above: String,
    workspace: &'a Workspace,
    does: Does<'a>,
    stands: Mutex<Stands>,
}

/// The part's work at a moment: its files as they are on disk, and the patches made until then.
#[derive(PartialEq)]
struct Seen {
    files: Vec<Option<Stamp>>,
    patches: usize,
}

/// Where a part stands by its check, and the work its check last looked at.
#[derive(Default)]
enum Stands {
    /// Nothing is given to it yet.
    Before,
    /// Its own word alone tells when it is done: it has no check, or one that tells nothing, as it
    /// passed before any work or may not run.
    #[default]
    Unchecked,
    /// Its check took too long to be waited for before the work: nobody has seen it fail.
    Unseen(Seen),
    Fails(Seen),
    /// Its check passes, and was never seen to fail: it may have passed all along.
    Passes(Seen),
    /// Its check passes, having failed before: the part is done.
    Proven(Seen),
}

impl<'a> Own<'a> {
    pub(super) fn new(part: Part, above: String, workspace: &'a Workspace, does: Does<'a>) -> Self {
        Self {
            part,
            above,
            workspace,
            does,
            stands: Mutex::new(Stands::Before),
        }
    }

    /// The same part once more: it has its files, and its check fails on them as they are.
    pub(super) fn again(part: Part, workspace: &'a Workspace, does: Does<'a>) -> Self {
        let own = Self::new(part, String::new(), workspace, does);
        *lock(&own.stands) = Stands::Fails(own.seen());
        own
    }

    /// Whether its check has still to pass: it failed at its last run, or was never waited for.
    pub(super) fn owes(&self) -> bool {
        matches!(*lock(&self.stands), Stands::Fails(_) | Stands::Unseen(_))
    }

    /// How it is known that the part is done, once its check says so.
    pub(super) fn over(&self) -> Option<String> {
        let proven = matches!(*lock(&self.stands), Stands::Proven(_));
        let check = self.part.check.as_ref().filter(|_| proven)?;
        Some(format!("Its check passes: `{check}`."))
    }

    /// What the part is told before its next turn: its files and its check as it begins; then what
    /// the check says each time its work changed, but once it is done.
    pub(super) fn news(&self) -> Option<String> {
        // Taken out while the commands run, as no lock is held over them (R6): only the part's own
        // thread asks.
        let before = std::mem::take(&mut *lock(&self.stands));
        let (now, said) = match before {
            Stands::Before => self.begin(),
            Stands::Unchecked => (Stands::Unchecked, None),
            Stands::Unseen(ref seen)
            | Stands::Fails(ref seen)
            | Stands::Passes(ref seen)
            | Stands::Proven(ref seen) => match self.seen() {
                now if now == *seen => (before, None),
                now => self.checked(&before, now),
            },
        };
        *lock(&self.stands) = now;
        said
    }

    fn begin(&self) -> (Stands, Option<String>) {
        let mut files = String::new();
        for path in &self.part.common {
            self.file(path, SHORT, &mut files);
        }
        for path in self.part.files.iter().take(MOST_FILES) {
            self.file(path, usize::MAX, &mut files);
        }
        if let Some(rest) = self.part.files.get(MOST_FILES..).filter(|r| !r.is_empty()) {
            let _ = writeln!(files, "=== read what you need of: {}", rest.join(", "));
        }
        let mut said = vec![];
        if !files.is_empty() {
            said.push(crate::arrivals::given("files", files.trim_end()));
        }
        let mut stands = Stands::Unchecked;
        if let Some(check) = &self.part.check {
            let seen = self.seen();
            let report = (self.does.run)(check, PATIENCE_MS);
            let (now, tells) = match exit_code(&report) {
                Some(0) => (
                    Stands::Unchecked,
                    format!(
                        "Your check (`{check}`) passes already, so it cannot tell when your part \
                         is done: say so yourself."
                    ),
                ),
                Some(_) => (
                    Stands::Fails(seen),
                    format!(
                        "Your check (`{check}`), as things are:\n{}",
                        output(&report)
                    ),
                ),
                None if report.starts_with(TIMED_OUT) => (
                    Stands::Unseen(seen),
                    format!(
                        "Your check (`{check}`) takes a while: it is run once you change something."
                    ),
                ),
                // Refused, or killed: the model reads why.
                None => (
                    Stands::Unchecked,
                    format!("Your check (`{check}`) did not run:\n{}", output(&report)),
                ),
            };
            stands = now;
            said.push(tells);
        }
        (stands, (!said.is_empty()).then(|| said.join("\n")))
    }

    /// The check once more, on the work as it is `now`, `before` being what it came to last.
    fn checked(&self, before: &Stands, now: Seen) -> (Stands, Option<String>) {
        let Some(check) = &self.part.check else {
            return (Stands::Unchecked, None);
        };
        let report = (self.does.run)(check, LONGEST_MS);
        match (exit_code(&report), before) {
            (Some(0), Stands::Fails(_) | Stands::Proven(_)) => (Stands::Proven(now), None),
            (Some(0), _) => {
                let said = format!(
                    "Your check (`{check}`) passes after that. It took too long to be run before \
                     your work, so it may have passed all along: once your part is whole, say so \
                     yourself."
                );
                (Stands::Passes(now), Some(said))
            }
            (Some(_) | None, _) => {
                let said = format!("Your check (`{check}`) after that:\n{}", output(&report));
                (Stands::Fails(now), Some(said))
            }
        }
    }

    fn seen(&self) -> Seen {
        let named = self.part.files.iter().chain(&self.part.common);
        Seen {
            files: named.map(|path| self.workspace.stamp(path)).collect(),
            patches: (self.does.patches)(),
        }
    }

    /// Say the file at `path` as it is now, but for what the conversation has read of it; its name
    /// alone when that is more than `most` characters.
    fn file(&self, path: &str, most: usize, said: &mut String) {
        let report = (self.does.run)(&format!("cat -- {}", word(path)), LONGEST_MS);
        // Nothing follows `Output:` when nothing was printed.
        let text = (report.split_once("\nOutput:")).map_or(report.as_str(), |(_, text)| text);
        let text = text.strip_prefix('\n').unwrap_or(text);
        if exit_code(&report) != Some(0) {
            let _ = writeln!(said, "=== {path}: {}", text.trim());
            return;
        }
        if text.trim().is_empty() {
            let _ = writeln!(said, "=== {path}: empty");
            return;
        }
        let lines: Vec<&str> = text.lines().collect();
        let new = unread(&lines, &self.above);
        let _ = if new.is_empty() {
            writeln!(said, "=== {path}: as it is above")
        } else if text.len() > most {
            let long = lines.len();
            writeln!(
                said,
                "=== {path}, {long} lines: read the ones you need, if any"
            )
        } else if new.len() == lines.len() {
            writeln!(said, "=== {path}\n{}", lines.join("\n"))
        } else {
            let (from, to) = (new.start + 1, new.end);
            let rest = lines.get(new).unwrap_or_default().join("\n");
            writeln!(
                said,
                "=== {path}, lines {from} to {to} (the rest is as it is above)\n{rest}"
            )
        };
    }
}

/// A check's `report` as the part reads it: data (C5), its start and its end when it is long.
pub(super) fn output(report: &str) -> String {
    crate::arrivals::given("check", &short(report))
}

/// `report` whole, or its first and its last lines when it is long.
fn short(report: &str) -> String {
    if report.len() <= MOST_TOLD {
        return report.to_string();
    }
    let lines: Vec<&str> = report.lines().collect();
    // How many of `lines`, taken in their order, come to `most` characters.
    let within = |lines: &mut dyn Iterator<Item = &&str>, most: usize| {
        let mut left = most;
        lines
            .take_while(|line| {
                let fits = line.len() < left;
                left = left.saturating_sub(line.len() + 1);
                fits
            })
            .count()
    };
    let start = within(&mut lines.iter(), MOST_TOLD / 3);
    let end = lines.len() - within(&mut lines.iter().rev(), MOST_TOLD * 2 / 3);
    let (first, last) = (lines.get(..start), lines.get(end..));
    let (first, last) = (first.unwrap_or_default(), last.unwrap_or_default());
    let cut = end.saturating_sub(start);
    format!(
        "{}\n[{cut} lines left out]\n{}",
        first.join("\n"),
        last.join("\n")
    )
}

/// `path` as a word of a command: quoted when the shell would read anything in it.
fn word(path: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+@".contains(c);
    match !path.is_empty() && path.chars().all(plain) {
        true => path.to_string(),
        false => format!("'{}'", path.replace('\'', "'\\''")),
    }
}

/// The lines `above` does not hold: what it has from their start, and up to their end, is left out
/// where that is worth it (a line or two may stand there by chance, in another file). A file is read so: its start (`head`, `sed -n '1,200p'`), or its start
/// and its end, with the middle cut.
fn unread(lines: &[&str], above: &str) -> Range<usize> {
    let above = format!("\n{above}\n");
    let held = |part: &[&str]| above.contains(&format!("\n{}\n", part.join("\n")));
    // Whoever holds a run of lines holds each shorter one from the same end.
    let most = |lines: &[&str], run: fn(&[&str], usize) -> Range<usize>| {
        let lengths: Vec<usize> = (1..=lines.len()).collect();
        lengths.partition_point(|&n| lines.get(run(lines, n)).is_some_and(held))
    };
    let start = most(lines, |_, n| 0..n);
    if start == lines.len() && start >= WORTH {
        return start..start;
    }
    let rest = lines.get(start..).unwrap_or_default();
    let end = most(rest, |lines, n| lines.len() - n..lines.len());
    let kept = |run: usize| if run < WORTH { 0 } else { run };
    kept(start)..lines.len() - kept(end)
}

#[cfg(test)]
#[path = "part_tests.rs"]
mod tests;
