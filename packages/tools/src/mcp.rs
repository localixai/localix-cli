//! Session-scoped MCP tools, exposed as a `bash` action on the same gate and process sandbox.

mod config;
mod process;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use contracts::gate::{Effect, Gate, Needs};
use contracts::tool::{Input, Tool, ToolError, ToolOutput, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};

pub use self::config::{Server, parse};
use self::process::Peer;
use crate::shell::{self, Scope};
use crate::workspace::Workspace;

const STARTUP: Duration = Duration::from_secs(6);
const REQUEST: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Pool(Mutex<Vec<Entry>>);

struct Entry {
    server: Server,
    peer: Option<(Scope, Peer)>,
    failed: Option<&'static str>,
}

impl Pool {
    /// A different configuration replaces the old peers. Never persist a client environment.
    pub fn replace(&self, servers: Vec<Server>, busy: bool) -> Result<(), &'static str> {
        let mut entries = if busy {
            self.0
                .try_lock()
                .map_err(|_busy| "cannot reconfigure MCP during a prompt")?
        } else {
            crate::lock(&self.0)
        };
        if entries.iter().map(|entry| &entry.server).eq(&servers) {
            return Ok(());
        }
        if busy {
            return Err("cannot reconfigure MCP during a prompt");
        }
        *entries = servers
            .into_iter()
            .map(|server| Entry {
                server,
                peer: None,
                failed: None,
            })
            .collect();
        Ok(())
    }
}

pub struct Bash<'a> {
    pub shell: &'a dyn Tool,
    pub pool: &'a Pool,
    pub workspace: &'a Workspace,
    pub gate: &'a dyn Gate,
    pub hidden: &'a (dyn Fn() -> Vec<String> + Sync),
    pub stopped: &'a (dyn Fn() -> bool + Sync),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    server: Option<String>,
    tool: Option<String>,
    arguments: Option<serde_json::Map<String, Value>>,
}

impl Bash<'_> {
    /// Start the configured local servers before the first model request. An unavailable server
    /// does not prevent the rest of the session from running.
    pub fn prepare(&self) {
        let mut entries = crate::lock(&self.pool.0);
        let deadline = Instant::now() + STARTUP;
        for entry in &mut *entries {
            if (self.stopped)() || Instant::now() >= deadline {
                break;
            }
            if entry.peer.is_none() && entry.failed.is_none() {
                // A refused launch is not retried without an explicit configuration change.
                if let Err(why) = self.connect(entry, None, deadline)
                    && !(self.stopped)()
                {
                    entry.failed = Some(why);
                }
            }
        }
    }

    fn connect(
        &self,
        entry: &mut Entry,
        tool: Option<&str>,
        deadline: Instant,
    ) -> Result<(), &'static str> {
        if (self.stopped)() {
            return Err("MCP request cancelled");
        }
        let command = process::argv(&entry.server);
        let action = tool.map_or_else(
            || "connect to MCP".to_owned(),
            |tool| format!("call MCP tool {tool} via"),
        );
        let vars = entry
            .server
            .env
            .iter()
            .map(|var| var.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let environment = if vars.is_empty() {
            String::new()
        } else {
            format!(" (env names: {vars})")
        };
        let summary = format!(
            "{action} {}: {command}{environment} (in {})",
            entry.server.name,
            self.workspace.root().display()
        );
        let scope = shell::permit(
            self.gate,
            Effect {
                tool: "bash",
                subject: &command,
                summary: &summary,
                needs: Needs::Sandbox,
            },
        )
        .map_err(|_private| "MCP command was refused by the current mode")?;
        if entry
            .peer
            .as_ref()
            .is_some_and(|(running, _)| *running == scope)
        {
            return Ok(());
        }
        entry.peer.take();
        let peer = Peer::start(
            &entry.server,
            self.workspace,
            &(self.hidden)(),
            scope,
            deadline,
            self.stopped,
        )?;
        entry.peer = Some((scope, peer));
        Ok(())
    }

    fn run(&self, action: Action) -> Result<ToolOutput, ToolError> {
        let mut entries = crate::lock(&self.pool.0);
        let Some(name) = action.server else {
            if action.tool.is_some() || action.arguments.is_some() {
                return Err(failed("select an MCP server first"));
            }
            let servers: Vec<_> = entries.iter().map(|entry| json!({
                "name":entry.server.name,"connected":entry.peer.is_some(),"error":entry.failed,
            })).collect();
            return Ok(ToolOutput::from(json!({"servers":servers}).to_string()));
        };
        let entry = entries
            .iter_mut()
            .find(|entry| entry.server.name == name)
            .ok_or_else(|| failed("no such MCP server in this session"))?;
        if let Some(why) = entry.failed {
            return Err(failed(why));
        }
        if action.tool.is_none() && action.arguments.is_some() {
            return Err(failed("arguments require an MCP tool name"));
        }
        self.connect(entry, action.tool.as_deref(), Instant::now() + STARTUP)
            .map_err(failed)?;
        let (_, peer) = entry
            .peer
            .as_mut()
            .ok_or_else(|| failed("MCP server not connected"))?;
        if !peer.tools {
            return Err(failed("MCP server does not expose tools"));
        }
        let deadline = Instant::now() + REQUEST;
        let result = match action.tool {
            Some(tool) => peer.request(
                "tools/call",
                &json!({
                    "name":tool,"arguments":action.arguments.unwrap_or_default()
                }),
                deadline,
                self.stopped,
            ),
            None => list(peer, deadline, self.stopped),
        };
        let mut result = match result {
            Ok(result) => result,
            Err(why) => {
                entry.peer.take();
                return Err(failed(why));
            }
        };
        redact(&mut result, &entry.server);
        if result["isError"] == true {
            return Err(ToolError::Failed(result.to_string()));
        }
        Ok(ToolOutput::from(result.to_string()))
    }
}

