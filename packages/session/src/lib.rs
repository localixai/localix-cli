//! A history store: each session one JSON Lines file in a folder the app chooses, `<id>.jsonl`,
//! appended to by its one writer as it goes (`journal`, ARCHITECTURE.md K8).

// S5: this crate calls no operating system, so the compiler holds it to no `unsafe`.
#![forbid(unsafe_code)]

mod blobs;
mod fork;
pub mod held;
mod index;
mod journal;
pub mod sync;
pub mod tail;

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use contracts::history::{History, HistoryError, Record, Session};

pub use held::LockOwner;
pub use sync::{Delta, SyncOutcome};
pub use tail::TailEvent;

/// Unix seconds now.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The last part of the ids this process gives: drawn at random once, then counted up, so no two
/// sessions it starts in one second share an id (agents spawned together), and another process's,
/// drawn apart, seldom meet them.
fn serial() -> u16 {
    static NEXT: OnceLock<AtomicU16> = OnceLock::new();
    let next = NEXT.get_or_init(|| {
        let mut random = [0u8; 2];
        let _ = getrandom::fill(&mut random);
        AtomicU16::new(u16::from_be_bytes(random))
    });
    next.fetch_add(1, Ordering::Relaxed)
}

/// Whether `text` is written as the ids given here are: the second it began, then its serial
/// (`1700000000-ab12`).
pub fn is_id(text: &str) -> bool {
    text.split_once('-').is_some_and(|(created, serial)| {
        let number = created.len() >= 10 && created.bytes().all(|b| b.is_ascii_digit());
        number && serial.len() == 4 && serial.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// What a session is called by, without the rest of it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Named {
    /// Its title; empty until one is made.
    pub title: String,
    /// Its first task; empty where the title was read before it.
    pub goal: String,
}

/// Cached session summary from `index.json` (avoids decoding unchanged session journals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub created: u64,
    pub updated: u64,
    pub workspace: String,
    pub parent: Option<String>,
    pub forked_from: Option<String>,
    pub name: String,
    pub title: String,
    pub first_goal: String,
    pub turns: usize,
}

impl Summary {
    pub fn is_agent(&self) -> bool {
        self.parent.is_some()
    }
}

/// One-shot index reader so callers listing many sessions load `index.json` once.
pub struct NameIndex {
    dir: PathBuf,
    index: index::Index,
}

impl NameIndex {
    pub fn named(&self, id: &str) -> std::io::Result<Named> {
        let valid = !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
        if !valid {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no session {id}"),
            ));
        }
        let path = self.dir.join(format!("{id}.jsonl"));
        self.index.named_in(id, &path)
    }
}

/// Sessions as files in `dir`.
pub struct Sessions {
    pub dir: PathBuf,
}

impl History for Sessions {
    fn start(&self) -> Session {
        let created = now();
        Session {
            id: format!("{created}-{:04x}", serial()),
            created,
            updated: created,
            ..Session::default()
        }
    }

    fn load(&self, id: &str) -> Result<Session, HistoryError> {
        let path = self.safe_file(id)?;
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
        journal::read_bytes(id, &raw, Some(&self.dir))
    }

    fn newest(&self, limit: usize, wanted: &dyn Fn(&Session) -> bool) -> Vec<Session> {
        self.whole(self.begun().filter(wanted), limit)
    }

    fn count(&self, wanted: &dyn Fn(&Session) -> bool) -> usize {
        index::Index::refresh(&self.dir)
            .into_iter()
            .filter(|entry| entry.has_task && wanted(&entry.as_begun()))
            .count()
    }

    fn hold(&self, session: &Session) -> Result<Box<dyn Record>, HistoryError> {
        let path = self.safe_file(&session.id)?;
        held::private_dir(&self.dir).map_err(|error| HistoryError::Write(error.to_string()))?;
        let journal = journal::Journal::hold(path, session)?;
        Ok(Box::new(journal))
    }
}

