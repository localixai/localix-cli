//! How a command or a file change is approved at the terminal, and nothing once the task is
//! stopped. Which effects are asked at all is the mode's (`mode::ModeGate`). The question goes to
//! the terminal itself (`/dev/tty`, Windows' console), so it works while stdin is a pipe, stdout carries JSON and
//! stderr goes to a file. What the question shows came from the model: its control characters are
//! escaped, so it reads as what will run.

use std::sync::Mutex;

use contracts::gate::{Effect, Gate, Verdict};

use crate::printable::printable;
use protocol::Approval;

mod refusal;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

pub(crate) use self::refusal::{Refusal, refused_before, refused_now};

// The terminal itself, as each system opens and reads it.
#[cfg(unix)]
use self::unix as os;
#[cfg(windows)]
use self::windows as os;

/// Times an unreadable answer is asked again before it counts as no.
const TRIES: usize = 3;
/// Refuses everything once the person stopped the task, and asks `inner` until then: nothing
/// more runs after Ctrl-C, not even what was approved while the question was open.
pub(crate) struct Stoppable<'a> {
    pub inner: &'a dyn Gate,
    pub stopped: &'a (dyn Fn() -> bool + Sync),
}

pub(crate) const STOPPED: &str = "the person stopped the task";

/// Hold `person`'s attention for one question (K3): an approval or an `ask`, from the main session
/// or from any agent working beside it, waits on the lock of the person the run has
/// (`Shared::asking`) for the one open to be answered.
pub(crate) fn one_question(person: &Mutex<()>) -> std::sync::MutexGuard<'_, ()> {
    crate::sync::lock(person)
}

impl Gate for Stoppable<'_> {
    fn check(&self, effect: Effect) -> Verdict {
        if (self.stopped)() {
            crate::plugins::refused();
            return Verdict::Deny(STOPPED.into());
        }
        // Stopped while the question was open: a late yes does not count, and a question that
        // Ctrl-C ended reads as the stop it was, not as a silent terminal.
        let verdict = self.inner.check(effect);
        let verdict = match (self.stopped)() {
            true => Verdict::Deny(STOPPED.into()),
            false => verdict,
        };
        if matches!(verdict, Verdict::Deny(_)) {
            crate::plugins::refused();
        }
        verdict
    }

    fn settled(&self, effect: Effect) -> Option<Verdict> {
        match (self.stopped)() {
            true => Some(self.check(effect)),
            false => self.inner.settled(effect),
        }
    }
}

/// Where a question is asked and its answer read.
pub(crate) trait Prompter: Send + Sync {
    /// Show `question` and read one line; `None` when nothing can be read.
    fn ask(&self, question: &str) -> Option<String>;
}

/// The terminal this process was started from, opened for each question so nothing holds it between
/// them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tty;

impl Tty {
    /// Whether there is a terminal to ask on. Only the terminal itself counts, not where stdin or
    /// stderr go: a process with none (CI, cron, `nohup`) cannot open it.
    pub(crate) fn available() -> bool {
        os::available()
    }
}

impl Prompter for Tty {
    fn ask(&self, question: &str) -> Option<String> {
        os::ask(question)
    }
}

/// Asks the person whether an effect may happen: yes, always for `again` (the words of what that
/// covers), or no; `None` when no answer can come. What "always" covers is the mode's
/// (`mode::ModeGate`).
pub(crate) trait Asker: Send + Sync {
    fn approve(&self, effect: &Effect, again: &str) -> Option<Approval>;
}

/// Asks at the terminal, on `prompter`, one question at a time on the person's lock `asking`.
pub(crate) struct TerminalGate<'a, P: Prompter> {
    pub prompter: P,
    pub asking: &'a Mutex<()>,
}

impl<P: Prompter> Asker for TerminalGate<'_, P> {
    fn approve(&self, effect: &Effect, again: &str) -> Option<Approval> {
        let tool = printable(effect.tool);
        let question = format!(
            "\n  {tool}: {}\n  allow? [y]es  [n]o (n <why> tells the agent)  [a]lways for {} > ",
            printable(effect.summary),
            printable(again)
        );
        let _asking = one_question(self.asking);
        for _ in 0..TRIES {
            if let Some(approval) = answer(&self.prompter.ask(&question)?) {
                return Some(approval);
            }
        }
        Some(Approval::No(None))
    }
}

/// The person's line as an answer; `None` when it is none of them. Approval is only the bare
/// word (`y`, `yes`, `a`, `always`): a line that says more ("yes, and then...") was likely meant
/// for something else, and is asked again. A refusal may say why (`n use make`). A bare Enter is
/// no: nothing runs that was not approved.
fn answer(line: &str) -> Option<Approval> {
    let line = line.trim();
    match line.to_ascii_lowercase().as_str() {
        "y" | "yes" => return Some(Approval::Yes),
        "a" | "always" => return Some(Approval::Always),
        _ => {}
    }
    let (word, rest) = line
        .split_once(|c: char| c.is_whitespace() || c == ':' || c == ',')
        .unwrap_or((line, ""));
    let rest = rest.trim_start_matches([':', ',']).trim();
    match word.to_ascii_lowercase().as_str() {
        "" | "n" | "no" => Some(Approval::No((!rest.is_empty()).then(|| rest.to_string()))),
        _ => None,
    }
}

/// What every refusal of the person says, where the tool puts it (after `not allowed: `): the
/// interface knows a declined call by the failure that contains it.
pub(crate) const DECLINED: &str = "the person declined it";

pub(crate) fn declined(why: Option<String>) -> String {
    match why {
        // What they said is the person speaking now, not a tool's error: it comes first.
        Some(why) => format!(
            "{DECLINED} and said: {why}\nThis is the person's instruction to you: follow it \
             before anything else."
        ),
        None => format!("{DECLINED}; do not try the same thing another way"),
    }
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
