//! The two placeholders (§9.2): every exact `${PLUGIN_ROOT}` and `${PLUGIN_DATA}` replaced in
//! one pass, nothing it brings in scanned again, any other text (`$HOME`, `${HOME}`) left as it is.

use std::path::Path;

const ROOT: &str = "${PLUGIN_ROOT}";
const DATA: &str = "${PLUGIN_DATA}";

/// `text` with the plugin's `root` and `data` folders in place of their placeholders.
pub(crate) fn expand(text: &str, root: &Path, data: &Path) -> String {
    let (root, data) = (root.to_string_lossy(), data.to_string_lossy());
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("${") {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        if let Some(after) = from.strip_prefix(ROOT) {
            out.push_str(&root);
            rest = after;
        } else if let Some(after) = from.strip_prefix(DATA) {
            out.push_str(&data);
            rest = after;
        } else {
            out.push_str("${");
            rest = from.get(2..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
#[path = "expand_tests.rs"]
mod tests;
