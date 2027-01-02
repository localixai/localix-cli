//! What is known of a session beside its tasks, and changes while it runs: its title now. A
//! change reaches the interface as `Event::Updated`, and the session's file through the lane's
//! [`Kept`], the session's one writer (ARCHITECTURE.md K8), which appends each task start, step,
//! conversation message, task end and title as it comes.

pub(crate) mod title;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::sync::lock;
use contracts::history::{HistoryError, Record, Session, SnapshotKind, Turn};

/// A lane's session as it is written: its writer, shared with the threads that ask for its title
/// and with `Output` for incremental WAL step/message persistence.
#[derive(Clone)]
pub(crate) struct Kept(Arc<Shared>);

/// A failed metadata WAL operation queued for replay during recovery before `TaskEnd`.
#[derive(Clone)]
enum FailedOp {
    Checkpoint(String, usize),
    Rewound(usize),
}

struct Shared {
    record: Arc<dyn Record>,
    /// A title was made: none is asked for again.
    titled: AtomicBool,
    /// A title is being asked for.
    naming: AtomicBool,
    /// Latest title written asynchronously so live `/fork` keeps the displayed title.
    title: Mutex<Option<String>>,
    /// First unrecovered incremental WAL write error, triggering full snapshot recovery before
    /// `TaskEnd` is ever committed (P1 #1).
    dirty: Mutex<Option<String>>,
    /// Failed checkpoint/rewind operations queued for replay before committing `TaskEnd`.
    failed_ops: Mutex<Vec<FailedOp>>,
}

impl Kept {
    pub(crate) fn new(record: Box<dyn Record>) -> Self {
        Self(Arc::new(Shared {
            record: Arc::from(record),
            titled: AtomicBool::new(false),
            naming: AtomicBool::new(false),
            title: Mutex::new(None),
            dirty: Mutex::new(None),
            failed_ops: Mutex::default(),
        }))
    }

    fn note_error(&self, error: &HistoryError) {
        let mut slot = lock(&self.0.dirty);
        if slot.is_none() {
            *slot = Some(error.to_string());
        }
    }

    /// Record an external WAL failure (e.g. from `Output`'s observer writes).
    pub(crate) fn mark_dirty(&self, why: String) {
        let mut slot = lock(&self.0.dirty);
        if slot.is_none() {
            *slot = Some(why);
        }
    }

    /// Unrecovered WAL write error, if any.
    pub(crate) fn dirty_error(&self) -> Option<String> {
        lock(&self.0.dirty).clone()
    }

    /// Clear the dirty state after a full recovery snapshot succeeded.
    pub(crate) fn clear_dirty(&self) {
        *lock(&self.0.dirty) = None;
    }

    /// The underlying WAL writer, lent to `Output` without coupling `output` to `meta`.
    pub(crate) fn writer(&self) -> Arc<dyn Record> {
        Arc::clone(&self.0.record)
    }

    /// Write-ahead start of a task before `agent.run()` begins.
    pub(crate) fn begin_task(
        &self,
        task_id: u64,
        goal: &str,
        model: &str,
        at: u64,
    ) -> Result<(), HistoryError> {
        let res = self.0.record.begin_task(task_id, goal, model, at);
        if let Err(error) = &res {
            self.note_error(error);
        }
        res
    }

    /// Commit the end of a task started with [`begin_task`](Self::begin_task) and record it in
    /// `session`.
    pub(crate) fn end_task(
        &self,
        task_id: u64,
        session: &mut Session,
        turn: Turn,
    ) -> Result<(), HistoryError> {
        let written = self
            .0
            .record
            .end_task(task_id, &turn.status, &turn.answer, turn.at);
        if let Err(error) = &written {
            self.note_error(error);
        }
        session.record(turn);
        written
    }

    /// Checked checkpoint write used when deferred `begin_task` recovers at task end.
    pub(crate) fn checkpoint_checked(&self, goal: &str, at: usize) -> Result<(), HistoryError> {
        self.0.record.checkpoint(goal, at)
    }

