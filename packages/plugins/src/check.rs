//! What the specification's JSON Schemas say of a plugin's files and a handler's output, checked
//! behind a port (G1): the app implements [`Check`] with the library it names (P8), so this crate
//! holds the schemas as data and no validator of its own.

use serde_json::Value;

/// The manifest's schema, `plugin.schema.json`.
const PLUGIN: &str = include_str!("../schemas/plugin.schema.json");
/// `mcp.schema.json`.
const MCP_DOCUMENT: &str = include_str!("../schemas/mcp.schema.json");
/// `hooks.schema.json`.
const HOOKS_DOCUMENT: &str = include_str!("../schemas/hooks.schema.json");

/// One schema to check against: a whole document, or one of its definitions (`$defs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Definition {
    /// The schema document, as the specification publishes it.
    pub document: &'static str,
    /// The definition under `$defs`; empty for the document itself.
    pub name: &'static str,
}

/// `plugin.json`, its unknown top-level fields taken out first (§5.2).
pub const MANIFEST: Definition = Definition {
    document: PLUGIN,
    name: "",
};
/// `mcp.json`'s top level, checked with `mcpServers` empty: each server is checked alone.
pub const MCP: Definition = Definition {
    document: MCP_DOCUMENT,
    name: "",
};
/// One server of `mcpServers`.
pub const SERVER: Definition = Definition {
    document: MCP_DOCUMENT,
    name: "server",
};
/// `hooks.json`'s top level, checked with `hooks` empty: each event and handler is checked alone.
pub const HOOKS: Definition = Definition {
    document: HOOKS_DOCUMENT,
    name: "",
};
/// One handler of an event.
pub const HANDLER: Definition = Definition {
    document: HOOKS_DOCUMENT,
    name: "handler",
};

/// `name` of the hooks schema: an event's input or output.
pub(crate) const fn hooks(name: &'static str) -> Definition {
    Definition {
        document: HOOKS_DOCUMENT,
        name,
    }
}

/// JSON checked against the specification's schemas.
pub trait Check: Send + Sync {
    /// Every way `value` is not `definition`; none when it is.
    fn mismatches(&self, definition: &Definition, value: &Value) -> Vec<String>;
}

/// `value` held to `definition`, every way it is not said.
pub(crate) fn held(
    check: &dyn Check,
    definition: &Definition,
    value: &Value,
) -> Result<(), String> {
    let mismatches = check.mismatches(definition, value);
    match mismatches.is_empty() {
        true => Ok(()),
        false => Err(mismatches.join("; ")),
    }
}
