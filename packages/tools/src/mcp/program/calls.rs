//! What a program asks for, done: a call of a server's tool, a command, what is known of the tools.

mod types;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;

use contracts::chat::ToolCall;
use contracts::gate::{Effect, Gate, Verdict};
use contracts::tool::{ToolError, ToolOutput};
use serde_json::{Map, Value, json};

use super::ahead::{Noted, Prefetched, Read, Slot};
use super::data::{data, fault, numbered};
use super::{Program, What};
use crate::mcp::Servers;
use crate::mcp::pool::Entry;
use crate::mcp::reply::MARK;
use crate::mcp::tool::NAME;
use crate::shell::{self, Undone};

/// The gate as a call made ahead meets it: what a person would be asked about is refused.
struct Unasked<'g>(&'g dyn Gate);

impl Gate for Unasked<'_> {
    fn check(&self, effect: Effect) -> Verdict {
        let settled = self.0.settled(effect);
        settled.unwrap_or_else(|| Verdict::Deny("the person would be asked".into()))
    }
}

impl Program<'_> {
    /// What the program asks for, `what`, as a call that only reads: none where it may do more, and
    /// then nothing called ahead is of use any longer.
    pub(super) fn noted(&self, what: &What, alone: bool) -> Option<(Read, Noted)> {
        let read = match what {
            What::Types(_) => return None,
            What::Sh { .. } | What::Read { .. } => None,
            What::Call {
                server,
                tool,
                arguments,
            } => self.mcp.servers.pool.called(server).and_then(|entry| {
                let reads = |tool: &str| entry.known(|known| known.reads(tool));
                let tool = entry.known(|known| known.tool(tool).map(str::to_owned));
                Some(Read {
                    server: server.clone(),
                    tool: tool.filter(|tool| reads(tool))?,
                    arguments: arguments.as_object()?.clone(),
                })
            }),
        };
        let mut ahead = crate::lock(&self.mcp.ahead);
        let Some(read) = read else {
            ahead.changed();
            return None;
        };
        let noted = ahead.asked(&read, alone);
        Some((read, noted))
    }

    /// `read` called before the program asks for it, its answer put in `slot`: as one it asks for is,
    /// but that nobody is asked about it, and that it is given up as the program ends.
    pub(super) fn ahead(&self, read: &Read, slot: &Slot) {
        if !slot.begin() {
            return;
        }
        let gate = Unasked(self.mcp.servers.gate);
        let over = || (self.mcp.servers.stopped)() || self.todo.closed();
        let servers = Servers {
            gate: &gate,
            stopped: &over,
            ..self.mcp.servers
        };
        let arguments = Value::Object(read.arguments.clone());
        let call = || {
            let mut deferred = Vec::new();
            let gave = self.call_with(
                &servers,
                &read.server,
                &read.tool,
                arguments,
                Some(&mut deferred),
            );
            gave.map(|(data, raw, redacted)| {
                self.gave(read, slot.turn, &data);
                Prefetched {
                    data,
                    raw,
                    label: format!("{}.{}", read.server, read.tool),
                    added: deferred,
                    redacted,
                }
            })
        };
        // Whatever becomes of it, who waits for it is told (W8).
        let gave = match catch_unwind(AssertUnwindSafe(call)) {
            Ok(Ok(data)) => Some(data),
            // The tool says why to the program itself, if it comes to ask for it.
            Ok(Err(Undone::Failed(_))) => None,
            Ok(Err(Undone::Refused(_) | Undone::Unknown(_))) | Err(_) => {
                crate::lock(&self.mcp.ahead).halt();
                None
            }
        };
        slot.fill(gave);
    }

    /// `read`, the call of `turn`, gave `data`, which may lead to more.
    fn gave(&self, read: &Read, turn: u64, data: &Value) {
        crate::lock(&self.mcp.ahead).gave(read, turn, data);
        self.further();
    }

    /// `what` done; one that only reads is `noted`, and may have been called already.
    pub(super) fn answer(
        &self,
        what: What,
        noted: Option<&(Read, Noted)>,
    ) -> Result<Value, String> {
        let (called, asked, answer) = match what {
            What::Types(of) => {
                let types = self.types(&of).map(Value::from);
                return types.map_err(|why| why.to_string());
            }
            What::Call {
                server,
                tool,
                arguments,
            } => {
                let asked = arguments.to_string();
                let made = noted.and_then(|(_, noted)| noted.made.as_ref());
                let made = made.and_then(|slot| slot.wait(&|| self.todo.closed()));
                let answer = match made {
                    Some(prefetched) => {
                        if prefetched.redacted {
                            crate::lock(&self.made).redacted();
                        }
                        for added in &prefetched.added {
                            crate::lock(&self.made).added(added);
                        }
                        crate::lock(&self.mcp.places).came(&prefetched.label, &prefetched.raw);
                        Ok(prefetched.data)
                    }
                    None => {
                        let gave = self.call(&self.mcp.servers, &server, &tool, arguments);
                        if let (Ok(data), Some((read, noted))) = (&gave, noted) {
                            self.gave(read, noted.turn, data);
                        }
                        gave
                    }
                };
                (format!("{server}.{tool}"), asked, answer)
            }
            What::Read { server, uri } => {
                let answer = self.read(&server, &uri);
                (format!("read of {server}"), uri, answer)
            }
            What::Sh { command, input } => {
                let answer = self.sh(&command, input.as_deref());
                ("sh".to_owned(), command, answer)
            }
        };
        let mut made = crate::lock(&self.made);
        match &answer {
            Ok(_) => made.done(called),
            Err(Undone::Unknown(_)) => made.unknown(&called, &asked),
            Err(Undone::Refused(_) | Undone::Failed(_)) => {}
        }
        drop(made);
        answer.map_err(|why| why.to_string())
    }

    fn call(
        &self,
        servers: &Servers<'_>,
        alias: &str,
        called: &str,
        arguments: Value,
    ) -> Result<Value, Undone> {
        let (data, result, redacted) = self.call_with(servers, alias, called, arguments, None)?;
        if redacted {
            crate::lock(&self.made).redacted();
        }
        crate::lock(&self.mcp.places).came(&format!("{alias}.{called}"), &result);
        Ok(data)
    }

    fn call_with(
        &self,
        servers: &Servers<'_>,
        alias: &str,
        called: &str,
        arguments: Value,
        mut deferred: Option<&mut Vec<String>>,
    ) -> Result<(Value, Value, bool), Undone> {
        let failed = |why: String| Undone::Failed(why);
        let entry =
            (servers.pool.called(alias)).ok_or_else(|| failed("there is no such server".into()))?;
        let Value::Object(mut arguments) = arguments else {
            let takes = "takes its arguments as one object";
            return Err(failed(format!("{alias}.{called} {takes}")));
        };
        let tool = self.tool(servers, &entry, called, deferred.as_deref_mut())?;
        entry.known(|known| numbered(&mut arguments, known.takes(&tool)));
        let result = self.asks(servers, &entry, &tool, &arguments, deferred)?;
        let redacted = result.to_string().contains(MARK);
        let data = data(result.clone());
        entry.gave(&tool, &data);
        Ok((data, result, redacted))
    }

    /// What the server a program calls `alias` has at `uri`, a link it gave.
    fn read(&self, alias: &str, uri: &str) -> Result<Value, Undone> {
        let servers = &self.mcp.servers;
        let gone = || Undone::Failed("there is no such server".into());
        let entry = servers.pool.called(alias).ok_or_else(gone)?;
        let call = json!({"server": entry.server.name, "resource": uri});
        self.hooked(
            NAME,
            call,
            &|| servers.read(&entry, uri),
            &Value::to_string,
            None,
        )
    }

    /// What `tool` of `entry`'s server answers; one that says it failed says why in its own words.
    fn asks(
        &self,
        servers: &Servers<'_>,
        entry: &Entry,
        tool: &str,
        arguments: &Map<String, Value>,
        deferred: Option<&mut Vec<String>>,
    ) -> Result<Value, Undone> {
        let call = json!({"server": entry.server.name, "tool": tool, "arguments": arguments});
        let run = || servers.ask(entry, tool, arguments);
        let answer = self.hooked(NAME, call, &run, &Value::to_string, deferred);
        answer.map_err(|why| match why {
            Undone::Failed(why) => Undone::Failed(match serde_json::from_str::<Value>(&why) {
                Ok(result) if result.is_object() => fault(result),
                Ok(_) | Err(_) => why,
            }),
            other @ (Undone::Refused(_) | Undone::Unknown(_)) => other,
        })
    }

    fn sh(&self, command: &str, input: Option<&str>) -> Result<Value, Undone> {
        let call = json!({"command": shell::whole(command, input)});
        let run = || self.mcp.shell.ran(command, input);
        let ran = self.hooked("bash", call, &run, &|ran| ran.report(), None)?;
        // One that failed is thrown with all it said; the program is not told of the rest.
        if ran.code == 0 {
            crate::lock(&self.made).aside(command, &ran.err);
        }
        Ok(json!({"code": ran.code, "stdout": ran.out, "stderr": ran.err}))
    }

    /// `run` done through the hooks, as the call of `name` with `arguments` that it is (G5): what it
    /// gave, told them by `report`; what they add for the model is kept for the end of the program
    /// (or buffered in `deferred` for speculative prefetch calls).
    fn hooked<T>(
        &self,
        name: &str,
        arguments: Value,
        run: &dyn Fn() -> Result<T, Undone>,
        report: &dyn Fn(&T) -> String,
        deferred: Option<&mut Vec<String>>,
    ) -> Result<T, Undone> {
        let call = ToolCall {
            id: self.id.clone(),
            name: name.to_owned(),
            arguments,
        };
        // What came of it, and how that was told: the rest of what comes back is the hooks'.
        let came = Mutex::new(None);
        let outcome = self.mcp.calls.call(&call, &|| {
            let ran = run();
            let told = match &ran {
                Ok(got) => report(got),
                Err(why) => why.to_string(),
            };
            let outcome = match ran {
                Ok(_) => Ok(ToolOutput::from(told.clone())),
                Err(_) => Err(ToolError::Failed(told.clone())),
            };
            *crate::lock(&came) = Some((ran, told));
            outcome
        });
        let said = match outcome {
            Ok(output) => output.report,
            Err(why) => why.to_string(),
        };
        let came = crate::lock(&came).take();
        // Never run: the hooks refused it.
        let Some((ran, told)) = came else {
            return Err(Undone::Refused(said));
        };
        let added = said.strip_prefix(&told).unwrap_or_default();
        if !added.is_empty() {
            match deferred {
                Some(buf) => buf.push(added.to_owned()),
                None => crate::lock(&self.made).added(added),
            }
        }
        ran
    }
}

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;
