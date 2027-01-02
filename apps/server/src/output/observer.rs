//! [`Output`] as the agent's [`Observer`]: each call, its result, the model's turns, what it said.
//! The interface is told each as an event; so is the trace, which the interface's code draws.

use agent::observer::Observer;
use contracts::chat::{Ending, Message, ToolCall, Usage, Words};
use contracts::pace::Pace;
use contracts::tool::{ToolError, ToolOutput, ToolSpec};
use std::sync::Arc;
use std::time::Duration;

use super::{Output, Written, human, json, logged};
use crate::printable;
use crate::server::label::{doing, label, works_on};
use crate::server::wire;
use crate::sync::lock;
use protocol::Event;

/// An incremental WAL step write that failed mid-task and must be replayed before `TaskEnd`.
#[derive(Clone)]
pub(crate) enum FailedStep {
    Start(u64, String, contracts::history::Step),
    End(u64, String, u64, bool),
}

/// Detaches the active WAL journal when a task finishes or unwinds.
pub(crate) struct Attached<'a>(&'a Output);

impl Drop for Attached<'_> {
    fn drop(&mut self) {
        *lock(&self.0.journal) = None;
    }
}

impl Output {
    /// Attach the session's WAL writer for the duration of one task (K8).
    pub(crate) fn attach_journal(
        &self,
        task_id: u64,
        record: Arc<dyn contracts::history::Record>,
    ) -> Attached<'_> {
        *lock(&self.journal_error) = None;
        lock(&self.failed_steps).clear();
        *lock(&self.journal) = Some((task_id, record));
        Attached(self)
    }

    /// Record an incremental WAL write failure observed during the current task.
    pub(super) fn note_journal_error(&self, error: &contracts::history::HistoryError) {
        let mut slot = lock(&self.journal_error);
        if slot.is_none() {
            *slot = Some(error.to_string());
        }
    }

    /// Record a failed step write so recovery replays it before committing `TaskEnd`.
    pub(super) fn note_failed_step(
        &self,
        step: FailedStep,
        error: &contracts::history::HistoryError,
    ) {
        self.note_journal_error(error);
        lock(&self.failed_steps).push(step);
    }

    /// Take the first incremental WAL write failure from the just-finished task, if any.
    pub(crate) fn take_journal_error(&self) -> Option<String> {
        lock(&self.journal_error).take()
    }

    /// Take any failed incremental step writes queued during the just-finished task.
    pub(crate) fn take_failed_steps(&self) -> Vec<FailedStep> {
        std::mem::take(&mut *lock(&self.failed_steps))
    }

    /// Snapshot the active WAL writer without holding `self.journal` across disk I/O (R6).
    pub(super) fn journal(&self) -> Option<(u64, Arc<dyn contracts::history::Record>)> {
        lock(&self.journal)
            .as_ref()
            .map(|(task, record)| (*task, Arc::clone(record)))
    }
}

impl Observer for Output {
    fn words(&self) -> &dyn Words {
        self
    }

    fn offered(&self, system: &str, context: &str, tools: &[ToolSpec]) {
        self.recorded_offered("", system, context, tools);
    }

    fn told(&self, text: &str) {
        self.recorded_told("", text);
    }

    fn ended(&self, ending: Ending) {
        self.recorded_ended("", ending);
    }

    fn call(&self, call: &ToolCall) {
        logged::call(&self.who(), call);
        self.recorded_call("", call);
        let label = label(&call.name, &call.arguments);
        let step = contracts::history::Step {
            what: call.name.clone(),
            detail: printable::cut(&doing(&label), 120),
            at_ms: self.millis(),
            ..Default::default()
        };
        if let Some((task_id, journal)) = self.journal()
            && let Err(error) = journal.step_start(task_id, &call.id, &step)
        {
            self.note_failed_step(
                FailedStep::Start(task_id, call.id.clone(), step.clone()),
                &error,
            );
            log::warn!("session step start not saved: {error}");
        }
        lock(&self.done).push((call.id.clone(), step));
        let event = Event::Call {
            call: call.id.clone(),
            name: call.name.clone(),
            label,
            on: works_on(&call.name, &call.arguments),
        };
        if let Some(ui) = &self.ui {
            return ui.send(event);
        }
        if self.json {
            self.event(&json::call(call, self.millis()));
        }
        self.draw(&event);
    }

