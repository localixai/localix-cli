//! The advisor (C9) over the decision model: one decision as a conversation's first task starts,
//! the level it thinks at, under `auto`. It is held to a few seconds (`providers::adviser`); a
//! failure, a late answer or a doubt changes nothing.

use std::collections::BTreeMap;
use std::sync::Mutex;

use contracts::advice::Advisor;
use contracts::catalog::Effort;
use contracts::model::{Answer, Decider, Decision, Question};
use serde_json::{Value, json};

use crate::choice::{Choice, Level};
use crate::sync::lock;

/// The odds the level chosen covers: the lowest whose odds and those below reach it.
const COVER: f64 = 0.8;
const LEVEL: &str = "level";
/// Characters of the goal the decision model reads.
const GOAL: usize = 6_000;

/// The levels a conversation may be given, lowest first (past them a turn is slow for little),
/// and what each is for, as the decision model reads it.
const LEVELS: [(Effort, &str); 4] = [
    (
        Effort::Low,
        "Routine work: a lookup, a small or mechanical change, a command to run.",
    ),
    (
        Effort::Medium,
        "Ordinary work: a feature or a fix across a few files, with checks to run.",
    ),
    (
        Effort::High,
        "Hard work: a subtle bug, a change across many files, careful reasoning.",
    ),
    (
        Effort::XHigh,
        "Very hard work: deep algorithmic or design reasoning, mistakes costly.",
    ),
];

/// What the advisors of a lane share: the decision model, where what it costs is counted (the
/// task's budget), and the levels a fresh conversation may be given while the level is `auto`.
pub(crate) struct Advice<'a> {
    decider: &'a dyn Decider,
    charge: &'a (dyn Fn(f64) + Sync),
    levels: Mutex<Vec<Effort>>,
}

/// One conversation's advisor.
pub(crate) struct ConversationAdvisor<'a> {
    advice: &'a Advice<'a>,
}

impl<'a> Advice<'a> {
    pub(crate) fn new(decider: &'a dyn Decider, charge: &'a (dyn Fn(f64) + Sync)) -> Self {
        Self {
            decider,
            charge,
            levels: Mutex::new(vec![]),
        }
    }

    /// The levels of `choice` a fresh conversation may be given: under `auto`, those its model
    /// offers of [`LEVELS`]; none under a level the person chose.
    pub(crate) fn offer(&self, choice: &Choice) {
        let offered = choice.selection.model().offered();
        *lock(&self.levels) = match choice.level {
            Level::Auto => (LEVELS.iter())
                .map(|(effort, _)| *effort)
                .filter(|e| offered.contains(e))
                .collect(),
            Level::Fixed => vec![],
        };
    }

    pub(crate) fn advisor(&'a self) -> ConversationAdvisor<'a> {
        ConversationAdvisor { advice: self }
    }
}

impl ConversationAdvisor<'_> {
    /// The decision, logged; `None` when none came in time.
    fn decide(
        &self,
        edge: &str,
        state: &Value,
        asked: &BTreeMap<String, Question>,
    ) -> Option<Decision> {
        match self.advice.decider.decide(state, asked) {
            Ok(decision) => {
                (self.advice.charge)(decision.cost);
                log::info!(
                    "advice as the task {edge}: {} in {} ms (${:.6}): {:?}",
                    decision.model,
                    decision.millis,
                    decision.cost,
                    decision.answers
                );
                Some(decision)
            }
            Err(error) => {
                log::info!("no advice as the task {edge}: {error}");
                None
            }
        }
    }
}

impl Advisor for ConversationAdvisor<'_> {
    fn level(&self, goal: &str) -> Option<Effort> {
        let levels = lock(&self.advice.levels).clone();
        if levels.len() < 2 {
            return None;
        }
        let criteria = (LEVELS.iter())
            .filter(|(effort, _)| levels.contains(effort))
            .map(|(effort, what)| (effort.name().to_string(), json!(what)))
            .collect();
        let instructions = json!(
            "How hard is this coding goal for an agent to reason about at each step? Pick the \
            effort it needs."
        );
        let asked = BTreeMap::from([(
            LEVEL.to_string(),
            Question::Choice {
                instructions,
                criteria,
            },
        )]);
        let state = json!({"goal": head(goal, GOAL)});
        let odds = odds(&self.decide("starts", &state, &asked)?, LEVEL)?;
        let mut covered = 0.0;
        levels.into_iter().find(|effort| {
            covered += odds.get(effort.name()).copied().unwrap_or(0.0);
            covered >= COVER
        })
    }
}

/// The odds of each option of the choice `key`.
fn odds(decision: &Decision, key: &str) -> Option<BTreeMap<String, f64>> {
    match decision.answers.get(key)? {
        Answer::Choice { probabilities, .. } => Some(probabilities.clone()),
        Answer::Noul(_) => None,
    }
}

/// The first `most` characters of `text`.
fn head(text: &str, most: usize) -> &str {
    text.char_indices()
        .nth(most)
        .map_or(text, |(at, _)| text.get(..at).unwrap_or(text))
}

#[cfg(test)]
#[path = "advice_tests.rs"]
mod tests;
