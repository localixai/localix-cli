//! The real stdio peer, from an ACP session through the model's tool calls.

use serde_json::json;

use super::{Client, Home, Model, Reply, prompt, root};

const SERVER: &str = r#"
while IFS= read -r line; do
    case "$line" in
        *'"method":"initialize"'*)
            printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"test","version":"1"}}}' ;;
        *'"method":"tools/list"'*)
            printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"greet","inputSchema":{"type":"object"}}]}}' ;;
        *'"method":"tools/call"'*)
            if [ "$GREETING" = "from-wire" ] && [ -z "$OPENROUTER_API_KEY" ] && [ "$1" = 'literal $HOME; "quotes"' ]; then
                printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"MCP-REPLY"}]}}'
            else
                printf '%s\n' '{"jsonrpc":"2.0","id":3,"error":{"code":-32603,"message":"wrong environment"}}'
            fi ;;
    esac
done
"#;

#[test]
fn stdio_mcp_is_available_on_both_versions_without_inheriting_model_keys() {
    for version in [1, 2] {
        let home = Home::new();
        std::fs::write(home.path().join("server.sh"), SERVER).unwrap();
        let model = Model::start(vec![
            Reply::call("bash", json!({"mcp":{}})),
            Reply::call("bash", json!({"mcp":{"server":"peer"}})),
            Reply::call(
                "bash",
                json!({"mcp":{"server":"peer","tool":"greet","arguments":{"name":"world"}}}),
            ),
            Reply::done("MCP finished."),
        ]);
        let mut agent = Client::with_args(&home, &model, &["--mode", "plan"]);
        let init = agent.initialize(version);
        if version == 2 {
            assert!(init["result"]["capabilities"]["session"]["mcp"]["stdio"].is_object());
        }
        let mut location = root(&home);
        let mut server = json!({"name":"peer","command":"/bin/sh","args":["server.sh","literal $HOME; \"quotes\""],
            "env":[{"name":"GREETING","value":"from-wire"}]});
        if version == 2 {
            server["type"] = json!("stdio");
        }
        location["mcpServers"] = json!([server]);
        agent.call(2, "session/new", location);
        let opened = agent.response(2);
        let session = opened["result"]["sessionId"].as_str().unwrap_or_else(|| {
            panic!("session/new rejected stdio MCP: {opened}");
        });
        agent.call(3, "session/prompt", prompt(session, "Use MCP.", "a"));
        // The editor names the call as the terminal does, by its server and tool.
        let named =
            |msg: &serde_json::Value| msg["params"]["update"]["title"] == "Calling peer · greet";
        if version == 1 {
            agent.wait(named);
            assert_eq!(agent.response(3)["result"]["stopReason"], "end_turn");
        } else {
            assert!(agent.response(3)["result"]["messageId"].is_string());
            agent.wait(named);
            agent.wait(|msg| msg["params"]["update"]["stopReason"] == "end_turn");
        }
        agent.close(session);
        agent.finish();
        let requests = model.requests();
        assert!(requests[0].to_string().contains("MCP"));
        assert!(requests[1].to_string().contains("connected"));
        assert!(requests[2].to_string().contains("greet"));
        assert!(requests[3].to_string().contains("MCP-REPLY"));
    }
}

#[test]
fn loading_without_mcp_removes_the_previous_server_and_deny_rules_take_precedence() {
    let home = Home::new();
    std::fs::write(home.path().join("server.sh"), SERVER).unwrap();
    let model = Model::start(vec![
        Reply::call("bash", json!({"mcp":{}})),
        Reply::done("Denied."),
        Reply::call("bash", json!({"mcp":{}})),
        Reply::done("Unset."),
    ]);
    let mut agent = Client::with_args(&home, &model, &["--deny", "bash(sh *)"]);
    agent.initialize(1);
    let mut location = root(&home);
    location["mcpServers"] = json!([{"name":"peer","command":"/bin/sh","args":["server.sh"]}]);
    agent.call(2, "session/new", location);
    let opened = agent.response(2);
    let id = opened["result"]["sessionId"].as_str().unwrap();
    agent.call(
        3,
        "session/prompt",
        prompt(id, "Try the denied server.", "a"),
    );
    assert_eq!(agent.response(3)["result"]["stopReason"], "end_turn");
    let mut resume = root(&home);
    resume["sessionId"] = json!(id);
    agent.call(4, "session/resume", resume);
    super::settled(&agent.response(4));
    agent.call(
        5,
        "session/prompt",
        prompt(id, "There should be no servers.", "b"),
    );
    assert_eq!(agent.response(5)["result"]["stopReason"], "end_turn");
    agent.finish();
    let requests = model.requests();
    // The rule that refused it is what the model reads.
    assert!(
        (requests[1].to_string()).contains("refused by the rule `bash(sh *)`"),
        "{}",
        requests[1]
    );
    assert!(requests[3].to_string().contains(r#"\"servers\":[]"#));
}

#[test]
fn invalid_mcp_transports_duplicates_and_environment_are_rejected_without_echoing_values() {
    let home = Home::new();
    let model = Model::start(vec![]);
    let mut agent = Client::start(&home, &model);
    agent.initialize(2);
    let peer = json!({"type":"stdio","name":"same","command":"/bin/sh","args":[],"env":[]});
    let invalid = [
        json!([{"type":"sse","name":"peer","url":"http://127.0.0.1","headers":[]}]),
        // v2 takes an HTTP server without headers, never one without its address.
        json!([{"type":"http","name":"peer"}]),
        json!([peer.clone(), peer]),
        json!([{"name":"peer","command":"/bin/sh"}]),
        json!([{"type":"stdio","name":"peer","command":"/bin/sh","env":[
            {"name":"X","value":"test-env-sentinel"},
            {"name":"X","value":"test-env-sentinel"}
        ]}]),
    ];
    for (at, servers) in invalid.into_iter().enumerate() {
        let mut location = root(&home);
        location["mcpServers"] = servers;
        let id = at as u64 + 2;
        agent.call(id, "session/new", location);
        let reply = agent.response(id);
        assert_eq!(reply["error"]["code"], -32602);
        assert!(!reply.to_string().contains("test-env-sentinel"));
    }
    agent.finish();
}
