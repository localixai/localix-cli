//! Wire format of each line in a session's write-ahead JSON Lines log (`journal.rs`).

use std::borrow::Cow;

use contracts::chat::Message;
use contracts::history::{SnapshotKind, Step, Turn};
use serde::{Deserialize, Serialize};

/// One line of a session's file: borrowed as written, owned as read. Its JSON is `wire`'s: one
/// object, its kind in `type`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Line<'a> {
    Session {
        id: String,
        created: u64,
        workspace: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        turns_workspace: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        forked_from: Option<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        name: String,
    },
    Turn(Cow<'a, Turn>),
    Title {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        title: Cow<'a, str>,
        /// Original author sequence when re-sequenced during sync merge, preserving LWW
        /// convergence and preventing title rollback or ping-pong across peers (P2-2).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin_seq: Option<u64>,
    },
    TaskBegin {
        #[serde(default)]
        seq: u64,
        task_id: u64,
        goal: Cow<'a, str>,
        #[serde(default, skip_serializing_if = "str::is_empty")]
        model: Cow<'a, str>,
        at: u64,
    },
    StepStart {
        #[serde(default)]
        seq: u64,
        task_id: u64,
        #[serde(default, skip_serializing_if = "str::is_empty")]
        call_id: Cow<'a, str>,
        step: Cow<'a, Step>,
    },
    StepEnd {
        #[serde(default)]
        seq: u64,
        task_id: u64,
        call_id: Cow<'a, str>,
        ms: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        failed: bool,
    },
    TaskEnd {
        #[serde(default)]
        seq: u64,
        task_id: u64,
        status: Cow<'a, str>,
        answer: Cow<'a, str>,
        at: u64,
    },
    Msg {
        #[serde(default)]
        seq: u64,
        message: Cow<'a, Message>,
    },
    Snapshot {
        #[serde(default)]
        seq: u64,
        messages: Cow<'a, [Message]>,
        #[serde(default, skip_serializing_if = "is_empty_slice")]
        places: Cow<'a, [usize]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        next_place: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<SnapshotKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upto: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note_index: Option<usize>,
    },
    ActiveTurns {
        #[serde(default)]
        seq: u64,
        indices: Vec<usize>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        places: Vec<Option<usize>>,
    },
    Checkpoint {
        #[serde(default)]
        seq: u64,
        goal: Cow<'a, str>,
        at: usize,
    },
    Rewound {
        #[serde(default)]
        seq: u64,
        to: usize,
    },
    Config {
        #[serde(default)]
        seq: u64,
        #[serde(default, skip_serializing_if = "str::is_empty")]
        mode: Cow<'a, str>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        lean: bool,
        #[serde(default, skip_serializing_if = "str::is_empty")]
        workspace: Cow<'a, str>,
    },
}

impl Line<'_> {
    /// Committed WAL sequence number of this line (0 for unsequenced legacy/header lines).
    pub(crate) fn seq(&self) -> u64 {
        match self {
            Self::Session { .. } | Self::Turn(_) => 0,
            Self::Title { seq, .. } => seq.unwrap_or(0),
            Self::TaskBegin { seq, .. }
            | Self::StepStart { seq, .. }
            | Self::StepEnd { seq, .. }
            | Self::TaskEnd { seq, .. }
            | Self::Msg { seq, .. }
            | Self::Snapshot { seq, .. }
            | Self::ActiveTurns { seq, .. }
            | Self::Checkpoint { seq, .. }
            | Self::Rewound { seq, .. }
            | Self::Config { seq, .. } => *seq,
        }
    }
}

fn is_empty_slice(slice: &[usize]) -> bool {
    slice.is_empty()
}

/// Parse one committed `\n`-terminated raw WAL line, tolerating legacy 0.18.0 truncated-plus-newline
/// lines before the first sequenced WAL event (`seq > 0`), while strictly checking the header
/// (`is_header`) and every line after a sequenced event (P2-03, P2-B).
pub(crate) fn parse_committed_line<'a>(
    id: &str,
    offset: usize,
    raw: &'a [u8],
    is_header: bool,
    saw_sequenced: &mut bool,
) -> Result<Option<(&'a str, Line<'a>)>, contracts::history::HistoryError> {
    let parsed = std::str::from_utf8(raw)
        .map_err(|error| format!("corrupt WAL UTF-8 at byte {offset}: {error}"))
        .and_then(|text| {
            Line::read(text)
                .map(|line| (text, line))
                .map_err(|error| format!("corrupt WAL JSON at byte {offset}: {error}"))
        });
    match parsed {
        Ok((text, line)) => {
            if line.seq() > 0 {
                *saw_sequenced = true;
            }
            Ok(Some((text, line)))
        }
        Err(_) if !is_header && !*saw_sequenced => Ok(None),
        Err(why) => Err(contracts::history::HistoryError::Corrupt {
            id: id.to_string(),
            why,
        }),
    }
}

/// Reorder any contiguous run of `Message::ToolResult` immediately following an
/// `Message::Assistant { calls, .. }` to match the model's `calls` order by `call.id` (C4).
pub(super) fn normalize_tool_result_order(messages: &mut [Message]) {
    let mut i = 0;
    while i < messages.len() {
        let Message::Assistant { calls, .. } = &messages[i] else {
            i += 1;
            continue;
        };
        if calls.len() <= 1 {
            i += 1;
            continue;
        }
        let call_ids: Vec<String> = calls.iter().map(|c| c.id.clone()).collect();
        let start = i + 1;
        let mut end = start;
        while end < messages.len() && matches!(messages[end], Message::ToolResult { .. }) {
            end += 1;
        }
        if end - start > 1 {
            messages[start..end].sort_by_cached_key(|msg| match msg {
                Message::ToolResult { id, .. } => {
                    call_ids.iter().position(|c| c == id).unwrap_or(usize::MAX)
                }
                Message::System(_)
                | Message::User(_)
                | Message::Assistant { .. }
                | Message::Image { .. } => usize::MAX,
            });
        }
        i = end;
    }
}
