//! The history port: sessions of goals, kept by whatever store the app composes. A session is the
//! goals asked one after another with the same tools, and how each ended, so it can be listed and
//! continued. It has one writer at a time (ARCHITECTURE.md K8): the [`Record`] its store hands
//! out, which writes each change as it comes.

use serde::{Deserialize, Serialize};

use crate::chat::{Message, Usage};
use crate::pace::Rate;

/// Where a conversation stood before a task began, kept so `/rewind` works across restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub goal: String,
    pub at: usize,
}

/// Semantic intent of a WAL conversation snapshot (`Record::snapshot_with`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotKind {
    /// Compaction summary: pushes the previous conversation onto the rewind prior chain at `upto`.
    Compaction,
    /// In-place replacement (elision, blinding, post-rewind): keeps the existing prior chain.
    Replace,
    /// Full state recovery / fork base: clears any prior chain and installs these messages as base.
    Recovery,
}

/// Pre-compaction conversation snapshot retained during WAL replay so `/rewind` past a summary
/// restores exact pre-compaction messages across restarts.
#[derive(Debug, Clone)]
pub struct PriorConversation {
    pub upto: usize,
    pub messages: Vec<Message>,
    pub places: Vec<usize>,
    pub next_place: usize,
    /// Index of the `<taken_out>` / `<summary>` note message inside `messages`, if any.
    pub note_index: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct Session {
    pub id: String,
    /// Unix seconds.
    pub created: u64,
    /// Unix seconds: when its last goal ended, or it was created.
    pub updated: u64,
    /// Where its goals ran, as the app names it (a directory): a session continued elsewhere is
    /// told apart from one continued in place.
    pub workspace: String,
    /// Most recent workspace whose conversation is stored in `conversation` (falls back to
    /// `workspace` when empty, e.g. legacy files or sessions that never moved directories).
    pub conversation_workspace: String,
    /// Workspace where historical `turns` ran when forked into a different directory (empty when
    /// `turns` ran in `conversation_place()`).
    pub turns_workspace: String,
    /// The session that started this one, when it is an agent another session's agent started.
    pub parent: Option<String>,
    /// The session this one was forked from (by `/fork`, `llx fork`, or sync divergence); unlike
    /// `parent`, a forked session is a top-level user session, not a subagent.
    pub forked_from: Option<String>,
    /// An agent's short name, as its parent calls it; empty for a session the person started.
    pub name: String,
    /// What the session is about, as a title made from its first task; empty until one is.
    pub title: String,
    pub turns: Vec<Turn>,
    /// The persisted conversation messages, when recorded by the WAL journal: empty for legacy
    /// sessions that stored only task summaries.
    pub conversation: Vec<Message>,
    /// Running message places corresponding to `conversation`, preserved across compaction and
    /// multiple resumes so `/rewind` checkpoints stay in one coordinate space.
    pub conversation_places: Vec<usize>,
    /// Next running message place after `conversation`.
    pub conversation_next_place: usize,
    /// Index of the active `<taken_out>` / `<summary>` note message in `conversation`, if any.
    pub conversation_note: Option<usize>,
    /// Pre-compaction snapshots (oldest to newest, capped) reconstructed from WAL history so
    /// `/rewind` past a compaction restores the exact earlier conversation after restart.
    pub conversation_prior: Vec<PriorConversation>,
    /// Indices into `turns` belonging to the active (un-rewound) conversation branch when a
    /// `/rewind` occurred; `None` means all `turns` are active (legacy or never rewound).
    pub active_turns: Option<Vec<usize>>,
    /// Running conversation place at which each entry in `turns` began (`None` for legacy 0.18.0
    /// or prior-workspace turns that predate the active conversation), preserved across same-dir
    /// forks so `/rewind` keeps exact turn boundaries without erasing earlier history (P2-D, P2-3).
    pub turn_places: Vec<Option<usize>>,
    /// Task start places for `/rewind` across restarts.
    pub checkpoints: Vec<Checkpoint>,
    /// Last active mode name recorded in the session WAL (empty for legacy files).
    pub mode: String,
    /// Whether the conversation was started with lean rules/tools (K10).
    pub lean: bool,
    /// Highest committed journal sequence number read from this session (0 for legacy files).
    pub seq: u64,
}

/// One goal in a session, and how it ended.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Turn {
    pub goal: String,
    pub answer: String,
    pub status: String,
    /// Unix seconds.
    pub at: u64,
    /// Workspace directory where this turn ran (empty for legacy turns that inherit the session's).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub workspace: String,
    /// What the task did, in the order it began: each call and each model turn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
}

