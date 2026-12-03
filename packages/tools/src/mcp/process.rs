//! One bounded stdio connection to a child in the ordinary shell's process session and sandbox.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::Server;
use crate::shell::{self, Held, Quiet, Scope, Tracked};
use crate::workspace::Workspace;

const MAX_FRAME: usize = 1024 * 1024;
const CHECK_STOP: Duration = Duration::from_millis(25);
const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub(super) struct Peer {
    child: Child,
    _tracked: Tracked,
    _sandbox: Held,
    send: SyncSender<Vec<u8>>,
    receive: Receiver<Value>,
    next: u64,
    pub(super) tools: bool,
}

impl Peer {
    pub(super) fn start(
        server: &Server,
        workspace: &Workspace,
        hidden: &[String],
        scope: Scope,
        deadline: Instant,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Self, &'static str> {
        let script = format!("exec {}", argv(server));
        let data: Vec<_> = server
            .plugin
            .iter()
            .map(|plugin| plugin.data.clone())
            .collect();
        let made = shell::scoped_writing(&script, scope, workspace, hidden, Quiet::Off, &data);
        let (mut command, sandbox) =
            made.map_err(|_private| "cannot set up the MCP process sandbox")?;
        // Never inherit the editor or model's credentials. Do not let the supplied environment
        // change how the launcher/sandbox itself starts.
        command.env_clear();
        for name in [
            "PATH", "HOME", "USER", "LOGNAME", "LANG", "LC_ALL", "LC_CTYPE",
        ] {
            let value = match workspace.env() {
                Some(vars) => vars
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, v)| v.into()),
                None => std::env::var_os(name),
            };
            if let Some(value) = value {
                command.env(name, value);
            }
        }
        if let Some(scratch) = sandbox.scratch() {
            command.env("TMPDIR", scratch);
        }
        // A plugin's `env` is the person's installed configuration and overlays the base whole
        // (§9.1); an editor's may not reach the launcher or the model's credentials.
        let plugin = server.plugin.is_some();
        for var in &server.env {
            let kept = !hidden.contains(&var.name) && !reserved(&var.name);
            if (plugin || kept) && !plugged(&var.name) {
                command.env(&var.name, &var.value);
            }
        }
        if let Some(plugin) = &server.plugin {
            command
                .env("PLUGIN_ROOT", &plugin.root)
                .env("PLUGIN_DATA", &plugin.data);
        }
        let cwd = (server.plugin.as_ref()).map_or_else(|| workspace.root(), |p| &p.cwd);
        let child = command
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_private| "cannot launch the MCP process")?;
        let (send, outbound) = sync_channel::<Vec<u8>>(4);
        let (inbound, receive) = sync_channel(4);
        let tracked = shell::track(&child);
        let mut peer = Self {
            child,
            _tracked: tracked,
            _sandbox: sandbox,
            send,
            receive,
            next: 0,
            tools: false,
        };
        let mut stdin = peer.child.stdin.take().ok_or("MCP stdin is missing")?;
        let stdout = peer.child.stdout.take().ok_or("MCP stdout is missing")?;
        std::thread::Builder::new()
            .name("llx-mcp-input".into())
            .spawn(move || {
                for data in outbound {
                    if stdin.write_all(&data).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_private| "cannot start the MCP writer")?;
        std::thread::Builder::new()
            .name("llx-mcp-output".into())
            .spawn(move || {
                read(stdout, &inbound);
            })
            .map_err(|_private| "cannot start the MCP reader")?;
        let init = peer.request(
            "initialize",
            &json!({
                "protocolVersion":VERSIONS[0],"capabilities":{},
                "clientInfo":{"name":"llx","version":env!("CARGO_PKG_VERSION")}
            }),
            deadline,
            stopped,
        )?;
        if !init["protocolVersion"]
            .as_str()
            .is_some_and(|v| VERSIONS.contains(&v))
            || !init["capabilities"].is_object()
            || !init["serverInfo"].is_object()
        {
            return Err("incompatible MCP server initialization");
        }
        peer.tools = init["capabilities"]["tools"].is_object();
        peer.write(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))?;
        Ok(peer)
    }

    pub(super) fn request(
        &mut self,
        method: &str,
        params: &Value,
        deadline: Instant,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Value, &'static str> {
        self.next += 1;
        let id = self.next;
        self.write(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        loop {
            if stopped() {
                return Err("MCP request cancelled");
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("MCP server did not answer in time");
            }
            match self.receive.recv_timeout(left.min(CHECK_STOP)) {
                Ok(message) if message.get("method").is_some() => {
                    if let Some(request) = message.get("id") {
                        let reply = match message["method"].as_str() {
                            Some("ping") => json!({"jsonrpc":"2.0","id":request,"result":{}}),
                            _ => json!({"jsonrpc":"2.0","id":request,"error":{
                                "code":-32601,"message":"MCP client method not supported"
                            }}),
                        };
                        self.write(&reply)?;
                    }
                }
                Ok(mut message) if message["id"] == id => {
                    if let Some(result) = message.as_object_mut().and_then(|m| m.remove("result")) {
                        return Ok(result);
                    }
                    return Err("MCP server rejected the request");
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("MCP server closed stdout"),
            }
        }
    }

    fn write(&self, value: &Value) -> Result<(), &'static str> {
        let mut data = serde_json::to_vec(value).map_err(|_private| "invalid MCP request")?;
        if data.len() >= MAX_FRAME {
            return Err("MCP request is too large");
        }
        data.push(b'\n');
        self.send
            .try_send(data)
            .map_err(|_private| "MCP server is not reading requests")
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        let _ = shell::kill(&mut self.child);
    }
}

fn read(stdout: impl Read, to: &SyncSender<Value>) {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader
            .by_ref()
            .take(MAX_FRAME as u64)
            .read_until(b'\n', &mut line)
            .is_err()
            || line.last() != Some(&b'\n')
        {
            break;
        }
        let Ok(message) = serde_json::from_slice::<Value>(&line) else {
            break;
        };
        if message["jsonrpc"] != "2.0" || to.send(message).is_err() {
            break;
        }
    }
}

/// Shell is only a launcher here; each client-supplied word is one literal argument.
pub(super) fn argv(server: &Server) -> String {
    let words = std::iter::once(&server.command).chain(&server.args);
    words
        .map(|word| {
            if !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/-._@:".contains(&b))
            {
                word.clone()
            } else {
                format!("'{}'", word.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The plugin variables, which only llx sets (§9.1).
fn plugged(name: &str) -> bool {
    matches!(name, "PLUGIN_ROOT" | "PLUGIN_DATA")
}

fn reserved(name: &str) -> bool {
    ["DYLD_", "LD_", "BASH_FUNC_"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || matches!(
            name,
            "TMPDIR" | "ENV" | "BASH_ENV" | "SHELLOPTS" | "BASHOPTS"
        )
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
