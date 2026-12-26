//! What an agent is told before its first task: who it answers to, and how. One that goes on from the
//! main conversation is told what is its own there; one that does a part of a split, which part.

use super::asked::Part;

/// What one that knows nothing is told.
const FRESH: &str = include_str!("told/fresh.md").trim_ascii_end();

/// What a fork is told: the conversation above is its own start.
const FORK: &str = include_str!("told/fork.md").trim_ascii_end();

/// What the one that does a part of a split is told: the conversation above it does not hold the
/// split, so the others doing the parts beside it are named.
const PART: &str = include_str!("told/part.md").trim_ascii_end();

/// What agent `name` is told, by whether it goes on from the main conversation, and whether it is
/// there for a part of a split.
pub(super) fn brief(name: &str, forked: bool, part: Option<&Part>) -> String {
    let told = match (part, forked) {
        (Some(part), true) => PART.replace("{beside}", &part.beside.join("`, `")),
        (None, true) => FORK.to_string(),
        (_, false) => FRESH.to_string(),
    };
    told.replace("{name}", name)
}
