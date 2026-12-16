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

/// The names MCP's results are made of: a field so named keeps its name, so a secret that is one
/// of them (`content`, `text`) never breaks a result's shape, and a hook still reads it as one.
const SHAPE: [&str; 20] = [
    "content",
    "structuredContent",
    "isError",
    "_meta",
    "type",
    "text",
    "data",
    "mimeType",
    "annotations",
    "resource",
    "uri",
    "name",
    "title",
    "description",
    "size",
    "blob",
    "icons",
    "audience",
    "priority",
    "lastModified",
];

/// The kinds of MCP content a `type` names: kept, as the field names are.
const KINDS: [&str; 5] = ["text", "image", "audio", "resource", "resource_link"];

/// `value` with `secrets` taken out wherever they appear, however short: inside a text, or as a
/// number written the same. MCP's own field names and content kinds stay as they are.
pub(super) fn redact(value: &mut Value, secrets: &Secrets) {
    let clean = |text: &mut String| {
        for secret in &secrets.0 {
            if text.contains(secret.as_str()) {
                *text = text.replace(secret.as_str(), "[REDACTED]");
            }
        }
    };
    match value {
        Value::Number(n) if secrets.0.iter().any(|secret| *secret == n.to_string()) => {
            *value = Value::from("[REDACTED]");
        }
        Value::String(s) => clean(s),
        Value::Array(items) => items.iter_mut().for_each(|item| redact(item, secrets)),
        Value::Object(map) => {
            for (mut key, mut item) in std::mem::take(map) {
                let kind = key == "type" && item.as_str().is_some_and(|kind| KINDS.contains(&kind));
                if !SHAPE.contains(&key.as_str()) {
                    clean(&mut key);
                }
                if !kind {
                    redact(&mut item, secrets);
                }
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

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
