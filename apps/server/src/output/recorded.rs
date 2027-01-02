//! Recording helpers on [`Output`] shared by the main run and its subagents: model turns,
//! conversation elisions, record JSONL, ATIF trajectory and WAL step persistence.

use std::fmt::Write as _;

use contracts::chat::{Ending, ToolCall, Usage};
use contracts::tool::{ToolError, ToolOutput, ToolSpec};

use super::{Output, told};
use crate::sync::lock;

impl Output {
    /// A model turn of `agent`'s (empty: the session's own), kept as a step of the task and
    /// counted in the session's spend; the note to show when it missed the prompt cache.
    pub(crate) fn turn_by(&self, agent: &str, usage: &Usage) -> Option<String> {
        let spent = contracts::history::Spent::from(usage);
        let at_ms = self.millis().saturating_sub(usage.millis);
        // The streams' clock is the wall's: a pause between tasks counts.
        let begun = crate::clock::now_ms().saturating_sub(usage.millis);
        let miss = lock(&self.streams).request(agent, &usage.model, (begun, usage.millis), &spent);
        let mut detail = format!("{} in · {} out", usage.input_tokens, usage.output_tokens);
        if let Some(miss) = &miss {
            let _ = write!(detail, " · cache missed: {}", miss.cause.words());
        }
        let step = contracts::history::Step {
            what: "model".into(),
            detail,
            agent: agent.to_string(),
            model: usage.model.clone(),
            at_ms,
            ms: usage.millis,
            failed: false,
            spent,
        };
        if let Some((task_id, journal)) = self.journal()
            && let Err(error) = journal.step_start(task_id, "", &step)
        {
            self.note_failed_step(
                super::FailedStep::Start(task_id, String::new(), step.clone()),
                &error,
            );
            log::warn!("session turn step not saved: {error}");
        }
        lock(&self.done).push((String::new(), step));
        self.record(agent, || {
            serde_json::json!({
                "kind": "turn",
                "model": usage.model,
                "input_tokens": usage.input_tokens,
                "cached_tokens": usage.cached_tokens,
                "written_tokens": usage.written_tokens,
                "output_tokens": usage.output_tokens,
                "cost": usage.cost,
                "ms": usage.millis,
            })
        });
        if let Some(atif) = &self.atif {
            atif.turn(agent, usage);
        }
        self.spend(spent);
        // A new conversation's first request is no news.
        miss.filter(|miss| miss.cause != crate::spend::Cause::Cold)
            .map(|miss| crate::spend::noted(agent, &miss))
    }

    /// `agent`'s conversation was made less before its next request, as `report` says: kept as a
    /// step, so the miss that follows is told by its cause. The note to show.
    pub(crate) fn fitted_by(&self, agent: &str, report: &agent::history::Report) -> String {
        let sizes = match (report.before, report.after) {
            (0, _) => String::new(),
            (before, after) => {
                let said = crate::spend::short;
                format!(" ({} → {} tokens)", said(before), said(after))
            }
        };
        let said = format!("{report}{sizes}");
        lock(&self.streams).elided(agent);
        let step = contracts::history::Step {
            what: "elided".into(),
            detail: said.clone(),
            agent: agent.to_string(),
            at_ms: self.millis(),
            ..Default::default()
        };
        if let Some((task_id, journal)) = self.journal()
            && let Err(error) = journal.step_start(task_id, "", &step)
        {
            self.note_failed_step(
                super::FailedStep::Start(task_id, String::new(), step.clone()),
                &error,
            );
            log::warn!("session elision step not saved: {error}");
        }
        lock(&self.done).push((String::new(), step));
        self.record(
            agent,
            || serde_json::json!({"kind": "elided", "stages": said, "told": report.told}),
        );
        if let Some(atif) = &self.atif {
            atif.fitted(agent, &said);
        }
        let whose = match agent {
            "" => String::new(),
            agent => format!(" ({agent})"),
        };
        format!("✻ Made room in the conversation{whose}: {said}\n")
    }

    /// What `agent`'s model is given before its goal, for the ATIF trajectory.
    pub(crate) fn recorded_offered(
        &self,
        agent: &str,
        system: &str,
        context: &str,
        tools: &[ToolSpec],
    ) {
        if let Some(atif) = &self.atif {
            atif.offered(agent, system, context, tools);
        }
    }

    /// What the run told `agent`'s model between turns, for the ATIF trajectory.
    pub(crate) fn recorded_told(&self, agent: &str, text: &str) {
        if let Some(atif) = &self.atif {
            atif.told(agent, text);
        }
    }

    /// How `agent`'s last reply ended, for the ATIF trajectory.
    pub(crate) fn recorded_ended(&self, agent: &str, ending: Ending) {
        if let Some(atif) = &self.atif {
            atif.ended(agent, ending);
        }
    }

    /// Reasoning text of `agent`'s turn, for the ATIF trajectory.
    pub(crate) fn recorded_thought(&self, agent: &str, text: &str) {
        if let Some(atif) = &self.atif {
            atif.thought(agent, text);
        }
    }

    /// Words `agent` said in a turn, in the record and ATIF trajectory.
    pub(crate) fn recorded_said(&self, agent: &str, text: &str) {
        self.record(agent, || serde_json::json!({"kind": "said", "text": text}));
        if let Some(atif) = &self.atif {
            atif.said(agent, text);
        }
    }

    /// A call of `agent`'s in the record, its arguments as the model wrote them.
    pub(crate) fn recorded_call(&self, agent: &str, call: &ToolCall) {
        self.record(agent, || {
            serde_json::json!({
                "kind": "call", "id": call.id, "name": call.name, "arguments": call.arguments,
            })
        });
        if let Some(atif) = &self.atif {
            atif.call(agent, call);
        }
    }

    /// What a call of `agent`'s came to in the record, whole, as the model read it.
    pub(crate) fn recorded_result(
        &self,
        agent: &str,
        call: &ToolCall,
        outcome: &Result<ToolOutput, ToolError>,
    ) {
        self.record(agent, || {
            serde_json::json!({
                "kind": "result", "id": call.id, "name": call.name, "content": told(outcome),
                "failed": outcome.is_err(),
            })
        });
        if let Some(atif) = &self.atif {
            atif.result(agent, call, outcome);
        }
    }
}
