//! `/rewind` (also `/undo`, or Esc Esc on an empty prompt): the conversation back to before one
//! of its tasks, the task's words back in the prompt to change. Files stay as they are: the model
//! changes them through the shell, and nothing records a command's files (ARCHITECTURE.md B4).

use crate::compose::Rig;
use crate::picker::{Item, Terminal};
use crate::printable::{clipped, one_line};
use crate::server::Ui;
use protocol::Event;

/// Characters of a task shown in the list.
const SHOWN: usize = 70;

pub(super) fn run(rig: &mut Rig, ui: &Ui) {
    let said = steps(rig, &mut ui.clone());
    rig.output.note(&said);
}

fn steps(rig: &mut Rig, terminal: &mut dyn Terminal) -> String {
    let tasks = &rig.checkpoints;
    if tasks.is_empty() {
        return "Nothing to rewind: no task yet in this conversation.\n".into();
    }
    // The newest first: the usual rewind is one step back.
    let items: Vec<Item> = tasks
        .iter()
        .rev()
        .map(|task| {
            let shown = crate::server::wire::shown(&task.goal);
            let line = shown.lines().next().unwrap_or("");
            Item::new(clipped(&one_line(line), SHOWN), "", false)
        })
        .collect();
    let Some(picked) = terminal.pick("Rewind the conversation to before", &items) else {
        return "Nothing changed.\n".into();
    };
    let index = tasks.len() - 1 - picked;
    let dropped = tasks.len() - index;
    // The task picked is taken out with those after it: they are forgotten.
    let Some(task) = rig.checkpoints.drain(index..).next() else {
        return "Nothing changed.\n".into();
    };
    let active = rig
        .session
        .active_turns
        .get_or_insert_with(|| (0..rig.session.turns.len()).collect());
    if rig.session.turn_places.len() == rig.session.turns.len() {
        // Preserve turns predating this conversation (`None`, e.g. legacy 0.18.0 or prior
        // workspace) even when rewinding back to `task.at == 0` (P2-3).
        active.retain(|&idx| {
            rig.session
                .turn_places
                .get(idx)
                .copied()
                .flatten()
                .is_none_or(|at| at < task.at)
        });
    } else {
        active.truncate(active.len().saturating_sub(dropped));
    }
    match &mut rig.conversation {
        Some(conversation) if task.at > 0 => conversation.rewind(task.at),
        _ => rig.conversation = None,
    }
    // Only write the follow-up `Replace` / empty snapshot when `Rewound` persisted cleanly: if
    // `Rewound` failed, writing an empty snapshot before its replay would mark rewound turns as
    // pre-conversation `None` and leave them active (Round 5 P3 #3).
    if rig.meta.rewound(task.at) {
        match &mut rig.conversation {
            Some(conversation) => {
                let (places, next_place) = conversation.places();
                let (_, note_index) = agent::conversation::snapshot_meta(conversation);
                rig.meta.snapshot_with(
                    conversation.messages(),
                    &places,
                    next_place,
                    contracts::history::SnapshotKind::Replace,
                    None,
                    note_index,
                );
                conversation.set_persisted(conversation.messages().len());
            }
            None => rig.meta.snapshot(&[], &[], 0),
        }
    }
    rig.snapshot_wal = false;
    rig.agents.forget(rig.output);
    // The person's own words go back in the prompt; what came from the background does not.
    if let Some(ui) = &rig.ui
        && crate::server::wire::shown(&task.goal) == task.goal
    {
        ui.send(Event::Prefill(task.goal));
    }
    "Rewound: the conversation is back to before it; the files stay as they are.\n".into()
}

#[cfg(test)]
#[path = "rewind_tests.rs"]
mod tests;
