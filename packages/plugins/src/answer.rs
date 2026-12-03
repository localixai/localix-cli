//! What a handler's run comes to (§7.3.3): a nonzero exit is a failure; at 0, nothing but JSON
//! whitespace is no opinion, and anything else must be exactly one JSON object its event's output
//! schema holds, else the run failed. `{}` is not no opinion.

use serde_json::Value;

use crate::check::Check;
use crate::hooks::Event;

/// One handler's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// No opinion.
    Nothing,
    /// The run failed, and why: it contributes nothing.
    Failed(String),
    /// Context for the model.
    Context(String),
    /// `PreToolUse`: the call's discretionary permission is satisfied.
    Allow,
    /// `UserPromptSubmit`, `PreToolUse`: refused, and why.
    Deny(String),
    /// `Stop`: one more turn, and why.
    Continue(String),
}

/// What a handler of `event` that printed `stdout` and exited `0` answered.
pub fn read(event: Event, stdout: &[u8], check: &dyn Check) -> Answer {
    let Ok(text) = std::str::from_utf8(stdout) else {
        return Answer::Failed("its output is not UTF-8".into());
    };
    if text.trim_matches([' ', '\t', '\n', '\r']).is_empty() {
        return Answer::Nothing;
    }
    let value: Value = match serde_json::from_str(text) {
        Ok(value @ Value::Object(_)) => value,
        Ok(_) => return Answer::Failed("its output is not a JSON object".into()),
        Err(error) => return Answer::Failed(format!("its output is not one JSON object: {error}")),
    };
    let mismatches = check.mismatches(&event.output(), &value);
    if !mismatches.is_empty() {
        return Answer::Failed(format!(
            "its output is not a {} result: {}",
            event.name(),
            mismatches.join("; ")
        ));
    }
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_string();
    match value["decision"].as_str() {
        Some("allow") => Answer::Allow,
        Some("deny") => Answer::Deny(text("reason")),
        Some("continue") => Answer::Continue(text("reason")),
        Some(_) | None => Answer::Context(text("additional_context")),
    }
}

#[cfg(test)]
#[path = "answer_tests.rs"]
mod tests;
