//! The `agents` tool's `split`: the pieces of the work that need nothing of each other, each done by
//! a copy of the main conversation, all at the same time. The call returns once every part is done,
//! with what each did and what the check of the whole says, so the main agent spends one turn on
//! naming the parts and one on reading what they came to.
//!
//! Parts share a workspace, and often a build: one that does not compile yet fails the checks of
//! all. So a part whose check has still to pass as it ends is checked again once all are written,
//! and goes on, once, when it still fails.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::atomic::Ordering;

use contracts::tool::{ToolError, ToolOutput};
use tools::shell::exit_code;

use super::asked::{Context, Part};
use super::kit::Tools;
use super::tool::AgentsTool;
use super::{Child, MAX_WORKING, POLL, State, part};

/// A part begun: its session's id and its name.
type Begun = (String, String);

/// What waits for a place among the agents at work.
enum Next {
    Part(Part),
    /// An agent goes on with its part, told this.
    Again(Begun, String),
}

/// A split being carried out.
struct Work {
    left: VecDeque<Next>,
    begun: Vec<Begun>,
    /// What of it could not be, and why.
    failed: Vec<String>,
}

/// How a wait for the parts ended.
#[derive(PartialEq)]
enum Waited {
    /// Every part has ended.
    Out,
    /// The person wrote meanwhile.
    Steered,
}

impl AgentsTool<'_, '_> {
    pub(super) fn split(
        &self,
        parts: Vec<Part>,
        then: Option<&str>,
    ) -> Result<ToolOutput, ToolError> {
        self.registry.split.store(true, Ordering::SeqCst);
        let mut work = Work {
            begun: Vec::with_capacity(parts.len()),
            left: parts.into_iter().map(Next::Part).collect(),
            failed: vec![],
        };
        let came = self.carry_out(&mut work, then);
        // However it ended: an agent left open would count against those of the next task.
        self.let_go(&work.begun);
        came
    }

    fn carry_out(&self, work: &mut Work, then: Option<&str>) -> Result<ToolOutput, ToolError> {
        let count = work.left.len();
        let mut late = vec![];
        let mut waited = self.wait_out(work)?;
        if waited == Waited::Out {
            late = self.check_again(work);
            waited = self.wait_out(work)?;
        }
        let mut report = self.answers(&work.begun);
        for failed in &work.failed {
            let _ = write!(report, "\n\n{failed}");
        }
        if !late.is_empty() {
            let names = late.join("`, `");
            let _ = write!(
                report,
                "\n\nNow that all are written, the check of `{names}` passes too."
            );
        }
        if waited == Waited::Steered {
            return Ok(steered(report, &work.left, then));
        }
        report.push_str("\n\nAll the parts have ended.");
        if let Some(then) = then {
            let said = self.checked(then);
            let _ = write!(report, " Then `{then}`:\n{said}");
        }
        Ok(ToolOutput {
            report,
            shown: format!("{count} parts have ended"),
        })
    }

    /// Give each of the work's parts an agent as there is a place for one, and wait until all end.
    fn wait_out(&self, work: &mut Work) -> Result<Waited, ToolError> {
        loop {
            while self.registry.working() < MAX_WORKING
                && let Some(next) = work.left.pop_front()
            {
                self.go(next, work);
            }
            let busy = working(&self.registry.lock(), &work.begun);
            if busy == 0 && work.left.is_empty() {
                return Ok(Waited::Out);
            }
            if (self.kit.stopped)() {
                return Err(ToolError::Failed(crate::gate::STOPPED.into()));
            }
            if (self.kit.output.ui()).is_some_and(crate::server::Ui::steering) {
                return Ok(Waited::Steered);
            }
            (self.registry).wait_until(POLL, |state| working(state, &work.begun) < busy);
        }
    }

    /// Have an agent begin `next`, or go on with it. One that cannot is told with the rest: the
    /// others are at work by then, and the main agent must not take the whole for undone.
    fn go(&self, next: Next, work: &mut Work) {
        let (name, went) = match next {
            Next::Part(part) => {
                let (task, name) = (part.task.clone(), part.name.clone());
                let agent = self.add(part.name.clone(), Context::Fork, Some(part));
                let went = agent.and_then(|agent| {
                    work.begun.push(agent.clone());
                    self.start(&agent.0, &task)
                });
                (name.unwrap_or(task), went)
            }
            Next::Again((id, name), message) => (name, self.start(&id, &message)),
        };
        if let Err(why) = went {
            (work.failed).push(format!("`{name}` was not done ({why}): it is yours to do."));
        }
    }

