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
fn a_result_keeps_its_content_blocks_shape_and_loses_every_secret_else() {
    // A value that is one of MCP's own names (`content`, `text`, `src`, `user`) leaves a
    // `CallToolResult`'s content blocks their field names, kinds and audience, so it is still one;
    // their texts lose it, and so does everything that is the server's own data.
    let mut value = json!({"content": [
        {"type": "text", "text": "a text with content",
            "annotations": {"audience": ["user"], "lastModified": "user"}},
        {"type": "resource_link", "uri": "file:///text", "name": "text",
            "icons": [{"src": "https://x/text.png", "theme": "light"}]}],
        "isError": false,
        "structuredContent": {"content": "x", "type": "image", "texts": 1}});
    let secrets = secrets(&["content", "text", "image", "src", "user", "t"]);
    redact_result(&mut value, &secrets);
    assert_eq!(
        value,
        json!({"content": [
            {"type": "text", "text": "a [REDACTED] wi[REDACTED]h [REDACTED]",
                "annotations": {"audience": ["user"], "lastModified": "[REDACTED]"}},
            {"type": "resource_link", "uri": "file:///[REDACTED]", "name": "[REDACTED]",
                "icons": [{"src": "h[REDACTED]ps://x/[REDACTED].png", "theme": "light"}]}],
            "isError": false,
            "structuredContent": {"[REDACTED]": "x", "[REDACTED]ype": "[REDACTED]",
                "[REDACTED]s": 1}})
    );
}

#[test]
fn a_secret_is_taken_out_once_however_its_mark_reads() {
    // Each secret is looked for in what the server wrote, never in a mark put in for another:
    // secrets that are the mark's own letters leave one mark where they stand together, not a
    // mark of marks.
    let mut value = json!("A CAT");
    redact(
        &mut value,
        &secrets(&["A", "C", "D", "E", "R", "T", "[", "]"]),
    );
    assert_eq!(value, json!("[REDACTED] [REDACTED]"));
}

#[test]
fn a_secret_that_overlaps_another_is_taken_out_whole() {
    // Where two secrets overlap, all that either covers goes, as one mark: neither leaves a part
    // of the other behind.
    let mut value = json!("key=sk-live-123 end");
    redact(&mut value, &secrets(&["key=sk-", "sk-live-123"]));
    assert_eq!(value, json!("[REDACTED] end"));
}

#[test]
fn a_content_blocks_own_fields_keep_their_names_and_numbers_and_no_other_does() {
    // A field MCP does not define on a block is the server's: its name loses a secret too. The
    // block's own numbers (`size`, `priority`) stay numbers, as MCP shapes them.
    let mut value = json!({"content": [{"type": "resource_link", "uri": "file:///a",
        "name": "a", "size": 1, "annotations": {"priority": 1}, "sk-live-123": 1}]});
    redact_result(&mut value, &secrets(&["sk-live-123", "1"]));
    assert_eq!(
        value,
        json!({"content": [{"type": "resource_link", "uri": "file:///a", "name": "a",
            "size": 1, "annotations": {"priority": 1}, "[REDACTED]": "[REDACTED]"}]})
    );
}

#[test]
fn a_results_own_fields_keep_their_names_and_no_other_does() {
    // Two names a secret made alike both stay, the later numbered.
    let mut value = json!({"_meta": {"key": "key"}, "content": "key", "isError": 1,
        "structuredContent": 1, "a key": 1, "a meta": 2, "plain": "key"});
    let given = secrets(&["content", "isError", "_meta", "meta", "key", "1"]);
    redact_result(&mut value, &given);
    assert_eq!(
        value,
        json!({"_meta": {"[REDACTED]": "[REDACTED]"}, "content": "[REDACTED]",
            "isError": "[REDACTED]", "structuredContent": "[REDACTED]",
            "a [REDACTED]": "[REDACTED]", "a [REDACTED] (2)": 2, "plain": "[REDACTED]"})
    );
    let mut value = json!("key");
    redact_result(&mut value, &given);
    assert_eq!(value, json!("[REDACTED]"));
}

#[test]
fn data_stays_data_when_a_secret_is_taken_out_of_it() {
    let text = |data: &Value| json!({"content": [{"type": "text", "text": data.to_string()}]});
    let mut value = text(&json!({"env": "production", "total": 4271, "of": ["a production run"]}));
    redact_result(&mut value, &secrets(&["production", "4271"]));
    let data = json!({"env": "[REDACTED]", "total": "[REDACTED]", "of": ["a [REDACTED] run"]});
    assert_eq!(value, text(&data));
    // Nothing of it there, and it is as the server wrote it.
    let mut spaced = json!({"content": [{"type": "text", "text": "{ \"b\": 1,  \"a\": 2 }"}]});
    let before = spaced.clone();
    redact_result(&mut spaced, &secrets(&["production"]));
    assert_eq!(spaced, before);
}

#[test]
fn a_switch_or_a_small_number_is_no_secret() {
    for value in ["", "1", "050", "TRUE", "off"] {
        assert!(plain(value), "{value}");
    }
    for value in ["abc", "4271", "production", "s3cr3t"] {
        assert!(!plain(value), "{value}");
    }
}

#[test]
fn a_picture_is_not_broken_by_a_secret_its_base64_happens_to_hold() {
    let file = crate::testing::picture(image::ImageFormat::Png, 60, 40);
    let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, file);
    // As short as a region's name, it stands somewhere in most pictures.
    let secret = data.get(200..203).unwrap().to_owned();
    let mut value = json!({"content": [
        {"type": "image", "data": data, "mimeType": "image/png"},
        {"type": "text", "text": format!("in {secret}")}],
        "structuredContent": {"shot": format!("data:image/png;base64,{data}")}});
    redact_result(&mut value, &secrets(&[&secret]));
    assert_eq!(value["content"][0]["data"], data);
    assert_eq!(value["content"][1]["text"], format!("in {MARK}"));
    let shot = value["structuredContent"]["shot"].as_str().unwrap();
    assert!(shot.ends_with(&data), "{shot}");
}