    /// Record a `/rewind` checkpoint before a task starts.
    pub(crate) fn checkpoint(&self, goal: &str, at: usize) {
        if let Err(error) = self.0.record.checkpoint(goal, at) {
            self.note_error(&error);
            lock(&self.0.failed_ops).push(FailedOp::Checkpoint(goal.to_string(), at));
            log::warn!("the session checkpoint was not saved: {error}");
        }
    }

    /// Record a `/rewind` back to `to`. Returns `true` if persisted to disk (Round 5 P3 #3).
    pub(crate) fn rewound(&self, to: usize) -> bool {
        if let Err(error) = self.0.record.rewound(to) {
            self.note_error(&error);
            lock(&self.0.failed_ops).push(FailedOp::Rewound(to));
            log::warn!("the session rewind was not saved: {error}");
            return false;
        }
        true
    }

    /// Replay any failed checkpoint or rewind operations before committing `TaskEnd`.
    pub(crate) fn replay_failed_ops(&self) -> Result<(), HistoryError> {
        let pending = std::mem::take(&mut *lock(&self.0.failed_ops));
        let mut iter = pending.into_iter();
        while let Some(op) = iter.next() {
            let res = match &op {
                FailedOp::Checkpoint(goal, at) => self.0.record.checkpoint(goal, *at),
                FailedOp::Rewound(to) => self.0.record.rewound(*to),
            };
            if let Err(error) = res {
                let mut rest = vec![op];
                rest.extend(iter);
                lock(&self.0.failed_ops).extend(rest);
                return Err(error);
            }
        }
        Ok(())
    }

    /// Checked step-start write used during WAL error recovery before committing `TaskEnd`.
    pub(crate) fn step_start_checked(
        &self,
        task_id: u64,
        call_id: &str,
        step: &contracts::history::Step,
    ) -> Result<(), HistoryError> {
        self.0.record.step_start(task_id, call_id, step)
    }

    /// Checked step-end write used during WAL error recovery before committing `TaskEnd`.
    pub(crate) fn step_end_checked(
        &self,
        task_id: u64,
        call_id: &str,
        ms: u64,
        failed: bool,
    ) -> Result<(), HistoryError> {
        self.0.record.step_end(task_id, call_id, ms, failed)
    }

    /// Record a conversation snapshot with semantic [`SnapshotKind`], optional compaction `upto`,
    /// and optional summary `note_index`.
    pub(crate) fn snapshot_with(
        &self,
        messages: &[contracts::chat::Message],
        places: &[usize],
        next_place: usize,
        kind: SnapshotKind,
        upto: Option<usize>,
        note_index: Option<usize>,
    ) {
        if let Err(error) = self
            .0
            .record
            .snapshot_with(messages, places, next_place, kind, upto, note_index)
        {
            self.note_error(&error);
            log::warn!("the session snapshot was not saved: {error}");
        }
    }

    /// Record a full conversation recovery snapshot (including any pre-compaction `before` chain)
    /// during WAL error recovery before committing `TaskEnd` (P1-01, P1-06).
    pub(crate) fn recover_conversation(
        &self,
        conv: &agent::conversation::Conversation,
    ) -> Result<(), HistoryError> {
        let prior = agent::conversation::prior_snapshots(conv);
        let (places, next_place) = conv.places();
        let (_, note_index) = agent::conversation::snapshot_meta(conv);
        agent::conversation::persist_recovery(
            self.0.record.as_ref(),
            &prior,
            (conv.messages(), &places, next_place, note_index),
        )
    }

    /// Replace the persisted conversation with `conv` as a `Replace` snapshot (P1-A).
    pub(crate) fn replace_conversation_checked(
        &self,
        conv: &agent::conversation::Conversation,
    ) -> Result<(), HistoryError> {
        let (places, next_place) = conv.places();
        let (_, note_index) = agent::conversation::snapshot_meta(conv);
        self.0.record.snapshot_with(
            conv.messages(),
            &places,
            next_place,
            SnapshotKind::Replace,
            None,
            note_index,
        )
    }