impl Sessions {
    /// Every session as its refreshed index says (reflecting `Config.workspace` and `updated`),
    /// newest first by `updated` time, so `begun()`, `newest()`, and `summaries()` always select
    /// the exact same session even before the index was warmed (P2-06).
    pub fn begun(&self) -> impl Iterator<Item = Session> + use<> {
        let mut entries = index::Index::refresh(&self.dir);
        entries.sort_by(|a, b| (b.updated, &b.id).cmp(&(a.updated, &a.id)));
        entries.into_iter().map(|entry| entry.as_begun())
    }

    /// Check whether a regular session file exists for `id` without decoding its WAL (P2-10).
    pub fn exists(&self, id: &str) -> Result<(), HistoryError> {
        let path = self.safe_file(id)?;
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => Ok(()),
            Ok(_) => Err(HistoryError::Unreadable {
                id: id.to_string(),
                why: "session path is not a regular file".into(),
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(HistoryError::NotFound(id.to_string()))
            }
            Err(error) => Err(HistoryError::Unreadable {
                id: id.to_string(),
                why: error.to_string(),
            }),
        }
    }

    /// Resolve the latest workspace recorded for session `id` without refreshing the whole
    /// session directory index (P3 #8).
    pub fn workspace_of(&self, id: &str) -> Result<String, HistoryError> {
        self.exists(id)?;
        let path = self.safe_file(id)?;
        index::Index::workspace_of(&self.dir, id, &path)
    }

    /// The first `limit` of `begun` with a task, each read whole: newest first by when their last
    /// task ended. One with no task (a crash left it so) has nothing to go on with.
    pub fn whole(&self, begun: impl Iterator<Item = Session>, limit: usize) -> Vec<Session> {
        let mut sessions: Vec<Session> = begun
            .filter_map(|session| self.load(&session.id).ok())
            .filter(|session| !session.turns.is_empty())
            .take(limit)
            .collect();
        sessions.sort_by_key(|session| std::cmp::Reverse(session.updated));
        sessions
    }

    /// Cached summaries of every session in `self.dir` with at least one task, newest first by
    /// `updated` time, without decoding conversations or hydrating blobs.
    pub fn summaries(&self) -> Vec<Summary> {
        let mut out: Vec<Summary> = index::Index::refresh(&self.dir)
            .into_iter()
            .map(|entry| Summary {
                id: entry.id,
                created: entry.created,
                updated: entry.updated,
                workspace: entry.workspace,
                parent: entry.parent,
                forked_from: entry.forked_from,
                name: entry.name,
                title: entry.title,
                first_goal: entry.first_goal,
                turns: entry.turn_count,
            })
            .collect();
        out.sort_by_key(|s| std::cmp::Reverse(s.updated));
        out
    }

    /// Load `index.json` once for batch [`NameIndex::named`] lookups across many sessions.
    pub fn name_index(&self) -> NameIndex {
        NameIndex {
            dir: self.dir.clone(),
            index: index::Index::load(&self.dir),
        }
    }

