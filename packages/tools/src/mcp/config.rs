//! Validate client-supplied stdio descriptions without printing their contents.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize, PartialEq, Eq)]
pub struct Server {
    #[serde(rename = "type")]
    transport: Option<String>,
    pub(super) name: String,
    pub(super) command: String,
    #[serde(default)]
    pub(super) args: Vec<String>,
    #[serde(default)]
    pub(super) env: Vec<Variable>,
}

#[derive(Deserialize, PartialEq, Eq)]
pub(super) struct Variable {
    pub(super) name: String,
    pub(super) value: String,
}

/// V1 describes stdio with no type; v2 requires it. Neither accepts remote transports here.
pub fn parse(servers: Vec<Value>, explicit: bool) -> Result<Vec<Server>, &'static str> {
    if servers.len() > 16 {
        return Err("at most 16 stdio MCP servers can be configured");
    }
    let mut names = BTreeSet::new();
    let mut parsed = Vec::with_capacity(servers.len());
    let mut total = 0;
    for value in servers {
        total += value.to_string().len();
        if total > 256 * 1024 {
            return Err("MCP configuration is too large");
        }
        if !matches!(value.get("type"), Some(Value::String(kind)) if kind == "stdio")
            && (explicit || value.get("type").is_some())
        {
            return Err("only stdio MCP servers are supported");
        }
        let server: Server =
            serde_json::from_value(value).map_err(|_private| "invalid MCP server")?;
        if server.name.trim().is_empty()
            || server.name.len() > 128
            || server.name.chars().any(char::is_control)
            || !names.insert(server.name.clone())
        {
            return Err("MCP server names must be nonempty and unique");
        }
        if server.command.trim().is_empty()
            || server.command.contains('\0')
            || server.command.starts_with('-')
            || server.args.iter().any(|arg| arg.contains('\0'))
        {
            return Err("invalid MCP command or arguments");
        }
        let mut variables = BTreeSet::new();
        if server.env.len() > 32
            || server.env.iter().any(|var| {
                var.name.is_empty()
                    || var.name.contains(['=', '\0'])
                    || var.value.contains('\0')
                    || !variables.insert(&var.name)
            })
        {
            return Err("MCP environment variable names must be valid and unique");
        }
        parsed.push(server);
    }
    Ok(parsed)
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
