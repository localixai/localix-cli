//! Session-scoped MCP tools, exposed as a `bash` action on the same gate and process sandbox.

mod config;
mod process;
mod reply;

use std::sync::Mutex;
use std::time::{Duration, Instant};

use contracts::gate::{Effect, Gate, Needs};
use contracts::tool::{Input, Tool, ToolError, ToolOutput, ToolSpec};
use serde::Deserialize;
use serde_json::{Value, json};

pub use self::config::{Server, parse};
use self::process::Peer;
use self::reply::{list, redact};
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
    /// The plugins' servers (G4): kept through every [`Pool::replace`], each started at its first
    /// use.
    #[must_use]
    pub fn of_plugins(servers: Vec<Server>) -> Self {
        Self(Mutex::new(servers.into_iter().map(Entry::new).collect()))
    }

    /// Whether it has no server at all.
    pub fn is_empty(&self) -> bool {
        crate::lock(&self.0).is_empty()
    }

    /// A different configuration replaces the old peers, the plugins' kept. Never persist a
    /// client environment.
    pub fn replace(&self, servers: Vec<Server>, busy: bool) -> Result<(), &'static str> {
        let mut entries = if busy {
            self.0
                .try_lock()
                .map_err(|_busy| "cannot reconfigure MCP during a prompt")?
        } else {
            crate::lock(&self.0)
        };
        let editors = |entry: &&Entry| entry.server.plugin.is_none();
        if entries
            .iter()
            .filter(editors)
            .map(|entry| &entry.server)
            .eq(&servers)
        {
            return Ok(());
        }
        if busy {
            return Err("cannot reconfigure MCP during a prompt");
        }
        entries.retain(|entry| entry.server.plugin.is_some());
        entries.splice(0..0, servers.into_iter().map(Entry::new));
        Ok(())
    }
}

impl Entry {
    fn new(server: Server) -> Self {
        Self {
            server,
            peer: None,
            failed: None,
        }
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
            // A plugin's server waits for its first use: most sessions never need most of them.
            if entry.peer.is_none() && entry.failed.is_none() && entry.server.plugin.is_none() {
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
        let place =
            (entry.server.plugin.as_ref()).map_or_else(|| self.workspace.root(), |p| &p.cwd);
        let summary = format!(
            "{action} {}: {command}{environment} (in {})",
            entry.server.name,
            place.display()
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
        // A plugin's server is the plugin's own program, as its hooks are (G4, G6): the person
        // installed it, so the workspace's sandbox would keep nothing from it. A read-only mode
        // still keeps it reading (its data folder aside), and the gate still answers each call.
        let scope = match (&entry.server.plugin, scope) {
            (Some(_), Scope::Workspace) => Scope::Open,
            (Some(_) | None, Scope::Open) => Scope::Open,
            (Some(_) | None, Scope::ReadOnly) => Scope::ReadOnly,
            (None, Scope::Workspace) => Scope::Workspace,
        };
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
        spec.description.push_str(" To list or call tools on the session's MCP servers (the editor's local ones in ACP sessions, and those of the person's plugins), use `mcp` instead of `command`.");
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

fn failed(why: &str) -> ToolError {
    ToolError::Failed(why.into())
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
