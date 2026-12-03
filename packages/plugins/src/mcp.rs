//! MCP servers (§7.2): `mcp.json` at the root alone, of the plugin's version, closed at its top
//! level; each server checked alone, an invalid one or one of a transport llx does not speak
//! skipped while the rest load. llx speaks stdio: the command one token, its arguments,
//! environment and working directory with the two placeholders expanded, the working directory
//! inside the plugin (or its data folder, for one rooted there).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::check::{Check, MCP, SERVER};
use crate::expand::expand;
use crate::manifest::other_version;
use crate::place::{self, Kind, Program};

/// A stdio MCP server of a plugin, ready to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server {
    /// Its key in `mcpServers`: the name the model reaches it by.
    pub key: String,
    pub program: Program,
    pub args: Vec<String>,
    /// What its `env` sets over the environment it is given, in order.
    pub env: Vec<(String, String)>,
    /// Where it runs, filesystem-resolved.
    pub cwd: PathBuf,
}

/// The servers of the plugin at `root`, whose data folder is `data`; what is skipped said.
pub(crate) fn read(
    root: &Path,
    data: &Path,
    check: &dyn Check,
    say: &mut dyn FnMut(String),
) -> Vec<Server> {
    let servers = match top(root, check) {
        Ok(Some(servers)) => servers,
        Ok(None) => return vec![],
        Err(why) => {
            say(format!("{why}: its MCP servers are not loaded"));
            return vec![];
        }
    };
    let mut out = vec![];
    for (key, entry) in servers {
        match server(root, data, check, &key, &entry) {
            Ok(Some(server)) => out.push(server),
            Ok(None) => say(format!(
                "mcp.json: the server {key} is skipped: llx speaks the stdio transport alone"
            )),
            Err(why) => say(format!("mcp.json: the server {key} is skipped: {why}")),
        }
    }
    out
}

/// `mcpServers` of a valid `mcp.json`; `None` when there is none.
fn top(root: &Path, check: &dyn Check) -> Result<Option<Map<String, Value>>, String> {
    let Some(path) = place::fixed(root, "mcp.json", Kind::File)? else {
        return Ok(None);
    };
    let text = std::fs::read(&path).map_err(|error| format!("mcp.json cannot be read: {error}"))?;
    let value: Value =
        serde_json::from_slice(&text).map_err(|error| format!("mcp.json is not JSON: {error}"))?;
    let Value::Object(mut fields) = value else {
        return Err("mcp.json does not hold a JSON object".into());
    };
    if let Some(why) = fields
        .get("$schema")
        .and_then(|s| other_version(s, "mcp", "mcp.json"))
    {
        return Err(why);
    }
    let servers = match fields.get_mut("mcpServers") {
        Some(Value::Object(servers)) => std::mem::take(servers),
        Some(_) | None => Map::new(),
    };
    let mismatches = check.mismatches(&MCP, &Value::Object(fields));
    match mismatches.is_empty() {
        true => Ok(Some(servers)),
        false => Err(format!("mcp.json is not valid: {}", mismatches.join("; "))),
    }
}

/// The server `key` configures as `entry`: `None` for a valid one of another transport.
fn server(
    root: &Path,
    data: &Path,
    check: &dyn Check,
    key: &str,
    entry: &Value,
) -> Result<Option<Server>, String> {
    let mismatches = check.mismatches(&SERVER, entry);
    if !mismatches.is_empty() {
        return Err(mismatches.join("; "));
    }
    if entry["type"] != "stdio" {
        return Ok(None);
    }
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let program = place::program(root, entry["command"].as_str().unwrap_or_default())?;
    let args = (entry["args"].as_array().into_iter().flatten())
        .map(|arg| expand(&text(arg), root, data))
        .collect();
    let env = (entry["env"].as_object().into_iter().flatten())
        .map(|(name, value)| (name.clone(), expand(&text(value), root, data)))
        .collect();
    let cwd = match entry["cwd"].as_str() {
        None => root.to_path_buf(),
        Some(cwd) => working(root, data, cwd)?,
    };
    Ok(Some(Server {
        key: key.to_string(),
        program,
        args,
        env,
        cwd,
    }))
}

/// The folder `cwd` names, expanded then resolved: inside the root, or the data folder for one
/// rooted there (§7.2.1).
fn working(root: &Path, data: &Path, cwd: &str) -> Result<PathBuf, String> {
    let (within, path) = if let Some(rel) = cwd.strip_prefix("./") {
        // Placeholders are expanded before the path is resolved (§7.2.1), here too.
        (root, root.join(expand(rel, root, data)))
    } else if cwd == "${PLUGIN_DATA}" || cwd.starts_with("${PLUGIN_DATA}/") {
        (data, PathBuf::from(expand(cwd, root, data)))
    } else if cwd == "${PLUGIN_ROOT}" || cwd.starts_with("${PLUGIN_ROOT}/") {
        (root, PathBuf::from(expand(cwd, root, data)))
    } else {
        return Err(format!("its cwd {cwd} is not one of the forms it may take"));
    };
    place::inside(within, &path).ok_or_else(|| format!("its cwd {cwd} resolves outside its folder"))
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
