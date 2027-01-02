//! A session's prompt, in the interface: `llx` at a terminal, its first message (when one was
//! given) read as any entry is. Each entry is the next task, in the same conversation, workspace
//! and session, or one of the slash commands (`entry.rs`); `/exit` ends the session. The time
//! limit is per task, so waiting for the person to type never times out.

use crate::commands::{login, model};
use crate::compose::Rig;
use crate::exit;
use crate::mode;
use crate::server::Ui;
use protocol::Event;

use super::entry::{Entry, HELP, entry};

/// The session in `ui`, after `first` when it is given.
pub(crate) fn run(rig: &mut Rig, ui: &Ui, first: Option<&str>) -> i32 {
    ui.send(Event::Mode(rig.mode.get().name().to_string()));
    ui.send(header(rig));
    if !rig.session.turns.is_empty() {
        let turns = rig.session.turns.iter().map(crate::server::wire::turn);
        ui.send(Event::Earlier(turns.collect()));
    }
    // The banner's line for a session signed out.
    let provider = &rig.choice.provider;
    if provider.signed_in_by(rig.shared.workspace.env()).is_none() {
        let note = match provider.host(None) {
            Some(_) => format!("{}, or type /model.\n", provider.how_to_sign_in()),
            None => format!("Not signed in to {}: type /login.\n", provider.name()),
        };
        ui.send(Event::Note(note));
    }
    if let Some(first) = first
        && !carry_out(rig, ui, first)
    {
        return exit::OK;
    }
    // `llx acp --login`: the sign-in alone, then back to the client that asked for it.
    if rig.shared.options.once {
        return exit::OK;
    }
    while !crate::interrupt::terminating()
        && let Some(typed) = ui.next_entry()
    {
        if !typed.images.is_empty() {
            rig.attached = typed.images;
        }
        if !carry_out(rig, ui, &typed.text) || crate::interrupt::terminating() {
            return exit::OK;
        }
    }
    exit::OK
}

/// Carry out what `text` asks; false once the session is over: `/exit`, or the output's reader
/// gone.
fn carry_out(rig: &mut Rig, ui: &Ui, text: &str) -> bool {
    match entry(text) {
        None => true,
        Some(Entry::Exit) => false,
        // Run the task it asks for, if any; over once the output's reader is gone.
        Some(entry) => command(rig, ui, entry).is_none_or(|task| {
            rig.task(&task);
            !rig.output.closed()
        }),
    }
}

/// The session's header: the version, the model it thinks with, the workspace. Sent again when
/// the model changes, so the line printed last, and the one replayed on attach, names it.
pub(super) fn header(rig: &Rig) -> Event {
    Event::Header(vec![
        env!("CARGO_PKG_VERSION").to_string(),
        rig.choice.label(),
        super::sessions::home_relative(rig.shared.workspace.root()),
    ])
}

/// Carry out an entry that is not `/exit`; the task it asks to run, if any.
fn command(rig: &mut Rig, ui: &Ui, entry: Entry) -> Option<String> {
    let note = |text: &str| rig.output.note(text);
    match entry {
        Entry::Task(task) => return Some(task),
        Entry::Login => login::run(rig, ui),
        Entry::Model => model::run_model(rig, ui),
        Entry::Autocompact(size) => super::autocompact::run(rig, ui, &size),
        Entry::Rewind => crate::commands::rewind::run(rig, ui),
        Entry::Fork => fork_live(rig, ui),
        Entry::Help => note(HELP),
        Entry::Diff => note(&super::extras::diff(&rig.shared.workspace)),
        Entry::Copy => {
            if let Some(said) = super::extras::copy(rig) {
                note(said);
            }
        }
        Entry::Usage => note(&super::extras::usage(rig)),
        Entry::Status => note(&status(rig)),
        Entry::Modes => note(&mode::list(&rig.mode.get(), rig.shared.modes.all())),
        Entry::Switch(name) => match rig.shared.modes.named(&name) {
            Some(mode) => {
                note(&mode::switched(&mode));
                rig.switch(mode);
            }
            None => note(&format!(
                "unknown mode {name}: {}\n",
                rig.shared.modes.names()
            )),
        },
        Entry::Reasoning(up) => {
            let said = model::step_reasoning(rig, up);
            note(&said);
        }
        Entry::CycleMode => {
            let mode = rig.shared.modes.after(&rig.mode.get());
            note(&mode::switched(&mode));
            rig.switch(mode);
        }
        Entry::Unknown(command) => {
            // A plugin's skill, typed as a command (G3).
            let skill = rig.shared.plugins.skill_task(&format!("/{command}"));
            if skill.is_some() {
                return skill;
            }
            note(&format!("unknown command /{command}: /help lists them\n"));
        }
        // The interface opens a lane for `/new` typed at the prompt; one reaches the session
        // only kept for after a task, or as its first message.
        Entry::New => note("Nothing opened: /new opens a session when typed at the prompt.\n"),
        // `carry_out` ends the session first.
        Entry::Exit => {}
    }
    None
}

