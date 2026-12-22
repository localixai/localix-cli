use serde_json::json;

use super::*;

#[test]
fn arguments_a_model_wrote_with_a_bare_line_break_or_a_stray_escape_are_read() {
    // Refused, the model writes the whole call again; each of these can mean one thing only.
    let command = |raw: &str| read(raw)["command"].clone();
    assert_eq!(command("{\"command\": \"a\nb\tc\"}"), json!("a\nb\tc"));
    assert_eq!(
        command(r#"{"command": "grep 'a\.b' \$x"}"#),
        json!(r"grep 'a\.b' \$x")
    );
    assert_eq!(
        command(r#"{"command": "echo \u00e9 \user"}"#),
        json!(r"echo é \user")
    );
    // What was right is not touched: a kept escape beside a stray one.
    assert_eq!(
        command("{\"command\": \"a\\nb\\\\.c \\.\"}"),
        json!("a\nb\\.c \\.")
    );
}

#[test]
fn an_object_written_as_a_string_is_the_object() {
    let raw = json!(r#"{"command": "ls"}"#).to_string();
    assert_eq!(read(&raw), json!({"command": "ls"}));
    let patch = json!("*** Begin Patch").to_string();
    assert_eq!(read(&patch), json!("*** Begin Patch"), "a text stays one");
}

#[test]
fn arguments_that_stop_early_stay_the_text_they_are() {
    // What is missing is not known: a `workdir` may have been to come.
    for raw in [
        r#"{"command": "rm -r build""#,
        r#"{"command": "rm -r bu"#,
        "",
    ] {
        assert_eq!(read(raw), json!(raw));
    }
}
