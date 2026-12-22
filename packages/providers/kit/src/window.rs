//! The model's window as a request meets it: the room it leaves the reply, and a host's refusal of
//! a conversation that does not fit, told from any other.

use serde_json::Value;

/// A picture in a prompt, in the bytes of text it is counted as.
const PICTURE: usize = 6_000;
/// Longer than any text of a request that is not one: a picture's base64 where its field names it.
const ENCODED: usize = 1 << 10;

/// The tokens the prompt in `body` leaves a reply of a `window`: some hosts refuse a request whose
/// prompt and output limit together pass it, whatever the reply would come to. Counted as dense
/// text (three bytes a token), and never less than the share the agent's history keeps free, so a
/// count too high costs the reply little; no bound where the window is not known (0).
#[must_use]
pub fn room(window: u64, body: &Value) -> u64 {
    if window == 0 {
        return u64::MAX;
    }
    let reserve = (window / 5).min(16_384).max(window / 10);
    window.saturating_sub(weight(body) as u64 / 3).max(reserve)
}

/// The bytes of text in `value`, a picture counted as [`PICTURE`].
fn weight(value: &Value) -> usize {
    match value {
        Value::String(text) if text.starts_with("data:image/") => PICTURE,
        Value::String(text) => text.len(),
        Value::Array(items) => items.iter().map(weight).sum(),
        Value::Object(fields) => {
            let encoded = fields.get("type").is_some_and(|kind| kind == "base64");
            (fields.iter())
                .map(|(key, value)| {
                    let data = value
                        .as_str()
                        .filter(|data| encoded && data.len() > ENCODED);
                    data.map_or_else(|| key.len() + weight(value), |_| PICTURE)
                })
                .sum()
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => 4,
    }
}

/// How hosts word it, in lower case.
const TOO_LONG: [&str; 14] = [
    "context length",
    "context_length",
    "context window",
    "context limit",
    "context size",
    "prompt is too long",
    "prompt too long",
    "input is too long",
    "maximum prompt length",
    "maximum number of tokens allowed",
    "input token count",
    "model token limit",
    "reduce the length of the messages",
    "exceeds the maximum length",
];

/// Whether a refusal with `status` that says `message` is of a conversation longer than the model
/// takes: a shorter one may be asked again. A rate limit (429) that counts tokens is not, but where
/// the one request is larger than a minute's: OpenAI words that one so.
#[must_use]
pub fn too_long(status: u16, message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    let said = || TOO_LONG.iter().any(|words| message.contains(words));
    match status {
        413 => true,
        400 | 422 => said(),
        429 => message.contains("request too large"),
        _ => false,
    }
}

#[cfg(test)]
#[path = "window_tests.rs"]
mod tests;
