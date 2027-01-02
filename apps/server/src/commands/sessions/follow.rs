//! `llx resume --follow`: read-only WAL event stream without taking the session's writer lock,
//! using cached metadata summaries for target selection and skipping message blob hydration.

use contracts::history::HistoryError;
use session::Sessions;

use super::store;
use crate::cli::RunOptions;
use crate::commands::run;
use crate::error::{self, Failure};
use crate::exit;
use crate::printable::{one_line, printable};

/// Stream a session's WAL events read-only to stdout without taking its writer lock, until Ctrl-C.
pub(crate) fn follow(id: Option<&str>, options: &RunOptions) -> Result<i32, Failure> {
    let here = run::root(options)?.root().display().to_string();
    let store = store();
    let session_id = chosen_id(&store, id, &here)?;
    crate::interrupt::install();
    let interrupt = crate::interrupt::Interrupt::new();
    interrupt.begin();
    let state = if store.is_held(&session_id) {
        "live"
    } else {
        "idle"
    };
    error::note(&format!(
        "llx: following session {} ({state}, Ctrl-C to stop)\n",
        printable(&session_id)
    ));
    let mut offset = 0u64;
    let (_tx, wait) = std::sync::mpsc::sync_channel::<()>(1);
    while !interrupt.stopped() && !crate::interrupt::terminating() {
        let (events, next) = store
            .tail_display(&session_id, offset)
            .map_err(|why| Failure::Environment(why.to_string()))?;
        offset = next;
        for event in events {
            if let Some(line) = format_tail(&event) {
                error::print(&line)?;
            }
        }
        let _ = wait.recv_timeout(std::time::Duration::from_millis(250));
    }
    interrupt.end();
    Ok(exit::OK)
}

/// Resolve a session id using metadata alone (no full WAL decode, P2-10).
fn chosen_id(store: &Sessions, id: Option<&str>, here: &str) -> Result<String, Failure> {
    if let Some(id) = id {
        store
            .exists(id)
            .map_err(|why| Failure::Environment(why.to_string()))?;
        return Ok(id.to_string());
    }
    let all = store.summaries();
    let pick = all
        .iter()
        .find(|s| s.turns > 0 && s.workspace == here && !s.is_agent())
        .or_else(|| all.iter().find(|s| s.turns > 0 && !s.is_agent()));
    pick.map(|s| s.id.clone())
        .ok_or_else(|| Failure::Environment(HistoryError::Empty.to_string()))
}

pub(super) fn format_tail(event: &session::TailEvent) -> Option<String> {
    use session::TailEvent;
    match event {
        TailEvent::TaskBegin { goal, model, .. } => {
            let tag = if model.is_empty() {
                String::new()
            } else {
                format!(" ({})", printable(model))
            };
            Some(format!("\n> {}{tag}\n", printable(&one_line(goal))))
        }
        TailEvent::StepStart { step, .. } if step.what == "model" => None,
        TailEvent::StepStart { step, .. } => {
            let detail = if step.detail.is_empty() {
                String::new()
            } else {
                format!(" {}", printable(&one_line(&step.detail)))
            };
            Some(format!("  · {}{detail}\n", printable(&step.what)))
        }
        TailEvent::StepEnd { ms, failed, .. } if !*failed && *ms < 500 => None,
        TailEvent::StepEnd {
            call_id,
            ms,
            failed,
            ..
        } => {
            let state = if *failed { "failed" } else { "ok" };
            Some(format!("    ({}: {state}, {ms}ms)\n", printable(call_id)))
        }
        TailEvent::TaskEnd { status, answer, .. } => {
            let (status, body) = (printable(status), answer.trim());
            Some(if body.is_empty() {
                format!("[{status}]\n")
            } else {
                format!("{}\n[{status}]\n", printable(body))
            })
        }
        TailEvent::Turn(turn) => Some(format!(
            "\n> {}\n{}\n[{}]\n",
            printable(&one_line(&turn.goal)),
            printable(turn.answer.trim()),
            printable(&turn.status)
        )),
        TailEvent::Title(title) => Some(format!("  # {}\n", printable(title))),
        TailEvent::Rewound(to) => Some(format!("  [rewound to {to}]\n")),
        TailEvent::Message(_) => None,
    }
}