/// Fork the current live session into a new independent session with its full conversation,
/// turns, mode, lean flag, title, and `/rewind` checkpoints, then open it as a new lane so the
/// original lane stays intact under its own id.
fn fork_live(rig: &mut Rig, ui: &Ui) {
    use contracts::history::History as _;
    let old_id = rig.session.id.clone();
    let here = rig.shared.workspace.root().display().to_string();
    let mut forked = rig.shared.history.start();
    forked.workspace.clone_from(&here);
    forked.conversation_workspace.clone_from(&here);
    let turns_place = rig.session.turns_place();
    if !turns_place.is_empty() && turns_place != here {
        forked.turns_workspace = turns_place.to_string();
    }
    forked.forked_from = Some(old_id.clone());
    let title = rig
        .meta
        .current_title()
        .unwrap_or_else(|| rig.session.title.clone());
    if !title.is_empty() {
        forked.title = format!("{title} (fork)");
    }
    forked.turns.clone_from(&rig.session.turns);
    forked.active_turns.clone_from(&rig.session.active_turns);
    forked.turn_places.clone_from(&rig.session.turn_places);
    forked.checkpoints = rig
        .checkpoints
        .iter()
        .map(|cp| contracts::history::Checkpoint {
            goal: cp.goal.clone(),
            at: cp.at,
        })
        .collect();
    if let Some(conv) = rig.conversation.as_ref() {
        let (places, next_place) = conv.places();
        let (_, note_index) = agent::conversation::snapshot_meta(conv);
        forked.conversation = conv.messages().to_vec();
        forked.conversation_places = places;
        forked.conversation_next_place = next_place;
        forked.conversation_note = note_index;
        forked.conversation_prior = agent::conversation::prior_snapshots(conv);
    }
    let active_mode = rig.mode.get();
    // Persist the mode last told to the model (`rig.told`) in the WAL so resume sends a
    // `<mode_change>` notice if the user switched modes right before `/fork`, while still opening
    // the new lane's gate immediately in `active_mode` (P3-01).
    forked.mode = rig.told.name().to_string();
    forked.lean = matches!(rig.agent.rules, agent::agent::Rules::Lean);
    forked.updated = rig.session.updated.max(forked.created);
    let written = match rig.shared.history.write_fork(forked) {
        Ok(written) => written,
        Err(why) => {
            rig.output
                .note(&format!("llx: could not write forked session: {why}\n"));
            return;
        }
    };
    let new_id = written.id;
    if ui.open_fork(new_id.clone(), active_mode.name().to_string()) {
        rig.output.note(&format!(
            "Forked {old_id} -> {new_id} (opened in new lane)\n"
        ));
    } else {
        rig.output.note(&format!(
            "Forked {old_id} -> {new_id} (resume with `llx resume {new_id}`)\n"
        ));
    }
}

/// `/status`: what the next task runs with.
pub(crate) fn status(rig: &Rig) -> String {
    format!(
        "model      {} ({})\nworkspace  {}\nmode       {}\ncompact    {}\nsession    {} ({} tasks)\n",
        rig.choice.label(),
        login::signed(&rig.choice, rig.shared.workspace.env()),
        super::sessions::home_relative(rig.shared.workspace.root()),
        rig.mode.get().name(),
        super::autocompact::holds(rig),
        rig.session.id,
        rig.session.turns.len(),
    )
}

#[cfg(test)]
#[path = "repl_tests.rs"]
mod tests;
