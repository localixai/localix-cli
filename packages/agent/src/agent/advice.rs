//! The advisor's word as a conversation's first task starts (C9): the level it thinks at.

use contracts::chat::Message;

use super::{Agent, Run};
use crate::conversation::Conversation;

/// Whether a task opens its conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opening {
    /// A new conversation: its level may still be chosen.
    Fresh,
    /// One that goes on (a follow-up, a fork): its level stays.
    Continued,
}

/// Where a task starts: its goal, and whether it opens the conversation.
#[derive(Debug, Clone, Copy)]
pub(super) struct Begun<'g> {
    goal: &'g str,
    opening: Opening,
}

impl<'g> Begun<'g> {
    /// The task whose goal is the last message of `conversation`. It opens the conversation when
    /// the model has said nothing there yet (what came before is the app's: a brief, a mode).
    pub(super) fn at(goal: &'g str, conversation: &Conversation) -> Self {
        let messages = conversation.messages();
        let opening = match (messages.iter()).any(|m| matches!(m, Message::Assistant { .. })) {
            true => Opening::Continued,
            false => Opening::Fresh,
        };
        Self { goal, opening }
    }
}

impl Agent<'_> {
    /// The advisor's level for a conversation the task opens; one that goes on is not asked.
    pub(super) fn advise_start(&self, begun: &Begun<'_>, run: &mut Run) {
        let Some(advisor) = self.advisor.filter(|_| begun.opening == Opening::Fresh) else {
            return;
        };
        if let Some(effort) = advisor.level(begun.goal) {
            run.conversation.set_effort(Some(effort));
        }
    }
}

#[cfg(test)]
#[path = "advice_tests.rs"]
mod tests;
