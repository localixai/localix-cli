//! What a server's process is given to run with: a base of the person's own variables, never the
//! editor's or the model's credentials, and the server's configured ones over it.

use std::path::Path;
use std::process::Command;

use crate::mcp::config::{Plugged, Variable};
use crate::workspace::Workspace;

/// The person's own variables every server is given.
#[cfg(unix)]
const BASE: &str = "PATH HOME USER LOGNAME LANG LC_ALL LC_CTYPE";
/// On Windows those a program needs to start and to find the person's folders.
#[cfg(windows)]
const BASE: &str = "PATH HOME USERNAME USERPROFILE HOMEDRIVE HOMEPATH APPDATA LOCALAPPDATA \
    PROGRAMDATA PROGRAMFILES PROCESSOR_ARCHITECTURE PATHEXT COMSPEC SYSTEMDRIVE SYSTEMROOT TEMP \
    TMP";

/// `command`'s environment for a server configured with `env` (and run for `plugin`, when it is
/// one's), cleared first, `hidden` names left out.
pub(super) fn give(
    command: &mut Command,
    env: &[Variable],
    plugin: Option<&Plugged>,
    workspace: &Workspace,
    hidden: &[String],
    scratch: Option<&Path>,
) {
    // Never inherit the editor or model's credentials. Do not let the supplied environment
    // change how the launcher/sandbox itself starts.
    command.env_clear();
    for name in BASE.split(' ') {
        let value = match workspace.env() {
            Some(vars) => vars
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, v)| v.into()),
            None => std::env::var_os(name),
        };
        if let Some(value) = value {
            command.env(name, value);
        }
    }
    if let Some(scratch) = scratch {
        command.env("TMPDIR", scratch);
    }
    crate::shell::literal(command);
    // A plugin's `env` is the person's installed configuration and overlays the base whole
    // (§9.1); an editor's may not reach the launcher or the active model's credentials.
    for var in env {
        let is_hidden = hidden.iter().any(|name| same_var(name, &var.name));
        let kept = !is_hidden && !reserved(&var.name);
        if (plugin.is_some() || kept) && !plugged(&var.name) {
            command.env(&var.name, &var.value);
        }
    }
    // Keep the sandbox's scratch TMPDIR authoritative even if a plugin configured TMPDIR.
    if let Some(scratch) = scratch {
        command.env("TMPDIR", scratch);
    }
    if let Some(plugin) = plugin {
        command
            .env("PLUGIN_ROOT", &plugin.root)
            .env("PLUGIN_DATA", &plugin.data);
    }
}

fn same_var(a: &str, b: &str) -> bool {
    match cfg!(windows) {
        true => a.eq_ignore_ascii_case(b),
        false => a == b,
    }
}

/// The plugin variables, which only llx sets (§9.1).
fn plugged(name: &str) -> bool {
    same_var(name, "PLUGIN_ROOT") || same_var(name, "PLUGIN_DATA")
}

/// Names that change how the launcher or a shell starts, never taken from an editor's servers.
pub(super) fn reserved(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["DYLD_", "LD_", "BASH_FUNC_"]
        .iter()
        .any(|prefix| upper.starts_with(prefix))
        || matches!(
            upper.as_str(),
            "TMPDIR" | "ENV" | "BASH_ENV" | "SHELLOPTS" | "BASHOPTS"
        )
}
