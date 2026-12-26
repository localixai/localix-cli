//! The session's MCP servers: stdio ones in the process sandbox, Streamable HTTP ones through the
//! app's web port, each use of one asked of the gate, any number of them at once.

mod config;
mod engine;
mod failure;
#[cfg(test)]
mod fakes;
mod http;
mod known;
mod launch;
mod peer;
mod pool;
mod process;
mod program;
mod reply;
mod spec;
mod tool;
mod types;

use std::sync::Arc;
use std::time::{Duration, Instant};

use contracts::gate::Gate;
use contracts::tool::ToolError;
use contracts::web::Web;
use serde_json::{Map, Value};

pub use self::config::{Server, parse, shown};
pub use self::engine::{ENGINE, engine};
use self::failure::Failure;
use self::launch::Use;
use self::peer::Peer;
use self::pool::Entry;
pub use self::pool::Pool;
use self::reply::{Secrets, list, redact, redact_result};
use self::spec::Ask;
pub use self::tool::Mcp;
use crate::shell::Undone;
use crate::workspace::Workspace;

const STARTUP: Duration = Duration::from_secs(6);
const REQUEST: Duration = Duration::from_secs(30);
/// What a call of a tool is given: one that makes a picture, or asks a model, takes minutes.
const CALL: Duration = Duration::from_secs(300);

/// A session's servers as its calls reach them.
#[derive(Clone, Copy)]
pub struct Servers<'a> {
    pub pool: &'a Pool,
    pub workspace: &'a Workspace,
    pub gate: &'a dyn Gate,
    /// How an HTTP server's messages go out: the app's client (A7).
    pub web: &'a Arc<dyn Web>,
    pub hidden: &'a (dyn Fn() -> Vec<String> + Sync),
    pub stopped: &'a (dyn Fn() -> bool + Sync),
}

impl Servers<'_> {
    /// The tools of the server `name` as they are now, a list of what it says of each.
    pub fn tools(&self, name: &str) -> Result<Value, ToolError> {
        let entry = self.entry(name)?;
        self.list(&entry).map_err(|why| failed(&why.to_string()))
    }

    /// What `tool` of the server `name` answers to `arguments`, as [`Servers::ask`] says it.
    pub fn call(
        &self,
        name: &str,
        tool: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Value, ToolError> {
        let entry = self.entry(name)?;
        let answer = self.ask(&entry, tool, arguments);
        answer.map_err(|why| failed(&why.to_string()))
    }

    fn entry(&self, name: &str) -> Result<Arc<Entry>, ToolError> {
        let entry = (self.pool.entries().into_iter()).find(|entry| entry.server.name == name);
        entry.ok_or_else(|| failed("no such MCP server in this session"))
    }

    /// The tools of `entry`'s server as they are now, kept as what is known of it.
    fn list(&self, entry: &Entry) -> Result<Value, Undone> {
        let tools = self.used(entry, Use::List, redact, |peer| {
            list(peer, Instant::now() + REQUEST, self.stopped)
        })?;
        entry.listed(&tools);
        Ok(tools)
    }

    /// What `tool` of `entry`'s server answers to `arguments`: its `CallToolResult`, the server's
    /// secrets taken out; one that says the tool failed is a failure, whole.
    fn ask(
        &self,
        entry: &Entry,
        tool: &str,
        arguments: &Map<String, Value>,
    ) -> Result<Value, Undone> {
        // The name is in the one line the person judges: nothing in it may break that line.
        if tool.is_empty() || tool.contains(char::is_control) {
            return Err(Undone::Failed("invalid MCP tool name".into()));
        }
        let result = self.used(entry, Use::Call(tool, arguments), redact_result, |peer| {
            let ask = Ask::CallTool {
                name: tool.to_owned(),
                arguments: arguments.clone(),
            };
            let result = peer.request(ask, Instant::now() + CALL, self.stopped)?;
            // Read before the server's secrets are taken out, which may touch its keys.
            let invalid = Failure::Broken("invalid MCP tool result");
            spec::is_error(&result).ok_or(invalid)?;
            Ok(result)
        })?;
        match spec::is_error(&result) {
            Some(true) => Err(Undone::Failed(result.to_string())),
            Some(false) | None => Ok(result),
        }
    }

    /// What `entry`'s server has at `uri`, where a link it gave leads.
    fn read(&self, entry: &Entry, uri: &str) -> Result<Value, Undone> {
        if uri.contains(char::is_control) {
            return Err(Undone::Failed("invalid MCP link".into()));
        }
        self.used(entry, Use::Read(uri), redact_result, |peer| {
            let ask = Ask::ReadResource {
                uri: uri.to_owned(),
            };
            peer.request(ask, Instant::now() + CALL, self.stopped)
        })
    }

    /// One use of `entry`'s server: what `ask` gets of its connection, made when there is none, with
    /// the server's secrets taken out by `clean`.
    fn used(
        &self,
        entry: &Entry,
        using: Use<'_>,
        clean: fn(&mut Value, &Secrets),
        ask: impl FnOnce(&Peer) -> Result<Value, Failure>,
    ) -> Result<Value, Undone> {
        if let Some(why) = entry.failed() {
            return Err(Undone::Failed(why));
        }
        let lent = self.connect(entry, Some(using), STARTUP).map_err(|why| {
            let secrets = Secrets::of(&entry.server, entry.running().as_deref());
            let refused = matches!(why, Failure::Refused(_));
            let why = why.told(&secrets);
            match refused {
                true => Undone::Refused(why),
                false => Undone::Failed(why),
            }
        })?;
        let peer = lent.peer();
        if !peer.tools {
            let why = "MCP server does not expose tools";
            return Err(Undone::Failed(why.into()));
        }
        let answer = ask(peer);
        let secrets = Secrets::of(&entry.server, Some(peer));
        answer
            .map(|mut value| {
                clean(&mut value, &secrets);
                value
            })
            .map_err(|why| {
                // An error answer, a stop, a refusal or a late request the server was told of keep
                // the server.
                if let Failure::Broken(_) = why {
                    lent.broken();
                }
                let answered = matches!(why, Failure::Rejected(_));
                let why = why.told(&secrets);
                match answered {
                    true => Undone::Failed(why),
                    false => Undone::Unknown(why),
                }
            })
    }
}

fn failed(why: &str) -> ToolError {
    ToolError::Failed(why.into())
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
