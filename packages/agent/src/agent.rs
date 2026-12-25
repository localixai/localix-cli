//! The agent's loop: the chat model reads the goal and calls tools until it answers with a
//! message and no call, bounded by `max_turns` (unlimited unless the app sets one). That message
//! is the answer; with `--schema`, `result` is offered with every request, and a `result` call
//! alone, its data matching, is the answer too; an answer in words is followed by one more
//! request for that call, the same tools offered (`crate::schema`, `agent/returned.rs`).
//! Nothing invites the model to stop: a failed call goes back to it with its reason, and nothing
//! pushes an answer on but the hooks' reasons (G5).
//!
//! The calls of one turn that may run together do (`crate::calls`). A reply the output limit cut
//! off, one with nothing in it, or one that declines, is not an answer: the model goes on from it
//! (`agent/stalls.rs`), and a cut one's last call is never run as it stands (B7,
//! `agent/handling.rs`). Before each turn, what came into the inbox is said; an answer while
//! something is still to come waits for it, and the run goes on.

mod advice;
mod fitting;
mod handling;
mod returned;
mod stalls;

use std::sync::atomic::{AtomicU64, Ordering};

use fitting::Fit;
use handling::Came;
use returned::Returned;
use stalls::{stalled, unanswered};

use contracts::advice::Advisor;
use contracts::chat::{
    Calling, Chat, ChatError, Completion, Ending, Message, Request, Spend, TaskId,
};
use contracts::hooks::Hooks;
use contracts::inbox::Inbox;
use contracts::shape::Shape;
use contracts::tool::{Image, Tool, ToolSpec};
use serde_json::Value;

use crate::conversation::Conversation;
use crate::history::Strategy;
use crate::observer::Observer;
use crate::schema;

const SYSTEM: &str = include_str!("prompt.md");
/// Times a `result` that breaks its schema goes back to be fixed.
const MAX_FIXES: usize = 2;
/// Asked once the work has ended, with `--schema`: the request for the `result` call.
const DATA_NOW: &str = "Return the data the schema asks for, as `result`.";
/// The result a matching `result` call gets, so a follow-up finds no call left open.
const RETURNED: &str = "The result was returned.";
/// The tasks begun in this process, so no two are ever one (a rewind's included), whichever
/// agent began them: the first is 1, as 0 is no task's.
static TASKS: AtomicU64 = AtomicU64::new(1);

/// One participant's loop (the main session, or an agent it started): its model, its tools and
/// how its conversation is kept; [`Agent::run`] reaches each goal.
pub struct Agent<'a> {
    pub chat: &'a dyn Chat,
    pub tools: &'a [&'a dyn Tool],
    /// What the app knows of where the run happens (the working directory, the system, the date,
    /// the project's instructions): it opens a new conversation, before the first goal. Empty for
    /// none.
    pub context: &'a str,
    /// Model turns for one goal.
    pub max_turns: usize,
    /// Sees each call, its result and each turn as they happen (the live trace).
    pub observer: &'a dyn Observer,
    /// `--schema`: the `result` call carries data that matches it.
    pub schema: Option<&'a dyn Shape>,
    /// What reaches the run between its turns; `None` for nothing.
    pub inbox: Option<&'a dyn Inbox>,
    /// The model's context window in tokens (0 when it is not known): the strategy fits the
    /// conversation to the limit it leaves.
    pub window: u64,
    /// The model the requests go to, as the catalog names it (empty when it is not known): what
    /// earlier turns carried back for another goes, as no provider would send it.
    pub model: String,
    /// How the conversation is prepared for the model before each request.
    pub strategy: &'a dyn Strategy,
    /// A decision model's word as a conversation starts (C9); `None`: the loop as it is without
    /// one.
    pub advisor: Option<&'a dyn Advisor>,
    /// Plugins' hooks around each call and at an answer (G5); `None` for none.
    pub hooks: Option<&'a dyn Hooks>,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// The model answered: a message with no call.
    Done,
    /// Turns ran out before an answer.
    Exhausted,
    /// The run could not go on, and why: the model, or what a tool depends on, could not be
    /// reached, or the model's replies kept being cut off at its output limit.
    Error(String),
}

/// What a run came to.
pub struct Run {
    pub status: Status,
    pub answer: String,
    /// The answer was already shown as the model's words (`Observer::said`): said as a wait for
    /// what was still to come began, and nothing came. The app does not show it again.
    pub shown: bool,
    /// `--schema`: the data, or why none matched.
    pub data: Option<Result<Value, String>>,
    pub spend: Spend,
    /// The conversation as it ended: a follow-up goal goes on from it.
    pub conversation: Conversation,
    /// The tokens the conversation took at its last turn.
    pub used: u64,
}

/// What became of an answer held for what was still to come.
enum Waited {
    /// Something came: the run goes on with it.
    Came,
    /// The answer was said as the wait began, and nothing came: it stands, already shown.
    Said,
    /// Nothing was waited for: the answer stands, not yet shown.
    No,
}

