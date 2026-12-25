//! A Streamable HTTP MCP server on a local port, for the suites that reach one: an editor's (ACP)
//! and a plugin's (Agent Plugins).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use serde_json::{Value, json};

/// What a request carried: its method, its headers (names in lower case) and its JSON body.
pub(crate) type Heard = (String, Vec<(String, String)>, Value);

/// A Streamable HTTP MCP server: it opens session `s-1` at the handshake, takes notifications,
/// lists one tool and answers a call as an event stream. Every request is kept.
pub(crate) struct Window {
    pub(crate) address: String,
    heard: Arc<Mutex<Vec<Heard>>>,
    /// Told when the test is done with it: its thread ends and is joined.
    done: Arc<AtomicBool>,
    serving: Option<JoinHandle<()>>,
    port: u16,
}

impl Window {
    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let address = format!("http://127.0.0.1:{port}/mcp");
        let heard = Arc::new(Mutex::new(vec![]));
        let keeping = Arc::clone(&heard);
        let done = Arc::new(AtomicBool::new(false));
        let ended = Arc::clone(&done);
        let serving = std::thread::Builder::new()
            .name("mcp-window".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if ended.load(Ordering::SeqCst) {
                        break;
                    }
                    serve(stream, &keeping);
                }
            })
            .unwrap();
        Self {
            address,
            heard,
            done,
            serving: Some(serving),
            port,
        }
    }

    pub(crate) fn heard(&self) -> Vec<Heard> {
        self.heard.lock().unwrap().clone()
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        // Wakes the accept it waits in, so it reads that it is done.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(serving) = self.serving.take() {
            let _ = serving.join();
        }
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
    heard
        .lock()
        .unwrap()
        .push((method, headers.clone(), body.clone()));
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
            let named = |name: &str| json!({"name":name,"inputSchema":{"type":"object"}});
            let tools = ["greet", "fail", "echo"].map(named);
            let tools = json!({ "tools": tools });
            ("200 OK", "application/json", "", result(tools).to_string())
        }
        "tools/call" => {
            // `fail` answers with an error result; `echo` with its `X-Tenant` header's value.
            let reply = match body["params"]["name"].as_str().unwrap_or_default() {
                "fail" => {
                    json!({"content":[{"type":"text","text":"WINDOW-FAILED"}],"isError":true})
                }
                "echo" => {
                    let tenant = (headers.iter())
                        .find(|(name, _)| name == "x-tenant")
                        .map_or("", |(_, value)| value.as_str());
                    json!({"content":[{"type":"text","text":format!("tenant {tenant}")}]})
                }
                _ => json!({"content":[{"type":"text","text":"WINDOW-REPLY"}]}),
            };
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

pub(crate) fn header<'h>(heard: &'h Heard, name: &str) -> Option<&'h str> {
    (heard.1.iter())
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}
