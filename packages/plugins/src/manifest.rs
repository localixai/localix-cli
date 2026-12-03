//! `plugin.json` (§5): read before anything of the plugin, JSON holding one object of the
//! version llx implements; its unknown top-level fields reported and dropped, the rest held to the
//! schema, whose every other violation rejects the plugin. Nothing is ever fetched.

use std::path::Path;

use serde_json::Value;

use crate::check::{Check, MANIFEST};
use crate::place::{self, Kind};

/// The Agent Plugins version llx implements.
pub(crate) const VERSION: &str = "1.1.0";
/// Where every schema of every version is identified.
const SCHEMAS: &str = "https://agent-plugins.org/schemas/";

/// The fields `plugin.json` defines (§5.4); any other is unknown.
const FIELDS: [&str; 13] = [
    "$schema",
    "name",
    "version",
    "displayName",
    "description",
    "author",
    "homepage",
    "repository",
    "license",
    "privacyPolicyUrl",
    "termsOfServiceUrl",
    "keywords",
    "extensions",
];

/// The version an identifier of `kind`'s schema names, when it is one.
pub(crate) fn version_of<'a>(schema: &'a str, kind: &str) -> Option<&'a str> {
    let rest = schema.strip_prefix(SCHEMAS)?;
    let (version, file) = rest.split_once('/')?;
    (file == format!("{kind}.schema.json") && !version.is_empty()).then_some(version)
}

/// Whether `schema` is `kind`'s for another version than [`VERSION`]: why the file is not read.
pub(crate) fn other_version(schema: &Value, kind: &str, file: &str) -> Option<String> {
    let version = version_of(schema.as_str()?, kind)?;
    (version != VERSION).then(|| {
        format!("{file} targets Agent Plugins {version}; llx supports {VERSION}, as plugin.json")
    })
}

/// The name of the plugin at `root`, its unknown fields said in `notes`; or why it is rejected.
pub(crate) fn read(
    root: &Path,
    check: &dyn Check,
    notes: &mut Vec<String>,
) -> Result<String, String> {
    let path = place::fixed(root, "plugin.json", Kind::File)?
        .ok_or_else(|| "it has no plugin.json".to_string())?;
    let text =
        std::fs::read(&path).map_err(|error| format!("plugin.json cannot be read: {error}"))?;
    let value: Value = serde_json::from_slice(&text)
        .map_err(|error| format!("plugin.json is not JSON: {error}"))?;
    let Value::Object(mut fields) = value else {
        return Err("plugin.json does not hold a JSON object".into());
    };
    fields.retain(|key, _| {
        let known = FIELDS.contains(&key.as_str());
        if !known {
            notes.push(format!("plugin.json: the unknown field {key} is ignored"));
        }
        known
    });
    let Some(schema) = fields.get("$schema") else {
        return Err("plugin.json has no $schema".into());
    };
    if let Some(why) = other_version(schema, "plugin", "plugin.json") {
        return Err(why);
    }
    let value = Value::Object(fields);
    let mismatches = check.mismatches(&MANIFEST, &value);
    if !mismatches.is_empty() {
        return Err(format!(
            "plugin.json is not valid: {}",
            mismatches.join("; ")
        ));
    }
    value["name"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "plugin.json has no name".into())
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
