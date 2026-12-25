//! What an agent is told before its first task: who it answers to, and how. One that goes on from the
//! main conversation is told what is its own there; one that does a part of a split, which part.

use super::asked::Part;

/// What agent `name` is told, by whether it goes on from the main conversation, and whether it is
/// there for a part of a split.
pub(super) fn brief(name: &str, forked: bool, part: Option<&Part>) -> String {
    match (part, forked) {
        (Some(part), true) => part_brief(name, &part.beside),
        (None, true) => fork_brief(name),
        (_, false) => fresh_brief(name),
    }
}

/// What one that knows nothing is told.
fn fresh_brief(name: &str) -> String {
    format!(
        "You are `{name}`, an agent another agent started for one task. Your answer goes back to \
         that agent, not to the person, and it is all it gets: make it complete on its own. Say \
         what you found or changed (paths with line numbers), what you checked and how, and what \
         is left. Nobody answers questions here: decide on your best assumption and state it. \
         Do this task only."
    )
}

/// What a fork is told before its first task: the conversation above is its own start.
fn fork_brief(name: &str) -> String {
    format!(
        "You are `{name}`, an agent this conversation's agent started for one task: the \
         conversation above is its work so far, and yours to build on; read nothing again that \
         it already shows. From here on you work on the task below alone. Your answer goes back \
         to that agent, not to the person, and it is all it gets: say what you found or changed \
         (paths with line numbers), what you checked and how, and what is left; leave out what \
         the conversation above already says. Nobody answers questions here: decide on your \
         best assumption and state it. Do this task only."
    )
}

/// What the one that does a part of a split is told, the others doing the parts `beside` it: the
/// conversation above it does not hold the split.
fn part_brief(name: &str, beside: &[String]) -> String {
    let beside = beside.join("`, `");
    format!(
        "You are `{name}`, a copy of this conversation that does one part of its work, told below; \
         other copies do the parts `{beside}` at the same time. What your files hold and your check \
         says is given below: read nothing more unless you must. Begin with one line on what you change \
         and why, then make the whole change in the same reply. Your check is run for you after \
         each change, so do not run it yourself: once it passes you are done, and nothing more is \
         asked of you; without one, answer in a line or two when you are done. Change the files of \
         your own part alone, and take the others as they are specified to be: what fails in \
         another part's file is not yours to mend. Your words go back to the conversation you were \
         copied from, not to the person. Nobody answers questions here: decide on your best \
         assumption and state it."
    )
}
