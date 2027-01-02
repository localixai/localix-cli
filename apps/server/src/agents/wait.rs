//! The `agents` tool's `wait`, and how it finds the agent a call names.

use std::time::{Duration, Instant};

use contracts::tool::{ToolError, ToolOutput};

use super::tool::AgentsTool;
use super::{POLL, State, asked};

impl AgentsTool<'_, '_> {
    /// Wait for one of `agents` (any agent working, when none is named) to answer.
    pub(super) fn wait(
        &self,
        agents: &[String],
        timeout: Duration,
    ) -> Result<ToolOutput, ToolError> {
        let named: Vec<String> = {
            let state = self.registry.lock();
            (agents.iter())
                .map(|agent| find(&state, agent).map(|at| state.children[at].session.id.clone()))
                .collect::<Result<_, _>>()?
        };
        let ui = self.kit.output.ui();
        let until = Instant::now() + timeout;
        loop {
            // Copy out state under `Registry::state` and release it before locking `Queue` (R6).
            let (active_ids, working): (Vec<String>, Vec<String>) = {
                let state = self.registry.lock();
                let active = (state.children.iter())
                    .filter(|c| c.run.busy())
                    .map(|c| c.session.id.clone())
                    .collect();
                let names = (state.children.iter())
                    .filter(|c| c.run.busy())
                    .map(|c| format!("`{}`", c.session.name))
                    .collect();
                (active, names)
            };
            let queue = &self.registry.queue;
            let targets: Vec<String> = match named.is_empty() {
                true => active_ids
                    .into_iter()
                    .chain(queue.keys(crate::arrivals::AGENT_RESULT))
                    .collect(),
                false => named.clone(),
            };
            let keys: Vec<&str> = targets.iter().map(String::as_str).collect();
            let answers: Vec<String> = queue
                .take_keyed(crate::arrivals::AGENT_RESULT, &keys)
                .iter()
                .map(|e| e.render())
                .collect();
            let still = match working.is_empty() {
                true => String::new(),
                false => format!("\n\nStill working: {}.", working.join(", ")),
            };
            if !answers.is_empty() {
                return Ok(ToolOutput::from(format!("{}{still}", answers.join("\n\n"))));
            }
            if (self.kit.stopped)() {
                return Err(ToolError::Failed(crate::gate::STOPPED.into()));
            }
            if ui.is_some_and(crate::server::Ui::steering) {
                return Ok(ToolOutput::showing(
                    format!(
                        "The wait ended: the person wrote to you. Read it, then wait again if you \
                         still need to.{still}"
                    ),
                    "Ended early to read your message",
                ));
            }
            let busy_count = {
                let state = self.registry.lock();
                state
                    .children
                    .iter()
                    .filter(|c| c.run.busy() && targets.contains(&c.session.id))
                    .count()
            };
            if busy_count == 0 {
                // One last check of the queue in case an agent posted between our first look and
                // its transition to idle (R7).
                let late: Vec<String> = queue
                    .take_keyed(crate::arrivals::AGENT_RESULT, &keys)
                    .iter()
                    .map(|e| e.render())
                    .collect();
                if !late.is_empty() {
                    return Ok(ToolOutput::from(format!("{}{still}", late.join("\n\n"))));
                }
                return Ok(ToolOutput::showing(
                    format!(
                        "No agent you wait for is working, and none has an answer waiting: an \
                         answer that came already is above, as an `<agent_result>` message.{still}"
                    ),
                    "None of them was working",
                ));
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(ToolOutput::from(format!(
                    "Timed out after {} s with no answer.{still}",
                    timeout.as_secs()
                )));
            }
            // Wait under `Registry::state` checking the target busy count so a finish right after
            // our look is never missed (R7).
            self.registry.wait_until(left.min(POLL), |state| {
                let now = state
                    .children
                    .iter()
                    .filter(|c| c.run.busy() && targets.contains(&c.session.id))
                    .count();
                now < busy_count
            });
        }
    }
}

/// The agent `agent` names, among those `state` holds: its name, or its session id. The index is
/// good while the caller keeps the guard (R7).
pub(super) fn find(state: &State, agent: &str) -> Result<usize, ToolError> {
    let wanted = asked::tidy(agent).unwrap_or_default();
    let at = (state.children.iter())
        .position(|child| child.session.id == agent.trim() || child.session.name == wanted);
    at.ok_or_else(|| {
        let names: Vec<String> = (state.children.iter())
            .map(|child| format!("`{}`", child.session.name))
            .collect();
        ToolError::Failed(match names.is_empty() {
            true => format!(
                "there is no agent `{agent}`: none was started in this session (an agent \
                 does not outlive the session it was started in)"
            ),
            false => format!(
                "there is no agent `{agent}`; there are {}",
                names.join(", ")
            ),
        })
    })
}
