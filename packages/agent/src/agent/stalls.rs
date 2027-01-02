//! A task that does not move, and what becomes of it: from a reply cut off at the output limit, one
//! with nothing in it, or one that declines to answer, the model is asked to go on, a few times in a
//! row at most; the same calls with the same results are said to be so, and end the task when they
//! go on; and what a reply the person stopped had said is kept.

use contracts::chat::{ChatError, Completion, Ending, Message};
use serde_json::Value;

use super::{Agent, Run, Status, said};

/// Replies in a row, cut off, empty or declined, with nothing done, that a task goes on from; the
/// next one ends it with an error.
const MAX_STALLS: usize = 3;
/// What the model is told when its output limit cut a reply off before it ended.
const GO_ON: &str = "Your last reply was cut off at your output limit before it ended. Go on \
from where it stopped, without repeating it; do a long piece of work in smaller steps.";
/// The same, when it was cut off while it was still thinking, its thought kept before this.
const GO_ON_THINKING: &str = "Your last reply was cut off at your output limit while you were \
still thinking; what you had thought is above. Go on from it without thinking it through again, \
and act: do a long piece of work in smaller steps.";
/// What it is told when its reply had no words and no call.
const EMPTY: &str = "Your last reply was empty: no words and no call. Go on with the task, or, \
if it is done, say what came of it.";
/// The same, when it thought and stopped there, its thought kept before this.
const EMPTY_THINKING: &str = "Your last reply ended with your thinking, which is above: no words \
and no call reached anyone. Go on from it: make the call, or, if the task is done, say what came \
of it.";
/// The same, when it declined to go on from what it had said, which is kept before this.
const DECLINED: &str = "Your last reply broke off after the words above: you declined to go on. Go \
on with the task, or, if you will not, say so and why.";

/// What it is told, with the person's next words, of a reply they stopped.
const STOPPED_THERE: &str = "Your reply above was stopped before its end.";

/// The same calls with the same results in a row: said at each of these many, and the task ended
/// at the last. A model that has not seen it by then goes on for as long as it is let; one that
/// waits for something slow, a minute a call, has half an hour for it.
const SAME: usize = 4;
const MAX_SAME: usize = 8 * SAME;
/// What starts the words added to such a result.
const REPEATED: &str = "\n\n[The same call with the same result, ";

/// Whether a reply that calls nothing is no answer: it says nothing, or the model declined to give
/// one, even midway through its words.
pub(super) fn unanswered(completion: &Completion) -> bool {
    completion.calls.is_empty() && (said(completion).is_empty() || completion.refusal.is_some())
}

/// `reply` is one more with nothing done; whether that is one too many in a row, the run ended with
/// the error: the model's own words where it declined to answer.
pub(super) fn stalled(stalls: &mut usize, reply: &Completion, run: &mut Run) -> bool {
    *stalls += 1;
    if *stalls <= MAX_STALLS {
        return false;
    }
    let how = match (reply.ending, reply.refusal.as_deref()) {
        (Ending::Whole, Some(why)) => {
            run.status = Status::Error(format!("the model declined to answer: {why}"));
            return true;
        }
        (Ending::Cut, _) => "were cut off at its output limit",
        (Ending::Whole, None) => "had nothing in them",
    };
    run.status = Status::Error(format!("the model's replies {how} {stalls} times in a row"));
    true
}

impl Agent<'_> {
    /// A reply cut off with no call, or one that is no answer, goes on: what it said is already kept,
    /// and when it said nothing, what it thought is kept as its words. A host drops a reasoning that a
    /// user message follows, so the model would think it all through again, to be cut off again.
    /// Words alone: the reasoning's own parts, cut midway, may be refused when they go back.
    /// The note to go on with reaches the model as the loop's own words (`Agent::note`).
    pub(super) fn go_on(&self, completion: &Completion, run: &mut Run) {
        let thought = (completion.thought.as_deref())
            .map(str::trim)
            .filter(|thought| said(completion).is_empty() && !thought.is_empty());
        if let Some(thought) = thought {
            run.conversation.push(Message::Assistant {
                text: Some(thought.into()),
                calls: vec![],
                carried: vec![],
            });
        }
        let note = match (completion.ending, thought) {
            (Ending::Cut, Some(_)) => GO_ON_THINKING,
            (Ending::Cut, None) => GO_ON,
            (Ending::Whole, Some(_)) => EMPTY_THINKING,
            (Ending::Whole, None) if said(completion).is_empty() => EMPTY,
            (Ending::Whole, None) => DECLINED,
        };
        self.note(run, note.into());
    }

    /// The model's words until the person stopped its reply are kept: they read them, and what
    /// they say next is about them.
    pub(super) fn stopped(&self, error: &ChatError, run: &mut Run) {
        let ChatError::Stopped { said, .. } = error else {
            return;
        };
        let said = said.trim();
        if !said.is_empty() {
            run.conversation.push(Message::Assistant {
                text: Some(said.into()),
                calls: vec![],
                carried: vec![],
            });
            self.note(run, STOPPED_THERE.into());
        }
    }
}

/// Outcome of checking whether the latest tool turn repeats earlier turns identically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Looping {
    Ok,
    /// A repeated-call nudge was appended to the last `ToolResult` in place (caller persists it).
    Nudged,
    /// Repeated identical calls exceeded `MAX_SAME` and ended the run with an error.
    Ended,
}

/// Look at the turn just carried out: when it is the same as those before it, calls and results,
/// that is said with its last result now and then; whether it was so for too long, the run ended.
pub(super) fn looping(run: &mut Run) -> Looping {
    let mut turns = turns(run.conversation.messages());
    let last = turns.next();
    let times = 1 + turns.take_while(|turn| last.as_ref() == Some(turn)).count();
    if times.is_multiple_of(MAX_SAME) {
        run.status = Status::Error(format!(
            "the model made the same call {times} times in a row, with the same result"
        ));
        return Looping::Ended;
    }
    if times.is_multiple_of(SAME) {
        run.conversation.add_to_result(&format!(
            "{REPEATED}{times} times in a row: asked again at once, it will not change. Do something \
             else, wait longer in one call if it takes time, or say what stands in the way.]"
        ));
        return Looping::Nudged;
    }
    Looping::Ok
}

/// A turn's calls, each by its name and arguments, and what they came to, the last first.
type Turn<'m> = (Vec<(&'m str, &'m Value)>, Vec<&'m str>);

/// The turns with calls, the last first, to the first message that is an answer in words.
fn turns(messages: &[Message]) -> impl Iterator<Item = Turn<'_>> {
    let mut before = messages.iter().rev();
    std::iter::from_fn(move || {
        let mut results = vec![];
        for message in before.by_ref() {
            match message {
                Message::ToolResult { content, .. } => {
                    results.push(content.split(REPEATED).next().unwrap_or_default());
                }
                Message::Assistant { calls, .. } if !calls.is_empty() => {
                    let calls = calls
                        .iter()
                        .map(|call| (call.name.as_str(), &call.arguments));
                    return Some((calls.collect(), results));
                }
                Message::Assistant { .. } | Message::System(_) => return None,
                // What came between two turns (a note, the person's words) changes neither.
                Message::User(_) | Message::Image { .. } => {}
            }
        }
        None
    })
}

#[cfg(test)]
#[path = "stalls_tests.rs"]
mod tests;
