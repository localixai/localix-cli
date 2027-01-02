//! A session's file, as a write-ahead JSON Lines log: its header, then each task start, step,
//! conversation message, task end and title appended under one writer lock (ARCHITECTURE.md K8).
//! A brand-new session creates its file lazily on its first task so an empty run leaves no file
//! and `Drop` never unlinks a path (eliminating the Unix `flock` + `unlink` race).

mod line;
mod read;
mod replay;
mod wire;
mod write;

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use contracts::chat::Message;
use contracts::history::{HistoryError, Record, Session, SnapshotKind, Step, Turn};

use self::write::{Header, Writer, release, reserve_key, written};
use crate::{blobs, held};
pub(crate) use line::{Line, parse_committed_line};
pub(crate) use read::{begun, named, read_bytes};
pub(crate) use write::{is_locally_held, reserve_local};

/// A held session's writer: serialized under its own mutex and locked by the OS. Immutable `dir`
/// lives outside the mutex so content-addressed blob writes happen before locking `writer` (R6).
pub(crate) struct Journal {
    writer: Mutex<Writer>,
    dir: PathBuf,
    key: PathBuf,
}

impl Journal {
    /// Hold `session` at `path`. Existing files are opened and OS-locked immediately (truncating
    /// any incomplete tail left by a crash); brand-new sessions are reserved in-process and
    /// materialized lazily when their first task begins.
    pub(crate) fn hold(path: PathBuf, session: &Session) -> Result<Self, HistoryError> {
        reserve_key(&path, &session.id)?;
        let dir = path.parent().map_or_else(PathBuf::new, PathBuf::from);
        let mut seq = session.seq;
        let file = if path.exists() {
            let file = match held::open_journal(&path, false) {
                Ok(Some(file)) => file,
                Ok(None) => {
                    release(&path);
                    return Err(HistoryError::Held(session.id.clone()));
                }
                Err(error) => {
                    release(&path);
                    return Err(written(&error));
                }
            };
            if let Err(error) = held::truncate_tail(&file) {
                release(&path);
                return Err(written(&error));
            }
            seq = seq.max(write::max_seq(&file));
            held::write_owner(&path);
            Some(file)
        } else {
            None
        };
        let key = path.clone();
        Ok(Self {
            writer: Mutex::new(Writer {
                file,
                path,
                dir: dir.clone(),
                header: Header::from_session(session),
                pending_title: None,
                seq,
                broken: false,
            }),
            dir,
            key,
        })
    }

    /// Acquire the exclusive OS writer lock on an existing session file, truncate any torn tail,
    /// and replay the locked file once into `(Session, Journal)` without reading or parsing twice.
    pub(crate) fn hold_loaded(path: PathBuf, id: &str) -> Result<(Session, Self), HistoryError> {
        reserve_key(&path, id)?;
        let dir = path.parent().map_or_else(PathBuf::new, PathBuf::from);
        let (file, raw) = match write::open_existing_locked(&path, id) {
            Ok(loaded) => loaded,
            Err(error) => {
                release(&path);
                return Err(error);
            }
        };
        let session = match read_bytes(id, &raw, Some(&dir)) {
            Ok(session) => session,
            Err(error) => {
                release(&path);
                return Err(error);
            }
        };
        held::write_owner(&path);
        let (key, seq, header) = (path.clone(), session.seq, Header::from_session(&session));
        Ok((
            session,
            Self {
                writer: Mutex::new(Writer {
                    file: Some(file),
                    path,
                    dir: dir.clone(),
                    header,
                    pending_title: None,
                    seq,
                    broken: false,
                }),
                dir,
                key,
            },
        ))
    }

    fn append(&self, line: &Line<'_>, sync: bool) -> Result<(), HistoryError> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        writer.ensure_open()?;
        writer.write_raw(line, sync)
    }

    fn append_seq<'a>(
        &self,
        sync: bool,
        make: impl FnOnce(u64) -> Line<'a>,
    ) -> Result<(), HistoryError> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        writer.ensure_open()?;
        let seq = writer.next_seq()?;
        writer.write_raw(&make(seq), sync)
    }

    fn write_snapshot(
        &self,
        messages: &[Message],
        places: &[usize],
        next_place: usize,
        kind: Option<SnapshotKind>,
        upto: Option<usize>,
        note_index: Option<usize>,
    ) -> Result<(), HistoryError> {
        let stored: Vec<Message> = messages
            .iter()
            .map(|m| blobs::externalize(&self.dir, m))
            .collect();
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        writer.ensure_open()?;
        let seq = writer.next_seq()?;
        writer.write_raw(
            &Line::Snapshot {
                seq,
                messages: Cow::Owned(stored),
                places: Cow::Borrowed(places),
                next_place: (next_place > 0).then_some(next_place),
                kind,
                upto,
                note_index,
            },
            true,
        )
    }
}

