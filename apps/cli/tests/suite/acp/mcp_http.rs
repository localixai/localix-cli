//! An editor's MCP server over Streamable HTTP, from an ACP session through the model's tool calls:
//! the binary's own client on the network, against a server on a local port.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{Client, Home, Model, Reply, prompt, root};

/// What a request carried: its method, its headers (names in lower case) and its JSON body.
type Heard = (String, Vec<(String, String)>, Value);

/// A Streamable HTTP MCP server: it opens session `s-1` at the handshake, takes notifications,
/// lists one tool and answers its call as an event stream. Every request is kept.
struct Window {
    address: String,
    heard: Arc<Mutex<Vec<Heard>>>,
}

impl Window {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/mcp", listener.local_addr().unwrap());
        let heard = Arc::new(Mutex::new(vec![]));
        let keeping = Arc::clone(&heard);
        std::thread::Builder::new()
            .name("mcp-window".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    serve(stream, &keeping);
                }
            })
            .unwrap();
        Self { address, heard }
    }

    fn heard(&self) -> Vec<Heard> {
        self.heard.lock().unwrap().clone()
    }
}

/// One request read and answered on `stream`, which is then closed.
fn serve(mut stream: TcpStream, heard: &Mutex<Vec<Heard>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let method = line.split(' ').next().unwrap_or_default().to_owned();
    let (mut length, mut headers) = (0, vec![]);
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let (name, value) = (name.trim().to_ascii_lowercase(), value.trim().to_owned());
            if name == "content-length" {
                length = value.parse().unwrap();
            }
            headers.push((name, value));
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    heard.lock().unwrap().push((method, headers, body.clone()));
    let result = |result: Value| json!({"jsonrpc":"2.0","id":body["id"],"result":result});
    let (status, kind, extra, text) = match body["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let init = json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}},
                "serverInfo":{"name":"window","version":"1"}});
            (
                "200 OK",
                "application/json",
                "Mcp-Session-Id: s-1\r\n",
                result(init).to_string(),
            )
        }
        "tools/list" => {
            let tools = json!({"tools":[{"name":"greet","inputSchema":{"type":"object"}}]});
            ("200 OK", "application/json", "", result(tools).to_string())
        }
        "tools/call" => {
            let reply = json!({"content":[{"type":"text","text":"WINDOW-REPLY"}]});
            let event = format!("id: e-1\ndata: {}\n\n", result(reply));
            ("200 OK", "text/event-stream", "", event)
        }
        _ => ("202 Accepted", "application/json", "", String::new()),
    };
    let answer = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    stream.write_all(answer.as_bytes()).unwrap();
}

fn header<'h>(heard: &'h Heard, name: &str) -> Option<&'h str> {
    (heard.1.iter())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// The editor's HTTP server, offered as llx says it takes them, listed and called by the model
