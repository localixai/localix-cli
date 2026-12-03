use super::*;
use crate::tests::{Lenient, folder};

fn reading(text: &str) -> (Result<String, String>, Vec<String>) {
    let root = folder("manifest");
    std::fs::write(root.join("plugin.json"), text).unwrap();
    let mut notes = vec![];
    (read(&root, &Lenient, &mut notes), notes)
}

#[test]
fn unknown_fields_are_noted_and_the_name_is_read() {
    let (name, notes) = reading(&format!(
        r#"{{"$schema":"{SCHEMAS}{VERSION}/plugin.schema.json","name":"p","category":1}}"#
    ));
    assert_eq!(name, Ok("p".into()));
    assert_eq!(
        notes,
        ["plugin.json: the unknown field category is ignored"]
    );
}

#[test]
fn another_version_no_schema_or_no_object_rejects_it() {
    let future =
        r#"{"$schema":"https://agent-plugins.org/schemas/9.4.0/plugin.schema.json","name":"p"}"#;
    assert!(reading(future).0.unwrap_err().contains("9.4.0"));
    assert!(
        reading(r#"{"name":"p"}"#)
            .0
            .unwrap_err()
            .contains("$schema")
    );
    assert!(reading("[1]").0.is_err());
    assert!(reading("{").0.is_err());
}

#[test]
fn a_version_is_read_only_from_a_schema_identifier() {
    assert_eq!(
        version_of(
            "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json",
            "mcp"
        ),
        Some("1.0.0")
    );
    assert_eq!(
        version_of(
            "https://agent-plugins.org/schemas/1.0.0/mcp.schema.json",
            "hooks"
        ),
        None
    );
    assert_eq!(version_of("plugin.schema.json", "plugin"), None);
}
