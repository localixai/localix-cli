//! A server made ready for a use, none of it under the pool's lock (R6): a stdio one with the gate
//! asked its whole command and the sandbox it runs in, its process started; an HTTP one with the
//! gate asked for this very use, as an effect beyond any sandbox (B1, B6), its session opened.

use std::time::{Duration, Instant};

use contracts::gate::{Effect, Needs, Subject, Verdict};
use serde_json::{Map, Value};

use super::config::{Transport, shown};
use super::failure::Failure;
use super::peer::{Peer, STOPPED};
use super::reply::{Secrets, redact};
use super::{Bash, Lent, STARTUP};
use crate::shell::{self, Scope};
use crate::workspace::written;

/// What a use does: list the server's tools, or call one with its arguments.
#[derive(Clone, Copy)]
pub(super) enum Use<'u> {
    List,
    Call(&'u str, &'u Map<String, Value>),
}

impl Bash<'_> {
    /// Start the configured local servers before the first model request. An unavailable server
    /// does not prevent the rest of the session from running. An HTTP server waits for its first
    /// use: each use is the gate's to allow.
    pub fn prepare(&self) {
        let deadline = Instant::now() + STARTUP;
        // A plugin's server waits for its first use: most sessions never need most of them.
        let waiting: Vec<_> = crate::lock(&self.pool.0)
            .iter()
            .filter(|entry| !entry.connected() && entry.failed.is_none())
            .filter(|entry| entry.server.plugin.is_none())
            .filter(|entry| matches!(entry.server.transport, Transport::Stdio { .. }))
            .map(|entry| entry.server.name.clone())
            .collect();
        for name in waiting {
            if (self.stopped)() || Instant::now() >= deadline {
                break;
            }
            let Ok(mut lent) = self.pool.lend(&name) else {
                continue;
            };
            // A refused launch is not retried without an explicit configuration change.
            let startup = deadline.saturating_duration_since(Instant::now());
            lent.failed = (self.connect(&mut lent, None, startup).err())
                .filter(|_| !(self.stopped)())
                .map(|why| why.told(&Secrets::of(&lent.server, None)));
        }
    }

    /// `lent`'s server ready for `using` (`None`: started ahead of any use), started anew when it
    /// is not running where this use may run, within `startup` from the gate's answer: the time the
    /// person took to give it is not the server's.
    pub(super) fn connect(
        &self,
        lent: &mut Lent<'_>,
        using: Option<Use<'_>>,
        startup: Duration,
    ) -> Result<(), Failure> {
        if (self.stopped)() {
            return Err(Failure::Abandoned(STOPPED));
        }
        let scope = match &lent.server.transport {
            Transport::Stdio { command, args, env } => {
                self.permit_stdio(lent, &shell::argv(command, args), env, using)?
            }
            Transport::Http { address, .. } => {
                self.permit_http(lent, address, using.unwrap_or(Use::List))?
            }
        };
        // The person may have stopped while the gate asked them: nothing starts then.
        if (self.stopped)() {
            return Err(Failure::Abandoned(STOPPED));
        }
        if (lent.peer.as_ref()).is_some_and(|(running, _)| *running == scope) {
            return Ok(());
        }
        // The one running in another scope ends before its successor starts.
        lent.peer = None;
        let deadline = Instant::now() + startup;
        let peer = match lent.server.transport {
            Transport::Stdio { .. } => {
                let hidden = (self.hidden)();
                let server = &lent.server;
                Peer::stdio(
                    server,
                    self.workspace,
                    &hidden,
                    scope,
                    deadline,
                    self.stopped,
                )?
            }
            Transport::Http { .. } => Peer::http(&lent.server, self.web, deadline, self.stopped)?,
        };
        lent.peer = Some((scope, peer));
        Ok(())
    }

    /// The scope a stdio server runs this use in: the gate's answer to its whole command.
    fn permit_stdio(
        &self,
        lent: &Lent<'_>,
        command: &str,
        env: &[super::config::Variable],
        using: Option<Use<'_>>,
    ) -> Result<Scope, Failure> {
        let server = &lent.server;
        let (action, given) = match using {
            None | Some(Use::List) => ("connect to MCP".to_owned(), String::new()),
            Some(Use::Call(tool, arguments)) => (
                format!("call MCP tool {tool} via"),
                format!(": {}", given(lent, arguments)),
            ),
        };
        let vars = (env.iter())
            .map(|var| var.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let environment = if vars.is_empty() {
            String::new()
        } else {
            format!(" (env names: {vars})")
        };
        let place = (server.plugin.as_ref()).map_or_else(|| self.workspace.root(), |p| &p.cwd);
        let summary = format!(
            "{action} {}: {command}{environment} (in {}){given}",
            server.name,
            written(place)
        );
        let effect = Effect {
            tool: "bash",
            subject: Subject::Command(command),
            summary: &summary,
            needs: Needs::Sandbox,
        };
        let scope = shell::permit(self.gate, effect).map_err(Failure::Refused)?;
        // A plugin's server is the plugin's own program, as its hooks are (G4, G6): the person
        // installed it, so the workspace's sandbox would keep nothing from it. A read-only mode
        // still keeps it reading (its data folder aside), and the gate still answers each call.
        Ok(match (&server.plugin, scope) {
            (Some(_), Scope::Workspace) => Scope::Open,
            (Some(_) | None, Scope::Open) => Scope::Open,
            (Some(_) | None, Scope::ReadOnly) => Scope::ReadOnly,
            (None, Scope::Workspace) => Scope::Workspace,
        })
    }

    /// Whether an HTTP server may be used so: llx itself goes on the network, and what the tool
    /// does there no sandbox keeps, so only an allow lets it through.
    fn permit_http(
        &self,
        lent: &Lent<'_>,
        address: &str,
        using: Use<'_>,
    ) -> Result<Scope, Failure> {
        let server = &lent.server;
        // A rule is matched against the whole address; the person is shown it with its query
        // folded, and the arguments with every secret taken out, the session's id among them.
        let place = shown(address);
        let (subject, summary) = match using {
            Use::List => (
                format!("{address} tools/list"),
                format!("list the MCP tools of {} at {place}", server.name),
            ),
            Use::Call(tool, arguments) => (
                format!("{address} tools/call {tool}"),
                format!(
                    "call MCP tool {tool} of {} at {place}: {}",
                    server.name,
                    given(lent, arguments)
                ),
            ),
        };
        let effect = Effect {
            tool: "bash",
            subject: Subject::Address(&subject),
            summary: &summary,
            needs: Needs::Open,
        };
        match self.gate.check(effect) {
            Verdict::Allow => Ok(Scope::Open),
            Verdict::Deny(why) => Err(Failure::Refused(why)),
            Verdict::Workspace | Verdict::ReadOnly => Err(Failure::Refused(
                "MCP server over HTTP was refused by the current mode".into(),
            )),
        }
    }
}

/// A call's `arguments` as the person is shown them: whole, but for the secrets of `lent`'s server.
fn given(lent: &Lent<'_>, arguments: &Map<String, Value>) -> Value {
    let mut given = Value::Object(arguments.clone());
    let peer = lent.peer.as_ref().map(|(_, peer)| peer);
    redact(&mut given, &Secrets::of(&lent.server, peer));
    given
}
