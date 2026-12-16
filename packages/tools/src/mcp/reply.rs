//! What a server's answers are made into for the model: its tools listed page by page, within
//! bounds, and the values of its environment never shown back.

use std::time::Instant;

use serde_json::{Value, json};

use super::config::Server;
use super::failure::Failure;
use super::peer::Peer;
use super::spec::{self, Ask};

pub(super) fn list(
    peer: &mut Peer,
    deadline: Instant,
    stopped: &dyn Fn() -> bool,
) -> Result<Value, Failure> {
    let mut cursor = None;
    let mut all = Vec::new();
    let mut size = 0;
    for _ in 0..16 {
        let ask = Ask::ListTools { cursor };
        let mut page = peer.request(ask, deadline, stopped)?;
        let (mut items, next) =
            spec::page(&mut page).ok_or(Failure::Broken("invalid MCP tool list"))?;
        size += items
            .iter()
            .map(|item| item.to_string().len())
            .sum::<usize>();
        if size > 1024 * 1024 {
            return Err(Failure::Broken("MCP tool list is too large"));
        }
        all.append(&mut items);
        cursor = next;
        if cursor.is_none() {
            return Ok(json!({"tools":all}));
        }
    }
    Err(Failure::Broken("MCP tool list has too many pages"))
}

/// What a server's answers must never show back: what it was given ([`Server::secrets`]) and
/// the id of its session, which only the transport needs; the longest first, so that one inside
/// another is taken out with it.
pub(super) struct Secrets(Vec<String>);

impl Secrets {
    pub(super) fn of(server: &Server, peer: Option<&Peer>) -> Self {
        let mut all: Vec<String> = (server.secrets().into_iter())
            .chain(peer.and_then(Peer::session))
            .filter(|secret| !secret.is_empty())
            .collect();
        all.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        all.dedup();
        Self(all)
    }
}

/// What a secret is replaced with.
const MARK: &str = "[REDACTED]";

/// The kinds of MCP content a block's `type` names, the audiences its annotations name and the
/// themes its icons are for: MCP's own words, kept where a block holds them.
const KINDS: [&str; 5] = ["text", "image", "audio", "resource", "resource_link"];
const AUDIENCES: [&str; 2] = ["user", "assistant"];
const THEMES: [&str; 2] = ["light", "dark"];

/// `text` with every secret taken out, however short, read once from what was written: at each
/// place the longest secret starting there goes, and no mark put in is looked at again (a mark of
/// marks could grow without end). `None` when it holds none.
fn clean(text: &str, secrets: &Secrets) -> Option<String> {
    if !(secrets.0.iter()).any(|secret| text.contains(secret.as_str())) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        let found = (secrets.0.iter())
            .filter(|secret| rest.starts_with(secret.as_str()))
            .max_by_key(|secret| secret.len());
        let (put, taken) = match found {
            Some(secret) => (MARK, secret.len()),
            None => (
                rest.get(..next.len_utf8()).unwrap_or_default(),
                next.len_utf8(),
            ),
        };
        out.push_str(put);
        rest = rest.get(taken..).unwrap_or_default();
    }
    Some(out)
}

/// `value` with `secrets` taken out wherever they appear: inside a text or a field's name, or as
/// a number written the same.
pub(super) fn redact(value: &mut Value, secrets: &Secrets) {
    match value {
        Value::Number(n) if secrets.0.iter().any(|secret| *secret == n.to_string()) => {
            *value = Value::from(MARK);
        }
        Value::String(text) => {
            if let Some(clean) = clean(text, secrets) {
                *text = clean;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| redact(item, secrets)),
        Value::Object(map) => {
            for (key, mut item) in std::mem::take(map) {
                let key = clean(&key, secrets).unwrap_or(key);
                redact(&mut item, secrets);
                // Names a secret made alike all stay, the later numbered: none replaces another.
                let mut named = key.clone();
                for count in 2.. {
                    if !map.contains_key(&named) {
                        break;
                    }
                    named = format!("{key} ({count})");
                }
                map.insert(named, item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// A `CallToolResult` with `secrets` taken out: its content blocks keep their fields' names,
/// their kinds, and the audiences and themes they name, MCP's shape, so it is still one and a
/// hook reads it as one (Agent Plugins §7.3.7); everything else in it, `structuredContent` and
/// `_meta` too, is the server's own data, taken out as [`redact`] does.
pub(super) fn redact_result(result: &mut Value, secrets: &Secrets) {
    let Value::Object(fields) = result else {
        return redact(result, secrets);
    };
    // Its own fields keep their names; any other is the server's, its name taken out too.
    let mut own = serde_json::Map::new();
    for name in ["content", "isError", "structuredContent", "_meta"] {
        if let Some(item) = fields.remove(name) {
            own.insert(name.to_string(), item);
        }
    }
    let mut rest = Value::Object(std::mem::take(fields));
    redact(&mut rest, secrets);
    if let Value::Object(rest) = rest {
        *fields = rest;
    }
    for (key, mut item) in own {
        match (key.as_str(), &mut item) {
            ("content", Value::Array(blocks)) => {
                blocks.iter_mut().for_each(|block| content(block, secrets));
            }
            ("isError", Value::Bool(_)) => {}
            (_, item) => redact(item, secrets),
        }
        fields.insert(key, item);
    }
}

/// One content block: its fields' names kept, its kind, and the parts MCP shapes (annotations,
/// icons, an embedded resource) as MCP shapes them; every other value taken out.
fn content(block: &mut Value, secrets: &Secrets) {
    fields(block, secrets, &|key, item, secrets| match key {
        "type" if item.as_str().is_some_and(|kind| KINDS.contains(&kind)) => {}
        "annotations" => fields(item, secrets, &|key, item, secrets| match key {
            "audience" => words(item, secrets, &AUDIENCES),
            _ => redact(item, secrets),
        }),
        "icons" => match item {
            Value::Array(icons) => {
                for icon in icons {
                    fields(icon, secrets, &|key, item, secrets| match key {
                        "theme" => words(item, secrets, &THEMES),
                        _ => redact(item, secrets),
                    });
                }
            }
            other @ (Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Object(_)) => redact(other, secrets),
        },
        "resource" => fields(item, secrets, &|_, item, secrets| redact(item, secrets)),
        _ => redact(item, secrets),
    });
}

/// `value`'s fields, their names kept, each given to `each`; a value that is no object is taken
/// out as [`redact`] does.
fn fields(value: &mut Value, secrets: &Secrets, each: &dyn Fn(&str, &mut Value, &Secrets)) {
    match value {
        Value::Object(map) => map
            .iter_mut()
            .for_each(|(key, item)| each(key, item, secrets)),
        other @ (Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Array(_)) => redact(other, secrets),
    }
}

/// `value` kept where it is one of `own` (MCP's words), or a list of them; else taken out.
fn words(value: &mut Value, secrets: &Secrets, own: &[&str]) {
    match value {
        Value::String(word) if own.contains(&word.as_str()) => {}
        Value::Array(items) => items.iter_mut().for_each(|item| words(item, secrets, own)),
        other @ (Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Object(_)) => redact(other, secrets),
    }
}

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
