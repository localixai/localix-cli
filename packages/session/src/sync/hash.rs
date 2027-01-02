//! Structural delta validation, sequence-number monotonicity, snapshot coordinate verification,
//! and blob integrity/reference checks for WAL delta sync (`sync.rs`).

use std::collections::BTreeMap;
use std::path::Path;

use contracts::history::HistoryError;

use super::Delta;
use crate::blobs;
use crate::journal::Line;

/// Validated metadata extracted from a [`Delta`] before touching storage.
pub(super) struct Validated {
    /// Highest sequence number among non-title history lines in `delta.lines`.
    pub(super) history_to_seq: u64,
    /// Whether `delta.lines` contains only `Line::Title` metadata lines (and no history events).
    pub(super) title_only: bool,
    /// Exact raw `Line::Session` header line carried by a `from_seq == 0` delta, if any.
    pub(super) header: Option<String>,
}

/// Validate `delta` structurally and verify every blob hash (both provided and referenced) before
/// any storage mutation occurs (P1-03).
pub(super) fn validate_delta(dir: &Path, delta: &Delta) -> Result<Validated, HistoryError> {
    if delta.to_seq < delta.from_seq {
        return Err(HistoryError::Write(
            "delta to_seq is smaller than from_seq".into(),
        ));
    }
    if delta.lines.is_empty() && delta.to_seq != delta.from_seq {
        return Err(HistoryError::Write(
            "empty delta must have to_seq == from_seq".into(),
        ));
    }
    if delta.from_seq > 0 && !blobs::valid_hash(&delta.base_hash) {
        return Err(HistoryError::Write(
            "delta with from_seq > 0 requires a valid SHA-256 base_hash".into(),
        ));
    }
    for (hash, payload) in &delta.blobs {
        if !blobs::valid_hash(hash) || blobs::sha256_hex(payload.as_bytes()) != *hash {
            return Err(HistoryError::Write(format!(
                "delta blob integrity check failed for {hash}"
            )));
        }
    }
    let mut state = LineScan::new(delta.from_seq);
    for (idx, raw) in delta.lines.iter().enumerate() {
        state.scan(delta, idx, raw)?;
    }
    if !delta.lines.is_empty() && state.max_seq != delta.to_seq {
        return Err(HistoryError::Write(format!(
            "delta to_seq {} does not match highest line sequence {}",
            delta.to_seq, state.max_seq
        )));
    }
    check_referenced_blobs(dir, &delta.blobs, &state.referenced)?;
    let title_only = !delta.lines.is_empty() && !state.saw_history && state.header.is_none();
    Ok(Validated {
        history_to_seq: state.history_to_seq,
        title_only,
        header: state.header,
    })
}

struct LineScan {
    header: Option<String>,
    prev_history_seq: u64,
    prev_title_seq: u64,
    history_to_seq: u64,
    max_seq: u64,
    saw_history: bool,
    referenced: Vec<String>,
}

impl LineScan {
    fn new(from_seq: u64) -> Self {
        Self {
            header: None,
            prev_history_seq: from_seq,
            prev_title_seq: from_seq,
            history_to_seq: from_seq,
            max_seq: from_seq,
            saw_history: false,
            referenced: Vec::new(),
        }
    }

    fn scan(&mut self, delta: &Delta, idx: usize, raw: &str) -> Result<(), HistoryError> {
        if raw.contains(['\n', '\r']) {
            return Err(HistoryError::Write(
                "delta line contains embedded newline".into(),
            ));
        }
        let parsed: Line<'_> = serde_json::from_str(raw)
            .map_err(|error| HistoryError::Write(format!("invalid delta line {idx}: {error}")))?;
        match &parsed {
            Line::Session { id, .. } => {
                if delta.from_seq != 0 || idx != 0 {
                    return Err(HistoryError::Write(
                        "unexpected session header inside delta".into(),
                    ));
                }
                if id != &delta.session_id {
                    return Err(HistoryError::Write(format!(
                        "delta header id '{id}' does not match session_id '{}'",
                        delta.session_id
                    )));
                }
                self.header = Some(raw.to_string());
            }
            Line::Title { seq, .. } => self.scan_title(delta, *seq)?,
            Line::Turn(_) => {
                if delta.from_seq != 0 || self.header.is_none() {
                    return Err(HistoryError::Write(
                        "legacy turn line is only valid in a full delta starting with a header"
                            .into(),
                    ));
                }
                self.saw_history = true;
            }
            Line::TaskBegin { .. }
            | Line::StepStart { .. }
            | Line::StepEnd { .. }
            | Line::TaskEnd { .. }
            | Line::Msg { .. }
            | Line::Snapshot { .. }
            | Line::ActiveTurns { .. }
            | Line::Checkpoint { .. }
            | Line::Rewound { .. }
            | Line::Config { .. } => self.scan_event(delta, idx, &parsed)?,
        }
        Ok(())
    }

