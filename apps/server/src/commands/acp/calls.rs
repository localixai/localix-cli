//! A call as the client is told it, a lane's or an agent's: its title, what it works on as data
//! (the command and where it runs, the files) and how it ended.

use std::path::Path;

use protocol::{Label, Outcome, WorksOn};
use serde_json::{Value, json};

use super::prompt;
use super::session::Call;
use crate::printable::{laid_out, printable};

/// A call's title: what it does, `verb` as it runs or once done.
fn title(verb: &str, subject: &str) -> String {
    printable(format!("{verb} {subject}").trim())
}

/// `call` began, in a session that works in `cwd`.
pub(super) fn began(call: &Call, label: &Label, on: &WorksOn, cwd: &Path) -> Value {
    let mut update = json!({"sessionUpdate":"tool_call_update","toolCallId":call.id,
        "name":call.name,"kind":kind(&call.name),"title":title(&label.doing, &label.subject),
        "status":"in_progress"});
    let absolute = |path: &str| {
        let path = tools::workspace::resolve(cwd, path);
        path.display().to_string()
    };
    match on {
        WorksOn::Command { command, directory } => {
            // A client shows it in place of the title: what would redraw it is escaped too.
            update["rawInput"] = json!({"command":laid_out(command),"cwd":absolute(directory)});
        }
        WorksOn::Files(paths) if !paths.is_empty() => {
            let locations = paths.iter().map(|path| json!({"path":absolute(path)}));
            update["locations"] = locations.collect();
        }
        WorksOn::Files(_) | WorksOn::Other => {}
    }
    update
}

/// `call` ended with `outcome`, or as cancelled where that is why it failed. One that was done is
/// titled so; a failed one may never have run, and keeps the title it has.
pub(super) fn ended(call: &Call, label: &Label, outcome: Outcome, cancelled: bool) -> Value {
    let done = matches!(outcome, Outcome::Done { .. }).then(|| title(&label.done, &label.subject));
    let (status, text, raw, pictures) = match outcome {
        Outcome::Done {
            report,
            shown,
            pictures,
        } => {
            let code = (call.name == "bash").then(|| tools::shell::exit_code(&report));
            let raw = code.flatten().map(|code| json!({"exitCode":code}));
            let text = if shown.is_empty() { report } else { shown };
            ("completed", text, raw, pictures)
        }
        Outcome::Failed { why, pictures, .. } => {
            let status = if cancelled { "cancelled" } else { "failed" };
            let raw = json!({"message":why});
            (status, why, Some(raw), pictures)
        }
    };
    // The person sees what the model does (B13).
    let pictures = (pictures.into_iter())
        .map(|it| json!({"type":"image","data":it.data,"mimeType":it.media_type}));
    let content: Vec<Value> = std::iter::once(prompt::text(&text))
        .chain(pictures)
        .map(|content| json!({"type":"content","content":content}))
        .collect();
    let mut update = json!({"sessionUpdate":"tool_call_update","toolCallId":call.id,
        "status":status,"content":content});
    if let Some(raw) = raw {
        update["rawOutput"] = raw;
    }
    if let Some(done) = done {
        update["title"] = done.into();
    }
    update
}

fn kind(tool: &str) -> &'static str {
    match tool {
        "bash" | "mcp" => "execute",
        "apply_patch" => "edit",
        _ => "other",
    }
}
