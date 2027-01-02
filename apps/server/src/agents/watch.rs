//! What an agent's run shows, and how its approvals read. Its calls go to its own view in the
//! interface (the person switches to it) and, as one line each, under the call running in the
//! main session; its turns count in the trace and in `--json` as the task's. Its approvals name
//! it, so the person knows which agent asks.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use agent::observer::Observer;
use contracts::chat::{Ending, Message, ToolCall, Usage, Words};
use contracts::gate::{Effect, Gate, Verdict};
use contracts::history::{HistoryError, PriorConversation, Record, SnapshotKind, Step};
use contracts::pace::Pace;
use contracts::tool::{ToolError, ToolOutput, ToolSpec};

use super::kit::PATCH;
use crate::output::{Output, Written, logged};
use crate::printable;
use crate::server::label::{doing, label, works_on};
use protocol::Event;

/// Watches one agent's run.
pub(crate) struct Watch<'a> {
    pub output: &'a Output,
    /// Its session id: where the interface shows it.
    pub id: &'a str,
    pub name: &'a str,
    /// The words of its reply being written, sent to its view.
    pub written: Written,
    /// How many patches it has made.
    pub patches: AtomicUsize,
    /// Active WAL writer for this subagent's own session, when opened.
    pub journal: Option<(u64, &'a dyn Record, Instant)>,
    /// Start times of in-flight tool calls for accurate per-step duration logging.
    pub call_started: Mutex<HashMap<String, Instant>>,
    /// First incremental WAL write failure during this subagent task so commit can recover or
    /// refuse to commit an incomplete `TaskEnd`.
    pub wal_error: Mutex<Option<String>>,
    /// Failed incremental step writes queued for replay before committing subagent `TaskEnd`.
    pub failed_steps: Mutex<Vec<crate::output::FailedStep>>,
}

impl Watch<'_> {
    fn note_wal_error(&self, what: &str, error: &HistoryError) {
        log::warn!("subagent {} {what} not saved: {error}", self.id);
        crate::sync::lock(&self.wal_error).get_or_insert_with(|| error.to_string());
    }
    /// Send `event` to the agent's view.
    pub(crate) fn show(&self, event: Event) {
        if let Some(ui) = self.output.ui() {
            ui.for_lane(self.id).send(event);
        }
    }

    fn elapsed_ms(&self) -> u64 {
        self.journal.map_or(0, |(_, _, started)| {
            u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
        })
    }
}

impl Words for Watch<'_> {
    fn more(&self, text: &str) {
        self.written.more(text, |event| self.show(event));
    }

    fn thought(&self, text: &str) {
        self.written.thought(text, |event| self.show(event));
    }

    fn pace(&self, pace: Pace) {
        self.written.pace(pace, |event| self.show(event));
    }

    fn again(&self) {
        self.written.again(|event| self.show(event));
    }

    fn waits(&self, why: &str, pause: std::time::Duration) {
        logged::waits(self.id, why, pause);
        Written::waits(why, pause, |event| self.show(event));
    }
}

