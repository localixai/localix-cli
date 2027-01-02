//! Atomic file creation, buffered append with rollback, canonical prefix hashing, local WAL
//! inspection, and deterministic conflict fork materialization for WAL delta sync (`sync.rs`).

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use contracts::history::HistoryError;
use sha2::{Digest, Sha256};

use super::{Delta, SyncOutcome};
use crate::journal::{Line, parse_committed_line};
use crate::{Sessions, held};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Summary of the local WAL file read under the writer lock.
pub(super) struct LocalState {
    pub(super) history_seq: u64,
    pub(super) max_seq: u64,
    pub(super) non_header: usize,
    pub(super) prefix_hash: String,
    pub(super) prefix_lines: Vec<String>,
    pub(super) local_header: Option<String>,
    pub(super) last_title: String,
    /// Winning LWW `(logical_seq, title)` seen locally (for sequenced title convergence, P2-2).
    pub(super) best_title: (u64, String),
    /// All `(logical_seq, title)` pairs already seen locally (using `origin_seq.or(seq)`).
    pub(super) title_seqs: HashSet<(u64, String)>,
}

/// Title metadata is excluded from base/prefix hashes so renaming a session after a sync never
/// triggers a false divergence fork.
pub(super) fn hashed_in_base(parsed: &Line<'_>, seq: u64, upto: u64) -> bool {
    !matches!(parsed, Line::Title { .. })
        && seq <= upto
        && (upto > 0 || matches!(parsed, Line::Session { .. }))
}

pub(super) fn inspect_local(id: &str, raw: &[u8], upto: u64) -> Result<LocalState, HistoryError> {
    let (mut history_seq, mut max_seq, mut non_header) = (0u64, 0u64, 0usize);
    let (mut base, mut prefix_lines) = (Sha256::new(), Vec::new());
    let (mut local_header, mut last_title) = (None, String::new());
    let (mut best_title, mut title_seqs) = ((0u64, String::new()), HashSet::new());
    let mut saw_sequenced = false;
    for (idx, (offset, bytes)) in held::complete_raw_lines(raw).enumerate() {
        let Some((line, parsed)) =
            parse_committed_line(id, offset, bytes, idx == 0, &mut saw_sequenced)?
        else {
            continue;
        };
        let seq = parsed.seq();
        max_seq = max_seq.max(seq);
        if let Line::Title {
            seq: tseq,
            title,
            origin_seq,
        } = &parsed
        {
            let logical = origin_seq.or(*tseq).unwrap_or(0);
            let key = (logical, title.to_string());
            if logical > 0 && key > best_title {
                best_title = key.clone();
            }
            title_seqs.insert(key);
            if !title.is_empty() {
                last_title = title.to_string();
            }
            continue;
        }
        if matches!(parsed, Line::Session { .. }) {
            local_header = Some(line.to_string());
        } else {
            non_header += 1;
            history_seq = history_seq.max(seq);
        }
        if hashed_in_base(&parsed, seq, upto) {
            base.update(line.as_bytes());
            base.update(b"\n");
            prefix_lines.push(line.to_string());
        }
    }
    Ok(LocalState {
        history_seq,
        max_seq,
        non_header,
        prefix_hash: hex_digest(base),
        prefix_lines,
        local_header,
        last_title,
        best_title,
        title_seqs,
    })
}

pub(super) fn prefix_hash_at(id: &str, raw: &[u8], upto: u64) -> Result<String, HistoryError> {
    let mut hasher = Sha256::new();
    let mut saw_sequenced = false;
    for (idx, (offset, bytes)) in held::complete_raw_lines(raw).enumerate() {
        let Some((line, parsed)) =
            parse_committed_line(id, offset, bytes, idx == 0, &mut saw_sequenced)?
        else {
            continue;
        };
        if !matches!(parsed, Line::Title { .. }) && parsed.seq() <= upto {
            hasher.update(line.as_bytes());
            hasher.update(b"\n");
        }
    }
    Ok(hex_digest(hasher))
}

pub(super) fn hash_lines(prefix: &[String], delta: &[String]) -> String {
    let mut hasher = Sha256::new();
    let has_header = prefix.iter().any(|l| {
        matches!(
            serde_json::from_str::<Line<'_>>(l),
            Ok(Line::Session { .. })
        )
    });
    for line in prefix {
        if !matches!(
            serde_json::from_str::<Line<'_>>(line),
            Ok(Line::Title { .. })
        ) {
            hasher.update(line.as_bytes());
            hasher.update(b"\n");
        }
    }
    for line in delta {
        let parsed = serde_json::from_str::<Line<'_>>(line);
        if matches!(parsed, Ok(Line::Title { .. }))
            || (has_header && matches!(parsed, Ok(Line::Session { .. })))
        {
            continue;
        }
        hasher.update(line.as_bytes());
        hasher.update(b"\n");
    }
    hex_digest(hasher)
}

