//! Reading a session's WAL JSON Lines file back into a [`Session`]: validates every committed
//! `\n`-terminated line strictly while ignoring any torn trailing fragment, replays legacy and
//! incremental records, normalizes parallel tool-result order, hydrates blobs once, and recovers
//! interrupted tasks.

use std::io::{self, BufRead};
use std::path::Path;

use contracts::history::{Checkpoint, HistoryError, Session};

use super::line::{Line, normalize_tool_result_order};
use super::replay::{
    OpenTask, Replay, SnapshotData, apply_rewound, apply_snapshot, apply_step_end,
    apply_step_start, apply_task_begin, bump, finish_interrupted, record_turn,
};
use crate::{Named, blobs, held};

/// Session `id` as its file's `header`, the first line, says it began: no task and no title yet.
/// Its id is the file's name, by which it is loaded.
pub(crate) fn begun(id: &str, header: &str) -> Result<Session, HistoryError> {
    let corrupt = |why: String| HistoryError::Corrupt {
        id: id.to_string(),
        why,
    };
    let first = serde_json::from_str(header).map_err(|error| corrupt(error.to_string()))?;
    let Line::Session {
        created,
        workspace,
        turns_workspace,
        parent,
        forked_from,
        name,
        ..
    } = first
    else {
        return Err(corrupt("its first line is not its header".into()));
    };
    Ok(Session {
        id: id.to_string(),
        created,
        updated: created,
        conversation_workspace: workspace.clone(),
        turns_workspace,
        workspace,
        parent,
        forked_from,
        name,
        ..Session::default()
    })
}

/// Session `id` read back from its file's raw `bytes`: only complete `\n`-terminated lines are
/// consumed so replay matches [`held::truncate_tail`], `sync::export`, `index`, and `tail`
/// byte-for-byte. Any corrupt committed line fails explicitly with `HistoryError::Corrupt` (P2-03).
pub(crate) fn read_bytes(
    id: &str,
    raw: &[u8],
    dir: Option<&Path>,
) -> Result<Session, HistoryError> {
    let corrupt = |why: String| HistoryError::Corrupt {
        id: id.to_string(),
        why,
    };
    let mut lines = held::complete_raw_lines(raw);
    let (_, first_bytes) = lines
        .next()
        .ok_or_else(|| corrupt("empty or unterminated session header".into()))?;
    let first_str = std::str::from_utf8(first_bytes)
        .map_err(|e| corrupt(format!("corrupt header UTF-8 at byte 0: {e}")))?;
    let mut session = begun(id, first_str)?;
    let (mut open, mut replay, mut saw_sequenced) = (None, Replay::default(), false);
    for (offset, line_bytes) in lines {
        let parsed = std::str::from_utf8(line_bytes)
            .map_err(|e| format!("corrupt WAL UTF-8 at byte {offset}: {e}"))
            .and_then(|text| {
                serde_json::from_str::<Line<'_>>(text)
                    .map_err(|e| format!("corrupt WAL JSON at byte {offset}: {e}"))
            });
        let line = match parsed {
            Ok(line) => line,
            // Legacy 0.18.0 files appended `\n` after truncated lines; skip unparseable lines
            // before the first sequenced WAL event, then enforce strict parsing (P2-B).
            Err(_) if !saw_sequenced => continue,
            Err(why) => return Err(corrupt(why)),
        };
        if line.seq() > 0 {
            saw_sequenced = true;
        }
        apply(&mut session, &mut open, &mut replay, dir, line)?;
    }
    normalize_tool_result_order(&mut session.conversation);
    for prior in &mut session.conversation_prior {
        normalize_tool_result_order(&mut prior.messages);
    }
    if let Some(dir) = dir {
        for msg in &mut session.conversation {
            blobs::hydrate(dir, msg);
        }
        for prior in &mut session.conversation_prior {
            for msg in &mut prior.messages {
                blobs::hydrate(dir, msg);
            }
        }
    }
    // `session.conversation` is already hydrated above; pass `None` so literals are never
    // unescaped/resolved a second time (P2-02).
    if let Some(in_flight) = open {
        finish_interrupted(&mut session, &mut replay, in_flight, None);
    }
    session.conversation_places = replay.places;
    session.conversation_next_place = replay.next_place;
    session.turn_places = replay.turn_places;
    Ok(session)
}