/// with the editor's headers on every request and the session the server opened after the
/// handshake; a mode that lets nothing reach the network refuses it, and nothing is sent.
#[test]
fn http_mcp_is_offered_and_used_on_both_versions() {
    for version in [1, 2] {
        let home = Home::new();
        let window = Window::start();
        let model = Model::start(vec![
            Reply::call("bash", json!({"mcp":{"server":"window"}})),
            Reply::call(
                "bash",
                json!({"mcp":{"server":"window","tool":"greet","arguments":{"name":"world"}}}),
            ),
            Reply::done("MCP finished."),
        ]);
        let mut agent = Client::with_args(&home, &model, &["--mode", "bypass"]);
        let init = agent.initialize(version);
        if version == 1 {
            assert_eq!(
                init["result"]["agentCapabilities"]["mcpCapabilities"]["http"],
                true
            );
        } else {
            assert!(init["result"]["capabilities"]["session"]["mcp"]["http"].is_object());
        }
        let mut location = root(&home);
        location["mcpServers"] = json!([{"type":"http","name":"window","url":window.address,
            "headers":[{"name":"Authorization","value":"Bearer t0k3n"}]}]);
        agent.call(2, "session/new", location);
        let opened = agent.response(2);
        let session = opened["result"]["sessionId"].as_str().unwrap_or_else(|| {
            panic!("session/new rejected an HTTP MCP server: {opened}");
        });
        agent.call(3, "session/prompt", prompt(session, "Use MCP.", "a"));
        if version == 1 {
            assert_eq!(agent.response(3)["result"]["stopReason"], "end_turn");
        } else {
            assert!(agent.response(3)["result"]["messageId"].is_string());
            agent.wait(|msg| msg["params"]["update"]["stopReason"] == "end_turn");
        }
        agent.close(session);
        agent.finish();
        let requests = model.requests();
        assert!(requests[1].to_string().contains("greet"), "{}", requests[1]);
        assert!(
            requests[2].to_string().contains("WINDOW-REPLY"),
            "{}",
            requests[2]
        );
        let heard = window.heard();
        let rpcs: Vec<_> = (heard.iter())
            .map(|heard| heard.2["method"].as_str().unwrap_or(&heard.0).to_owned())
            .collect();
        assert_eq!(
            rpcs,
            [
                "initialize",
                "notifications/initialized",
                "tools/list",
                "tools/call",
                "DELETE"
            ]
        );
        for each in &heard {
            assert_eq!(header(each, "authorization"), Some("Bearer t0k3n"));
        }
        for after in &heard[1..] {
            assert_eq!(header(after, "mcp-session-id"), Some("s-1"));
            assert_eq!(header(after, "mcp-protocol-version"), Some("2025-11-25"));
        }
    }
}

#[test]
fn a_mode_that_keeps_to_the_sandbox_refuses_an_http_mcp_server() {
    let home = Home::new();
    let window = Window::start();
    let model = Model::start(vec![
        Reply::call("bash", json!({"mcp":{"server":"window"}})),
        Reply::done("Refused."),
    ]);
    let mut agent = Client::with_args(&home, &model, &["--mode", "plan"]);
    agent.initialize(1);
    let mut location = root(&home);
    location["mcpServers"] =
        json!([{"type":"http","name":"window","url":window.address,"headers":[]}]);
    agent.call(2, "session/new", location);
    let session = agent.response(2)["result"]["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();
    agent.call(3, "session/prompt", prompt(&session, "Use MCP.", "a"));
    assert_eq!(agent.response(3)["result"]["stopReason"], "end_turn");
    agent.close(&session);
    agent.finish();
    let requests = model.requests();
    assert!(
        requests[1]
            .to_string()
            .contains("the mode is read-only: nothing runs outside its sandbox (mode plan)"),
        "{}",
        requests[1]
    );
    assert!(window.heard().is_empty());
}

/// What a rule on `bash` matches for an HTTP server is its address and the operation: allowed so,
/// its uses run in the default mode with no one asked.
#[test]
fn an_allow_rule_on_the_servers_address_lets_its_uses_through_unasked() {
    let home = Home::new();
    let window = Window::start();
    let model = Model::start(vec![
        Reply::call("bash", json!({"mcp":{"server":"window"}})),
        Reply::call(
            "bash",
            json!({"mcp":{"server":"window","tool":"greet","arguments":{}}}),
        ),
        Reply::done("Allowed."),
    ]);
    let rule = format!("bash({} tools/*)", window.address);
    let mut agent = Client::with_args(&home, &model, &["--allow", &rule]);
    agent.initialize(1);
    let mut location = root(&home);
    location["mcpServers"] =
        json!([{"type":"http","name":"window","url":window.address,"headers":[]}]);
    agent.call(2, "session/new", location);
    let session = agent.response(2)["result"]["sessionId"]
        .as_str()
        .unwrap()
        .to_owned();
    agent.call(3, "session/prompt", prompt(&session, "Use MCP.", "a"));
    assert_eq!(agent.response(3)["result"]["stopReason"], "end_turn");
    agent.close(&session);
    agent.finish();
    let requests = model.requests();
    assert!(
        requests[2].to_string().contains("WINDOW-REPLY"),
        "{}",
        requests[2]
    );
}