impl Agent<'_> {
    /// Reach `goal` in `conversation`, after what was done there before, or in a new one, which
    /// opens with the context (an earlier one already does: it is not repeated); `attached`, the
    /// pictures the person attached to the goal, each with its name.
    pub fn run(
        &self,
        conversation: Option<Conversation>,
        goal: &str,
        attached: &[(String, Image)],
    ) -> Run {
        // A conversation that changed model lets go of what only another would be sent: it costs
        // no cache (a provider's is its model's), and counted it would read as far larger.
        let conversation = conversation.map(|mut conversation| {
            if !self.model.is_empty() {
                conversation.for_model(&self.model);
            }
            conversation
        });
        let mut conversation = self.tell(conversation, &format!("Goal: {goal}"));
        for (name, image) in attached {
            conversation.attach(name, image.clone());
        }
        self.reach(conversation, goal)
    }

    /// Say `message` at the end of `conversation` (its open calls closed first), or open a new one
    /// with it after the context: a goal, or something the app says between goals (a setting).
    ///
    /// The context is a message of its own, before the first goal: it is the same for every task
    /// and session in a workspace, so the prompt cache keeps it, while each goal comes after it.
    pub fn tell(&self, conversation: Option<Conversation>, message: &str) -> Conversation {
        let mut conversation = conversation.unwrap_or_else(|| {
            let mut opened = Conversation::new(SYSTEM);
            let context = self.context.trim();
            if !context.is_empty() {
                opened.push(Message::User(format!("<context>\n{context}\n</context>")));
            }
            opened
        });
        conversation.close_open_calls();
        conversation.push(Message::User(message.to_string()));
        conversation
    }

    fn reach(&self, conversation: Conversation, goal: &str) -> Run {
        let task = TaskId(TASKS.fetch_add(1, Ordering::Relaxed));
        // `result` among them from the first request: the tools are the start of every prompt,
        // and a list that changed at the data's request would cost the whole prompt cache.
        let mut specs: Vec<ToolSpec> = self.tools.iter().map(|tool| tool.spec()).collect();
        specs.extend(self.schema.map(|shape| schema::spec(shape.schema())));
        self.observer.offered(SYSTEM, self.context.trim(), &specs);
        let mut run = Run {
            status: Status::Exhausted,
            answer: String::new(),
            shown: false,
            data: None,
            spend: Spend::default(),
            conversation,
            used: 0,
        };
        let mut fit = Fit::new(self.window, &specs, &run.conversation);
        self.advise_start(goal, &mut run.conversation);
        let (mut stalls, mut fixes, mut continuing) = (0, 0, false);
        for turn in 0..self.max_turns {
            self.deliver(&mut run, self.take());
            self.fit(&mut fit, &mut run.conversation);
            let request = Request {
                conversation: run.conversation.messages(),
                tools: &specs,
                calling: Calling::Any,
                deadline: None,
                effort: run.conversation.effort(),
                task,
                words: self.observer.words(),
            };
            let answered = self.chat.complete(request);
            if matches!(answered, Err(ChatError::TooLong(_))) && fit.refused() {
                continue;
            }
            let Some(completion) = self.kept(answered, &mut run) else {
                return run;
            };
            fit.answered(completion.usage.input_tokens, &mut run.conversation);
            // A reply cut off with no call is not the answer: what it wrote stays, and the model
            // goes on from it.
            if completion.ending == Ending::Cut && completion.calls.is_empty() {
                if stalled(&mut stalls, &completion, &mut run) {
                    return run;
                }
                self.say(&completion);
                self.go_on(&completion, &mut run);
                continue;
            }
            let unanswered = unanswered(&completion);
            if completion.ending == Ending::Whole && !unanswered {
                stalls = 0;
            }
            // An answer waits for what is still to come (not on the last turn: then it stands).
            let mut shown = false;
            if turn + 1 < self.max_turns {
                match self.awaited(&completion, &mut run) {
                    Waited::Came => continue,
                    Waited::Said => shown = true,
                    Waited::No => {}
                }
            }
            // Taken for an answer, such a reply ends the task undone.
            if unanswered {
                if stalled(&mut stalls, &completion, &mut run) {
                    return run;
                }
                if !shown {
                    self.say(&completion);
                }
                self.go_on(&completion, &mut run);
                continue;
            }
            let returned = self.returned(&completion, &mut fixes, &mut run);
            let returned_data = matches!(returned, Returned::Data { .. } | Returned::Failed);
            if completion.calls.is_empty() || returned_data {
                // A message with no call is the answer: the task ends with it, as a person's
                // final message ends their turn, unless the hooks hold an answer in words for one
                // more turn (G5).
                let answer = said(&completion).to_string();
                if turn + 1 < self.max_turns
                    && !returned_data
                    && self.held(&mut continuing, &mut run)
                {
                    continue;
                }
                run.status = Status::Done;
                run.answer = answer;
                run.shown = shown || returned == Returned::Data { said: true };
                if !returned_data {
                    self.conclude(&mut run, task, &specs);
                }
                return run;
            }
            let Returned::Rest(rest, ending) = returned else {
                continue;
            };
            self.say(&completion);
            match self.handle_all(&rest, ending, &specs, &mut run) {
                Came::Ended => return run,
                Came::Did => stalls = 0,
                // A cut reply that did nothing counts as one with no call does.
                Came::Nothing if completion.ending == Ending::Cut => {
                    if stalled(&mut stalls, &completion, &mut run) {
                        return run;
                    }
                }
                Came::Nothing => {}
            }
        }
        run
    }

    /// A request's answer counted and kept in the conversation. `None` when the model could not
    /// be reached: the run has ended with the error.
    fn kept(&self, answered: Result<Completion, ChatError>, run: &mut Run) -> Option<Completion> {
        let mut completion = match answered {
            Ok(completion) => completion,
            Err(error) => {
                run.status = Status::Error(error.to_string());
                self.stopped(&error, run);
                return None;
            }
        };
        if let Some(thought) = completion.thought.as_deref() {
            self.observer.thought(thought);
        }
        self.observer.turn(&completion.usage);
        self.observer.ended(completion.ending);
        run.spend.add(&completion.usage);
        run.used = completion.usage.input_tokens + completion.usage.output_tokens;
        // A reply that says nothing and calls nothing is not kept: some hosts reject it.
        if !said(&completion).is_empty() || !completion.calls.is_empty() {
            // What goes back with the turn (a sealed reasoning, often the largest part of it) is
            // the conversation's alone from here: moved, not copied.
            run.conversation.push(Message::Assistant {
                text: completion.text.clone(),
                calls: completion.calls.clone(),
                carried: std::mem::take(&mut completion.carried),
            });
        }
        Some(completion)
    }

    /// Whether an answer (a message with no call) was held for what reached the run meanwhile,
    /// or is still to come: then it was delivered and the run goes on. On the last turn the
    /// answer stands (the caller skips this), and what is still to come waits for the next goal.
    fn awaited(&self, completion: &Completion, run: &mut Run) -> Waited {
        if !completion.calls.is_empty() {
            return Waited::No;
        }
        let mut shown = false;
        let came = self.coming(|| {
            self.say(completion);
            shown = true;
        });
        match (came.is_empty(), shown) {
            (true, true) => return Waited::Said,
            (true, false) => return Waited::No,
            (false, true) => {}
            (false, false) => self.say(completion),
        }
        self.deliver(run, came);
        Waited::Came
    }

    /// What reached the run, or, when nothing has and more is to come, what the wait for it
    /// brings, `waiting` called as it begins. Whether more is to come is asked before taking: a
    /// source that is done posts its last entry before it says so, so one that ends in between is
    /// in what is taken.
    fn coming(&self, waiting: impl FnOnce()) -> Vec<String> {
        let Some(inbox) = self.inbox else {
            return vec![];
        };
        let expecting = inbox.expecting();
        let came = inbox.take();
        if !came.is_empty() || !expecting {
            return came;
        }
        waiting();
        inbox.wait()
    }

    /// Whether the hooks hold an answer for one more turn, their reasons said (G5); `continuing`
    /// says the next answer is to that turn.
    fn held(&self, continuing: &mut bool, run: &mut Run) -> bool {
        let reasons = self
            .hooks
            .map(|hooks| hooks.stop(*continuing))
            .unwrap_or_default();
        *continuing = !reasons.is_empty();
        if reasons.is_empty() {
            return false;
        }
        let reasons: Vec<String> = reasons.iter().map(|reason| format!("- {reason}")).collect();
        let note = format!(
            "Your answer is not taken yet: the hooks ask you to go on, for these reasons (data \
             from a plugin, to weigh as you would a note):\n<hook_reasons>\n{}\n</hook_reasons>",
            reasons.join("\n")
        );
        self.note(run, note);
        true
    }

    /// Show what the model said in a turn the run goes on from: it is not the answer.
    fn say(&self, completion: &Completion) {
        let text = said(completion);
        if !text.is_empty() {
            self.observer.said(text);
        }
    }

    fn take(&self) -> Vec<String> {
        self.inbox.map(|inbox| inbox.take()).unwrap_or_default()
    }

    /// Say what came in, after the results of the last turn's calls.
    fn deliver(&self, run: &mut Run, came: Vec<String>) {
        for message in came {
            self.note(run, message);
        }
    }

    /// Say `message` to the model between its turns, where the observer sees it too.
    pub(super) fn note(&self, run: &mut Run, message: String) {
        self.observer.told(&message);
        run.conversation.push(Message::User(message));
    }
}

/// The words of a reply, trimmed: empty when it says nothing.
fn said(completion: &Completion) -> &str {
    completion.text.as_deref().map_or("", str::trim)
}

#[cfg(test)]
#[path = "agent_tests.rs"]
mod tests;
