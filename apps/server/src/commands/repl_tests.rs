use super::*;
use crate::testing::{answers, composed, fake_ui, users};

#[test]
fn switching_to_a_mode_that_is_not_one_changes_nothing() {
    composed(crate::modes::built("default"), true, answers(0), |rig| {
        assert_eq!(
            command(rig, &fake_ui().0, Entry::Switch("nope".into())),
            None
        );
        assert_eq!(rig.mode.get().name(), "default");
        assert_eq!(
            command(rig, &fake_ui().0, Entry::Switch("plan".into())),
            None
        );
        assert_eq!(rig.mode.get().name(), "plan");
        0
    });
}

#[test]
fn shift_tab_cycles_every_mode_and_tells_the_next_task() {
    composed(crate::modes::built("default"), true, answers(6), |rig| {
        for expected in [
            crate::modes::built("plan"),
            crate::modes::built("bypass"),
            crate::modes::built("default"),
        ]
        .into_iter()
        .cycle()
        .take(6)
        {
            assert_eq!(command(rig, &fake_ui().0, entry("\u{1b}[Z").unwrap()), None);
            assert_eq!(rig.mode.get(), expected);
            assert_eq!(rig.task("continue"), exit::OK);
            let messages = users(rig);
            assert!(
                messages[messages.len() - 2].starts_with(&format!(
                    "<mode_change>\nThe mode is now {}: ",
                    expected.name()
                )),
                "the next task must hear the cycled mode: {messages:?}"
            );
            assert_eq!(messages.last().unwrap(), "Goal: continue");
        }
        0
    });
}

#[expect(
    clippy::disallowed_methods,
    reason = "test desk channel matching Peer::set_desk's Sender"
)]
#[test]
fn live_fork_preserves_plan_mode_and_async_title_without_escalating_to_bypass() {
    composed(crate::modes::built("bypass"), true, answers(1), |rig| {
        let (desk_tx, desk_rx) = std::sync::mpsc::channel();
        let peer = crate::server::Peer::stream(|_| {});
        peer.set_desk(desk_tx);
        let ui = Ui::new(peer);

        // Process started in `bypass`, then user switched down to `plan` and got an async title.
        assert_eq!(command(rig, &ui, Entry::Switch("plan".into())), None);
        assert_eq!(rig.mode.get().name(), "plan");
        rig.task("inspect repository");
        rig.meta.title("Async Repo Title");

        assert_eq!(command(rig, &ui, Entry::Fork), None);
        let req = desk_rx
            .try_recv()
            .expect("/fork must request desk to open the new fork");
        let crate::desk::Request::OpenFork { id, mode } = req else {
            panic!("expected Request::OpenFork, got {req:?}");
        };
        assert_eq!(
            mode, "plan",
            "live /fork must never escalate back to bypass"
        );

        // Opening via `seat_loaded` with the trusted fork mode pins the new lane to `plan` and
        // preserves the async title and checkpoints.
        let forked_seat = rig
            .shared
            .seat_loaded(&id, Some(&mode), None)
            .expect("forked session must load cleanly");
        assert_eq!(forked_seat.session.title, "Async Repo Title (fork)");
        assert_eq!(
            forked_seat.mode.as_ref().unwrap().get().name(),
            "plan",
            "forked lane ModeCell must stay in plan"
        );
        assert_eq!(forked_seat.session.checkpoints.len(), 1);
        0
    });
}

#[expect(
    clippy::disallowed_methods,
    reason = "test desk channel matching Peer::set_desk's Sender"
)]
#[test]
fn live_fork_before_first_task_on_legacy_session_preserves_active_turns() {
    use crate::compose::{Models, assemble};
    use crate::interrupt::Interrupt;
    use crate::testing::{Scratch, ScriptedChat, quiet, setup};
    use contracts::history::History as _;

    let scratch = Scratch::new();
    let (shared, _) = setup(&scratch, crate::modes::built("bypass"), true);
    let root = shared.workspace.root().display().to_string();
    let id = "1700000000-0181";
    let path = shared.history.dir.join(format!("{id}.jsonl"));
    std::fs::create_dir_all(&shared.history.dir).unwrap();
    let legacy = format!(
        "{{\"type\":\"session\",\"id\":\"{id}\",\"created\":10,\"workspace\":{}}}\n\
         {{\"type\":\"turn\",\"goal\":\"old one\",\"answer\":\"a1\",\"status\":\"done\",\"at\":11}}\n\
         {{\"type\":\"turn\",\"goal\":\"old two\",\"answer\":\"a2\",\"status\":\"done\",\"at\":12}}\n",
        serde_json::to_string(&root).unwrap()
    );
    std::fs::write(&path, legacy).unwrap();

    let loaded = shared.history.load(id).unwrap();
    let seat = shared.seat(loaded, None).unwrap();
    let chat = ScriptedChat::new(vec![]);
    let (desk_tx, desk_rx) = std::sync::mpsc::channel();
    let peer = crate::server::Peer::stream(|_| {});
    peer.set_desk(desk_tx);
    let ui = Ui::new(peer);

    assemble(
        &shared,
        seat,
        Models {
            chat: &chat,
            live: None,
            namer: None,
        },
        &quiet(),
        &Interrupt::new(),
        |rig| {
            assert!(rig.conversation.is_none(), "0.18.0 session has no conv");
            assert_eq!(command(rig, &ui, Entry::Fork), None);
            0
        },
    );

    let crate::desk::Request::OpenFork { id: fork_id, .. } = desk_rx.try_recv().unwrap() else {
        panic!("expected OpenFork request");
    };
    let forked = shared.history.load(&fork_id).unwrap();
    let active: Vec<&str> = forked
        .active_turn_list()
        .into_iter()
        .map(|t| t.goal.as_str())
        .collect();
    assert_eq!(
        active,
        ["old one", "old two"],
        "live /fork on a legacy 0.18.0 session before its first new task must keep prior turns active"
    );
}