impl Observer for Watch<'_> {
    fn words(&self) -> &dyn Words {
        self
    }

    fn call(&self, call: &ToolCall) {
        logged::call(self.id, call);
        self.output.recorded_call(self.name, call);
        let label = label(&call.name, &call.arguments);
        if let Some((task_id, journal, _)) = self.journal {
            crate::sync::lock(&self.call_started).insert(call.id.clone(), Instant::now());
            let step = Step {
                what: call.name.clone(),
                detail: printable::cut(&doing(&label), 120),
                agent: self.name.to_string(),
                at_ms: self.elapsed_ms(),
                ..Default::default()
            };
            if let Err(error) = journal.step_start(task_id, &call.id, &step) {
                self.note_wal_error("step start", &error);
                crate::sync::lock(&self.failed_steps).push(crate::output::FailedStep::Start(
                    task_id,
                    call.id.clone(),
                    step,
                ));
            }
        }
        self.show(Event::Call {
            call: call.id.clone(),
            name: call.name.clone(),
            label,
            on: works_on(&call.name, &call.arguments),
        });
    }

    fn result(&self, call: &ToolCall, outcome: &Result<ToolOutput, ToolError>) {
        if call.name == PATCH && outcome.is_ok() {
            self.patches.fetch_add(1, Ordering::SeqCst);
        }
        logged::result(self.id, call, outcome);
        self.output.recorded_result(self.name, call, outcome);
        if let Some((task_id, journal, _)) = self.journal {
            let ms = crate::sync::lock(&self.call_started)
                .remove(&call.id)
                .map_or(0, |t| {
                    u64::try_from(t.elapsed().as_millis()).unwrap_or(u64::MAX)
                });
            let mut start_failed = false;
            for item in crate::sync::lock(&self.failed_steps).iter_mut().rev() {
                if let crate::output::FailedStep::Start(_, cid, step) = item
                    && *cid == call.id
                {
                    step.ms = ms;
                    step.failed = outcome.is_err();
                    start_failed = true;
                    break;
                }
            }
            let end_err = journal.step_end(task_id, &call.id, ms, outcome.is_err());
            if let Err(error) = &end_err {
                self.note_wal_error("step end", error);
            }
            if end_err.is_err() || start_failed {
                crate::sync::lock(&self.failed_steps).push(crate::output::FailedStep::End(
                    task_id,
                    call.id.clone(),
                    ms,
                    outcome.is_err(),
                ));
            }
        }
        let label = label(&call.name, &call.arguments);
        // Said once it is done, as it reads (`scout: Ran cargo test`): not while it runs still.
        let what = format!("{} {}", label.done, label.subject);
        self.output
            .substep(format!("{}: {}", self.name, what.trim()));
        self.show(Event::Result {
            call: call.id.clone(),
            name: call.name.clone(),
            label,
            outcome: crate::server::wire::outcome(outcome),
        });
    }

    fn said(&self, text: &str) {
        logged::said(self.id, text);
        self.output.recorded_said(self.name, text);
        self.show(Event::Answer(text.to_string()));
    }

    fn thought(&self, text: &str) {
        self.output.recorded_thought(self.name, text);
    }

    fn offered(&self, system: &str, context: &str, tools: &[ToolSpec]) {
        self.output
            .recorded_offered(self.name, system, context, tools);
    }

    fn told(&self, text: &str) {
        self.output.recorded_told(self.name, text);
    }

    fn ended(&self, ending: Ending) {
        self.output.recorded_ended(self.name, ending);
    }

    fn turn(&self, usage: &Usage) {
        logged::turn(self.id, usage);
        self.written.over(|event| self.show(event));
        self.show(Event::Spent(usage.input_tokens + usage.output_tokens));
        if let Some(miss) = self.output.turn_by(self.name, usage) {
            self.show(Event::Note(miss));
        }
    }

    fn summing_up(&self) {
        self.written.summing_up(|event| self.show(event));
    }

    fn fitted(&self, report: &agent::history::Report) {
        self.written.over(|event| self.show(event));
        let note = self.output.fitted_by(self.name, report);
        self.show(Event::Note(note));
    }

    fn appended(&self, message: &Message) -> bool {
        let Some((_, journal, _)) = self.journal else {
            return false;
        };
        if let Err(error) = journal.message(message) {
            self.note_wal_error("message", &error);
            return false;
        }
        true
    }

    fn compacted(
        &self,
        messages: &[Message],
        places: &[usize],
        next_place: usize,
        upto: Option<usize>,
        note_index: Option<usize>,
    ) -> bool {
        let Some((_, journal, _)) = self.journal else {
            return false;
        };
        let kind = upto.map_or(SnapshotKind::Replace, |_| SnapshotKind::Compaction);
        journal
            .snapshot_with(messages, places, next_place, kind, upto, note_index)
            .inspect_err(|e| self.note_wal_error("snapshot", e))
            .is_ok()
    }
}

