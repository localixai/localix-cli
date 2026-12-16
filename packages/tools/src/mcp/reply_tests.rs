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
fn a_value_too_short_to_be_a_key_is_taken_out_only_where_it_stands_whole() {
    // A one-letter header value would otherwise cut every word that holds the letter, the result's
    // own field names too, and the model would read nothing whole.
    let mut value = json!({"content": [{"type": "text", "text": "a text"}], "t": "t", "n": 7});
    redact(&mut value, &secrets(&["t", "7"]));
    assert_eq!(
        value,
        json!({"content": [{"type": "text", "text": "a text"}], "[REDACTED]": "[REDACTED]",
            "n": "[REDACTED]"})
    );
}
