//! A conversation taken back to a place, whatever went out of it since, and asked something that is
//! not kept.

use contracts::chat::Message;
use contracts::history::PriorConversation;

use super::gone::Gone;
use super::{Conversation, Messages};

/// Maximum summary snapshots retained for rewind, bounding memory in long sessions.
const MAX_BEFORE: usize = 4;

/// The conversation as it was before it was summed up, and the place the summary stands before.
#[derive(Debug)]
pub(super) struct Before {
    pub(super) upto: usize,
    pub(super) whole: Box<Conversation>,
}

/// Drop snapshots older than [`MAX_BEFORE`] so repeated summaries never accumulate unbounded
/// full-history copies.
pub(super) fn trim_depth(mut head: &mut Option<Before>) {
    for _ in 0..MAX_BEFORE {
        let Some(before) = head else {
            return;
        };
        head = &mut before.whole.before;
    }
    *head = None;
}

impl Conversation {
    /// Where the next message will stand: what a rewind to before it names, whatever goes out of the
    /// conversation meanwhile.
    pub fn place(&self) -> usize {
        self.messages.next()
    }

    /// The conversation as it was before message `to` was said ([`Conversation::place`]).
    pub fn rewind(&mut self, to: usize) {
        // A summary of what came later too tells what is to be undone: the conversation it was made
        // of comes back, with the shelf as long as it is by now.
        while let Some(before) = self.before.take_if(|before| to < before.upto) {
            let shelf = self.gone.shelf.take();
            *self = *before.whole;
            self.gone.shelf = shelf;
        }
        // If rewinding past snapshots dropped by MAX_BEFORE, drop the summary of undone work.
        if to < self.summarized_upto {
            self.gone.account.clear();
            self.untell();
            self.summarized_upto = 0;
        }
        self.messages.before(to);
        self.persisted = self.persisted.min(self.messages().len());
        // What the last pass left is no measure of a conversation taken back.
        self.settled = 0;
    }

    /// What `answer` makes of the conversation with `question` at its end, which is not kept.
    pub(crate) fn aside<T>(&mut self, question: String, answer: impl FnOnce(&[Message]) -> T) -> T {
        let place = self.place();
        self.messages.push(Message::User(question));
        let answered = answer(self.messages());
        self.messages.before(place);
        answered
    }
}

/// Restore a persisted [`Conversation`] preserving its WAL running `places`, `next_place`, and
/// pre-compaction rewind snapshots across restarts; any open calls are answered with `unanswered`.
pub fn restore(
    messages: Vec<Message>,
    places: &[usize],
    next_place: usize,
    unanswered: &str,
) -> Conversation {
    restore_with_prior(messages, places, next_place, None, &[], unanswered)
}

/// As [`restore`], additionally rebuilding the bounded `before` compaction chain from `prior`
/// (oldest to newest) and preserving `note_index` so `/rewind` and subsequent compactions match
/// an uninterrupted in-memory session. Missing tool results in partial parallel batches are
/// inserted in the model's exact `calls` order (C4).
pub fn restore_with_prior(
    messages: Vec<Message>,
    places: &[usize],
    next_place: usize,
    note_index: Option<usize>,
    prior: &[PriorConversation],
    unanswered: &str,
) -> Conversation {
    restore_session(messages, places, next_place, note_index, prior, unanswered).0
}

/// As [`restore_with_prior`], also returning `true` when open tool calls were synthetically
/// answered or a tool-result batch was reordered — signaling that the caller must write a
/// `Replace` WAL snapshot before the next task's `TaskBegin` so repaired results are persisted
/// once in model call order without duplicating shifted results (P1-A, P2-D).
pub fn restore_session(
    mut messages: Vec<Message>,
    places: &[usize],
    mut next_place: usize,
    mut note_index: Option<usize>,
    prior: &[PriorConversation],
    unanswered: &str,
) -> (Conversation, bool) {
    let mut before: Option<Before> = None;
    let mut summarized_upto = 0usize;
    for snap in prior {
        let gone = restored_gone(&snap.messages, snap.note_index);
        let whole = Conversation {
            messages: Messages::of_placed_with_note(
                snap.messages.clone(),
                &snap.places,
                snap.next_place,
                snap.note_index,
            ),
            ratio: 1.0,
            settled: 0,
            gone,
            before: before.take(),
            summarized_upto,
            persisted: snap.messages.len(),
        };
        summarized_upto = snap.upto;
        before = Some(Before {
            upto: snap.upto,
            whole: Box::new(whole),
        });
    }
    trim_depth(&mut before);
    let loaded = messages.len();
    let mut placed: Vec<usize> = if !places.is_empty() && places.len() == messages.len() {
        places.to_vec()
    } else {
        vec![]
    };
    let mutated = close_open_calls_in_order(
        &mut messages,
        &mut placed,
        &mut next_place,
        &mut note_index,
        unanswered,
    );
    // When `mutated` is true, mark all repaired messages as covered by the caller's pre-task
    // `Replace` snapshot so incremental `sync_new()` never appends shifted tail results twice.
    let persisted = if mutated { messages.len() } else { loaded };
    let gone = restored_gone(&messages, note_index);
    (
        Conversation {
            messages: Messages::of_placed_with_note(messages, &placed, next_place, note_index),
            ratio: 1.0,
            settled: 0,
            gone,
            before,
            summarized_upto,
            persisted,
        },
        mutated,
    )
}

