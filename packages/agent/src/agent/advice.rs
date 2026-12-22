//! The advisor's word as a conversation's first task starts (C9): the level it thinks at.

use contracts::chat::Message;

use super::Agent;
use crate::conversation::Conversation;

impl Agent<'_> {
    /// The advisor's level for a conversation the task of `goal` opens: the model has said nothing
    /// there yet (what came before is the app's: a brief, a mode). One that goes on (a follow-up, a
    /// fork) keeps its level and is not asked.
    pub(super) fn advise_start(&self, goal: &str, conversation: &mut Conversation) {
        let mut messages = conversation.messages().iter();
        if messages.any(|message| matches!(message, Message::Assistant { .. })) {
            return;
        }
        if let Some(effort) = self.advisor.and_then(|advisor| advisor.level(goal)) {
            conversation.set_effort(Some(effort));
        }
    }
}

#[cfg(test)]
#[path = "advice_tests.rs"]
mod tests;
