//! Unified atomic materialization of forked sessions (`Sessions::fork` and live `/fork`): writes
//! the header, turns, active turn branch, title, checkpoints, config, pre-compaction prior
//! snapshots (with exact `upto` and `note_index`), and active conversation snapshot in one buffered
//! temp file, syncs once, and publishes atomically without ever overwriting an existing session.

use std::borrow::Cow;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use contracts::chat::Message;
use contracts::history::{HistoryError, Session, SnapshotKind};

use crate::journal::Line;
use crate::{Sessions, blobs, held};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Materialize `forked` into `sessions.dir` atomically with a single `sync_data()` and parent
/// directory sync, never overwriting an existing session file (P1-04).
pub(crate) fn write(sessions: &Sessions, mut forked: Session) -> Result<Session, HistoryError> {
    let path = sessions.safe_file(&forked.id)?;
    let _guard = crate::journal::reserve_local(&path, &forked.id)?;
    held::private_dir(&sessions.dir).map_err(|e| HistoryError::Write(e.to_string()))?;
    let (buf, seq) = encode_fork(&sessions.dir, &forked)?;
    publish_exclusive(&sessions.dir, &path, &forked.id, &buf)?;
    forked.seq = seq;
    Ok(forked)
}

struct EncodedPrior<'a> {
    msgs: Vec<Message>,
    places: &'a [usize],
    next_place: usize,
    upto: usize,
    note_index: Option<usize>,
}

fn encode_fork(dir: &Path, forked: &Session) -> Result<(Vec<u8>, u64), HistoryError> {
    let mut buf = Vec::new();
    push_line(
        &mut buf,
        &Line::Session {
            id: forked.id.clone(),
            created: forked.created,
            workspace: forked.workspace.clone(),
            turns_workspace: forked.turns_workspace.clone(),
            parent: forked.parent.clone(),
            forked_from: forked.forked_from.clone(),
            name: forked.name.clone(),
        },
    )?;
    for turn in &forked.turns {
        push_line(&mut buf, &Line::Turn(Cow::Borrowed(turn)))?;
    }
    let mut seq = 0u64;
    if forked.active_turns.is_some() || !forked.turn_places.is_empty() {
        let indices = forked
            .active_turns
            .clone()
            .unwrap_or_else(|| (0..forked.turns.len()).collect());
        seq += 1;
        push_line(
            &mut buf,
            &Line::ActiveTurns {
                seq,
                indices,
                places: forked.turn_places.clone(),
            },
        )?;
    }
    if !forked.title.is_empty() {
        seq += 1;
        push_line(
            &mut buf,
            &Line::Title {
                seq: Some(seq),
                title: Cow::Borrowed(&forked.title),
                origin_seq: None,
            },
        )?;
    }
    for cp in &forked.checkpoints {
        seq += 1;
        push_line(
            &mut buf,
            &Line::Checkpoint {
                seq,
                goal: Cow::Borrowed(&cp.goal),
                at: cp.at,
            },
        )?;
    }
    if !forked.mode.is_empty() || forked.lean || !forked.conversation_workspace.is_empty() {
        seq += 1;
        push_line(
            &mut buf,
            &Line::Config {
                seq,
                mode: Cow::Borrowed(&forked.mode),
                lean: forked.lean,
                workspace: Cow::Borrowed(&forked.conversation_workspace),
            },
        )?;
    }
    encode_snapshots(dir, forked, &mut buf, &mut seq)?;
    Ok((buf, seq))
}

fn encode_snapshots(
    dir: &Path,
    forked: &Session,
    buf: &mut Vec<u8>,
    seq: &mut u64,
) -> Result<(), HistoryError> {
    let prior_ext: Vec<EncodedPrior<'_>> = forked
        .conversation_prior
        .iter()
        .map(|p| EncodedPrior {
            msgs: p
                .messages
                .iter()
                .map(|m| blobs::externalize(dir, m))
                .collect(),
            places: p.places.as_slice(),
            next_place: p.next_place,
            upto: p.upto,
            note_index: p.note_index,
        })
        .collect();
    let conv_ext: Vec<Message> = forked
        .conversation
        .iter()
        .map(|m| blobs::externalize(dir, m))
        .collect();
    for (idx, prior) in prior_ext.iter().enumerate() {
        let (kind, prev_upto) = match idx.checked_sub(1) {
            None => (SnapshotKind::Recovery, None),
            Some(i) => (SnapshotKind::Compaction, Some(prior_ext[i].upto)),
        };
        *seq += 1;
        push_line(
            buf,
            &Line::Snapshot {
                seq: *seq,
                messages: Cow::Borrowed(&prior.msgs),
                places: Cow::Borrowed(prior.places),
                next_place: (prior.next_place > 0).then_some(prior.next_place),
                kind: Some(kind),
                upto: prev_upto,
                note_index: prior.note_index,
            },
        )?;
    }
    if !conv_ext.is_empty() {
        let (kind, last_upto) = match prior_ext.last() {
            None => (SnapshotKind::Recovery, None),
            Some(p) => (SnapshotKind::Compaction, Some(p.upto)),
        };
        *seq += 1;
        push_line(
            buf,
            &Line::Snapshot {
                seq: *seq,
                messages: Cow::Borrowed(&conv_ext),
                places: Cow::Borrowed(&forked.conversation_places),
                next_place: (forked.conversation_next_place > 0)
                    .then_some(forked.conversation_next_place),
                kind: Some(kind),
                upto: last_upto,
                note_index: forked.conversation_note,
            },
        )?;
    }
    Ok(())
}

/// Publish `buf` to `path` atomically without replacing any existing file: temp + `sync_data()` +
/// `hard_link` (returning `HistoryError::Held` if `path` already exists).
fn publish_exclusive(dir: &Path, path: &Path, id: &str, buf: &[u8]) -> Result<(), HistoryError> {
    let tmp_id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{id}.{}.{tmp_id}.tmp", std::process::id()));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let wrote = opts.open(&tmp).and_then(|mut file| {
        file.write_all(buf)?;
        held::sync_file(&file)
    });
    if let Err(error) = wrote {
        let _ = std::fs::remove_file(&tmp);
        return Err(HistoryError::Write(error.to_string()));
    }
    let linked = std::fs::hard_link(&tmp, path);
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => {
            held::sync_dir(dir).map_err(|e| HistoryError::Write(e.to_string()))?;
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(HistoryError::Held(id.to_string()))
        }
        Err(error) => Err(HistoryError::Write(error.to_string())),
    }
}

fn push_line(buf: &mut Vec<u8>, line: &Line<'_>) -> Result<(), HistoryError> {
    let text = line
        .written()
        .map_err(|e| HistoryError::Write(e.to_string()))?;
    buf.extend_from_slice(text.as_bytes());
    buf.push(b'\n');
    Ok(())
}
