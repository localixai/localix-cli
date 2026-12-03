//! Hooks' configuration (§7.3.1, §7.3.2): `hooks.json` at the root alone, of the plugin's
//! version, closed at its top level; an event it does not define, or one that is not a nonempty
//! list, skipped; each handler checked alone, its command one token inside the plugin or a bare
//! name, its arguments with the two placeholders expanded.

use std::path::Path;

use serde_json::{Map, Value};

use crate::check::{self, Check, Definition, HANDLER, HOOKS};
use crate::expand::expand;
use crate::manifest::other_version;
use crate::place::{self, Kind, Program};

/// The events Agent Plugins defines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Event {
    SessionStart,
    UserPromptSubmit,
    PreToolUse,
    PostToolUse,
    Stop,
}

impl Event {
    pub const ALL: [Self; 5] = [
        Self::SessionStart,
        Self::UserPromptSubmit,
        Self::PreToolUse,
        Self::PostToolUse,
        Self::Stop,
    ];

    /// Its name, as `hooks.json` and an input say it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::SessionStart => "SessionStart",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::Stop => "Stop",
        }
    }

    /// The schema of what a handler of it may print.
    pub(crate) fn output(self) -> Definition {
        check::hooks(match self {
            Self::SessionStart => "sessionStartOutput",
            Self::UserPromptSubmit => "userPromptSubmitOutput",
            Self::PreToolUse => "preToolUseOutput",
            Self::PostToolUse => "postToolUseOutput",
            Self::Stop => "stopOutput",
        })
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.name() == name)
    }
}

/// A hook handler, ready to run in its plugin's root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handler {
    pub program: Program,
    /// Its arguments, the placeholders expanded.
    pub args: Vec<String>,
}

/// The handlers of the plugin at `root`, whose data folder is `data`; what is skipped said.
pub(crate) fn read(
    root: &Path,
    data: &Path,
    check: &dyn Check,
    say: &mut dyn FnMut(String),
) -> Vec<(Event, Handler)> {
    let events = match top(root, check) {
        Ok(Some(events)) => events,
        Ok(None) => return vec![],
        Err(why) => {
            say(format!("{why}: its hooks are not loaded"));
            return vec![];
        }
    };
    let mut out = vec![];
    for (name, handlers) in events {
        let Some(event) = Event::named(&name) else {
            say(format!(
                "hooks.json: {name} is no event Agent Plugins defines; skipped"
            ));
            continue;
        };
        let handlers = match handlers {
            Value::Array(handlers) if !handlers.is_empty() => handlers,
            Value::Array(_)
            | Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Object(_) => vec![],
        };
        if handlers.is_empty() {
            say(format!(
                "hooks.json: {name} is not a nonempty list; skipped"
            ));
        }
        for (at, entry) in handlers.iter().enumerate() {
            match handler(root, data, check, entry) {
                Ok(handler) => out.push((event, handler)),
                Err(why) => say(format!("hooks.json: {name} handler {at} is skipped: {why}")),
            }
        }
    }
    out
}

/// `hooks` of a valid `hooks.json`; `None` when there is none.
fn top(root: &Path, check: &dyn Check) -> Result<Option<Map<String, Value>>, String> {
    let Some(path) = place::fixed(root, "hooks.json", Kind::File)? else {
        return Ok(None);
    };
    let text =
        std::fs::read(&path).map_err(|error| format!("hooks.json cannot be read: {error}"))?;
    let value: Value = serde_json::from_slice(&text)
        .map_err(|error| format!("hooks.json is not JSON: {error}"))?;
    let Value::Object(mut fields) = value else {
        return Err("hooks.json does not hold a JSON object".into());
    };
    if let Some(why) = (fields.get("$schema")).and_then(|s| other_version(s, "hooks", "hooks.json"))
    {
        return Err(why);
    }
    let events = match fields.get_mut("hooks") {
        Some(Value::Object(events)) => std::mem::take(events),
        Some(_) | None => Map::new(),
    };
    let mismatches = check.mismatches(&HOOKS, &Value::Object(fields));
    match mismatches.is_empty() {
        true => Ok(Some(events)),
        false => Err(format!(
            "hooks.json is not valid: {}",
            mismatches.join("; ")
        )),
    }
}

/// The handler `entry` configures, or why it is skipped.
fn handler(root: &Path, data: &Path, check: &dyn Check, entry: &Value) -> Result<Handler, String> {
    let mismatches = check.mismatches(&HANDLER, entry);
    if !mismatches.is_empty() {
        return Err(mismatches.join("; "));
    }
    let program = place::program(root, entry["command"].as_str().unwrap_or_default())?;
    let args = (entry["args"].as_array().into_iter().flatten())
        .map(|arg| expand(arg.as_str().unwrap_or_default(), root, data))
        .collect();
    Ok(Handler { program, args })
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;
