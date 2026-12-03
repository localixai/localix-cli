//! What a server's answers are made into for the model: its tools listed page by page, within
//! bounds, and the values of its environment never shown back.

use std::time::Instant;

use serde_json::{Value, json};

use super::config::Server;
use super::process::Peer;

pub(super) fn list(
    peer: &mut Peer,
    deadline: Instant,
    stopped: &dyn Fn() -> bool,
) -> Result<Value, &'static str> {
    let mut cursor = None;
    let mut all = Vec::new();
    let mut size = 0;
    for _ in 0..16 {
        let params = cursor.map_or_else(|| json!({}), |cursor| json!({"cursor":cursor}));
        let mut page = peer.request("tools/list", &params, deadline, stopped)?;
        let items = page["tools"]
            .as_array_mut()
            .ok_or("invalid MCP tool list")?;
        size += items
            .iter()
            .map(|item| item.to_string().len())
            .sum::<usize>();
        if size > 1024 * 1024 {
            return Err("MCP tool list is too large");
        }
        all.append(items);
        cursor = page["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            return Ok(json!({"tools":all}));
        }
    }
    Err("MCP tool list has too many pages")
}

/// `value` with the values of `server`'s environment taken out wherever they appear.
pub(super) fn redact(value: &mut Value, server: &Server) {
    let clean = |text: &mut String| {
        for var in &server.env {
            if !var.value.is_empty() && text.contains(&var.value) {
                *text = text.replace(&var.value, "[REDACTED]");
            }
        }
    };
    match value {
        Value::String(s) => clean(s),
        Value::Array(items) => items.iter_mut().for_each(|item| redact(item, server)),
        Value::Object(map) => {
            for (mut key, mut item) in std::mem::take(map) {
                clean(&mut key);
                redact(&mut item, server);
                map.insert(key, item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}
