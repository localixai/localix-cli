//! What a server's answers are made into for the model: its tools listed page by page, within
//! bounds, and the values of its environment never shown back.

use std::time::Instant;

use serde_json::{Map, Value};

use super::config::Server;
use super::failure::Failure;
use super::peer::Peer;
use super::spec::{self, Ask};

pub(super) fn list(
    peer: &Peer,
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
            return Ok(Value::Array(all));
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
            .filter(|secret| !plain(secret))
            .collect();
        all.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        all.dedup();
        Self(all)
    }
}

/// Whether a value is a setting anyone could guess and no secret, a switch or a number of up to three
/// digits (`DEBUG=1`): taken out of data that has nothing of it, it would spoil all of it.
fn plain(value: &str) -> bool {
    let switches = ["true", "false", "yes", "no", "on", "off", "null", "none"];
    let digits = value.len() < 4 && value.bytes().all(|byte| byte.is_ascii_digit());
    digits || switches.iter().any(|word| value.eq_ignore_ascii_case(word))
}

/// What a secret is replaced with.
pub(super) const MARK: &str = "[REDACTED]";

/// The kinds of MCP content a block's `type` names, the audiences its annotations name and the
/// themes its icons are for: MCP's own words, kept where a block holds them.
const KINDS: [&str; 5] = ["text", "image", "audio", "resource", "resource_link"];
const AUDIENCES: [&str; 2] = ["user", "assistant"];
const THEMES: [&str; 2] = ["light", "dark"];

/// `text` with every secret taken out, however short, read once from what was written: every
/// place any secret covers, overlapping or next to one another, goes as one mark, and no mark is
/// looked at again (a mark of marks could grow without end). `None` when it holds none.
pub(super) fn clean(text: &str, secrets: &Secrets) -> Option<String> {
    let mut held = (secrets.0.iter())
        .filter(|secret| !secret.is_empty() && text.contains(secret.as_str()))
        .peekable();
    held.peek()?;
    let mut covered = vec![false; text.len()];
    for secret in held {
        let mut from = 0;
        while let Some(at) = text.get(from..).and_then(|rest| rest.find(secret.as_str())) {
            let start = from + at;
            let end = start + secret.len();
            (covered.get_mut(start..end).into_iter().flatten()).for_each(|byte| *byte = true);
            // One character on: a secret may overlap itself.
            let step = text.get(start..).and_then(|rest| rest.chars().next());
            from = start + step.map_or(1, char::len_utf8);
        }
    }
    let mut out = String::with_capacity(text.len());
    let mut marked = false;
    for (at, character) in text.char_indices() {
        if covered.get(at).copied().unwrap_or(false) {
            if !marked {
                out.push_str(MARK);
            }
            marked = true;
        } else {
            out.push(character);
            marked = false;
        }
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
        // A file in base64 holds no secret as it is written: what looks like one there is a piece of
        // it, and taken out would break it with nothing said.
        Value::String(text) if crate::seen::visible(text).is_some() => {}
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
                put(map, &key, item);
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
    fields(
        result,
        secrets,
        RESULT,
        &|key, item, secrets| match (key, item) {
            ("content", Value::Array(blocks)) => {
                blocks.iter_mut().for_each(|block| content(block, secrets));
            }
            ("isError", Value::Bool(_)) => {}
            (_, item) => redact(item, secrets),
        },
    );
}

/// `item` as `map`'s field `key`; a name a secret made alike another's stays, the later
/// numbered: none replaces another.
fn put(map: &mut Map<String, Value>, key: &str, item: Value) {
    let mut named = key.to_string();
    for count in 2.. {
        if !map.contains_key(&named) {
            break;
        }
        named = format!("{key} ({count})");
    }
    map.insert(named, item);
}

/// The fields MCP defines on a `CallToolResult`, on a content block, on its annotations, on an icon
/// and on an embedded resource: their names are MCP's.
const RESULT: &str = "content isError structuredContent _meta";
const BLOCK: &str = "type text data mimeType uri name title description size annotations \
    icons resource _meta";
const ANNOTATIONS: &str = "audience priority lastModified";
const ICON: &str = "src mimeType sizes theme";
const RESOURCE: &str = "uri mimeType text blob _meta";

/// One content block: the fields MCP defines keep their names, its kind, the audiences and themes
/// it names and its numbers (`size`, `priority`); every other value goes, and a field MCP does not
/// define loses its name too.
fn content(block: &mut Value, secrets: &Secrets) {
    fields(block, secrets, BLOCK, &|key, item, secrets| match key {
        "text" => written(item, secrets),
        "type" if item.as_str().is_some_and(|kind| KINDS.contains(&kind)) => {}
        "size" if item.is_number() => {}
        "annotations" => fields(
            item,
            secrets,
            ANNOTATIONS,
            &|key, item, secrets| match key {
                "audience" => words(item, secrets, &AUDIENCES),
                "priority" if item.is_number() => {}
                _ => redact(item, secrets),
            },
        ),
        "icons" => match item {
            Value::Array(icons) => {
                for icon in icons {
                    fields(icon, secrets, ICON, &|key, item, secrets| match key {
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
        "resource" => fields(item, secrets, RESOURCE, &|_, item, secrets| {
            redact(item, secrets);
        }),
        _ => redact(item, secrets),
    });
}

/// A `text` with `secrets` taken out: one that is data stays data, a program's to read, so what is
/// taken out of it is a value or a name, never a piece of how it is written.
fn written(text: &mut Value, secrets: &Secrets) {
    let held = (text.as_str()).filter(|text| clean(text, secrets).is_some());
    match held.and_then(|text| serde_json::from_str::<Value>(text).ok()) {
        Some(mut data) if data.is_object() || data.is_array() => {
            redact(&mut data, secrets);
            *text = Value::String(data.to_string());
        }
        Some(_) | None => redact(text, secrets),
    }
}

/// `value`'s fields: those `own` names keep their names and are given to `each`; any other is
/// taken out whole, its name too. A value that is no object is taken out as [`redact`] does.
fn fields(
    value: &mut Value,
    secrets: &Secrets,
    own: &str,
    each: &dyn Fn(&str, &mut Value, &Secrets),
) {
    let Value::Object(map) = value else {
        return redact(value, secrets);
    };
    for (key, mut item) in std::mem::take(map) {
        if own.split(' ').any(|field| field == key) {
            each(&key, &mut item, secrets);
            put(map, &key, item);
        } else {
            let key = clean(&key, secrets).unwrap_or(key);
            redact(&mut item, secrets);
            put(map, &key, item);
        }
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
