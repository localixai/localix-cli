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
    let expected = Transport::Stdio {
        program: Program::Bare("npx".into()),
        args: vec![format!("{}/c.json", root.display())],
        env: vec![("DIR".into(), format!("{}/db", data.display()))],
        cwd: data,
    };
    assert_eq!(servers[0].transport, expected);
}

/// Where a stdio server runs.
fn cwd(server: &Server) -> &Path {
    match &server.transport {
        Transport::Stdio { cwd, .. } => cwd,
        Transport::Http { .. } => panic!("{} is a remote server", server.key),
    }
}

#[test]
fn a_remote_server_keeps_its_address_and_headers_as_written() {
    let (servers, said, _, _) = servers(&json!({"api": {"type": "streamable-http",
        "url": "https://mcp.example.com/mcp?t=${PLUGIN_ROOT}",
        "headers": {"X-Tenant": "${PLUGIN_DATA}", "X-Two": "a b"}}}));
    assert_eq!(said, Vec::<String>::new());
    let expected = Transport::Http {
        url: "https://mcp.example.com/mcp?t=${PLUGIN_ROOT}".into(),
        headers: vec![
            ("X-Tenant".into(), "${PLUGIN_DATA}".into()),
            ("X-Two".into(), "a b".into()),
        ],
    };
    assert_eq!(servers[0].transport, expected);
}

#[test]
fn a_remote_address_is_absolute_bare_and_secure_but_on_the_loopback() {
    for url in [
        "https://mcp.example.com/mcp",
        "HTTPS://mcp.example.com:8443/mcp?x=1",
        "http://localhost/mcp",
        "http://LOCALHOST:9/mcp",
        "http://127.0.0.1:9/mcp",
        "http://127.255.0.9/mcp",
        "http://[::1]:9/mcp",
        "http://[::ffff:127.0.0.1]/mcp",
    ] {
        assert_eq!(address(url), Ok(()), "{url}");
    }
    for url in [
        "mcp.example.com/mcp",
        "/mcp",
        "ftp://mcp.example.com/mcp",
        "https:///mcp",
        "https://me@mcp.example.com/mcp",
        "https://mcp.example.com/mcp#top",
        "http://mcp.example.com/mcp",
        "http://localhost.example.com/mcp",
        "http://128.0.0.1/mcp",
        "http://[::2]/mcp",
        "https://mcp.example.com:0/mcp",
        "https://mcp.example.com:65536/mcp",
        "https://mcp example.com/mcp",
        "https://exämple.com/mcp",
    ] {
        assert!(address(url).is_err(), "{url}");
    }
}

#[test]
fn a_header_is_a_field_named_once() {
    for (headers, valid) in [
        (json!({"X-A": "1", "X-B": "two words"}), true),
        (json!({"X-A": ""}), true),
        (json!({"X-A": "1", "x-a": "2"}), false),
        (json!({"X A": "1"}), false),
        (json!({"": "1"}), false),
        (json!({"X-A": " leading"}), false),
        (json!({"X-A": "trailing\t"}), false),
        (json!({"X-A": "a\r\nX-B: b"}), false),
        (json!({"X-A": "naïve"}), false),
    ] {
        let entry = json!({"type": "streamable-http", "url": "https://x.example/mcp",
            "headers": headers});
        assert_eq!(remote(&entry).is_ok(), valid, "{headers}");
    }
}

#[test]
fn another_transport_and_a_bad_cwd_are_skipped_and_said() {
    let (servers, said, _, _) = servers(&json!({
        "legacy": {"type": "sse", "url": "https://x/mcp"},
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
    assert_eq!(cwd(&servers[0]), root);
}
