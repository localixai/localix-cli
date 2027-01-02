//! Low-level WAL file opening, header materialization, and partial-write rollback (`journal.rs`).

use std::borrow::Cow;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use contracts::history::{HistoryError, Session};

use super::Line;
use crate::held;

/// In-process reservation guard preventing a lazy [`super::Journal`] and [`crate::sync::apply`] in
/// the same process from racing on the same session path (P1-04).
pub(crate) struct LocalReservation(PathBuf);

impl Drop for LocalReservation {
    fn drop(&mut self) {
        release(&self.0);
    }
}

fn local_held() -> &'static Mutex<HashSet<PathBuf>> {
    static HELD: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    HELD.get_or_init(Mutex::default)
}

pub(super) fn reserve_key(path: &Path, id: &str) -> Result<(), HistoryError> {
    let inserted = local_held()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(path.to_path_buf());
    inserted
        .then_some(())
        .ok_or_else(|| HistoryError::Held(id.to_string()))
}

pub(crate) fn reserve_local(path: &Path, id: &str) -> Result<LocalReservation, HistoryError> {
    reserve_key(path, id)?;
    Ok(LocalReservation(path.to_path_buf()))
}

pub(crate) fn is_locally_held(path: &PathBuf) -> bool {
    local_held()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(path)
}

pub(super) fn release(key: &PathBuf) {
    local_held()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(key);
}

/// Slim session header metadata stored on [`Writer`] so holding a session never retains a duplicate
/// copy of its hydrated conversation or turns in memory.
pub(super) struct Header {
    pub(super) id: String,
    pub(super) created: u64,
    pub(super) workspace: String,
    pub(super) turns_workspace: String,
    pub(super) parent: Option<String>,
    pub(super) forked_from: Option<String>,
    pub(super) name: String,
}

impl Header {
    pub(super) fn from_session(session: &Session) -> Self {
        Self {
            id: session.id.clone(),
            created: session.created,
            workspace: session.workspace.clone(),
            turns_workspace: session.turns_workspace.clone(),
            parent: session.parent.clone(),
            forked_from: session.forked_from.clone(),
            name: session.name.clone(),
        }
    }
}

pub(super) struct Writer {
    pub(super) file: Option<File>,
    pub(super) path: PathBuf,
    pub(super) dir: PathBuf,
    pub(super) header: Header,
    pub(super) pending_title: Option<String>,
    pub(super) seq: u64,
    /// Set if a partial-write rollback (`set_len`) itself failed: all further writes are refused
    /// until the journal is reopened and truncated cleanly (P2-04).
    pub(super) broken: bool,
}

impl Writer {
    /// Materialize a brand-new session file (`create_new(true)`, mode `0600`) on first real task
    /// write so another process cannot concurrently create the same ID and mix two histories
    /// (P1-04). `self.file` is only populated after the header succeeds.
    pub(super) fn ensure_open(&mut self) -> Result<&mut File, HistoryError> {
        if self.broken {
            return Err(HistoryError::Write(
                "session journal is unusable after a failed rollback".into(),
            ));
        }
        if self.file.is_none() {
            held::private_dir(&self.dir).map_err(|e| written(&e))?;
            let mut file = match held::open_journal_new(&self.path) {
                Ok(Some(file)) => file,
                Ok(None) => return Err(HistoryError::Held(self.header.id.clone())),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(HistoryError::Held(self.header.id.clone()));
                }
                Err(error) => return Err(written(&error)),
            };
            let header = Line::Session {
                id: self.header.id.clone(),
                created: self.header.created,
                workspace: self.header.workspace.clone(),
                turns_workspace: self.header.turns_workspace.clone(),
                parent: self.header.parent.clone(),
                forked_from: self.header.forked_from.clone(),
                name: self.header.name.clone(),
            };
            if let Err((error, _)) = write_line(&mut file, &header, false) {
                let _ = file.set_len(0);
                drop(file);
                let _ = std::fs::remove_file(&self.path);
                return Err(error);
            }
            if let Err(error) = held::sync_dir(&self.dir) {
                let _ = file.set_len(0);
                drop(file);
                let _ = std::fs::remove_file(&self.path);
                return Err(written(&error));
            }
            if let Some(title) = self.pending_title.take() {
                let seq = self.next_seq()?;
                let line = Line::Title {
                    seq: Some(seq),
                    title: Cow::Borrowed(&title),
                    origin_seq: None,
                };
                if let Err((error, rb_failed)) = write_line(&mut file, &line, false) {
                    self.pending_title = Some(title);
                    self.broken |= rb_failed;
                    self.file = Some(file);
                    held::write_owner(&self.path);
                    return Err(error);
                }
            }
            held::write_owner(&self.path);
            self.file = Some(file);
        }
        self.file
            .as_mut()
            .ok_or_else(|| HistoryError::Write("session file closed".into()))
    }

    pub(super) fn write_raw(&mut self, line: &Line<'_>, sync: bool) -> Result<(), HistoryError> {
        if self.broken {
            return Err(HistoryError::Write(
                "session journal is unusable after a failed rollback".into(),
            ));
        }
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| HistoryError::Write("session file not open".into()))?;
        match write_line(file, line, sync) {
            Ok(()) => Ok(()),
            Err((error, rb_failed)) => {
                self.broken |= rb_failed;
                Err(error)
            }
        }
    }

    pub(super) fn next_seq(&mut self) -> Result<u64, HistoryError> {
        let next = self
            .seq
            .checked_add(1)
            .ok_or_else(|| HistoryError::Write("session sequence number overflow".into()))?;
        self.seq = next;
        Ok(next)
    }
}

