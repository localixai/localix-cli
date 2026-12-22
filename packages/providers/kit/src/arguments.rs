//! A call's arguments as a model wrote them, read as JSON with the slips that can mean one thing
//! only put right: a bare line break or tab inside a string, a backslash that escapes nothing (a
//! pattern's `\\.`), the object written as a string. A call refused for one of these is written
//! again whole, a patch or a script with it. What stops early is not mended: what was to come is
//! not known.

use serde_json::Value;

/// The arguments in `raw`; what is not JSON even so stays as its text, for the agent to refuse.
#[must_use]
pub fn read(raw: &str) -> Value {
    let value = (serde_json::from_str(raw).ok())
        .or_else(|| serde_json::from_str(&mended(raw)).ok())
        .unwrap_or_else(|| Value::String(raw.to_string()));
    let object = |text: &str| serde_json::from_str(text).ok().filter(Value::is_object);
    value.as_str().and_then(object).unwrap_or(value)
}

/// `raw` with its strings' bare control characters escaped, and the backslashes that escape
/// nothing doubled.
fn mended(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 16);
    let mut in_string = false;
    let mut rest = raw.chars();
    while let Some(c) = rest.next() {
        match c {
            '"' => {
                in_string = !in_string;
                out.push(c);
            }
            '\\' if in_string => {
                let after = rest.as_str();
                let hex = after.get(1..5).is_some_and(|code| {
                    after.starts_with('u') && code.bytes().all(|b| b.is_ascii_hexdigit())
                });
                if hex || after.starts_with(['"', '\\', '/', 'b', 'f', 'n', 'r', 't']) {
                    out.push(c);
                    out.extend(rest.next());
                } else {
                    out.push_str("\\\\");
                }
            }
            '\n' if in_string => out.push_str("\\n"),
            '\r' if in_string => out.push_str("\\r"),
            '\t' if in_string => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
#[path = "arguments_tests.rs"]
mod tests;