/// One step of a task: a tool call, a model turn or an elision (`elided`), when it began and how
/// long it took.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// The tool's name, `model` for a model turn, `elided` for the context elided before one.
    pub what: String,
    /// What the call did, in a few words (`ls src`), or a turn's tokens.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// The agent whose step it is, by its short name: an agent's model turns are its parent's
    /// steps. Empty for the session's own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub agent: String,
    /// The model that answered a model turn, as the provider names it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    /// Milliseconds from the task's start.
    pub at_ms: u64,
    pub ms: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
    /// What it spent: a model turn's tokens and cost.
    #[serde(default, skip_serializing_if = "Spent::is_empty")]
    pub spent: Spent,
}

/// Tokens and money a step spent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Spent {
    pub input_tokens: u64,
    /// Input tokens read from the provider's prompt cache.
    pub cached_tokens: u64,
    /// Input tokens written to the provider's prompt cache, where it bills them apart.
    #[serde(default)]
    pub written_tokens: u64,
    pub output_tokens: u64,
    /// US dollars.
    pub cost: f64,
    /// What of the prompt was read, and what was written, where how fast is known.
    #[serde(default, skip_serializing_if = "Rate::is_empty")]
    pub reading: Rate,
    #[serde(default, skip_serializing_if = "Rate::is_empty")]
    pub writing: Rate,
}

impl Spent {
    /// Whether it spent nothing, as a step that is not a model turn.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

impl From<&Usage> for Spent {
    fn from(usage: &Usage) -> Self {
        let pace = usage.pace.unwrap_or_default();
        Self {
            input_tokens: usage.input_tokens,
            cached_tokens: usage.cached_tokens,
            written_tokens: usage.written_tokens,
            output_tokens: usage.output_tokens,
            cost: usage.cost,
            reading: pace.reading,
            writing: pace.writing,
        }
    }
}

impl Session {
    /// Record a finished goal; the session was updated when it ended.
    pub fn record(&mut self, turn: Turn) {
        let idx = self.turns.len();
        self.updated = turn.at;
        self.turns.push(turn);
        if let Some(active) = &mut self.active_turns {
            active.push(idx);
        }
    }

    /// Whether another session started this one.
    pub fn is_agent(&self) -> bool {
        self.parent.is_some()
    }

    /// The workspace `conversation` belongs to: the most recent conversation workspace recorded
    /// in the WAL, falling back to the session's initial `workspace`.
    pub fn conversation_place(&self) -> &str {
        match self.conversation_workspace.is_empty() {
            true => &self.workspace,
            false => &self.conversation_workspace,
        }
    }

    /// The workspace where the historical turns summarized in `<previous_session>` actually ran.
    pub fn turns_place(&self) -> &str {
        match self.turns_workspace.is_empty() {
            true => self.conversation_place(),
            false => &self.turns_workspace,
        }
    }

    /// Turns belonging to the active (un-rewound) conversation branch; excludes turns discarded by
    /// `/rewind` while keeping `self.turns` intact for spend accounting.
    pub fn active_turn_list(&self) -> Vec<&Turn> {
        match &self.active_turns {
            None => self.turns.iter().collect(),
            Some(indices) => indices
                .iter()
                .filter_map(|&idx| self.turns.get(idx))
                .collect(),
        }
    }
}

/// Why a session was not saved or loaded; the causes are the store's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryError {
    /// No session is saved at all.
    Empty,
    /// No session has this id.
    NotFound(String),
    /// The session `id` is there but could not be read.
    Unreadable { id: String, why: String },
    /// The session `id` was read but is not a session.
    Corrupt { id: String, why: String },
    /// The session could not be written.
    Write(String),
    /// The session `id` has its writer already, in this process or another.
    Held(String),
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("no saved sessions"),
            Self::NotFound(id) => write!(f, "no session {id}"),
            Self::Unreadable { id, why } => write!(f, "session {id} cannot be read: {why}"),
            Self::Corrupt { id, why } => write!(f, "session {id} is not a session: {why}"),
            Self::Write(why) => f.write_str(why),
            Self::Held(id) => write!(
                f,
                "session {id} is open in another llx: quit it there first"
            ),
        }
    }
}

