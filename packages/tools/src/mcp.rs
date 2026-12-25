//! Session-scoped MCP tools, exposed as a `bash` action on the same gate: stdio servers in the
//! process sandbox, Streamable HTTP ones through the app's web port.

mod config;
mod failure;
#[cfg(test)]
mod fakes;
mod http;
mod launch;
mod peer;
mod process;
mod reply;
mod spec;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use contracts::gate::Gate;
use contracts::tool::{Input, Salvaged, Tool, ToolError, ToolOutput, ToolSpec};
use contracts::web::Web;
use serde::Deserialize;
use serde_json::{Value, json};

pub use self::config::{Server, parse, shown};
use self::failure::Failure;
use self::launch::Use;
use self::peer::Peer;
use self::reply::{Secrets, list, redact, redact_result};
use self::spec::Ask;
use crate::shell::Scope;
use crate::workspace::Workspace;

const STARTUP: Duration = Duration::from_secs(6);
const REQUEST: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Pool(Mutex<Vec<Entry>>);

struct Entry {
    /// Shared with a [`Lent`] use, which finds its entry again by it.
    server: Arc<Server>,
    state: State,
    failed: Option<String>,
}

/// Where an entry's server is.
enum State {
    /// Not running: it starts at its next use.
    Idle,
    /// Running in the scope it was started in.
    Running(Scope, Peer),
    /// Lent out for a use, its peer with it: no other use gets it until it is given back (R7).
    Lent,
}

/// A server lent out of the pool for one use, its peer with it: no lock of the pool is held while
/// a server starts or is waited on (R6). Dropped, it goes back, with `failed` when its start
/// failed for good; a server the configuration no longer has is ended instead.
struct Lent<'p> {
    pool: &'p Pool,
    server: Arc<Server>,
    peer: Option<(Scope, Peer)>,
    failed: Option<String>,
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
        let mut entries = crate::lock(&self.0);
        let editors = |entry: &&Entry| entry.server.plugin.is_none();
        let same = entries.iter().filter(editors).map(|entry| &*entry.server);
        if same.eq(&servers) {
            return Ok(());
        }
        if busy {
            return Err("cannot reconfigure MCP during a prompt");
        }
        let (kept, ended): (Vec<_>, Vec<_>) = std::mem::take(&mut *entries)
            .into_iter()
            .partition(|entry| entry.server.plugin.is_some());
        *entries = servers.into_iter().map(Entry::new).chain(kept).collect();
        drop(entries);
        end(ended);
        Ok(())
    }

    /// `name`'s server for one use, or why it cannot be used.
    fn lend(&self, name: &str) -> Result<Lent<'_>, ToolError> {
        let mut entries = crate::lock(&self.0);
        let entry = entries
            .iter_mut()
            .find(|entry| entry.server.name == name)
            .ok_or_else(|| failed("no such MCP server in this session"))?;
        if let Some(why) = &entry.failed {
            return Err(failed(why));
        }
        let peer = match std::mem::replace(&mut entry.state, State::Lent) {
            State::Idle => None,
            State::Running(scope, peer) => Some((scope, peer)),
            State::Lent => return Err(failed("MCP server is busy with another call")),
        };
        let server = Arc::clone(&entry.server);
        Ok(Lent {
            pool: self,
            server,
            peer,
            failed: None,
        })
    }
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        // A use that panicked (W8) leaves its peer in a state no one knows: it ends, here, before
        // the lock is taken.
        let peer = self.peer.take().filter(|_| !std::thread::panicking());
        let mut entries = crate::lock(&self.pool.0);
        let home = (entries.iter_mut()).find(|entry| Arc::ptr_eq(&entry.server, &self.server));
        if let Some(entry) = home {
            entry.state = match peer {
                Some((scope, peer)) => State::Running(scope, peer),
                None => State::Idle,
            };
            entry.failed = self.failed.take();
            return;
        }
        drop(entries);
        drop(peer);
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        // No other reference is left: the entries are taken without a lock held while they end.
        let entries = self.0.get_mut().unwrap_or_else(PoisonError::into_inner);
        end(std::mem::take(entries));
    }
}

/// The entries' servers ended side by side, each by its [`Peer`]'s bounded shutdown, so a session
/// with several waits for the slowest alone.
fn end(entries: Vec<Entry>) {
    std::thread::scope(|scope| {
        for entry in entries {
            let peer = match entry.state {
                State::Running(_, peer) => peer,
                State::Idle | State::Lent => continue,
            };
            let ending = std::thread::Builder::new().name("llx-mcp-end".into());
            // A thread refused, the closure is dropped and the peer in it ends here, in turn.
            let _ = ending.spawn_scoped(scope, move || drop(peer));
        }
    });
}

