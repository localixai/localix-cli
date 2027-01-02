//! Deterministic delta export and conflict-free apply for WAL sessions: validates every line and
//! blob reference before mutation, reserves and locks the session before inspecting or writing
//! blobs, supports linear title/task sync and idempotent partial-delivery suffix append, and
//! materializes verified deterministic conflict forks.

mod hash;
mod write;

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use contracts::history::HistoryError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use self::hash::{Validated, collect_line_hashes, validate_delta};
use self::write::{
    append_lines, create_atomic, fork_diverged, hash_lines, hashed_in_base, hex_digest,
    inspect_local, prefix_hash_at,
};
use crate::journal::{self, Line, parse_committed_line};
use crate::{Sessions, blobs, held};

/// A portable, self-contained slice of a session WAL log after `from_seq`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    pub session_id: String,
    pub from_seq: u64,
    pub to_seq: u64,
    /// Complete WAL JSONL lines with sequence numbers in `(from_seq..=to_seq]` (including the
    /// session header when `from_seq == 0`).
    pub lines: Vec<String>,
    /// Content-addressed blobs referenced by `lines` (`sha256_hex -> payload`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blobs: BTreeMap<String, String>,
    /// SHA-256 hex digest of the canonical prefix through `from_seq`, for divergence detection.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base_hash: String,
}

/// Result of applying a [`Delta`] to a local session store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncOutcome {
    /// Local session already contains everything in the delta.
    UpToDate,
    /// Delta applied cleanly by creating or fast-forwarding `session_id`.
    Appended { session_id: String, to_seq: u64 },
    /// Local and remote histories diverged: remote branch materialized as a new forked session.
    Forked {
        original: String,
        forked: String,
        to_seq: u64,
    },
}

/// Export all complete WAL lines with `seq > after_seq` (plus the header when `after_seq == 0`)
/// along with all content-addressed blobs structurally referenced by them. Rejects corrupt
/// committed lines and cursors beyond the local tip (P1-03, P2-03).
pub(crate) fn export(sessions: &Sessions, id: &str, after_seq: u64) -> Result<Delta, HistoryError> {
    let path = sessions.safe_file(id)?;
    let raw = std::fs::read(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            HistoryError::NotFound(id.to_string())
        } else {
            HistoryError::Unreadable {
                id: id.to_string(),
                why: error.to_string(),
            }
        }
    })?;
    let mut base = Sha256::new();
    let mut lines = Vec::new();
    let mut tip_seq = 0u64;
    let mut to_seq = after_seq;
    let mut blob_map = BTreeMap::new();
    let mut refs = Vec::new();
    let mut saw_sequenced = false;
    for (idx, (offset, bytes)) in held::complete_raw_lines(&raw).enumerate() {
        let Some((line, parsed)) =
            parse_committed_line(id, offset, bytes, idx == 0, &mut saw_sequenced)?
        else {
            continue;
        };
        let seq = parsed.seq();
        tip_seq = tip_seq.max(seq);
        let include = match (&parsed, after_seq) {
            (Line::Session { .. }, 0) => true,
            (Line::Session { .. }, _) => false,
            _ => seq > after_seq || (after_seq == 0 && seq == 0),
        };
        if hashed_in_base(&parsed, seq, after_seq) {
            base.update(line.as_bytes());
            base.update(b"\n");
        }
        if include {
            to_seq = to_seq.max(seq);
            refs.clear();
            collect_line_hashes(&parsed, &mut refs);
            for hash in &refs {
                if !blob_map.contains_key(hash) {
                    let payload = blobs::read_blob(&sessions.dir, hash).ok_or_else(|| {
                        HistoryError::Corrupt {
                            id: id.to_string(),
                            why: format!("referenced blob {hash} is missing or corrupt"),
                        }
                    })?;
                    blob_map.insert(hash.clone(), payload);
                }
            }
            lines.push(line.to_string());
        }
    }
    if after_seq > tip_seq {
        return Err(HistoryError::Write(format!(
            "after_seq {after_seq} exceeds journal tip {tip_seq}"
        )));
    }
    Ok(Delta {
        session_id: id.to_string(),
        from_seq: after_seq,
        to_seq,
        lines,
        blobs: blob_map,
        base_hash: if after_seq == 0 {
            String::new()
        } else {
            hex_digest(base)
        },
    })
}