    /// Run again the checks that had still to pass as their parts ended, now that all are written:
    /// the names of the parts whose check passes, those it still fails to go on with their part.
    fn check_again(&self, work: &mut Work) -> Vec<String> {
        let owing: Vec<(Begun, String)> = {
            let state = self.registry.lock();
            (ours(&state, &work.begun))
                .filter(|child| child.status == "done")
                .filter_map(|child| {
                    let given = child.part.as_ref().filter(|given| given.owes)?;
                    let agent = (child.session.id.clone(), child.session.name.clone());
                    Some((agent, given.part.check.clone()?))
                })
                .collect()
        };
        let mut pass = vec![];
        for (agent, check) in owing {
            let said = self.checked(&check);
            if exit_code(&said) == Some(0) {
                pass.push(agent.1);
                continue;
            }
            let message = format!(
                "Every part is written now, and your check (`{check}`) still fails. Mend what of \
                 it is in your own files; where all of it is another part's, say so in a line.\n{}",
                part::output(&said)
            );
            work.left.push_back(Next::Again(agent, message));
        }
        pass
    }

    /// `command`, which the model named, run as the main agent's own: what it reads of it.
    fn checked(&self, command: &str) -> String {
        let tools = Tools::new(self.kit, self.kit.gate, self.kit.stopped);
        let said = tools.own(self.hooks, command);
        self.kit.output.substep(format!("Ran {command}"));
        said
    }

    /// The split is over: its agents go, one still at work once it ends.
    fn let_go(&self, begun: &[Begun]) {
        let mut state = self.registry.lock();
        for child in &mut state.children {
            if begun.iter().any(|(id, _)| *id == child.session.id) {
                child.open = child.working;
                if let Some(assigned) = &mut child.part {
                    assigned.leaves = true;
                }
            }
        }
    }

    /// What the parts `begun` answered, in the order they were named.
    fn answers(&self, begun: &[Begun]) -> String {
        let answers = begun.iter().map(|(id, name)| {
            let queue = &self.registry.queue;
            let came = queue.take_keyed(crate::arrivals::AGENT_RESULT, &[id.as_str()]);
            let came: Vec<String> = came.iter().map(|entry| entry.render()).collect();
            match came.is_empty() {
                true => format!("`{name}` has not answered."),
                false => came.join("\n\n"),
            }
        });
        answers.collect::<Vec<_>>().join("\n\n")
    }
}

/// The person wrote while the parts were at work: the main agent reads it at once. The parts begun
/// go on, and their answers come to it by themselves; nothing else of the split is done.
fn steered(mut report: String, left: &VecDeque<Next>, then: Option<&str>) -> ToolOutput {
    report.push_str(
        "\n\nThe person wrote to you: read it. The parts that have not answered go on, and their \
         answers come to you by themselves.",
    );
    let names: Vec<&str> = (left.iter())
        .map(|next| match next {
            Next::Part(part) => part.name.as_deref().unwrap_or(&part.task),
            Next::Again((_, name), _) => name,
        })
        .collect();
    if !names.is_empty() {
        let _ = write!(report, " Left as they are: {}.", names.join(", "));
    }
    if let Some(then) = then {
        let _ = write!(report, " `{then}` was not run.");
    }
    ToolOutput {
        report,
        shown: "Ended early to read your message".into(),
    }
}

/// The agents of the parts `begun`.
fn ours<'a>(state: &'a State, begun: &'a [Begun]) -> impl Iterator<Item = &'a Child> {
    let ours = |id: &str| begun.iter().any(|(begun, _)| begun == id);
    (state.children.iter()).filter(move |child| ours(&child.session.id))
}

/// How many of the parts `begun` are at work.
fn working(state: &State, begun: &[Begun]) -> usize {
    ours(state, begun).filter(|child| child.working).count()
}