impl Entry {
    fn new(server: Server) -> Self {
        Self {
            server: Arc::new(server),
            state: State::Idle,
            failed: None,
        }
    }

    /// Whether its server runs, or is in use.
    fn connected(&self) -> bool {
        match self.state {
            State::Running(..) | State::Lent => true,
            State::Idle => false,
        }
    }
}

pub struct Bash<'a> {
    pub shell: &'a dyn Tool,
    pub pool: &'a Pool,
    pub workspace: &'a Workspace,
    pub gate: &'a dyn Gate,
    /// How an HTTP server's messages go out: the app's client (A7).
    pub web: &'a Arc<dyn Web>,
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
    fn run(&self, action: Action) -> Result<ToolOutput, ToolError> {
        let Some(name) = action.server else {
            if action.tool.is_some() || action.arguments.is_some() {
                return Err(failed("select an MCP server first"));
            }
            let entries = crate::lock(&self.pool.0);
            let servers: Vec<_> = entries
                .iter()
                .map(|entry| {
                    json!({
                        "name":entry.server.name,"connected":entry.connected(),"error":entry.failed,
                    })
                })
                .collect();
            return Ok(ToolOutput::from(json!({"servers":servers}).to_string()));
        };
        if action.tool.is_none() && action.arguments.is_some() {
            return Err(failed("arguments require an MCP tool name"));
        }
        // The name is in the one line the person judges: nothing in it may break that line.
        if (action.tool.as_deref())
            .is_some_and(|tool| tool.is_empty() || tool.contains(char::is_control))
        {
            return Err(failed("invalid MCP tool name"));
        }
        let mut lent = self.pool.lend(&name)?;
        // A call's answer is a `CallToolResult`, whose shape is kept as its secrets go.
        let calling = action.tool.is_some();
        let answer = self.ask(&mut lent, action.tool, action.arguments);
        let secrets = Secrets::of(&lent.server, lent.peer.as_ref().map(|(_, peer)| peer));
        let answer = match answer {
            // Read before the values of its environment are taken out, which may touch its keys.
            Ok((mut result, failed)) => {
                match calling {
                    true => redact_result(&mut result, &secrets),
                    false => redact(&mut result, &secrets),
                }
                Ok((result, failed))
            }
            Err(failure) => {
                // An error answer, a stop, a refusal or a late request the server was told of keep
                // it.
                if let Failure::Broken(_) = failure {
                    lent.peer = None;
                }
                Err(ToolError::Failed(failure.told(&secrets)))
            }
        };
        drop(lent);
        let (result, failed) = answer?;
        if failed {
            return Err(ToolError::Failed(result.to_string()));
        }
        Ok(ToolOutput::from(result.to_string()))
    }

    /// One use of a lent server: started if it must be, then its tools listed or one called; with
    /// it, whether the call failed.
    fn ask(
        &self,
        lent: &mut Lent<'_>,
        tool: Option<String>,
        arguments: Option<serde_json::Map<String, Value>>,
    ) -> Result<(Value, bool), Failure> {
        let arguments = arguments.unwrap_or_default();
        let using = tool
            .as_deref()
            .map_or(Use::List, |tool| Use::Call(tool, &arguments));
        self.connect(lent, Some(using), STARTUP)?;
        let Some((_, peer)) = lent.peer.as_mut() else {
            return Err(Failure::Broken("MCP server not connected"));
        };
        if !peer.tools {
            return Err(Failure::Abandoned("MCP server does not expose tools"));
        }
        let deadline = Instant::now() + REQUEST;
        match tool {
            Some(name) => {
                let ask = Ask::CallTool { name, arguments };
                let result = peer.request(ask, deadline, self.stopped)?;
                let invalid = Failure::Broken("invalid MCP tool result");
                let failed = spec::is_error(&result).ok_or(invalid)?;
                Ok((result, failed))
            }
            None => list(peer, deadline, self.stopped).map(|tools| (tools, false)),
        }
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
        // An object, as the tool's schema says: serde would read a list by position too.
        if !action.is_object() {
            return Err(failed("invalid MCP action"));
        }
        self.run(Action::deserialize(action).map_err(|_private| failed("invalid MCP action"))?)
    }

    fn parallel(&self) -> bool {
        crate::lock(&self.pool.0).is_empty() && self.shell.parallel()
    }

    fn salvage(&self, cut: &Value) -> Option<Result<Salvaged, ToolError>> {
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
