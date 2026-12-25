//! What a call of `agents` asks: one tool with an `action`. Only the schema's names are read, in any
//! case, each action its own keys: a call that names another is told what is missing, and tries
//! again. A call without `action` that gives parts is a split, one that gives a task a spawn, one
//! that names an agent and a message a send.

use std::time::Duration;

use serde_json::Value;
use tools::shell::exit_code;

use crate::printable::{clipped, one_line};

/// How long `wait` waits by default, and at most.
const WAIT_MS: u64 = 30_000;
const MAX_WAIT_MS: u64 = 600_000;
/// Parts of one split: those there is no place for yet wait for one.
const MAX_PARTS: usize = 32;
/// Characters of an agent's name.
const NAME_CHARS: usize = 24;
/// Characters of its task a part with no name is called by.
const CALLED_CHARS: usize = 60;

/// What a call asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Action {
    Split {
        parts: Vec<Part>,
        /// The command that checks the whole, once every part is done.
        then: Option<String>,
    },
    Spawn {
        task: String,
        name: Option<String>,
        context: Context,
    },
    Send {
        agent: String,
        message: String,
    },
    Wait {
        agents: Vec<String>,
        timeout: Duration,
    },
    List,
    Close {
        agent: String,
    },
}

/// One part of a split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) name: Option<String>,
    /// What to do: what the split asks of every part, then what this one's own task adds.
    pub(super) task: String,
    /// The files it changes and what says how they must be: it begins with their text.
    pub(super) files: Vec<String>,
    /// Those other parts name too: a guide, mostly, and each part needs a page of it.
    pub(super) common: Vec<String>,
    /// The command that fails until the part is done.
    pub(super) check: Option<String>,
    /// What it said before any part began.
    pub(super) first: Option<String>,
    /// What the parts done beside it are called.
    pub(super) beside: Vec<String>,
}

impl Part {
    /// Other parts have changed the files since its check said it failed: it is asked anew. That it
    /// passed before any work stays so, and proves as little then.
    pub(super) fn begins_late(&mut self) {
        let passed = |first: &String| exit_code(first) == Some(0);
        self.first = self.first.take().filter(passed);
    }

    /// What the others call it.
    pub(super) fn called(&self) -> String {
        let named = self.name.clone();
        named.unwrap_or_else(|| clipped(&one_line(&self.task), CALLED_CHARS))
    }

    /// Whether its check runs the file at `path` itself: a test, whose failures it then tells.
    pub(super) fn runs(&self, path: &str) -> bool {
        let words = self.check.iter().flat_map(|check| check.split_whitespace());
        let around = ['"', '\'', ';', '(', ')'];
        let mut words = words.map(|word| word.trim_matches(around).trim_start_matches("./"));
        words.any(|word| word == path.trim_start_matches("./"))
    }
}

/// What a spawned agent starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Context {
    /// This conversation, as the last request sent it: everything read and done so far.
    Fork,
    /// Nothing but the context and its task.
    Fresh,
}

