//! A task's conversation kept within what the model takes: made less before each request by the
//! strategy, which may ask its model to sum it up, its size read from what the last answer's usage
//! says a token of the estimate comes to; and shortened further when a host refuses it as too long
//! (its window is smaller than the catalog says, or it counts otherwise).

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use contracts::chat::{
    Calling, ChatError, Completion, Ending, Message, Request, Spend, TaskId, Words,
};
use contracts::tool::ToolSpec;

use super::{Agent, Run};
use crate::conversation::Conversation;
use crate::history::{Report, Teller, Told, held, specs as size_of};

/// How often in a row a conversation refused as too long is made shorter and asked again.
const MAX_REFUSED: usize = 3;

/// What a task's requests are fitted to.
pub(super) struct Fit {
    /// The model's window as it is taken to be: less than the catalog's once a host refused.
    window: u64,
    /// Real tokens per estimated one, from the last answer's usage, an earlier task's too.
    ratio: f64,
    /// The specs, estimated: they go with every request, so they count in the usage the ratio is
    /// taken from, and against the limit, but no stage can elide them.
    fixed: u64,
    /// The conversation of the last request, estimated.
    estimate: u64,
    refused: usize,
}

impl Fit {
    pub(super) fn new(window: u64, specs: &[ToolSpec], conversation: &Conversation) -> Self {
        Self {
            window,
            ratio: conversation.ratio(),
            fixed: size_of(specs),
            estimate: 0,
            refused: 0,
        }
    }

    /// An answer came, to `input` tokens (0 when its host did not say).
    pub(super) fn answered(&mut self, input: u64, conversation: &mut Conversation) {
        self.refused = 0;
        if input > 0 && self.estimate > 0 {
            self.ratio = (input as f64 / (self.estimate + self.fixed) as f64).clamp(0.3, 4.0);
            conversation.measured(self.ratio);
        }
    }

    /// The host refused the last request as too long: the window is taken to be smaller than what
    /// was sent. Whether to ask again.
    pub(super) fn refused(&mut self) -> bool {
        self.refused += 1;
        let sent = held((self.estimate + self.fixed) as f64 * self.ratio);
        self.window = sent / 4 * 3;
        self.refused <= MAX_REFUSED && self.window > 0
    }
}

/// The conversation's own model asked for a summary of it, as part of `task`.
struct Asking<'a> {
    agent: &'a Agent<'a>,
    specs: &'a [ToolSpec],
    task: TaskId,
    /// What the answers took.
    spent: Mutex<Spend>,
}

impl Teller for Asking<'_> {
    fn tell(&self, asked: &[Message]) -> Told {
        self.agent.observer.summing_up();
        let answered = self.agent.chat.complete(Request {
            conversation: asked,
            tools: self.specs,
            // Said in words: a changed choice would drop the messages from some caches (C4).
            calling: Calling::Any,
            deadline: None,
            task: self.task,
            words: &Unshown(self.agent.observer.words()),
        });
        let Ok(completion) = answered else {
            return Told::Unreached;
        };
        self.agent.observer.turn(&completion.usage);
        (self.spent.lock().unwrap_or_else(PoisonError::into_inner)).add(&completion.usage);
        match completion.text {
            Some(text) if completion.ending == Ending::Whole && completion.calls.is_empty() => {
                Told::Words(text)
            }
            Some(_) | None => Told::Nothing,
        }
    }
}

/// The reader of a reply's words, for one that is not the answer: it is not shown them, but can
/// still say that nobody wants the reply, and is told what it waits for.
struct Unshown<'a>(&'a dyn Words);

impl Words for Unshown<'_> {
    fn more(&self, _text: &str) {}
    fn thought(&self, _text: &str) {}
    fn again(&self) {}
    fn waits(&self, why: &str, pause: Duration) {
        self.0.waits(why, pause);
    }
    fn unwanted(&self) -> bool {
        self.0.unwanted()
    }
}