pub(super) fn hex_digest(hasher: Sha256) -> String {
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for byte in hasher.finalize() {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Publish a brand-new session file atomically via temp file + `sync_data()` + `hard_link` (never
/// overwriting a file created concurrently and never falling back to a non-atomic public write,
/// P1-04C); returns `Ok(false)` if `path` already exists.
pub(super) fn create_atomic(
    dir: &Path,
    path: &Path,
    id: &str,
    lines: &[String],
) -> Result<bool, HistoryError> {
    let buf = joined_bytes(lines, false);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{id}.{}.{seq}.tmp", std::process::id()));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let wrote = opts.open(&tmp).and_then(|mut file| {
        file.write_all(&buf)?;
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
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(HistoryError::Write(error.to_string())),
    }
}

/// Append `lines` (skipping `Line::Session` only when `skip_header` is true) in one buffered
/// `write_all` + `sync_data`, rolling back to `before` on failure (P1-03, P2-04).
pub(super) fn append_lines(
    file: &mut File,
    lines: &[String],
    skip_header: bool,
) -> Result<(), HistoryError> {
    let buf = joined_bytes(lines, skip_header);
    if buf.is_empty() {
        return Ok(());
    }
    let before = file
        .metadata()
        .map_err(|e| HistoryError::Write(e.to_string()))?
        .len();
    #[cfg(windows)]
    {
        use std::io::{Seek, SeekFrom};
        file.seek(SeekFrom::End(0))
            .map_err(|e| HistoryError::Write(e.to_string()))?;
    }
    if let Err(error) = file.write_all(&buf).and_then(|()| held::sync_file(file)) {
        if let Err(rollback) = file.set_len(before) {
            return Err(HistoryError::Write(format!(
                "{error} (and rollback to {before} bytes failed: {rollback})"
            )));
        }
        return Err(HistoryError::Write(error.to_string()));
    }
    Ok(())
}

fn joined_bytes(lines: &[String], skip_header: bool) -> Vec<u8> {
    let mut buf = Vec::new();
    for line in lines {
        if skip_header
            && matches!(
                serde_json::from_str::<Line<'_>>(line),
                Ok(Line::Session { .. })
            )
        {
            continue;
        }
        buf.extend_from_slice(line.as_bytes());
        buf.push(b'\n');
    }
    buf
}

pub(super) fn fork_diverged(
    sessions: &Sessions,
    delta: &Delta,
    prefix_lines: &[String],
) -> Result<SyncOutcome, HistoryError> {
    let tip_hash = hash_lines(prefix_lines, &delta.lines);
    let short = tip_hash.get(..12).unwrap_or(&tip_hash);
    let forked_id = format!("{}-sync-{short}", delta.session_id);
    let forked_path = sessions.safe_file(&forked_id)?;
    let rewritten = rewrite_for_fork(&forked_id, &delta.session_id, prefix_lines, &delta.lines)?;
    let expected = hash_lines(&[], &rewritten);
    if forked_path.exists() || !create_atomic(&sessions.dir, &forked_path, &forked_id, &rewritten)?
    {
        let raw = std::fs::read(&forked_path).map_err(|error| HistoryError::Unreadable {
            id: forked_id.clone(),
            why: error.to_string(),
        })?;
        // Compare only the prefix through `delta.to_seq` so continuing a conflict fork locally
        // keeps redelivery of the original diverging delta idempotent (P2-E).
        if prefix_hash_at(&forked_id, &raw, delta.to_seq)? != expected {
            return Err(HistoryError::Held(forked_id));
        }
    }
    Ok(SyncOutcome::Forked {
        original: delta.session_id.clone(),
        forked: forked_id,
        to_seq: delta.to_seq,
    })
}

fn rewrite_for_fork(
    forked_id: &str,
    original_id: &str,
    prefix_lines: &[String],
    delta_lines: &[String],
) -> Result<Vec<String>, HistoryError> {
    let mut out = Vec::new();
    let mut wrote_header = false;
    for line in prefix_lines.iter().chain(delta_lines) {
        let rewritten = match serde_json::from_str::<Line<'_>>(line) {
            Ok(Line::Session {
                created,
                workspace,
                turns_workspace,
                parent,
                name,
                ..
            }) => {
                if wrote_header {
                    continue;
                }
                wrote_header = true;
                let header = Line::Session {
                    id: forked_id.to_string(),
                    created,
                    workspace,
                    turns_workspace,
                    parent,
                    forked_from: Some(original_id.to_string()),
                    name,
                };
                serde_json::to_string(&header).map_err(|e| HistoryError::Write(e.to_string()))?
            }
            Ok(_) | Err(_) => line.clone(),
        };
        out.push(rewritten);
    }
    Ok(out)
}
