//! Stateful WAL replay helpers: tracks running message places, pre-compaction snapshots, active
//! un-rewound turns, per-turn workspaces, and in-flight task steps across restarts (`journal/read.rs`).

use std::path::Path;

use contracts::chat::Message;
use contracts::history::{PriorConversation, Session, SnapshotKind, Step, Turn};

use crate::blobs;

/// Maximum pre-compaction snapshots retained during replay (matches `agent::conversation::place`).
const MAX_PRIOR: usize = 4;

/// Running message place coordinates and turn origins maintained during replay so `/rewind`
/// checkpoints, pre-compaction restores, and interrupted-task recovery stay exact across restarts.
#[derive(Default)]
pub(super) struct Replay {
    pub(super) places: Vec<usize>,
    pub(super) next_place: usize,
    /// Conversation running place at which each recorded turn began (`None` for legacy 0.18.0 or
    /// prior-workspace turns predating the current conversation, P2-3).
    pub(super) turn_places: Vec<Option<usize>>,
}

/// An in-flight WAL task being replayed from `TaskBegin` until `TaskEnd` (or EOF on crash).
pub(super) struct OpenTask {
    pub(super) task_id: u64,
    pub(super) goal: String,
    pub(super) at: u64,
    pub(super) workspace: String,
    pub(super) start_place: usize,
    pub(super) steps: Vec<(String, Step)>,
    pub(super) pending_calls: Vec<String>,
}

impl OpenTask {
    pub(super) fn finish(self, status: String, answer: String, at: u64, crashed: bool) -> Turn {
        let mut steps: Vec<Step> = self
            .steps
            .into_iter()
            .map(|(call_id, mut step)| {
                if crashed && !call_id.is_empty() && self.pending_calls.contains(&call_id) {
                    step.failed = true;
                }
                step
            })
            .collect();
        steps.sort_by_cached_key(|step| step.at_ms);
        Turn {
            goal: self.goal,
            answer,
            status,
            at,
            workspace: self.workspace,
            steps,
        }
    }
}

pub(super) fn bump(session: &mut Session, seq: u64) {
    session.seq = session.seq.max(seq);
}

pub(super) fn record_turn(
    session: &mut Session,
    replay: &mut Replay,
    mut turn: Turn,
    start_place: Option<usize>,
) {
    if turn.workspace.is_empty() {
        turn.workspace = session.conversation_place().to_string();
    }
    session.record(turn);
    replay.turn_places.push(start_place);
}

/// Finalize an interrupted task. Pass `hydrate_dir = Some(dir)` ONLY when `session.conversation`
/// has not yet been hydrated (mid-replay `apply_task_begin`); pass `None` at EOF after the main
/// hydration pass so escaped literal prefixes are never stripped twice (P2-02).
pub(super) fn finish_interrupted(
    session: &mut Session,
    replay: &mut Replay,
    in_flight: OpenTask,
    hydrate_dir: Option<&Path>,
) {
    let start_place = in_flight.start_place;
    let start = replay.places.partition_point(|&p| p < start_place);
    let mut answer = last_assistant_text(&session.conversation[start..]);
    if let Some(dir) = hydrate_dir {
        blobs::resolve_in_place(dir, &mut answer);
    }
    let at = in_flight.at;
    let turn = in_flight.finish("interrupted".into(), answer, at, true);
    record_turn(session, replay, turn, Some(start_place));
}

pub(super) fn apply_task_begin(
    session: &mut Session,
    open: &mut Option<OpenTask>,
    replay: &mut Replay,
    dir: Option<&Path>,
    (seq, task_id, goal, at): (u64, u64, String, u64),
) {
    bump(session, seq);
    if let Some(prev) = open.take() {
        finish_interrupted(session, replay, prev, dir);
    }
    *open = Some(OpenTask {
        task_id,
        goal,
        at,
        workspace: session.conversation_place().to_string(),
        start_place: replay.next_place,
        steps: vec![],
        pending_calls: vec![],
    });
}

pub(super) struct SnapshotData {
    pub(super) seq: u64,
    pub(super) messages: Vec<Message>,
    pub(super) places: Vec<usize>,
    pub(super) next_place: usize,
    pub(super) kind: Option<SnapshotKind>,
    pub(super) upto: Option<usize>,
    pub(super) note_index: Option<usize>,
}

