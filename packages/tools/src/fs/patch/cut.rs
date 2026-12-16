//! A patch the output limit cut off (B7): every file's section before the one the cut fell in
//! made a patch of its own, applied as any patch is (its hooks and gate shown it), and the report
//! told where it stopped. The section the cut fell in may be missing its end, so it and anything
//! after it are left for the model to send again.

use contracts::tool::{Salvaged, ToolError};
use serde_json::Value;

use super::{ADD, BEGIN, DELETE, END, UPDATE, header, probed};

/// What the model is told of the section the cut fell in.
const RESEND: &str = "it and anything after it were not applied: send them again in a new \
    patch, a long file in several smaller ones";

/// The patch of what of `patch` is whole, and where the cut fell; why none of it is.
pub(super) fn salvage(patch: &str) -> Result<Salvaged, ToolError> {
    let lines: Vec<&str> = patch.lines().collect();
    let probes = probes(&lines);
    // The cut fell after the end: the patch is whole.
    if probes.iter().rev().find(|probe| !probe.is_empty()) == Some(&END) {
        return Ok(Salvaged {
            arguments: Value::String(patch.to_string()),
            cut: String::new(),
        });
    }
    let begin = probes.iter().position(|probe| *probe == BEGIN);
    let last = probes.iter().rposition(|probe| header(probe));
    let (Some(begin), Some(last)) = (begin, last) else {
        return Err(ToolError::Failed(format!(
            "not applied: your reply was cut off at your output limit before any file's section \
             of this patch was whole. No file was changed. Send it again in smaller patches, a \
             long file in several, starting with '{BEGIN}'"
        )));
    };
    let fell_in = probes[last];
    // A file deleted to be written again in the section the cut fell in stays: the two are one
    // rewrite, and the deletion alone would leave no file.
    let path =
        |probe: &str, kind: &str| probe.strip_prefix(kind).map(|path| path.trim().to_string());
    let before = (probes.get(..last).unwrap_or_default().iter()).rposition(|probe| header(probe));
    let last = match before {
        Some(before)
            if path(fell_in, ADD).is_some()
                && path(probes[before], DELETE) == path(fell_in, ADD) =>
        {
            before
        }
        Some(_) | None => last,
    };
    let whole = lines.get(begin..last).unwrap_or_default();
    if !(probes.get(begin..last).unwrap_or_default().iter()).any(|probe| header(probe)) {
        return Err(ToolError::Failed(format!(
            "not applied: your reply was cut off at your output limit in this patch's first \
             section, '{fell_in}'. No file was changed. Send it again in smaller patches, a long \
             file in several"
        )));
    }
    let cut = format!(
        "Your reply was cut off at your output limit in the section '{fell_in}': {RESEND}."
    );
    // The lines before `*** Begin Patch` (a heredoc's opener, blank ones) kept as blank lines,
    // which the parser counts: a wrong line is numbered as the model's text has it.
    let closed = format!("{}{}\n{END}", "\n".repeat(begin), whole.join("\n"));
    Ok(Salvaged {
        arguments: Value::String(closed),
        cut,
    })
}

/// Each line as the parser reads it (`probed`), following which section it is in.
fn probes<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let mut in_update = false;
    (lines.iter())
        .map(|line| {
            let probe = probed(line, in_update);
            if header(probe) {
                in_update = probe.starts_with(UPDATE);
            }
            probe
        })
        .collect()
}

#[cfg(test)]
#[path = "cut_tests.rs"]
mod tests;