    fn scan_title(&mut self, delta: &Delta, seq: Option<u64>) -> Result<(), HistoryError> {
        if delta.from_seq == 0 && self.header.is_none() {
            return Err(HistoryError::Write(
                "delta from seq 0 must start with a session header".into(),
            ));
        }
        match seq {
            Some(s) => {
                if s <= self.prev_title_seq || s <= self.prev_history_seq || s > delta.to_seq {
                    return Err(HistoryError::Write(format!(
                        "delta title sequence {s} out of order (after {}/{}, max {})",
                        self.prev_title_seq, self.prev_history_seq, delta.to_seq
                    )));
                }
                self.prev_title_seq = s;
                self.max_seq = self.max_seq.max(s);
            }
            None if delta.from_seq > 0 => {
                return Err(HistoryError::Write(
                    "incremental delta cannot contain unsequenced legacy title".into(),
                ));
            }
            None => {}
        }
        Ok(())
    }

    fn scan_event(
        &mut self,
        delta: &Delta,
        idx: usize,
        parsed: &Line<'_>,
    ) -> Result<(), HistoryError> {
        if delta.from_seq == 0 && self.header.is_none() {
            return Err(HistoryError::Write(
                "delta from seq 0 must start with a session header".into(),
            ));
        }
        let s = parsed.seq();
        if s == 0 || s <= self.prev_history_seq || s > delta.to_seq {
            return Err(HistoryError::Write(format!(
                "delta line {idx} sequence {s} out of order (after {}, max {})",
                self.prev_history_seq, delta.to_seq
            )));
        }
        if let Line::Snapshot {
            messages,
            places,
            next_place,
            ..
        } = parsed
            && !places.is_empty()
        {
            let ok_len = places.len() == messages.len();
            // Compaction notes (`Messages::set_note`) legitimately share a neighbor's place (P1-B).
            let monotonic = places.windows(2).all(|w| w[0] <= w[1]);
            let floor = places.last().map_or(0, |&p| p.saturating_add(1));
            let ok_next = next_place.is_none_or(|np| np >= floor);
            if !ok_len || !monotonic || !ok_next {
                return Err(HistoryError::Write(format!(
                    "delta line {idx} has invalid snapshot place coordinates"
                )));
            }
        }
        self.prev_history_seq = s;
        self.saw_history = true;
        self.history_to_seq = self.history_to_seq.max(s);
        self.max_seq = self.max_seq.max(s);
        collect_line_hashes(parsed, &mut self.referenced);
        Ok(())
    }
}

/// Collect all valid 64-hex blob hashes referenced structurally by message fields in `line`.
pub(super) fn collect_line_hashes(line: &Line<'_>, out: &mut Vec<String>) {
    match line {
        Line::Msg { message, .. } => blobs::collect_message_hashes(message, out),
        Line::Snapshot { messages, .. } => {
            for message in messages.iter() {
                blobs::collect_message_hashes(message, out);
            }
        }
        Line::Session { .. }
        | Line::Turn(_)
        | Line::Title { .. }
        | Line::TaskBegin { .. }
        | Line::StepStart { .. }
        | Line::StepEnd { .. }
        | Line::TaskEnd { .. }
        | Line::ActiveTurns { .. }
        | Line::Checkpoint { .. }
        | Line::Rewound { .. }
        | Line::Config { .. } => {}
    }
}

fn check_referenced_blobs(
    dir: &Path,
    provided: &BTreeMap<String, String>,
    referenced: &[String],
) -> Result<(), HistoryError> {
    for hash in referenced {
        if !provided.contains_key(hash) && blobs::read_blob(dir, hash).is_none() {
            return Err(HistoryError::Write(format!(
                "delta references missing blob {hash}"
            )));
        }
    }
    Ok(())
}