impl Tool for Bash<'_> {
    fn spec(&self) -> ToolSpec {
        let mut spec = self.shell.spec();
        if let Input::Json(schema) = &mut spec.input {
            if let Some(fields) = schema.as_object_mut() {
                fields.remove("required");
            }
            schema["properties"]["mcp"] = json!({
                "type":"object","properties":{
                    "server":{"type":"string"},"tool":{"type":"string"},
                    "arguments":{"type":"object"}
                },"additionalProperties":false,
                "description":"List servers with {}, their tools with {server}, or call a tool with {server,tool,arguments}. Do not combine with shell arguments."
            });
        }
        spec.description.push_str(" In ACP sessions, use `mcp` instead of `command` to list or call tools on the editor's local MCP servers.");
        spec
    }

    fn call(&self, input: &Value) -> Result<ToolOutput, ToolError> {
        let Some(action) = input.get("mcp") else {
            return self.shell.call(input);
        };
        if !input.as_object().is_some_and(|input| input.len() == 1) {
            return Err(failed("MCP action cannot be combined with shell arguments"));
        }
        self.run(Action::deserialize(action).map_err(|_private| failed("invalid MCP action"))?)
    }

    fn parallel(&self) -> bool {
        crate::lock(&self.pool.0).is_empty() && self.shell.parallel()
    }

    fn salvage(&self, cut: &Value) -> Option<Result<ToolOutput, ToolError>> {
        if cut.get("mcp").is_some() {
            None
        } else {
            self.shell.salvage(cut)
        }
    }
}

fn list(
    peer: &mut Peer,
    deadline: Instant,
    stopped: &dyn Fn() -> bool,
) -> Result<Value, &'static str> {
    let mut cursor = None;
    let mut all = Vec::new();
    let mut size = 0;
    for _ in 0..16 {
        let params = cursor.map_or_else(|| json!({}), |cursor| json!({"cursor":cursor}));
        let mut page = peer.request("tools/list", &params, deadline, stopped)?;
        let items = page["tools"]
            .as_array_mut()
            .ok_or("invalid MCP tool list")?;
        size += items
            .iter()
            .map(|item| item.to_string().len())
            .sum::<usize>();
        if size > 1024 * 1024 {
            return Err("MCP tool list is too large");
        }
        all.append(items);
        cursor = page["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            return Ok(json!({"tools":all}));
        }
    }
    Err("MCP tool list has too many pages")
}

fn failed(why: &str) -> ToolError {
    ToolError::Failed(why.into())
}

fn redact(value: &mut Value, server: &Server) {
    let clean = |text: &mut String| {
        for var in &server.env {
            if !var.value.is_empty() && text.contains(&var.value) {
                *text = text.replace(&var.value, "[REDACTED]");
            }
        }
    };
    match value {
        Value::String(s) => clean(s),
        Value::Array(items) => items.iter_mut().for_each(|item| redact(item, server)),
        Value::Object(map) => {
            for (mut key, mut item) in std::mem::take(map) {
                clean(&mut key);
                redact(&mut item, server);
                map.insert(key, item);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
