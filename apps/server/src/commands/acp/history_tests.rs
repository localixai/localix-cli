use std::io::Write;

use serde_json::{Value, json};

use super::Journal;
use crate::testing::Scratch;

#[test]
fn failed_dispatch_followed_by_successful_retry_deduplicates_and_replays_once() {
    let dir = Scratch::new();
    let cwd = dir.path();
    let id = "1700000000-ac01";
    let mut j = Journal::new(cwd, id, cwd).unwrap();

    // First attempt fails dispatch.
    let msg = json!({"sessionUpdate":"user_message","messageId":"key-retry","text":"hi"});
    j.insert_pending(&msg).unwrap();
    j.mark_dispatch_failed("key-retry").unwrap();
    assert!(!j.contains_user("key-retry"));

    // Retry with the exact same key succeeds and produces an assistant reply.
    j.insert_pending(&msg).unwrap();
    j.mark_dispatched("key-retry").unwrap();
    j.insert(&json!({"sessionUpdate":"agent_message_chunk","text":"hello"}))
        .unwrap();
    drop(j);

    // Reopen: key-retry must be deduplicated, and replay must emit ONLY the successful attempt.
    let reopened = Journal::open(cwd, id).unwrap();
    assert!(
        reopened.contains_user("key-retry"),
        "successful retry after failed dispatch must stay deduplicated on reopen"
    );
    let replayed: Vec<Value> = reopened.replay_updates().unwrap();
    let user_msgs: Vec<&Value> = replayed
        .iter()
        .filter(|v| v["sessionUpdate"] == "user_message")
        .collect();
    assert_eq!(
        user_msgs.len(),
        1,
        "replay must skip failed attempt and keep the retried successful message: {replayed:?}"
    );
    assert_eq!(user_msgs[0]["messageId"], "key-retry");
}

#[test]
fn legacy_pre_marker_keys_stay_deduplicated_after_newer_marker_entries() {
    let dir = Scratch::new();
    let cwd = dir.path();
    let id = "1700000000-ac02";
    let path = cwd.join(format!("{id}.acp"));
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(file, "{}", json!({"cwd": cwd})).unwrap();
    // Legacy turn (no `_acp_state` markers), followed by an assistant response.
    writeln!(
        file,
        "{}",
        json!({"sessionUpdate":"user_message","messageId":"key-legacy","text":"old"})
    )
    .unwrap();
    writeln!(
        file,
        "{}",
        json!({"sessionUpdate":"agent_message_chunk","text":"old reply"})
    )
    .unwrap();
    // Newer turn with explicit `_acp_state` markers.
    writeln!(
        file,
        "{}",
        json!({"sessionUpdate":"user_message","messageId":"key-modern","text":"new"})
    )
    .unwrap();
    writeln!(
        file,
        "{}",
        json!({"_acp_state":"dispatched","messageId":"key-modern"})
    )
    .unwrap();
    drop(file);

    let reopened = Journal::open(cwd, id).unwrap();
    assert!(
        reopened.contains_user("key-legacy"),
        "legacy key with follow-up entries must not lose deduplication once markers appear"
    );
    assert!(reopened.contains_user("key-modern"));
}
