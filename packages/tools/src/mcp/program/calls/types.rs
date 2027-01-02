//! Describing MCP servers' known tools (`types()`) and listing them through hooks (`calls.rs`).

use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::mcp::Servers;
use crate::mcp::known::Known;
use crate::mcp::pool::{Entry, ROOM};
use crate::mcp::program::Program;
use crate::mcp::tool::NAME;
use crate::shell::Undone;

impl Program<'_> {
    /// The tool of `entry`'s server a program calls `called`. One not known may be new, or a name the
    /// model made up: the server says, and one that does not list its tools is called by it all the
    /// same.
    pub(super) fn tool(
        &self,
        servers: &Servers<'_>,
        entry: &Entry,
        called: &str,
        deferred: Option<&mut Vec<String>>,
    ) -> Result<String, Undone> {
        let named = || entry.known(|known| known.tool(called).map(str::to_owned));
        if let Some(tool) = named() {
            return Ok(tool);
        }
        match self.list(servers, entry, deferred) {
            Ok(()) => {}
            Err(why @ Undone::Refused(_)) => return Err(why),
            Err(Undone::Failed(_) | Undone::Unknown(_)) => return Ok(called.to_owned()),
        }
        let alias = &entry.alias;
        named().ok_or_else(|| {
            let tools = entry.known(|known| known.told(alias, ROOM));
            Undone::Failed(format!("{alias} has no tool {called}. It has:\n{tools}"))
        })
    }

    /// The tools of the server `of` names as they are now, every server's for none; or all there is
    /// on the one tool it names (`server.tool`), which may be known without asking.
    pub(super) fn types(&self, of: &str) -> Result<String, Undone> {
        let (alias, tool) = match of.split_once('.') {
            Some((alias, tool)) => (alias, Some(tool)),
            None => (of, None),
        };
        let entries = self.mcp.servers.pool.entries();
        if let (Some(entry), Some(tool)) = (entries.iter().find(|it| it.alias == alias), tool) {
            let named = match entry.known(|known| known.explained(alias, tool)) {
                Some(known) => return Ok(known),
                None => self.tool(&self.mcp.servers, entry, tool, None)?,
            };
            let known = entry.known(|known| known.explained(alias, &named));
            return known.ok_or_else(|| Undone::Failed(format!("nothing is known of {of}")));
        }
        let asked: Vec<_> = (entries.iter())
            .filter(|entry| alias.is_empty() || entry.alias == alias)
            .collect();
        if asked.is_empty() {
            let there: Vec<&str> = entries.iter().map(|entry| entry.alias.as_str()).collect();
            let there = there.join(", ");
            let why = format!("there is no server {alias}: there are {there}");
            return Err(Undone::Failed(why));
        }
        let one = asked.len() == 1;
        let mut said = String::new();
        for entry in asked {
            let alias = &entry.alias;
            let known = !entry.known(Known::is_empty);
            match self.list(&self.mcp.servers, entry, None) {
                Ok(()) => {}
                Err(why) if one && !known => return Err(why),
                Err(why) if known => {
                    let _ = writeln!(said, "({alias} could not be asked now: {why}. As it was:)");
                }
                Err(why) => {
                    let _ = writeln!(said, "({alias} could not be asked: {why})");
                    continue;
                }
            }
            said.push_str(&entry.known(|known| known.told(alias, usize::MAX)));
        }
        Ok(said)
    }

    /// `entry`'s server asked for its tools, which may start it: a call of its own to the hooks.
    fn list(
        &self,
        servers: &Servers<'_>,
        entry: &Entry,
        deferred: Option<&mut Vec<String>>,
    ) -> Result<(), Undone> {
        let run = || servers.list(entry);
        let call = json!({"server": entry.server.name});
        self.hooked(NAME, call, &run, &Value::to_string, deferred)
            .map(drop)
    }
}
