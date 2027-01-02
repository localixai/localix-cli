//! Validate client-supplied server descriptions, stdio and Streamable HTTP, without printing their
//! contents.

mod http;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use http::{basic_decoded, decoded, http, reachable, sent};

#[derive(PartialEq, Eq)]
pub struct Server {
    pub(super) name: String,
    pub(super) transport: Transport,
    /// A plugin's server: where it runs, and its folders (G4); none for an editor's, which its
    /// client replaces with each session's setup while a plugin's stays.
    pub(super) plugin: Option<Plugged>,
}

/// How a server is reached.
#[derive(PartialEq, Eq)]
pub(super) enum Transport {
    /// A program llx starts, spoken to on its standard input and output.
    Stdio {
        command: String,
        args: Vec<String>,
        env: Vec<Variable>,
    },
    /// An endpoint llx sends each message to over HTTP (MCP's Streamable HTTP), with the headers
    /// the editor gave (its credentials among them).
    Http {
        address: String,
        headers: Vec<Variable>,
    },
}

/// What a plugin's server has that an editor's does not (§7.2.1, §9.1): its working directory,
/// `PLUGIN_ROOT` and `PLUGIN_DATA` set over its environment, and its data folder, which it may
/// write. It starts at its first use, not with the session.
#[derive(PartialEq, Eq)]
pub(super) struct Plugged {
    pub(super) cwd: PathBuf,
    pub(super) root: PathBuf,
    pub(super) data: PathBuf,
}

impl Server {
    /// The stdio server `name` of the plugin at `root` whose data folder is `data`: `command`
    /// (one token, resolved) run with `args` in `cwd`, `env` over its environment.
    #[must_use]
    pub fn plugin(
        name: &str,
        command: &Path,
        args: Vec<String>,
        env: Vec<(String, String)>,
        [cwd, root, data]: [&Path; 3],
    ) -> Self {
        let env = (env.into_iter())
            .map(|(name, value)| Variable { name, value })
            .collect();
        Self {
            name: name.into(),
            transport: Transport::Stdio {
                command: command.display().to_string(),
                args,
                env,
            },
            plugin: Some(Plugged {
                cwd: cwd.into(),
                root: root.into(),
                data: data.into(),
            }),
        }
    }

    /// The Streamable HTTP server `name` of a plugin (Agent Plugins §7.2.1): its `address` and
    /// fixed `headers` as the plugin wrote them, the plugin's package having checked them. A
    /// header llx sets itself takes precedence over one of the same name, which is left out.
    /// `Err` when llx cannot reach the address as it is written. It is the plugin's at `root`,
    /// whose data folder is `data`, so a client's setup never replaces it.
    pub fn remote(
        name: &str,
        address: &str,
        headers: Vec<(String, String)>,
        [root, data]: [&Path; 2],
    ) -> Result<Self, &'static str> {
        if !reachable(address) {
            return Err("an address llx cannot reach as it is written");
        }
        let headers = (headers.into_iter()).map(|(name, value)| Variable { name, value });
        let headers = sent(headers).ok_or("headers llx cannot send")?;
        Ok(Self {
            name: name.into(),
            transport: Transport::Http {
                address: address.into(),
                headers,
            },
            plugin: Some(Plugged {
                cwd: root.into(),
                root: root.into(),
                data: data.into(),
            }),
        })
    }

    /// The values the server was given that the model must never read back: its environment's,
    /// or its headers' (of one that is a scheme and a credential, `Authorization`'s, the
    /// credential alone, decoded HTTP Basic user/password, and `%`-decoded forms) and its
    /// address's query's, any of which may be a key.
    pub(super) fn secrets(&self) -> Vec<String> {
        match &self.transport {
            Transport::Stdio { env, .. } => env.iter().map(|var| var.value.clone()).collect(),
            Transport::Http { address, headers } => {
                let mut out = Vec::new();
                for header in headers {
                    let value = header.value.as_str();
                    out.push(value.to_owned());
                    out.extend(decoded(value));
                    if let Some((scheme, rest)) = value.split_once(' ') {
                        let credential = rest.trim();
                        if !credential.is_empty() {
                            out.push(credential.to_owned());
                            out.extend(decoded(credential));
                            if scheme.eq_ignore_ascii_case("basic")
                                && let Some(pair) = basic_decoded(credential)
                            {
                                if let Some((_, pass)) = pair.split_once(':')
                                    && !pass.is_empty()
                                {
                                    out.push(pass.to_owned());
                                }
                                out.push(pair);
                            }
                        }
                    }
                }
                // A value as written, and as a server that decoded it would echo it.
                let query = address.split_once('?').map_or("", |(_, query)| query);
                let values = (query.split('&').filter_map(|pair| pair.split_once('=')))
                    .flat_map(|(_, value)| std::iter::once(value.to_owned()).chain(decoded(value)));
                out.extend(values);
                out
            }
        }
    }
}

#[derive(Deserialize, PartialEq, Eq)]
pub(super) struct Variable {
    pub(super) name: String,
    pub(super) value: String,
}

/// A stdio server as ACP describes it.
#[derive(Deserialize)]
struct Stdio {
    name: String,
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: Vec<Variable>,
}

/// V1 describes stdio with no type; v2 requires one. Both take stdio and HTTP; neither the old
/// HTTP+SSE transport.
pub fn parse(servers: Vec<Value>, explicit: bool) -> Result<Vec<Server>, &'static str> {
    if servers.len() > 16 {
        return Err("at most 16 MCP servers can be configured");
    }
    let mut names = BTreeSet::new();
    let mut parsed = Vec::with_capacity(servers.len());
    let mut total = 0;
    for value in servers {
        total += value.to_string().len();
        if total > 256 * 1024 {
            return Err("MCP configuration is too large");
        }
        let server = match value.get("type") {
            None if !explicit => stdio(value)?,
            Some(Value::String(kind)) if kind == "stdio" => stdio(value)?,
            Some(Value::String(kind)) if kind == "http" => http(value, explicit)?,
            None | Some(_) => return Err("only stdio and HTTP MCP servers are supported"),
        };
        if server.name.trim().is_empty()
            || server.name.len() > 128
            || server.name.chars().any(char::is_control)
            || !names.insert(server.name.clone())
        {
            return Err("MCP server names must be nonempty and unique");
        }
        parsed.push(server);
    }
    Ok(parsed)
}

fn stdio(value: Value) -> Result<Server, &'static str> {
    let Stdio {
        name,
        command,
        args,
        env,
    } = serde_json::from_value(value).map_err(|_private| "invalid MCP server")?;
    if command.trim().is_empty()
        || command.contains('\0')
        || command.starts_with('-')
        || args.iter().any(|arg| arg.contains('\0'))
    {
        return Err("invalid MCP command or arguments");
    }
    let mut variables = BTreeSet::new();
    if env.len() > 32
        || env.iter().any(|var| {
            var.name.is_empty()
                || var.name.contains(['=', '\0'])
                || var.value.contains('\0')
                || !variables.insert(&var.name)
        })
    {
        return Err("MCP environment variable names must be valid and unique");
    }
    let transport = Transport::Stdio { command, args, env };
    Ok(Server {
        name,
        transport,
        plugin: None,
    })
}

/// `address` as the person is shown it: its query, which may carry a key, folded to `?…`. A rule is
/// matched against the whole address.
pub fn shown(address: &str) -> String {
    match address.split_once('?') {
        Some((before, _)) => format!("{before}?…"),
        None => address.to_owned(),
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
