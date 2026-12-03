use serde_json::json;

use super::*;
use crate::tests::{Lenient, folder};

#[test]
fn each_event_keeps_its_handlers_and_what_is_wrong_is_skipped() {
    let (root, data) = (folder("hooks"), folder("data"));
    let text = json!({"$schema": "https://agent-plugins.org/schemas/1.1.0/hooks.schema.json",
    "hooks": {
        "Stop": [{"command": "./h", "args": ["${PLUGIN_DATA}"]}, {"command": "../out"}],
        "Later": [{"command": "./h"}],
        "PreToolUse": []
    }});
    std::fs::write(root.join("hooks.json"), text.to_string()).unwrap();
    let mut said = vec![];
    let handlers = read(&root, &data, &Lenient, &mut |what| said.push(what));
    assert_eq!(
        handlers,
        [(
            Event::Stop,
            Handler {
                program: Program::At(root.join("h")),
                args: vec![data.display().to_string()]
            }
        )]
    );
    assert_eq!(said.len(), 3, "{said:?}");
}

#[test]
fn hooks_of_another_version_are_not_loaded() {
    let (root, data) = (folder("hooks"), folder("data"));
    let text = json!({"$schema": "https://agent-plugins.org/schemas/1.0.0/hooks.schema.json",
        "hooks": {"Stop": [{"command": "./h"}]}});
    std::fs::write(root.join("hooks.json"), text.to_string()).unwrap();
    let mut said = vec![];
    assert!(read(&root, &data, &Lenient, &mut |what| said.push(what)).is_empty());
    assert!(said[0].contains("1.0.0"), "{said:?}");
}
