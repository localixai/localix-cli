//! The chat model a session thinks with, switchable between tasks: `/login` puts in the one it
//! chose without rebuilding the agent, its tools or its conversation.

use std::sync::{Arc, Mutex};

use contracts::chat::{Chat, ChatError, Completion, Request};

use crate::choice::Choice;
use crate::providers::{self, Provider};
use crate::sync::lock;

pub(crate) struct LiveChat(Mutex<Arc<dyn Chat>>);

impl LiveChat {
    /// The model of `choice` (one that asks to sign in, when there is no sign-in yet), its keys
    /// read in `vars`.
    pub(crate) fn of(choice: &Choice, vars: providers::Vars) -> Self {
        let chat = choice
            .provider
            .chat_in(&choice.selection, vars)
            .unwrap_or_else(|| Box::new(SignedOut(choice.provider.clone())));
        Self::new(chat)
    }

    pub(crate) fn new(chat: Box<dyn Chat>) -> Self {
        Self(Mutex::new(Arc::from(chat)))
    }

    /// Think with `chat` from the next request on without blocking on an in-flight request (R6).
    pub(crate) fn set(&self, chat: Box<dyn Chat>) {
        *lock(&self.0) = Arc::from(chat);
    }
}

impl Chat for LiveChat {
    fn complete(&self, request: Request) -> Result<Completion, ChatError> {
        let chat = Arc::clone(&lock(&self.0));
        chat.complete(request)
    }
}

/// The chat model of a session not signed in yet: every request says how to sign in.
pub(crate) struct SignedOut(pub Provider);

impl Chat for SignedOut {
    fn complete(&self, _: Request) -> Result<Completion, ChatError> {
        Err(ChatError::Unavailable(format!(
            "not signed in to {}: type /login",
            self.0.name()
        )))
    }
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
