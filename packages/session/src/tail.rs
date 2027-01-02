//! Read-only live tail of a session WAL file (`llx resume --follow <id>`): reads complete JSON
//! lines from a byte offset without taking the writer lock, tolerating partial trailing writes.

use std::fs::File;
use std::io::{BufRead, Seek, SeekFrom};
use std::path::Path;

use contracts::chat::Message;
use contracts::history::{HistoryError, Step, Turn};

use crate::blobs;
use crate::journal::Line;

/// One event observed while tailing a live session file.
#[derive(Debug, Clone)]
pub enum TailEvent {
    TaskBegin {
        task_id: u64,
        goal: String,
        model: String,
        at: u64,
    },
    StepStart {
        task_id: u64,
        call_id: String,
        step: Step,
    },
    StepEnd {
        task_id: u64,
        call_id: String,
        ms: u64,
        failed: bool,
    },
    TaskEnd {
        task_id: u64,
        status: String,
        answer: String,
        at: u64,
    },
    Turn(Turn),
    Title(String),
    Message(Message),
    Rewound(usize),
}

/// Read all complete lines appended to `path` starting at `offset`, returning the parsed events
/// (including hydrated `TailEvent::Message`) and the updated byte offset.
pub(crate) fn read_from(
    dir: &Path,
    id: &str,
    path: &Path,
    offset: u64,
) -> Result<(Vec<TailEvent>, u64), HistoryError> {
    read_events(Some(dir), id, path, offset)
}

/// Read display-only events appended to `path` starting at `offset` (`llx resume --follow`),
/// skipping `Line::Msg` payloads and avoiding unnecessary blob hydration.
pub(crate) fn read_display_from(
    id: &str,
    path: &Path,
    offset: u64,
) -> Result<(Vec<TailEvent>, u64), HistoryError> {
    read_events(None, id, path, offset)
}

fn read_events(
    hydrate_dir: Option<&Path>,
    id: &str,
    path: &Path,
    offset: u64,
) -> Result<(Vec<TailEvent>, u64), HistoryError> {
    let mut file = File::open(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            HistoryError::NotFound(id.to_string())
        } else {
            HistoryError::Unreadable {
                id: id.to_string(),
                why: error.to_string(),
            }
        }
    })?;
    let len = file
        .metadata()
        .map_err(|error| HistoryError::Unreadable {
            id: id.to_string(),
            why: error.to_string(),
        })?
        .len();
    let start = if len < offset { 0 } else { offset };
    if start == len {
        return Ok((vec![], start));
    }
    file.seek(SeekFrom::Start(start))
        .map_err(|error| HistoryError::Unreadable {
            id: id.to_string(),
            why: error.to_string(),
        })?;
    let mut reader = std::io::BufReader::new(file);
    let mut buf = Vec::new();
    let mut consumed = 0u64;
    let mut events = Vec::new();
    loop {
        buf.clear();
        let n = reader
            .read_until(b'\n', &mut buf)
            .map_err(|error| HistoryError::Unreadable {
                id: id.to_string(),
                why: error.to_string(),
            })?;
        if n == 0 || !buf.ends_with(b"\n") {
            break;
        }
        consumed = consumed.saturating_add(n as u64);
        let trimmed = buf.strip_suffix(b"\n").unwrap_or(&buf);
        let trimmed = trimmed.strip_suffix(b"\r").unwrap_or(trimmed);
        if trimmed.is_empty() {
            continue;
        }
        if hydrate_dir.is_none()
            && (trimmed.starts_with(br#"{"type":"msg""#)
                || trimmed.starts_with(br#"{"type":"snapshot""#))
        {
            continue;
        }
        let Ok(parsed) = serde_json::from_slice::<Line<'_>>(trimmed) else {
            continue;
        };
        if let Some(event) = into_event(hydrate_dir, parsed) {
            events.push(event);
        }
    }
    Ok((events, start + consumed))
}

fn into_event(hydrate_dir: Option<&Path>, line: Line<'_>) -> Option<TailEvent> {
    match line {
        Line::Session { .. }
        | Line::Snapshot { .. }
        | Line::ActiveTurns { .. }
        | Line::Checkpoint { .. } => None,
        Line::Turn(turn) => Some(TailEvent::Turn(turn.into_owned())),
        Line::Title { title, .. } => Some(TailEvent::Title(title.into_owned())),
        Line::TaskBegin {
            task_id,
            goal,
            model,
            at,
            ..
        } => Some(TailEvent::TaskBegin {
            task_id,
            goal: goal.into_owned(),
            model: model.into_owned(),
            at,
        }),
        Line::StepStart {
            task_id,
            call_id,
            step,
            ..
        } => Some(TailEvent::StepStart {
            task_id,
            call_id: call_id.into_owned(),
            step: step.into_owned(),
        }),
        Line::StepEnd {
            task_id,
            call_id,
            ms,
            failed,
            ..
        } => Some(TailEvent::StepEnd {
            task_id,
            call_id: call_id.into_owned(),
            ms,
            failed,
        }),
        Line::TaskEnd {
            task_id,
            status,
            answer,
            at,
            ..
        } => Some(TailEvent::TaskEnd {
            task_id,
            status: status.into_owned(),
            answer: answer.into_owned(),
            at,
        }),
        Line::Msg { message, .. } => {
            let dir = hydrate_dir?;
            let mut msg = message.into_owned();
            blobs::hydrate(dir, &mut msg);
            Some(TailEvent::Message(msg))
        }
        Line::Rewound { to, .. } => Some(TailEvent::Rewound(to)),
        Line::Config { .. } => None,
    }
}
