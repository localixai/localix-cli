//! The `/commands` an ACP client offers in its prompt box, and how a prompt that is one runs:
//! `/init` is a task for the model, the rest are carried out by llx and answered at once. The
//! interface's other commands are the client's own there (a new session, a model picker, a
//! sign-in), so they are not offered; a prompt that names one goes to the model as text.

use serde_json::{Value, json};

use super::wire::Version;
use crate::commands::entry::{Entry, entry};
use crate::commands::extras;
use crate::compose::Rig;
use crate::mode;

/// Each command: its name, what it does, and the hint for its input when it takes one.
const OFFERED: [(&str, &str, Option<&str>); 5] = [
    ("init", "Write an AGENTS.md for this project", None),
    (
        "diff",
        "The changes since the last commit, new files too",
        None,
    ),
    (
        "status",
        "The model, the workspace, the mode and the session",
        None,
    ),
    ("usage", "What this session spent", None),
    (
        "mode",
        "Show the modes, or switch to one",
        Some("a mode, as plan"),
    ),
];

/// The commands, as `version` shapes them.
pub(super) fn available(version: Version) -> Value {
    let own = (OFFERED.iter())
        .map(|(name, description, hint)| command(version, name, description, *hint));
    let skills = crate::plugins::Plugins::current().map(crate::plugins::Plugins::commands);
    let skills = (skills.into_iter().flatten())
        .filter(|(name, _)| !offered(name))
        .map(|(name, description)| {
            let hint = Some("what to do with it (optional)");
            command(version, &name, &description, hint)
        });
    Value::Array(own.chain(skills).collect())
}

fn command(version: Version, name: &str, description: &str, hint: Option<&str>) -> Value {
    let mut command = json!({"name":name,"description":description});
    if version == Version::V2 {
        command["type"] = json!("command");
    }
    if let Some(hint) = hint {
        command["input"] = match version {
            Version::V1 => json!({"hint":hint}),
            Version::V2 => json!({"type":"text","hint":hint}),
        };
    }
    command
}

/// Whether `name` is one of llx's own commands offered here.
fn offered(name: &str) -> bool {
    OFFERED.iter().any(|(offered, ..)| *offered == name)
}

/// What a prompt comes to.
pub(super) enum Run {
    /// A command llx carried out: its answer.
    Said(String),
    /// A task for the model: the prompt itself, or what a command asks of it.
    Task(String),
}

/// What prompt `text` comes to in `rig`'s session.
pub(super) fn run(rig: &mut Rig, text: &str) -> Run {
    let name = text.trim().strip_prefix('/').map(|rest| {
        rest.split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string()
    });
    if !name.as_deref().is_some_and(offered) {
        // A plugin's skill, typed as a command (G3), else the prompt itself.
        let skill = rig.shared.plugins.skill_task(text);
        return Run::Task(skill.unwrap_or_else(|| text.to_string()));
    }
    match entry(text) {
        Some(Entry::Task(goal)) if goal == extras::INIT => Run::Task(goal),
        Some(Entry::Diff) => Run::Said(extras::diff(&rig.shared.workspace)),
        Some(Entry::Usage) => Run::Said(extras::usage(rig)),
        Some(Entry::Status) => Run::Said(crate::commands::repl::status(rig)),
        Some(Entry::Modes) => Run::Said(mode::list(&rig.mode.get(), rig.shared.modes.all())),
        Some(Entry::Switch(name)) => Run::Said(match rig.shared.modes.named(&name) {
            Some(mode) => {
                let said = mode::switched(&mode);
                rig.switch(mode);
                said
            }
            None => format!("Unknown mode {name}: {}\n", rig.shared.modes.names()),
        }),
        _ => Run::Task(text.to_string()),
    }
}