/// Apply `delta` to `sessions`: validate everything up front, reserve the session path in-process
/// before touching disk (preventing races with lazy writers, P1-04A), defer blob storage until
/// validation and lock checks succeed (P1-03), fast-forward across sequenced titles cleanly
/// (P1-02), and materialize verified conflict forks on true divergence.
pub(crate) fn apply(sessions: &Sessions, delta: &Delta) -> Result<SyncOutcome, HistoryError> {
    let path = sessions.safe_file(&delta.session_id)?;
    let validated = validate_delta(&sessions.dir, delta)?;
    let _local = journal::reserve_local(&path, &delta.session_id)?;
    held::private_dir(&sessions.dir).map_err(|e| HistoryError::Write(e.to_string()))?;
    if !path.exists() {
        if delta.from_seq != 0 {
            return Err(HistoryError::NotFound(delta.session_id.clone()));
        }
        if delta.lines.is_empty() {
            return Ok(SyncOutcome::UpToDate);
        }
        store_blobs(&sessions.dir, &delta.blobs)?;
        if create_atomic(&sessions.dir, &path, &delta.session_id, &delta.lines)? {
            return Ok(SyncOutcome::Appended {
                session_id: delta.session_id.clone(),
                to_seq: delta.to_seq,
            });
        }
    }
    apply_locked(sessions, &path, delta, &validated)
}

fn store_blobs(dir: &Path, map: &BTreeMap<String, String>) -> Result<(), HistoryError> {
    for payload in map.values() {
        blobs::store(dir, payload.as_bytes()).map_err(|e| HistoryError::Write(e.to_string()))?;
    }
    Ok(())
}

/// Filter duplicate or stale `Line::Title` entries using deterministic LWW on `(origin_seq, title)`
/// so concurrent renames converge in one exchange without rollback or ping-pong, and re-sequence
/// winning titles whose `seq <= floor_seq` while preserving `origin_seq` (P2-E, P2-2).
fn prepare_append(
    lines: &[String],
    local: &write::LocalState,
    titles_only: bool,
) -> Result<Vec<String>, HistoryError> {
    let mut out = Vec::new();
    let mut floor_seq = local.max_seq;
    let mut best_title = local.best_title.clone();
    let mut current_title = local.last_title.clone();
    let mut seen = local.title_seqs.clone();
    for line in lines {
        match serde_json::from_str::<Line<'_>>(line) {
            Ok(Line::Title {
                seq,
                title,
                origin_seq,
            }) => {
                let logical = origin_seq.or(seq).unwrap_or(0);
                let key = (logical, title.to_string());
                if seen.contains(&key) {
                    continue;
                }
                if logical > 0 {
                    if key <= best_title {
                        continue;
                    }
                    best_title = key.clone();
                } else if title.as_ref() == current_title {
                    continue;
                }
                seen.insert(key);
                current_title = title.to_string();
                let next_seq = match seq {
                    None if floor_seq == 0 => None,
                    Some(s) if s > floor_seq => Some(s),
                    _ => Some(floor_seq.saturating_add(1)),
                };
                floor_seq = floor_seq.max(next_seq.unwrap_or(0));
                if next_seq == seq {
                    out.push(line.clone());
                } else {
                    let updated = Line::Title {
                        seq: next_seq,
                        title,
                        origin_seq: (logical > 0).then_some(logical),
                    };
                    let encoded = serde_json::to_string(&updated)
                        .map_err(|e| HistoryError::Write(e.to_string()))?;
                    out.push(encoded);
                }
            }
            Ok(parsed) if !titles_only => {
                floor_seq = floor_seq.max(parsed.seq());
                out.push(line.clone());
            }
            Ok(_) => {}
            Err(_) if !titles_only => out.push(line.clone()),
            Err(_) => {}
        }
    }
    Ok(out)
}

fn append_unseen_titles(
    file: &mut std::fs::File,
    delta: &Delta,
    local: &write::LocalState,
) -> Result<SyncOutcome, HistoryError> {
    let unseen = prepare_append(&delta.lines, local, true)?;
    if unseen.is_empty() {
        return Ok(SyncOutcome::UpToDate);
    }
    append_lines(file, &unseen, false)?;
    Ok(SyncOutcome::Appended {
        session_id: delta.session_id.clone(),
        to_seq: delta.to_seq,
    })
}