pub(super) fn apply_snapshot(
    session: &mut Session,
    open: &mut Option<OpenTask>,
    replay: &mut Replay,
    snap: SnapshotData,
) {
    bump(session, snap.seq);
    let len = snap.messages.len();
    // Compaction notes (`Messages::set_note`) legitimately share a neighbor's place (P1-B).
    let monotonic = snap.places.windows(2).all(|w| w[0] <= w[1]);
    let has_places = !snap.places.is_empty() && snap.places.len() == len && monotonic;
    let (new_places, new_next) = if has_places {
        let floor = snap.places.last().map_or(0, |&p| p.saturating_add(1));
        (snap.places, snap.next_place.max(floor))
    } else {
        ((0..len).collect(), len)
    };
    if len == 0 {
        session.conversation.clear();
        session.conversation_prior.clear();
        session.conversation_note = None;
        session.checkpoints.clear();
        replay.places.clear();
        replay.next_place = 0;
        replay.turn_places.fill(None);
        if let Some(task) = open.as_mut() {
            task.start_place = 0;
        }
        return;
    }
    let fallback_upto = || {
        compaction_upto(
            &session.conversation,
            &replay.places,
            replay.next_place,
            &snap.messages,
            &new_places,
        )
    };
    let save_prior = match snap.kind {
        Some(SnapshotKind::Recovery) => {
            session.conversation_prior.clear();
            None
        }
        Some(SnapshotKind::Replace) => None,
        Some(SnapshotKind::Compaction) => {
            (!session.conversation.is_empty()).then(|| snap.upto.unwrap_or_else(fallback_upto))
        }
        None => (!session.conversation.is_empty()
            && new_next >= replay.next_place
            && (snap.messages != session.conversation || new_places != replay.places))
            .then(|| snap.upto.unwrap_or_else(fallback_upto)),
    };
    if let Some(upto) = save_prior {
        session.conversation_prior.push(PriorConversation {
            upto,
            messages: std::mem::take(&mut session.conversation),
            places: std::mem::take(&mut replay.places),
            next_place: replay.next_place,
            note_index: session.conversation_note,
        });
        if session.conversation_prior.len() > MAX_PRIOR {
            let excess = session.conversation_prior.len() - MAX_PRIOR;
            session.conversation_prior.drain(..excess);
        }
    }
    session.conversation = snap.messages;
    session.conversation_note = snap.note_index.filter(|&idx| idx < len);
    replay.places = new_places;
    replay.next_place = new_next;
    if !has_places {
        session.checkpoints.retain(|cp| cp.at <= len);
        if let Some(task) = open.as_mut() {
            task.start_place = task.start_place.min(len);
        }
    }
}

/// First unchanged suffix place between `old` and `new`, used only as a backwards-compatible
/// fallback for legacy snapshots that did not record explicit `upto`.
fn compaction_upto(
    old_msgs: &[Message],
    old_places: &[usize],
    old_next: usize,
    new_msgs: &[Message],
    new_places: &[usize],
) -> usize {
    let matched = old_msgs
        .iter()
        .zip(old_places)
        .rev()
        .zip(new_msgs.iter().zip(new_places).rev())
        .take_while(|(a, b)| a == b)
        .count();
    if matched == 0 {
        old_next
    } else {
        old_places[old_places.len() - matched]
    }
}

pub(super) fn apply_rewound(
    session: &mut Session,
    open: &mut Option<OpenTask>,
    replay: &mut Replay,
    dir: Option<&Path>,
    seq: u64,
    to: usize,
) {
    bump(session, seq);
    // Finalize an interrupted task at or after the rewind point before filtering `active_turns`:
    // its spend stays in `session.turns` (P3 #7) while `active_turns` excludes it (P1-05).
    if let Some(in_flight) = open.take_if(|task| task.start_place >= to) {
        finish_interrupted(session, replay, in_flight, dir);
    }
    while let Some(prior) = session.conversation_prior.pop_if(|p| to < p.upto) {
        session.conversation = prior.messages;
        session.conversation_note = prior.note_index;
        replay.places = prior.places;
        replay.next_place = prior.next_place;
    }
    if to == 0 {
        session.conversation.clear();
        session.conversation_prior.clear();
        session.conversation_note = None;
        replay.places.clear();
        replay.next_place = 0;
    } else {
        let keep = replay
            .places
            .partition_point(|&p| p < to)
            .max(1)
            .min(session.conversation.len());
        session.conversation.truncate(keep);
        replay.places.truncate(keep);
        replay.next_place = to.max(1);
        if session.conversation_note.is_some_and(|idx| idx >= keep) {
            session.conversation_note = None;
        }
    }
    session.checkpoints.retain(|cp| cp.at < to);
    let active = session
        .active_turns
        .get_or_insert_with(|| (0..session.turns.len()).collect());
    // Keep turns predating this conversation (`None`, e.g. 0.18.0 or earlier workspace) active
    // even when rewinding the first task of a fresh conversation (`to == 0`, P2-3).
    active.retain(|&idx| {
        replay
            .turn_places
            .get(idx)
            .copied()
            .flatten()
            .is_none_or(|at| at < to)
    });
}

pub(super) fn apply_step_start(
    session: &mut Session,
    open: &mut Option<OpenTask>,
    seq: u64,
    task_id: u64,
    call: String,
    step: Step,
) {
    bump(session, seq);
    if let Some(task) = open.as_mut().filter(|t| t.task_id == task_id) {
        if !call.is_empty() {
            task.pending_calls.push(call.clone());
        }
        task.steps.push((call, step));
    }
}

pub(super) fn apply_step_end(
    session: &mut Session,
    open: &mut Option<OpenTask>,
    seq: u64,
    task_id: u64,
    call_id: &str,
    ms: u64,
    failed: bool,
) {
    bump(session, seq);
    if let Some(task) = open.as_mut().filter(|t| t.task_id == task_id) {
        if let Some((_, step)) = task.steps.iter_mut().rev().find(|(id, _)| id == call_id) {
            step.ms = ms;
            step.failed = failed;
        }
        task.pending_calls.retain(|id| id != call_id);
    }
}

pub(super) fn last_assistant_text(messages: &[Message]) -> String {
    messages
        .iter()
        .rev()
        .find_map(|msg| {
            if let Message::Assistant { text: Some(t), .. } = msg
                && !t.trim().is_empty()
            {
                return Some(t.clone());
            }
            None
        })
        .unwrap_or_default()
}