impl Record for Journal {
    fn turn(&self, turn: &Turn) -> Result<(), HistoryError> {
        self.append(&Line::Turn(Cow::Borrowed(turn)), true)
    }

    fn title(&self, title: &str) -> Result<(), HistoryError> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if writer.file.is_none() {
            writer.pending_title = Some(title.to_string());
            return Ok(());
        }
        let seq = writer.next_seq()?;
        writer.write_raw(
            &Line::Title {
                seq: Some(seq),
                title: Cow::Borrowed(title),
                origin_seq: None,
            },
            false,
        )
    }

    fn begin_task(
        &self,
        task_id: u64,
        goal: &str,
        model: &str,
        at: u64,
    ) -> Result<(), HistoryError> {
        self.append_seq(true, |seq| Line::TaskBegin {
            seq,
            task_id,
            goal: Cow::Borrowed(goal),
            model: Cow::Borrowed(model),
            at,
        })
    }

    fn step_start(&self, task_id: u64, call_id: &str, step: &Step) -> Result<(), HistoryError> {
        self.append_seq(false, |seq| Line::StepStart {
            seq,
            task_id,
            call_id: Cow::Borrowed(call_id),
            step: Cow::Borrowed(step),
        })
    }

    fn step_end(
        &self,
        task_id: u64,
        call_id: &str,
        ms: u64,
        failed: bool,
    ) -> Result<(), HistoryError> {
        self.append_seq(false, |seq| Line::StepEnd {
            seq,
            task_id,
            call_id: Cow::Borrowed(call_id),
            ms,
            failed,
        })
    }

    fn end_task(
        &self,
        task_id: u64,
        status: &str,
        answer: &str,
        at: u64,
    ) -> Result<(), HistoryError> {
        self.append_seq(true, |seq| Line::TaskEnd {
            seq,
            task_id,
            status: Cow::Borrowed(status),
            answer: Cow::Borrowed(answer),
            at,
        })
    }

    fn message(&self, message: &Message) -> Result<(), HistoryError> {
        // Externalize large payloads to content-addressed blobs before acquiring `writer` (R6).
        let stored = blobs::externalize(&self.dir, message);
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        writer.ensure_open()?;
        let seq = writer.next_seq()?;
        writer.write_raw(
            &Line::Msg {
                seq,
                message: Cow::Owned(stored),
            },
            false,
        )
    }

    fn snapshot(
        &self,
        messages: &[Message],
        places: &[usize],
        next_place: usize,
    ) -> Result<(), HistoryError> {
        self.write_snapshot(messages, places, next_place, None, None, None)
    }

    fn snapshot_with(
        &self,
        messages: &[Message],
        places: &[usize],
        next_place: usize,
        kind: SnapshotKind,
        upto: Option<usize>,
        note_index: Option<usize>,
    ) -> Result<(), HistoryError> {
        self.write_snapshot(messages, places, next_place, Some(kind), upto, note_index)
    }

    fn checkpoint(&self, goal: &str, at: usize) -> Result<(), HistoryError> {
        self.append_seq(false, |seq| Line::Checkpoint {
            seq,
            goal: Cow::Borrowed(goal),
            at,
        })
    }

    fn rewound(&self, to: usize) -> Result<(), HistoryError> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if writer.file.is_none() {
            return Ok(());
        }
        let seq = writer.next_seq()?;
        writer.write_raw(&Line::Rewound { seq, to }, true)
    }

    fn configure(&self, mode: &str, lean: bool, workspace: &str) -> Result<(), HistoryError> {
        self.append_seq(false, |seq| Line::Config {
            seq,
            mode: Cow::Borrowed(mode),
            lean,
            workspace: Cow::Borrowed(workspace),
        })
    }

    fn seq(&self) -> u64 {
        self.writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .seq
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        // Drop the OS file handle (releasing flock / Windows share lock) BEFORE removing the
        // in-process reservation so an immediate re-hold never races a still-open fd.
        self.writer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .file = None;
        held::remove_owner(&self.key);
        release(&self.key);
    }
}