/// The argument `key` of `arguments` as text, trimmed; `None` when it is missing or empty.
pub(crate) fn given(arguments: &Value, key: &str) -> Option<String> {
    (arguments.get(key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// The action `arguments` ask for, or what is missing from them.
pub(super) fn action(arguments: &Value) -> Result<Action, String> {
    let text = |key: &str| given(arguments, key);
    let named = arguments
        .get("action")
        .and_then(Value::as_str)
        .map(str::trim);
    let action = match named {
        Some(action) => action.to_ascii_lowercase(),
        None if text("agent").is_some() && text("message").is_some() => "send".into(),
        None if arguments.get("parts").is_some() => "split".into(),
        None if text("task").is_some() => "spawn".into(),
        None => return Err("give `action`: split, spawn, send, wait, list or close".into()),
    };
    match action.as_str() {
        "split" => Ok(Action::Split {
            parts: parts(arguments)?,
            then: text("then"),
        }),
        "spawn" => {
            let task = text("task").ok_or("spawn needs `task`: what the agent is to do")?;
            let name = text("name").and_then(|name| tidy(&name));
            let context = match text("context").map(|c| c.to_ascii_lowercase()).as_deref() {
                None | Some("fork") => Context::Fork,
                Some("fresh") => Context::Fresh,
                Some(other) => {
                    return Err(format!("`context` is `fork` or `fresh`, not `{other}`"));
                }
            };
            Ok(Action::Spawn {
                task,
                name,
                context,
            })
        }
        "send" => {
            let agent = text("agent").ok_or("send needs `agent`: the name `spawn` gave it")?;
            let message = text("message").ok_or("send needs `message`: what to tell the agent")?;
            Ok(Action::Send { agent, message })
        }
        "wait" => {
            let agents = texts(arguments, "agents");
            let millis = arguments
                .get("timeout_ms")
                .and_then(Value::as_u64)
                .unwrap_or(WAIT_MS)
                .clamp(1_000, MAX_WAIT_MS);
            Ok(Action::Wait {
                agents,
                timeout: Duration::from_millis(millis),
            })
        }
        "list" => Ok(Action::List),
        "close" => {
            let agent = text("agent").ok_or("close needs `agent`: the name `spawn` gave it")?;
            Ok(Action::Close { agent })
        }
        other => Err(format!(
            "there is no action `{other}`: use split, spawn, send, wait, list or close"
        )),
    }
}

/// The argument `key` of `arguments` as a list of texts: one alone is a list of it.
fn texts(arguments: &Value, key: &str) -> Vec<String> {
    let given = arguments.get(key);
    match given.and_then(Value::as_array) {
        Some(list) => (list.iter().filter_map(Value::as_str))
            .map(str::to_string)
            .collect(),
        None => (given.and_then(Value::as_str).map(str::to_string))
            .into_iter()
            .collect(),
    }
}

/// The parts of the split `arguments` ask for: two at least, as one alone is no split.
fn parts(arguments: &Value) -> Result<Vec<Part>, String> {
    let all = given(arguments, "task").unwrap_or_default();
    let listed = arguments.get("parts").and_then(Value::as_array);
    let listed: Vec<&Value> = listed.into_iter().flatten().collect();
    let named: Vec<Vec<String>> = listed.iter().map(|part| texts(part, "files")).collect();
    let common = |file: &String| named.iter().filter(|files| files.contains(file)).count() > 1;
    let parts: Vec<Part> = (listed.iter().zip(&named))
        .filter_map(|(part, files)| {
            let own = given(part, "task").unwrap_or_default();
            if own.is_empty() && files.is_empty() {
                return None;
            }
            let said = [all.as_str(), own.as_str()];
            let said = said.into_iter().filter(|text| !text.is_empty());
            let (common, files) = files.iter().cloned().partition(common);
            Some(Part {
                name: given(part, "name").and_then(|name| tidy(&name)),
                task: said.collect::<Vec<_>>().join("\n"),
                files,
                common,
                check: given(part, "check"),
                first: None,
                beside: vec![],
            })
        })
        .collect();
    match parts.len() {
        0 | 1 => Err(
            "split needs `parts`: two or more, each with its `files` or its `task` (one alone is \
             yours to do)"
                .into(),
        ),
        n if n > MAX_PARTS => Err(format!(
            "a split has {MAX_PARTS} parts at most, and this one {n}: join the smallest"
        )),
        _ => Ok(parts),
    }
}

/// How much of a spawn's task its block shows: about two rows of a terminal.
const TASK_CHARS: usize = 160;

/// What a call does, as its block's head says it while it runs and once it is done.
pub(crate) fn describe(arguments: &Value) -> ((&'static str, &'static str), String) {
    let agent = |name: &str| format!("agent {}", tidy(name).unwrap_or_else(|| name.into()));
    match action(arguments) {
        Ok(Action::Split { parts, .. }) => {
            let names: Vec<&str> = (parts.iter())
                .map(|part| part.name.as_deref().unwrap_or(&part.task))
                .collect();
            let names = clipped(&one_line(&names.join(", ")), TASK_CHARS);
            (("Splitting into", "Split into"), names)
        }
        Ok(Action::Spawn { task, name, .. }) => {
            let name = name.unwrap_or_else(|| "agent".into());
            // The agent's own view has the brief whole; here, who was started and what for.
            let task = clipped(&one_line(&task), TASK_CHARS);
            (("Spawning", "Spawned"), format!("{name} · {task}"))
        }
        Ok(Action::Send {
            agent: name,
            message,
        }) => (
            ("Messaging", "Messaged"),
            format!("{} · {message}", agent(&name)),
        ),
        Ok(Action::Wait { agents, .. }) if agents.is_empty() => {
            (("Waiting for", "Waited for"), "agents".into())
        }
        Ok(Action::Wait { agents, .. }) => {
            let names: Vec<String> = agents.iter().map(|name| agent(name)).collect();
            (("Waiting for", "Waited for"), names.join(", "))
        }
        Ok(Action::List) => (("Listing", "Listed"), "agents".into()),
        Ok(Action::Close { agent: name }) => (("Closing", "Closed"), agent(&name)),
        Err(_) => (("Calling", "Called"), "agents".into()),
    }
}

/// `name` as an agent is called: lowercase words joined by `-`, short; `None` when nothing is
/// left of it.
pub(crate) fn tidy(name: &str) -> Option<String> {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let joined: String = words.join("-").chars().take(NAME_CHARS).collect();
    let joined = joined.trim_end_matches('-').to_string();
    (!joined.is_empty()).then_some(joined)
}

#[cfg(test)]
#[path = "asked_tests.rs"]
mod tests;
