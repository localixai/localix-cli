use serde_json::json;

use super::*;
use crate::tests::{Lenient, folder};

fn servers(entries: &Value) -> (Vec<Server>, Vec<String>, PathBuf, PathBuf) {
    let (root, data) = (folder("mcp"), folder("data"));
    let text = json!({"$schema": "https://agent-plugins.org/schemas/1.1.0/mcp.schema.json",
        "mcpServers": entries});
    std::fs::write(root.join("mcp.json"), text.to_string()).unwrap();
    let mut said = vec![];
    let servers = read(&root, &data, &Lenient, &mut |what| said.push(what));
    (servers, said, root, data)
}

#[test]
fn a_stdio_server_is_expanded_and_runs_in_its_folder() {
    let (servers, said, root, data) = servers(&json!({"db": {"type": "stdio", "command": "npx",
        "args": ["${PLUGIN_ROOT}/c.json"], "env": {"DIR": "${PLUGIN_DATA}/db"},
        "cwd": "${PLUGIN_DATA}"}}));
    assert_eq!(said, Vec::<String>::new());
    let server = &servers[0];
    assert_eq!(server.program, Program::Bare("npx".into()));
    assert_eq!(server.args, [format!("{}/c.json", root.display())]);
    assert_eq!(
        server.env,
        [("DIR".into(), format!("{}/db", data.display()))]
    );
    assert_eq!(server.cwd, data);
}

#[test]
fn another_transport_and_a_bad_cwd_are_skipped_and_said() {
    let (servers, said, _, _) = servers(&json!({
        "remote": {"type": "streamable-http", "url": "https://x/mcp"},
        "far": {"type": "stdio", "command": "x", "cwd": "./../.."},
        "odd": {"type": "stdio", "command": "x", "cwd": "data"}}));
    assert!(servers.is_empty());
    assert_eq!(said.len(), 3, "{said:?}");
}

#[test]
fn a_relative_cwd_is_expanded_before_it_is_resolved() {
    let (servers, said, root, _) = servers(&json!({
        "inner": {"type": "stdio", "command": "x", "cwd": "./${PLUGIN_ROOT}"},
        "escaped": {"type": "stdio", "command": "x", "cwd": "./${PLUGIN_DATA}"}}));
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("escaped"), "{said:?}");
    assert_eq!(servers[0].cwd, root);
}
