//! A task's conversation kept within what the model takes: elided before each request by the
//! strategy, its size read from what the last answer's usage says a token of the estimate comes
//! to, and shortened further when a host refuses it as too long (its window is smaller than the
//! catalog says, or it counts otherwise).

use contracts::tool::ToolSpec;

use super::Agent;
use crate::conversation::Conversation;
use crate::history::{held, specs as size_of};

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

impl Agent<'_> {
    /// Prepare `conversation` for the next request: the elided stays elided.
    pub(super) fn fit(&self, fit: &mut Fit, conversation: &mut Conversation) {
        let limits = self
            .strategy
            .limits(fit.window)
            .less(held(fit.fixed as f64 * fit.ratio));
        let report = self.strategy.prepare(conversation, limits, fit.ratio);
        if !report.is_empty() {
            self.observer.fitted(&report);
        }
        fit.estimate = conversation.tokens();
    }

    /// Let go of what the calls of `conversation` showed, their host refusing it: whether there was
    /// any, and the request is worth making again. The last call's stays at first, as a host may take
    /// no more than a few at once.
    pub(super) fn blinded(&self, conversation: &mut Conversation) -> bool {
        let went = match conversation.lighten(0, 0) {
            0 => conversation.blind(),
            older => older,
        };
        if went > 0 {
            self.observer
                .fitted(&vec![("pictures its host refused", went)]);
        }
        went > 0
    }
}

#[cfg(test)]
#[path = "fitting_tests.rs"]
mod tests;
