use serde_json::json;

use super::*;

fn secrets(values: &[&str]) -> Secrets {
    Secrets(values.iter().map(ToString::to_string).collect())
}

#[test]
fn a_secret_is_taken_out_wherever_it_appears() {
    let mut value = json!({"text": "key sk-live-123 here", "sk-live-123": 1, "n": 4271});
    redact(&mut value, &secrets(&["sk-live-123", "4271"]));
    assert_eq!(
        value,
        json!({"text": "key [REDACTED] here", "[REDACTED]": 1, "n": "[REDACTED]"})
    );
}

#[test]
fn a_secret_of_any_length_is_taken_out_of_every_text() {
    // A short key is still a key: `abc` in an error's text would reach the model.
    let mut value = json!({"content": [{"type": "text", "text": "invalid key abc"}]});
    redact(&mut value, &secrets(&["abc"]));
    assert_eq!(
        value,
        json!({"content": [{"type": "text", "text": "invalid key [REDACTED]"}]})
    );
}

#[test]
fn a_secret_never_breaks_the_shape_of_a_result() {
    // A value that is one of MCP's own names (`content`, `text`) leaves the result's field names
    // and its content's kinds as they are, so it is still a `CallToolResult`; its texts lose it.
    let mut value = json!({"content": [{"type": "text", "text": "a text with content"}],
        "isError": false, "structuredContent": {"content": "x", "texts": 1}});
    redact(&mut value, &secrets(&["content", "text", "t"]));
    assert_eq!(
        value,
        json!({"content": [{"type": "text",
            "text": "a [REDACTED] wi[REDACTED]h [REDACTED]"}],
            "isError": false, "structuredContent": {"content": "x", "[REDACTED]s": 1}})
    );
}
