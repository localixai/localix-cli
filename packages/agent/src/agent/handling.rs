//! A turn's calls carried out and answered in the conversation.

use contracts::chat::{Ending, ToolCall};
use contracts::tool::{Tool, ToolError, ToolSpec};

use super::{Agent, Run, Status, stalls};
use crate::calls::{self, Outcome};

/// The answer to a call left unrun because one before it in its turn failed.
const NOT_RUN: &str = "not run: a call before it in this turn failed, and this one was written \
    expecting that call to succeed";

/// What a turn's calls came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Came {
    /// The run is over: a fatal failure, or the same calls again and again.
    Ended,
    /// At least one call did what it asked.
    Did,
    /// Every call failed or was left unrun.
    Nothing,
}

impl Agent<'_> {
    /// Carry out a turn's calls, those that may run together at once. Once a call fails, the
    /// turn's later calls are answered unrun: they were written expecting it to succeed (a check
    /// after a change that did not apply would test the old files). The last call of a reply the
    /// output limit cut off is never run as it stands: only what its tool can tell is whole (B7).
    pub(super) fn handle_all(
        &self,
        calls: &[ToolCall],
        ending: Ending,
        specs: &[ToolSpec],
        run: &mut Run,
    ) -> Came {
        let (whole, cut) = match (ending, calls.split_last()) {
            (Ending::Cut, Some((last, rest))) => (rest, Some(last)),
            (Ending::Cut | Ending::Whole, _) => (calls, None),
        };
        let parallel = |call: &ToolCall| calls::parallel(self.tools, specs, call);
        let (mut ends, mut failed, mut did) = (false, false, false);
        let mut start = 0;
        while start < whole.len() && !ends && !failed {
            let end = calls::batch_end(whole, start, parallel);
            let batch = &whole[start..end];
            let outcomes = if end - start == 1 {
                vec![self.handle(&whole[start], specs, calls::invoke)]
            } else {
                calls::together(batch, self.tools, specs, self.hooks, self.observer)
            };
            for (call, outcome) in batch.iter().zip(outcomes) {
                failed |= outcome.is_err();
                did |= outcome.is_ok();
                ends |= Self::record(call, outcome, run);
            }
            start = end;
        }
        if let Some(call) = cut.filter(|_| !ends && !failed) {
            let outcome = self.salvage(call, specs);
            did |= outcome.is_ok();
            ends |= Self::record(call, outcome, run);
            start = calls.len();
        }
        if ends {
            return Came::Ended;
        }
        for call in &calls[start..] {
            // A cut call is told so: sent again as it was, it would be cut again.
            let why = match cut {
                Some(cut) if std::ptr::eq(cut, call) => calls::CUT,
                Some(_) | None => NOT_RUN,
            };
            let outcome = Err(ToolError::Failed(why.into()));
            self.observer.call(call);
            self.observer.result(call, &outcome);
            answer_call(run, call, outcome);
        }
        if stalls::looping(run) {
            return Came::Ended;
        }
        if did { Came::Did } else { Came::Nothing }
    }

    /// Carry out what of `call`, cut off by the output limit, is whole: the call its tool makes of
    /// it run through the hooks, which see what runs, and the result told where the cut fell (B7).
    fn salvage(&self, call: &ToolCall, specs: &[ToolSpec]) -> Outcome {
        self.observer.call(call);
        let outcome = match calls::salvage(self.tools, specs, call) {
            calls::Cut::Whole(whole, cut) => {
                let run = || calls::invoke(self.tools, specs, &whole);
                calls::told(calls::hooked(self.hooks, specs, &whole, &run), &cut)
            }
            calls::Cut::Unrun(outcome) => outcome,
        };
        self.observer.result(call, &outcome);
        outcome
    }

    /// Carry out `call` with `how`, shown to the observer as it starts and ends.
    fn handle(
        &self,
        call: &ToolCall,
        specs: &[ToolSpec],
        how: fn(&[&dyn Tool], &[ToolSpec], &ToolCall) -> Outcome,
    ) -> Outcome {
        self.observer.call(call);
        let run = || how(self.tools, specs, call);
        let outcome = calls::hooked(self.hooks, specs, call, &run);
        self.observer.result(call, &outcome);
        outcome
    }

    /// Answer `call` with `outcome`; whether the run ends with it (a fatal failure).
    fn record(call: &ToolCall, outcome: Outcome, run: &mut Run) -> bool {
        let ends = match &outcome {
            Ok(_) | Err(ToolError::Failed(_)) => false,
            Err(ToolError::Fatal(why)) => {
                run.status = Status::Error(why.clone());
                true
            }
        };
        answer_call(run, call, outcome);
        ends
    }
}

/// Answer `call` in the conversation.
fn answer_call(run: &mut Run, call: &ToolCall, outcome: Outcome) {
    match outcome {
        Ok(output) => run.conversation.result(&call.id, &output.report),
        Err(error) => run.conversation.failure(&call.id, &error.to_string()),
    }
}