impl std::error::Error for HistoryError {}

/// Where sessions are kept.
pub trait History: Send + Sync {
    /// A new, empty session with a fresh id: nothing is written until it is held.
    fn start(&self) -> Session;
    /// The session with `id`.
    fn load(&self, id: &str) -> Result<Session, HistoryError>;
    /// The newest sessions with a task among those `wanted` takes, `limit` at most, newest first.
    /// `wanted` is asked of a session as it began (its id, its place, its parent), its tasks and
    /// its title not read; only those returned are read whole.
    fn newest(&self, limit: usize, wanted: &dyn Fn(&Session) -> bool) -> Vec<Session>;
    /// How many sessions with a task `wanted` takes, none of their tasks decoded: what a list cut
    /// by `newest` leaves out is told by it.
    fn count(&self, wanted: &dyn Fn(&Session) -> bool) -> usize;
    /// `session`'s one writer, for as long as it lives (K8): a second, in this process or
    /// another, is refused with [`HistoryError::Held`]. A session it leaves with no task is not
    /// kept.
    fn hold(&self, session: &Session) -> Result<Box<dyn Record>, HistoryError>;
}

/// A held session's writer: each change written as it comes, never the session rewritten whole.
pub trait Record: Send + Sync {
    /// A task that ended (legacy whole-turn write; kept for compatibility).
    fn turn(&self, turn: &Turn) -> Result<(), HistoryError>;
    /// The session's title, made after its first task began.
    fn title(&self, title: &str) -> Result<(), HistoryError>;
    /// Write-ahead start of a task before the agent loop runs (K8).
    fn begin_task(
        &self,
        _task_id: u64,
        _goal: &str,
        _model: &str,
        _at: u64,
    ) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Incremental step recorded as a tool call starts, a model turn finishes, or compaction runs.
    fn step_start(&self, _task_id: u64, _call_id: &str, _step: &Step) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Completion of an in-flight tool step identified by `call_id`.
    fn step_end(
        &self,
        _task_id: u64,
        _call_id: &str,
        _ms: u64,
        _failed: bool,
    ) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Commit the end of a task started with [`Record::begin_task`].
    fn end_task(
        &self,
        _task_id: u64,
        _status: &str,
        _answer: &str,
        _at: u64,
    ) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Append one conversation message to the WAL journal.
    fn message(&self, _message: &Message) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Record a conversation snapshot (and message running places) to the WAL.
    fn snapshot(
        &self,
        _messages: &[Message],
        _places: &[usize],
        _next_place: usize,
    ) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Record a conversation snapshot carrying its semantic [`SnapshotKind`], optional compaction
    /// boundary `upto`, and optional `<taken_out>` / `<summary>` `note_index`.
    fn snapshot_with(
        &self,
        messages: &[Message],
        places: &[usize],
        next_place: usize,
        _kind: SnapshotKind,
        _upto: Option<usize>,
        _note_index: Option<usize>,
    ) -> Result<(), HistoryError> {
        self.snapshot(messages, places, next_place)
    }
    /// Record a `/rewind` checkpoint before a task.
    fn checkpoint(&self, _goal: &str, _at: usize) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Record a `/rewind` truncating the conversation back to `to`.
    fn rewound(&self, _to: usize) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Record the active mode, lean-rules setting, and conversation workspace for accurate resume.
    fn configure(&self, _mode: &str, _lean: bool, _workspace: &str) -> Result<(), HistoryError> {
        Ok(())
    }
    /// Highest WAL sequence number written by this record so far.
    fn seq(&self) -> u64 {
        0
    }
}
