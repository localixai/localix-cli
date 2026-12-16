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

/// The fewest characters a secret has to be taken out of a text it is part of: a shorter value
/// (a one-letter header) is no key, and taking it out of every word would leave nothing whole.
const INSIDE: usize = 4;

/// `value` with `secrets` taken out wherever they appear: inside a text, or as a number written
/// the same; one shorter than [`INSIDE`] only where it is a whole text or number.
pub(super) fn redact(value: &mut Value, secrets: &Secrets) {
    let clean = |text: &mut String| {
        for secret in &secrets.0 {
            if *text == *secret {
                "[REDACTED]".clone_into(text);
            } else if secret.chars().count() >= INSIDE && text.contains(secret.as_str()) {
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
                clean(&mut key);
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

#[cfg(test)]
#[path = "reply_tests.rs"]
mod tests;