    /// Replace the persisted conversation with a prefix of `conv` (`0..pre_len`) as a `Replace`
    /// snapshot before deferred `TaskBegin` recovery so `start_place == checkpoint_at` (P3 #2).
    pub(crate) fn replace_prefix_checked(
        &self,
        conv: &agent::conversation::Conversation,
        pre_len: usize,
        next_place: usize,
    ) -> Result<(), HistoryError> {
        let msgs = conv.messages();
        let len = pre_len.min(msgs.len());
        let (places, _) = conv.places();
        let places = places.get(..len).unwrap_or(&[]);
        let note_index = agent::conversation::snapshot_meta(conv)
            .1
            .filter(|&i| i < len);
        self.0.record.snapshot_with(
            &msgs[..len],
            places,
            next_place,
            SnapshotKind::Replace,
            None,
            note_index,
        )
    }

    /// Clear the persisted conversation (workspace switch reset) via checked `Replace` snapshot.
    pub(crate) fn clear_conversation_checked(&self) -> Result<(), HistoryError> {
        self.0
            .record
            .snapshot_with(&[], &[], 0, SnapshotKind::Replace, None, None)
    }

    /// Record a conversation snapshot (e.g. starting fresh in a new workspace).
    pub(crate) fn snapshot(
        &self,
        messages: &[contracts::chat::Message],
        places: &[usize],
        next_place: usize,
    ) {
        self.snapshot_with(
            messages,
            places,
            next_place,
            SnapshotKind::Replace,
            None,
            None,
        );
    }

    /// Checked config write used during WAL error recovery.
    pub(crate) fn configure_checked(
        &self,
        mode: &str,
        lean: bool,
        workspace: &str,
    ) -> Result<(), HistoryError> {
        self.0.record.configure(mode, lean, workspace)
    }

    /// Record the active mode, lean-rules configuration, and conversation workspace for resume.
    pub(crate) fn configure(&self, mode: &str, lean: bool, workspace: &str) {
        if let Err(error) = self.0.record.configure(mode, lean, workspace) {
            self.note_error(&error);
            log::warn!("the session config was not saved: {error}");
        }
    }

    /// `turn`, a task that ended, recorded in `session` and written (legacy whole-turn path).
    #[cfg(test)]
    pub(crate) fn turn(&self, session: &mut Session, turn: Turn) -> Result<(), HistoryError> {
        let written = self.0.record.turn(&turn);
        session.record(turn);
        written
    }

    /// `title` written; one the store cannot write is logged, and the interface still shows it.
    pub(crate) fn title(&self, title: &str) {
        *lock(&self.0.title) = Some(title.to_string());
        self.0.titled.store(true, Ordering::SeqCst);
        if let Err(error) = self.0.record.title(title) {
            log::warn!("the session's title was not saved: {error}");
        }
    }

    /// Most recent title assigned during this live run, if any.
    pub(crate) fn current_title(&self) -> Option<String> {
        lock(&self.0.title).clone()
    }

    /// Whether `session` should be named now: it has no title, none is made yet, and none is
    /// being asked for. While the [`Naming`] returned lives, no other request starts; a request
    /// that fails lets the next task ask again.
    pub(crate) fn begin(&self, session: &Session) -> Option<Naming> {
        let titled = !session.title.is_empty() || self.0.titled.load(Ordering::SeqCst);
        let free = !titled && !self.0.naming.swap(true, Ordering::SeqCst);
        free.then(|| Naming(Arc::clone(&self.0)))
    }
}

/// A title being asked for: when it ends, another may be.
pub(crate) struct Naming(Arc<Shared>);

impl Drop for Naming {
    fn drop(&mut self) {
        self.0.naming.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
#[path = "meta_tests.rs"]
mod tests;