    fn result(&self, call: &ToolCall, outcome: &Result<ToolOutput, ToolError>) {
        logged::result(&self.who(), call, outcome);
        self.recorded_result("", call, outcome);
        let now = self.millis();
        let mut done = lock(&self.done);
        let mut elapsed_ms = 0;
        if let Some((_, step)) = done.iter_mut().rev().find(|(id, _)| *id == call.id) {
            elapsed_ms = now.saturating_sub(step.at_ms);
            step.ms = elapsed_ms;
            step.failed = outcome.is_err();
        }
        drop(done);
        let mut start_failed = false;
        for item in lock(&self.failed_steps).iter_mut().rev() {
            if let FailedStep::Start(_, cid, step) = item
                && *cid == call.id
            {
                step.ms = elapsed_ms;
                step.failed = outcome.is_err();
                start_failed = true;
                break;
            }
        }
        if let Some((task_id, journal)) = self.journal() {
            if let Err(error) = journal.step_end(task_id, &call.id, elapsed_ms, outcome.is_err()) {
                self.note_failed_step(
                    FailedStep::End(task_id, call.id.clone(), elapsed_ms, outcome.is_err()),
                    &error,
                );
                log::warn!("session step end not saved: {error}");
            } else if start_failed {
                // `StepStart` was queued for replay; queue `StepEnd` after it so replay clears
                // `pending_calls` and preserves final duration/failure (P2-C).
                lock(&self.failed_steps).push(FailedStep::End(
                    task_id,
                    call.id.clone(),
                    elapsed_ms,
                    outcome.is_err(),
                ));
            }
        }
        let event = Event::Result {
            call: call.id.clone(),
            name: call.name.clone(),
            label: label(&call.name, &call.arguments),
            outcome: wire::outcome(outcome),
        };
        if let Some(ui) = &self.ui {
            return ui.send(event);
        }
        if self.json {
            self.event(&json::result(call, outcome, self.millis()));
        }
        self.draw(&event);
    }

    // `--json` has no event for it: the events are a contract, changed only with the schema.
    fn said(&self, text: &str) {
        logged::said(&self.who(), text);
        self.recorded_said("", text);
        let said = Event::Answer(text.to_string());
        if let Some(ui) = &self.ui {
            return ui.send(said);
        }
        self.draw(&said);
    }

    fn thought(&self, text: &str) {
        self.recorded_thought("", text);
    }

    fn summing_up(&self) {
        match &self.ui {
            Some(ui) => self.written.summing_up(|event| ui.send(event)),
            None => self.note("✻ Summing up the conversation so far\n"),
        }
    }

    fn fitted(&self, report: &agent::history::Report) {
        // A summary that never came leaves its reply open.
        if let Some(ui) = &self.ui {
            self.written.over(|event| ui.send(event));
        }
        if self.json && report.before > 0 {
            self.event(&json::compacted(report, self.millis()));
        }
        let note = self.fitted_by("", report);
        self.note(&note);
    }

    fn appended(&self, message: &Message) -> bool {
        if let Some((_, journal)) = self.journal()
            && let Err(error) = journal.message(message)
        {
            self.note_journal_error(&error);
            log::warn!("session message not saved: {error}");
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
        let kind = match upto {
            Some(_) => contracts::history::SnapshotKind::Compaction,
            None => contracts::history::SnapshotKind::Replace,
        };
        if let Some((_, journal)) = self.journal()
            && let Err(error) =
                journal.snapshot_with(messages, places, next_place, kind, upto, note_index)
        {
            self.note_journal_error(&error);
            log::warn!("session snapshot not saved: {error}");
            return false;
        }
        true
    }

    fn turn(&self, usage: &Usage) {
        logged::turn(&self.who(), usage);
        if let Some(ui) = &self.ui {
            self.written.over(|event| ui.send(event));
        }
        if let Some(miss) = self.turn_by("", usage) {
            self.note(&miss);
        }
        // A lane's tokens: its agents' turns count in their own lane.
        if let Some(ui) = &self.ui {
            ui.send(Event::Spent(usage.input_tokens + usage.output_tokens));
        }
        if self.json {
            self.event(&json::turn(usage, self.millis()));
        }
        // With `-v`, in a session too: the line itself reaches the interface as a note.
        if self.verbose {
            let line = Event::Note(human::turn(usage));
            match &self.ui {
                Some(ui) => ui.send(line),
                None => self.draw(&line),
            }
        }
    }
}

/// The words reach the interface alone: the trace, stdout and `--json` keep the answer whole.
impl Words for Output {
    fn more(&self, text: &str) {
        if let Some(ui) = &self.ui {
            self.written.more(text, |event| ui.send(event));
        }
    }

    fn thought(&self, text: &str) {
        if let Some(ui) = &self.ui {
            self.written.thought(text, |event| ui.send(event));
        }
    }

    fn pace(&self, pace: Pace) {
        if let Some(ui) = &self.ui {
            self.written.pace(pace, |event| ui.send(event));
        }
    }

    fn again(&self) {
        if let Some(ui) = &self.ui {
            self.written.again(|event| ui.send(event));
        }
    }

    fn waits(&self, why: &str, pause: Duration) {
        logged::waits(&self.who(), why, pause);
        match &self.ui {
            Some(ui) => Written::waits(why, pause, |event| ui.send(event)),
            None => self.note(&format!(
                "llx: {why}; asked again in {:.0?}\n",
                pause.max(Duration::from_secs(1))
            )),
        }
    }
}