fn restored_gone(messages: &[Message], note_index: Option<usize>) -> Gone {
    let mut gone = Gone::default();
    if let Some(Message::User(text)) = note_index.and_then(|idx| messages.get(idx)) {
        gone.restore_from_note(text);
    }
    gone
}

/// Insert synthetic `unanswered` results directly inside each assistant batch that has missing
/// tool results and sort that batch to match `calls` order, preserving C4 prompt-cache order even
/// after a partial parallel batch crash. Returns `true` if any message was inserted or reordered.
fn close_open_calls_in_order(
    messages: &mut Vec<Message>,
    places: &mut Vec<usize>,
    next_place: &mut usize,
    note_index: &mut Option<usize>,
    unanswered: &str,
) -> bool {
    let mut mutated = false;
    let has_places = !places.is_empty() && places.len() == messages.len();
    if has_places {
        *next_place = (*next_place).max(places.last().map_or(0, |&p| p + 1));
    }
    let mut i = 0;
    while i < messages.len() {
        let call_ids: Vec<String> = match &messages[i] {
            Message::Assistant { calls, .. } if !calls.is_empty() => {
                calls.iter().map(|c| c.id.clone()).collect()
            }
            Message::System(_)
            | Message::User(_)
            | Message::Assistant { .. }
            | Message::ToolResult { .. }
            | Message::Image { .. } => {
                i += 1;
                continue;
            }
        };
        let start = i + 1;
        let mut end = start;
        while end < messages.len() && matches!(messages[end], Message::ToolResult { .. }) {
            end += 1;
        }
        let mut added = 0usize;
        for cid in &call_ids {
            let present = messages[start..end]
                .iter()
                .any(|m| matches!(m, Message::ToolResult { id, .. } if id == cid));
            if !present {
                messages.insert(
                    end,
                    Message::ToolResult {
                        id: cid.clone(),
                        content: unanswered.to_string(),
                        seen: vec![],
                        failed: false,
                    },
                );
                if has_places {
                    if end == places.len() {
                        places.push(*next_place);
                        *next_place = next_place.saturating_add(1);
                    } else {
                        // Malformed mid-history open call: drop sparse places so replay stays
                        // strictly monotonic.
                        places.clear();
                    }
                }
                if let Some(note) = note_index.as_mut()
                    && *note >= end
                {
                    *note += 1;
                }
                end += 1;
                added += 1;
            }
        }
        if added > 0 {
            mutated = true;
        }
        if end - start > 1 {
            let rank = |msg: &Message| match msg {
                Message::ToolResult { id, .. } => call_ids
                    .iter()
                    .position(|cid| cid == id)
                    .unwrap_or(usize::MAX),
                Message::System(_)
                | Message::User(_)
                | Message::Assistant { .. }
                | Message::Image { .. } => usize::MAX,
            };
            if !messages[start..end].is_sorted_by_key(rank) {
                messages[start..end].sort_by_cached_key(rank);
                mutated = true;
            }
        }
        i = end;
    }
    mutated
}

/// Exact compaction boundary `upto` (when a summary is held) and `<taken_out>`/`<summary>` note
/// index on `conversation`, persisted on WAL snapshots so restart/fork needs no heuristic.
pub fn snapshot_meta(conversation: &Conversation) -> (Option<usize>, Option<usize>) {
    let upto = (conversation.summarized_upto > 0).then_some(conversation.summarized_upto);
    (upto, conversation.messages.note_index())
}

/// Persist a complete recovery snapshot chain (`prior` from oldest to newest, followed by the
/// active snapshot) using `SnapshotKind::Recovery` for the base and `SnapshotKind::Compaction` for
/// each subsequent level so exact `upto` and `note_index` survive recovery (P1-01, P1-06).
pub fn persist_recovery(
    record: &dyn contracts::history::Record,
    prior: &[PriorConversation],
    (messages, places, next_place, note_index): (&[Message], &[usize], usize, Option<usize>),
) -> Result<(), contracts::history::HistoryError> {
    use contracts::history::SnapshotKind;
    let mut prev_upto = None;
    for snap in prior {
        let kind = prev_upto.map_or(SnapshotKind::Recovery, |_| SnapshotKind::Compaction);
        record.snapshot_with(
            &snap.messages,
            &snap.places,
            snap.next_place,
            kind,
            prev_upto,
            snap.note_index,
        )?;
        prev_upto = Some(snap.upto);
    }
    let kind = prev_upto.map_or(SnapshotKind::Recovery, |_| SnapshotKind::Compaction);
    record.snapshot_with(messages, places, next_place, kind, prev_upto, note_index)
}

/// Pre-compaction snapshots held on `conversation`, ordered oldest to newest, for live `/fork`
/// persistence so forked lanes keep exact pre-compaction `/rewind` fidelity.
pub fn prior_snapshots(conversation: &Conversation) -> Vec<PriorConversation> {
    let mut out = Vec::new();
    let mut cur = conversation.before.as_ref();
    while let Some(before) = cur {
        let (places, next_place) = before.whole.places();
        out.push(PriorConversation {
            upto: before.upto,
            messages: before.whole.messages().to_vec(),
            places,
            next_place,
            note_index: before.whole.messages.note_index(),
        });
        cur = before.whole.before.as_ref();
    }
    out.reverse();
    out
}