    /// What session `id` is called by, for a list of many: served from `index.json` when fresh,
    /// else decoded no further than its title.
    pub fn named(&self, id: &str) -> std::io::Result<Named> {
        let path = self
            .safe_file(id)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::NotFound, error))?;
        index::Index::named(&self.dir, id, &path)
    }

    /// Acquire the writer lock on existing session `id`, truncate any torn tail, and load the
    /// exact locked session in a single pass without double-reading or racing another writer.
    pub fn hold_loaded(&self, id: &str) -> Result<(Session, Box<dyn Record>), HistoryError> {
        let path = self.safe_file(id)?;
        let (session, journal) = journal::Journal::hold_loaded(path, id)?;
        Ok((session, Box::new(journal)))
    }

    /// Read all complete WAL events appended to session `id` starting at byte `offset` without
    /// taking the writer lock.
    pub fn tail(&self, id: &str, offset: u64) -> Result<(Vec<TailEvent>, u64), HistoryError> {
        let path = self.safe_file(id)?;
        tail::read_from(&self.dir, id, &path, offset)
    }

    /// Read display-only WAL events for `llx resume --follow` without decoding `Line::Msg` or
    /// hydrating blobs.
    pub fn tail_display(
        &self,
        id: &str,
        offset: u64,
    ) -> Result<(Vec<TailEvent>, u64), HistoryError> {
        let path = self.safe_file(id)?;
        tail::read_display_from(id, &path, offset)
    }

    /// Whether session `id` is currently held by an active writer in this process or another.
    pub fn is_held(&self, id: &str) -> bool {
        let Ok(path) = self.safe_file(id) else {
            return false;
        };
        journal::is_locally_held(&path) || held::is_locked(&path)
    }

    /// PID and host metadata of the writer currently holding session `id`, if available.
    pub fn held_owner(&self, id: &str) -> Option<LockOwner> {
        let path = self.safe_file(id).ok()?;
        (journal::is_locally_held(&path) || held::is_locked(&path))
            .then(|| held::read_owner(&path))
            .flatten()
    }

    /// Fork session `id` into a brand-new independent top-level session. When forked in the same
    /// workspace (or with `workspace` empty), preserves the full conversation, turns, title, mode,
    /// lean flag, and `/rewind` checkpoints via WAL snapshot; when forked into a different
    /// workspace, keeps only turns, title, and mode so the new directory starts with its own fresh
    /// workspace instructions and context. Works even while `id` is held by another `llx`.
    pub fn fork(&self, id: &str, workspace: &str) -> Result<Session, HistoryError> {
        let source = self.load(id)?;
        let mut forked = self.start();
        let source_place = source.conversation_place().to_string();
        let target_place = match workspace.is_empty() {
            true => source_place.clone(),
            false => workspace.to_string(),
        };
        let same_place = source_place.is_empty() || source_place == target_place;
        forked.workspace.clone_from(&target_place);
        forked.conversation_workspace.clone_from(&target_place);
        if !same_place {
            forked.turns_workspace = source.turns_place().to_string();
        } else if !source.turns_workspace.is_empty() {
            forked.turns_workspace = source.turns_workspace;
        }
        forked.forked_from = Some(source.id);
        if !source.title.is_empty() {
            forked.title = format!("{} (fork)", source.title);
        }
        forked.turns = source.turns;
        forked.active_turns = source.active_turns;
        forked.mode = source.mode;
        if same_place {
            forked.turn_places = source.turn_places;
            forked.conversation = source.conversation;
            forked.conversation_places = source.conversation_places;
            forked.conversation_next_place = source.conversation_next_place;
            forked.conversation_note = source.conversation_note;
            forked.conversation_prior = source.conversation_prior;
            forked.checkpoints = source.checkpoints;
            forked.lean = source.lean;
        }
        forked.updated = source.updated.max(forked.created);
        self.write_fork(forked)
    }

    /// Atomically materialize a prepared forked [`Session`] in one buffered write + single sync.
    pub fn write_fork(&self, forked: Session) -> Result<Session, HistoryError> {
        fork::write(self, forked)
    }

    /// Export a deterministic delta of all WAL lines after `after_seq` and their referenced blobs.
    pub fn export_delta(&self, id: &str, after_seq: u64) -> Result<Delta, HistoryError> {
        sync::export(self, id, after_seq)
    }

    /// Apply a delta from another machine or process, fast-forwarding when linear or
    /// automatically forking when histories diverged.
    pub fn apply_delta(&self, delta: &Delta) -> Result<SyncOutcome, HistoryError> {
        sync::apply(self, delta)
    }

    /// Where session `id` is kept, refusing any id that could traverse outside `self.dir`.
    pub(crate) fn safe_file(&self, id: &str) -> Result<PathBuf, HistoryError> {
        let valid = !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
        if !valid {
            return Err(HistoryError::NotFound(id.to_string()));
        }
        Ok(self.dir.join(format!("{id}.jsonl")))
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