impl Agent<'_> {
    /// Prepare the run's conversation for its next request, which offers `specs` as part of `task`:
    /// what went out of it stays out.
    pub(super) fn fit(
        &self,
        fit: &mut Fit,
        run: &mut Run,
        specs: &[ToolSpec],
        task: TaskId,
    ) -> Option<bool> {
        let limits = self
            .strategy
            .limits(fit.window, self.price)
            .less(held(fit.fixed as f64 * fit.ratio));
        let model = Asking {
            agent: self,
            specs,
            task,
            spent: Mutex::default(),
        };
        let prev_upto = crate::conversation::snapshot_meta(&run.conversation).0;
        let report = (self.strategy).prepare(&mut run.conversation, limits, fit.ratio, &model);
        let spent = model.spent.into_inner();
        run.spend
            .absorb(&spent.unwrap_or_else(PoisonError::into_inner));
        let mut compacted = None;
        if !report.is_empty() {
            self.observer.fitted(&report);
            let (places, next_place) = run.conversation.places();
            let (new_upto, note_index) = crate::conversation::snapshot_meta(&run.conversation);
            // Pass `Some(upto)` ONLY when this call actually created a new compaction summary;
            // pure elision/lightening passes `None` so replay replaces in place (P1-06).
            let upto = new_upto.filter(|&u| Some(u) != prev_upto);
            let saved = self.observer.compacted(
                run.conversation.messages(),
                &places,
                next_place,
                upto,
                note_index,
            );
            compacted = Some(saved);
        }
        fit.estimate = run.conversation.tokens();
        compacted
    }

    /// Run context fitting and update the durable persistence cursor (`synced`) accordingly.
    /// On snapshot failure, advance `synced` so `sync_new()` does not append rewritten messages on
    /// top of the old WAL, while resetting `persisted` to `0` so task commit triggers recovery.
    pub(super) fn fit_and_sync(
        &self,
        fit: &mut Fit,
        run: &mut Run,
        specs: &[ToolSpec],
        task: TaskId,
        synced: &mut usize,
    ) {
        match self.fit(fit, run, specs, task) {
            Some(true) => {
                *synced = run.conversation.messages().len();
                run.conversation.set_persisted(*synced);
            }
            Some(false) => {
                *synced = run.conversation.messages().len();
                run.conversation.set_persisted(0);
            }
            None => self.sync_new(&mut run.conversation, synced),
        }
    }

    /// Ask the model for one completion, retrying on `TooLong` or refused pictures; `None` means
    /// either retry this turn (when `run.status` is still `Exhausted`) or end the run.
    pub(super) fn next_completion(
        &self,
        fit: &mut Fit,
        run: &mut Run,
        specs: &[ToolSpec],
        task: TaskId,
        synced: &mut usize,
    ) -> Option<Completion> {
        let request = Request {
            conversation: run.conversation.messages(),
            tools: specs,
            calling: Calling::Any,
            deadline: None,
            task,
            words: self.observer.words(),
        };
        let answered = self.chat.complete(request);
        if matches!(answered, Err(ChatError::TooLong(_))) && fit.refused() {
            return None;
        }
        if matches!(answered, Err(ChatError::Refused(_)))
            && let Some(saved) = self.blinded(&mut run.conversation)
        {
            *synced = run.conversation.messages().len();
            run.conversation
                .set_persisted(if saved { *synced } else { 0 });
            return None;
        }
        let completion = self.kept(answered, run);
        self.sync_new(&mut run.conversation, synced);
        if let Some(completion) = &completion {
            fit.answered(completion.usage.input_tokens, &mut run.conversation);
        }
        completion
    }

    /// Let go of what the calls of `conversation` showed, their host refusing it: whether there was
    /// any, and the request is worth making again. The last call's stays at first, as a host may take
    /// no more than a few at once.
    pub(super) fn blinded(&self, conversation: &mut Conversation) -> Option<bool> {
        let went = match conversation.lighten(0, 0) {
            0 => conversation.blind(),
            older => older,
        };
        if went > 0 {
            let mut report = Report::default();
            report.add("pictures its host refused", went);
            self.observer.fitted(&report);
            let (places, next_place) = conversation.places();
            let (_, note_index) = crate::conversation::snapshot_meta(conversation);
            let saved = self.observer.compacted(
                conversation.messages(),
                &places,
                next_place,
                None,
                note_index,
            );
            return Some(saved);
        }
        None
    }
}

#[cfg(test)]
#[path = "fitting_tests.rs"]
mod tests;
