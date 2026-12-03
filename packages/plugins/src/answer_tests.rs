use serde_json::Value;

use super::*;
use crate::check::Definition;
use crate::tests::Lenient;

/// A check that holds every output to `{"decision": "allow"}` alone.
struct AllowOnly;

impl Check for AllowOnly {
    fn mismatches(&self, _: &Definition, value: &Value) -> Vec<String> {
        match *value == serde_json::json!({"decision": "allow"}) {
            true => vec![],
            false => vec!["not allow".into()],
        }
    }
}

#[test]
fn whitespace_is_no_opinion_and_anything_else_must_be_one_object() {
    assert_eq!(
        read(Event::PreToolUse, b" \n\t\r", &Lenient),
        Answer::Nothing
    );
    assert_eq!(
        read(Event::PreToolUse, br#" {"decision":"allow"} "#, &AllowOnly),
        Answer::Allow
    );
    for out in [
        r#"{"decision":"allow"}{}"#,
        "allow",
        "[1]",
        r#"{"decision":"allow"} x"#,
        "{}",
    ] {
        assert!(
            matches!(
                read(Event::PreToolUse, out.as_bytes(), &AllowOnly),
                Answer::Failed(_)
            ),
            "{out}"
        );
    }
}

#[test]
fn each_shape_comes_to_its_answer() {
    let read = |out: &str| read(Event::Stop, out.as_bytes(), &Lenient);
    assert_eq!(
        read(r#"{"decision":"deny","reason":"no"}"#),
        Answer::Deny("no".into())
    );
    assert_eq!(
        read(r#"{"decision":"continue","reason":"more"}"#),
        Answer::Continue("more".into())
    );
    assert_eq!(
        read(r#"{"additional_context":"c"}"#),
        Answer::Context("c".into())
    );
}