/// Write one serialized WAL line atomically with respect to partial writes: on I/O failure the
/// file is truncated back to its prior clean offset. Returns `(error, rollback_failed)`.
pub(super) fn write_line(
    file: &mut File,
    line: &Line<'_>,
    sync: bool,
) -> Result<(), (HistoryError, bool)> {
    let mut bytes = serde_json::to_vec(line)
        .map_err(|error| (HistoryError::Write(error.to_string()), false))?;
    bytes.push(b'\n');
    let before = file.metadata().map_err(|e| (written(&e), false))?.len();
    #[cfg(windows)]
    {
        use std::io::{Seek, SeekFrom};
        file.seek(SeekFrom::End(0))
            .map_err(|e| (written(&e), false))?;
    }
    if let Err(error) = file.write_all(&bytes) {
        let rb_failed = file.set_len(before).is_err();
        return Err((written(&error), rb_failed));
    }
    if sync && let Err(error) = held::sync_file(file) {
        let rb_failed = file.set_len(before).is_err();
        return Err((written(&error), rb_failed));
    }
    Ok(())
}

pub(super) fn written(error: &io::Error) -> HistoryError {
    HistoryError::Write(error.to_string())
}

/// Scan complete `\n`-terminated lines of an existing journal file to recover its highest
/// committed `seq`, ensuring a writer opened from a stale `Session` never reuses sequence numbers.
pub(super) fn max_seq(mut file: &File) -> u64 {
    use std::io::{BufReader, Read, Seek, SeekFrom};
    if file.seek(SeekFrom::Start(0)).is_err() {
        return 0;
    }
    let mut raw = Vec::new();
    if BufReader::new(file).read_to_end(&mut raw).is_err() {
        return 0;
    }
    let mut highest = 0u64;
    for line in held::complete_lines(&raw) {
        if let Ok(parsed) = serde_json::from_str::<Line<'_>>(&line) {
            highest = highest.max(parsed.seq());
        }
    }
    highest
}

/// Open and exclusively lock an existing journal file, truncate any crash-torn tail, and read its
/// committed bytes once under the lock.
pub(super) fn open_existing_locked(path: &Path, id: &str) -> Result<(File, Vec<u8>), HistoryError> {
    use std::io::{BufReader, Read, Seek, SeekFrom};
    let mut file = match held::open_journal(path, false) {
        Ok(Some(file)) => file,
        Ok(None) => return Err(HistoryError::Held(id.to_string())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(HistoryError::NotFound(id.to_string()));
        }
        Err(error) => return Err(written(&error)),
    };
    held::truncate_tail(&file).map_err(|e| written(&e))?;
    let mut raw = Vec::new();
    file.seek(SeekFrom::Start(0))
        .and_then(|_| BufReader::new(&file).read_to_end(&mut raw))
        .map_err(|error| HistoryError::Unreadable {
            id: id.to_string(),
            why: error.to_string(),
        })?;
    Ok((file, raw))
}