/// The gate as an agent asks it: each effect's summary starts with the agent's name.
pub(crate) struct Labeled<'a> {
    pub inner: &'a dyn Gate,
    pub label: String,
}

impl Gate for Labeled<'_> {
    fn check(&self, effect: Effect) -> Verdict {
        let summary = format!("[agent {}] {}", self.label, effect.summary);
        self.inner.check(Effect {
            summary: &summary,
            ..effect
        })
    }
}

/// The chat model, stopped when this agent is.
pub(super) struct Stoppable<'a> {
    pub(super) inner: &'a dyn contracts::chat::Chat,
    pub(super) stop: &'a (dyn Fn() -> bool + Sync),
}

impl contracts::chat::Chat for Stoppable<'_> {
    fn complete(
        &self,
        request: contracts::chat::Request,
    ) -> Result<contracts::chat::Completion, contracts::chat::ChatError> {
        if (self.stop)() {
            return Err(contracts::chat::ChatError::Unavailable(
                "the agent was stopped".into(),
            ));
        }
        let words = crate::brake::Wanted::new(request.words, self.stop);
        self.inner.complete(contracts::chat::Request {
            words: &words,
            ..request
        })
    }
}

/// What the main agent reads of a task that ended as `status` says, with `answer`, stopped by the
/// person or by a limit where `halt` says so.
pub(super) fn account(
    status: &agent::agent::Status,
    answer: &str,
    halt: Option<crate::brake::Halt>,
) -> String {
    match (status, halt) {
        (agent::agent::Status::Exhausted, _) => "It ran out of turns before an answer.".into(),
        (agent::agent::Status::Error(why), None) => format!("It stopped: {why}."),
        (agent::agent::Status::Done | agent::agent::Status::Error(_), Some(_))
            if answer.is_empty() =>
        {
            "It was stopped before it answered.".into()
        }
        (agent::agent::Status::Done | agent::agent::Status::Error(_), _) => answer.into(),
    }
}

/// Snapshot state captured for subagent WAL recovery before committing `TaskEnd` (P1-01, P1-06).
pub(super) struct ChildRecovery {
    pub(super) prior: Vec<PriorConversation>,
    pub(super) messages: Vec<Message>,
    pub(super) places: Vec<usize>,
    pub(super) next_place: usize,
    pub(super) note_index: Option<usize>,
}

impl ChildRecovery {
    pub(super) fn capture(conv: &agent::conversation::Conversation) -> Self {
        let (places, next_place) = conv.places();
        Self {
            prior: agent::conversation::prior_snapshots(conv),
            messages: conv.messages().to_vec(),
            places,
            next_place,
            note_index: agent::conversation::snapshot_meta(conv).1,
        }
    }
}

/// Replay any failed subagent step writes and conversation snapshots before committing `TaskEnd`.
pub(super) fn commit_child_wal(
    wal: Result<(u64, Box<dyn Record>), HistoryError>,
    failed_steps: &[crate::output::FailedStep],
    recovery: Option<ChildRecovery>,
    (status, answer, at): (&str, &str, u64),
) -> Result<u64, HistoryError> {
    let (task_id, record) = wal?;
    for step in failed_steps {
        match step {
            crate::output::FailedStep::Start(tid, cid, s) => record.step_start(*tid, cid, s)?,
            crate::output::FailedStep::End(tid, cid, ms, f) => {
                record.step_end(*tid, cid, *ms, *f)?
            }
        }
    }
    if let Some(rec) = recovery {
        agent::conversation::persist_recovery(
            record.as_ref(),
            &rec.prior,
            (&rec.messages, &rec.places, rec.next_place, rec.note_index),
        )?;
    }
    record.end_task(task_id, status, answer, at)?;
    Ok(record.seq())
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;
