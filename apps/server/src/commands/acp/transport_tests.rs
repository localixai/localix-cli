use protocol::{End, Event, Writing};

use super::*;
use crate::server::Ui;

#[test]
fn a_reply_as_it_is_written_takes_no_place_in_a_mailbox_nobody_reads() {
    // The connection's thread is busy (a client slow to read, a host asked what it runs) while a
    // lane and its agent write long replies: their words are not ACP's, and must not end it.
    let (send, inbox) = sync_channel(MAILBOX);
    let overflow = Arc::new(AtomicBool::new(false));
    let mail = Mail {
        send,
        overflow: Arc::clone(&overflow),
    };
    let peer = super::super::posting(mail);
    let ui = Ui::new(peer);
    let (lane, agent) = (ui.for_lane("lane"), ui.for_lane("agent"));
    for _ in 0..3 * MAILBOX {
        lane.send(Event::Writing(Writing::More("word ".into())));
        agent.send(Event::Writing(Writing::Thought("so ".into())));
    }
    for over in [Writing::Again, Writing::Over] {
        lane.send(Event::Writing(over));
    }
    lane.send(Event::Answer("Done.".into()));
    lane.send(Event::TaskEnded(End {
        status: "done".into(),
        millis: 0,
        turns: 1,
        speed: None,
        cost: 0.0,
    }));
    assert!(!overflow.load(Ordering::Acquire), "the mailbox is full");
    let heard: Vec<Input> = inbox.try_iter().collect();
    assert!(
        matches!(
            heard.as_slice(),
            [
                Input::Frame(ToClient::Event { event: Event::Answer(text), .. }),
                Input::Frame(ToClient::Event { event: Event::TaskEnded(_), .. }),
            ] if text == "Done."
        ),
        "{} frames arrived",
        heard.len()
    );
}

#[test]
fn acp_history_undispatched_and_failed_keys_are_not_deduplicated_on_reopen() {
    // Astra P2-01: only durably dispatched keyed prompts remain deduplicated after reopen; a
    // pre-dispatch crash (pending) or dispatch failure never poisons the idempotency key.
    let scratch = crate::testing::Scratch::new();
    let dir = scratch.path();
    let id = "acp-p2-01";
    let mut j = super::super::history::Journal::new(dir, id, dir).unwrap();
    let msg_ok = serde_json::json!({
        "sessionUpdate": "user_message",
        "messageId": "key-ok",
        "content": []
    });
    j.insert_pending(&msg_ok).unwrap();
    j.mark_dispatched("key-ok").unwrap();

    let msg_fail = serde_json::json!({
        "sessionUpdate": "user_message",
        "messageId": "key-failed",
        "content": []
    });
    j.insert_pending(&msg_fail).unwrap();
    j.mark_dispatch_failed("key-failed").unwrap();

    let msg_crash = serde_json::json!({
        "sessionUpdate": "user_message",
        "messageId": "key-crashed-before-dispatch",
        "content": []
    });
    j.insert_pending(&msg_crash).unwrap();
    drop(j);

    let reopened = super::super::history::Journal::open(dir, id).unwrap();
    assert!(reopened.contains_user("key-ok"));
    assert!(!reopened.contains_user("key-failed"));
    assert!(!reopened.contains_user("key-crashed-before-dispatch"));
}