fn apply(
    session: &mut Session,
    open: &mut Option<OpenTask>,
    replay: &mut Replay,
    dir: Option<&Path>,
    line: Line<'_>,
) -> Result<(), HistoryError> {
    match line {
        Line::Session { .. } => {}
        Line::Turn(turn) => record_turn(session, replay, turn.into_owned(), None),
        Line::Title { seq, title, .. } => {
            bump(session, seq.unwrap_or(0));
            session.title = title.into_owned();
        }
        Line::TaskBegin { .. }
        | Line::StepStart { .. }
        | Line::StepEnd { .. }
        | Line::TaskEnd { .. } => apply_task_line(session, open, replay, dir, line),
        Line::Msg { seq, message } => {
            bump(session, seq);
            let next = replay
                .next_place
                .checked_add(1)
                .ok_or_else(|| HistoryError::Corrupt {
                    id: session.id.clone(),
                    why: "message place counter overflow".into(),
                })?;
            session.conversation.push(message.into_owned());
            replay.places.push(replay.next_place);
            replay.next_place = next;
        }
        Line::Snapshot {
            seq,
            messages,
            places,
            next_place,
            kind,
            upto,
            note_index,
        } => apply_snapshot(
            session,
            open,
            replay,
            SnapshotData {
                seq,
                messages: messages.into_owned(),
                places: places.into_owned(),
                next_place: next_place.unwrap_or(0),
                kind,
                upto,
                note_index,
            },
        ),
        Line::ActiveTurns {
            seq,
            indices,
            places,
        } => {
            bump(session, seq);
            session.active_turns = Some(indices);
            if !places.is_empty() {
                replay.turn_places = places;
            }
        }
        Line::Checkpoint { seq, goal, at } => {
            bump(session, seq);
            session.checkpoints.push(Checkpoint {
                goal: goal.into_owned(),
                at,
            });
        }
        Line::Rewound { seq, to } => apply_rewound(session, open, replay, dir, seq, to),
        Line::Config {
            seq,
            mode,
            lean,
            workspace,
        } => {
            bump(session, seq);
            if !mode.is_empty() {
                session.mode = mode.into_owned();
            }
            session.lean = lean;
            if !workspace.is_empty() {
                session.conversation_workspace = workspace.into_owned();
                if let Some(task) = open.as_mut() {
                    task.workspace.clone_from(&session.conversation_workspace);
                }
            }
        }
    }
    Ok(())
}

fn apply_task_line(
    session: &mut Session,
    open: &mut Option<OpenTask>,
    replay: &mut Replay,
    dir: Option<&Path>,
    line: Line<'_>,
) {
    if let Line::TaskBegin {
        seq,
        task_id,
        goal,
        at,
        ..
    } = line
    {
        apply_task_begin(
            session,
            open,
            replay,
            dir,
            (seq, task_id, goal.into_owned(), at),
        );
    } else if let Line::StepStart {
        seq,
        task_id,
        call_id,
        step,
    } = line
    {
        apply_step_start(
            session,
            open,
            seq,
            task_id,
            call_id.into_owned(),
            step.into_owned(),
        );
    } else if let Line::StepEnd {
        seq,
        task_id,
        call_id,
        ms,
        failed,
    } = line
    {
        apply_step_end(session, open, seq, task_id, &call_id, ms, failed);
    } else if let Line::TaskEnd {
        seq,
        task_id,
        status,
        answer,
        at,
    } = line
    {
        bump(session, seq);
        if let Some(task) = open.take_if(|t| t.task_id == task_id) {
            let start = task.start_place;
            let turn = task.finish(status.into_owned(), answer.into_owned(), at, false);
            record_turn(session, replay, turn, Some(start));
        }
    }
}

/// How a title's line begins, as [`Line`] is written: its tag first.
const TITLE: &[u8] = br#"{"type":"title""#;

/// What names the session in `file`, read no further than its title, which is made once and with
/// its first task. Only complete `\n`-terminated lines are considered committed.
pub(crate) fn named(file: &mut impl BufRead) -> io::Result<Named> {
    let mut named = Named::default();
    let mut line = Vec::new();
    while file.read_until(b'\n', &mut line)? > 0 {
        if !line.ends_with(b"\n") {
            break;
        }
        if named.goal.is_empty() || line.starts_with(TITLE) {
            match serde_json::from_slice(&line) {
                Ok(Line::Title { title, .. }) if !title.is_empty() => {
                    named.title = title.into_owned();
                    break;
                }
                Ok(Line::Turn(turn)) if named.goal.is_empty() => {
                    named.goal = turn.into_owned().goal;
                }
                Ok(Line::TaskBegin { goal, .. }) if named.goal.is_empty() => {
                    named.goal = goal.into_owned();
                }
                _ => {}
            }
        }
        line.clear();
    }
    Ok(named)
}