fn apply_locked(
    sessions: &Sessions,
    path: &Path,
    delta: &Delta,
    validated: &Validated,
) -> Result<SyncOutcome, HistoryError> {
    let mut file = held::open_journal(path, false)
        .map_err(|e| HistoryError::Write(e.to_string()))?
        .ok_or_else(|| HistoryError::Held(delta.session_id.clone()))?;
    held::truncate_tail(&file).map_err(|e| HistoryError::Write(e.to_string()))?;
    let mut existing = Vec::new();
    file.seek(SeekFrom::Start(0))
        .and_then(|_| std::io::BufReader::new(&file).read_to_end(&mut existing))
        .map_err(|error| HistoryError::Unreadable {
            id: delta.session_id.clone(),
            why: error.to_string(),
        })?;
    let local = inspect_local(&delta.session_id, &existing, delta.from_seq)?;
    if delta.from_seq > 0 && local.prefix_hash != delta.base_hash {
        return Err(HistoryError::Write(
            "delta base hash mismatch: export a full delta from seq 0 to fork".into(),
        ));
    }
    if delta.lines.is_empty() {
        return Ok(SyncOutcome::UpToDate);
    }
    if validated.title_only {
        return append_unseen_titles(&mut file, delta, &local);
    }
    let compare_prefix: &[String] = match delta.from_seq {
        0 => &[],
        _ => &local.prefix_lines,
    };
    let header_ok = delta.from_seq > 0
        || local.local_header.is_none()
        || local.local_header == validated.header;
    if local.local_header.is_some() && local.history_seq >= validated.history_to_seq {
        let local_to = prefix_hash_at(&delta.session_id, &existing, validated.history_to_seq)?;
        if local_to == hash_lines(compare_prefix, &delta.lines) {
            return append_unseen_titles(&mut file, delta, &local);
        }
    }
    // `local.prefix_hash == delta.base_hash` already matched above, so any local history at or
    // before `delta.from_seq` (even if `local.max_seq < delta.from_seq` after skipping a
    // re-sequenced remote Title) is linearly at base (P2-2).
    let at_base = local.history_seq <= delta.from_seq;
    if header_ok && at_base && (delta.from_seq > 0 || local.non_header == 0) {
        store_blobs(&sessions.dir, &delta.blobs)?;
        let to_append = prepare_append(&delta.lines, &local, false)?;
        append_lines(&mut file, &to_append, local.local_header.is_some())?;
        return Ok(SyncOutcome::Appended {
            session_id: delta.session_id.clone(),
            to_seq: delta.to_seq,
        });
    }
    if header_ok
        && local.history_seq > delta.from_seq
        && local.history_seq < validated.history_to_seq
    {
        let (prefix_part, raw_suffix) = split_partial(&delta.lines, local.history_seq);
        let suffix_part = prepare_append(&raw_suffix, &local, false)?;
        let local_tip = prefix_hash_at(&delta.session_id, &existing, local.history_seq)?;
        if local_tip == hash_lines(compare_prefix, &prefix_part) && !suffix_part.is_empty() {
            store_blobs(&sessions.dir, &delta.blobs)?;
            append_lines(&mut file, &suffix_part, local.local_header.is_some())?;
            return Ok(SyncOutcome::Appended {
                session_id: delta.session_id.clone(),
                to_seq: delta.to_seq,
            });
        }
    }
    store_blobs(&sessions.dir, &delta.blobs)?;
    fork_diverged(sessions, delta, compare_prefix)
}

fn split_partial(lines: &[String], local_history_seq: u64) -> (Vec<String>, Vec<String>) {
    let mut prefix = Vec::new();
    let mut suffix = Vec::new();
    for line in lines {
        match serde_json::from_str::<Line<'_>>(line) {
            Ok(Line::Title { .. }) => suffix.push(line.clone()),
            Ok(parsed) if parsed.seq() <= local_history_seq => prefix.push(line.clone()),
            Ok(_) | Err(_) => suffix.push(line.clone()),
        }
    }
    (prefix, suffix)
}
