use serde_json::json;

use super::*;
use crate::testing::{fake_ui, quiet};
use protocol::ToClient;

/// The steps told so far to the session the agent works for.
fn steps(frames: &std::sync::mpsc::Receiver<ToClient>) -> Vec<String> {
    frames
        .try_iter()
        .filter_map(|frame| match frame {
            ToClient::Event {
                event: Event::Step(line),
                ..
            } => Some(line),
            ToClient::Event { .. }
            | ToClient::Ask { .. }
            | ToClient::Resolved { .. }
            | ToClient::Done { .. } => None,
        })
        .collect()
}

#[test]
fn a_command_of_an_agents_is_said_to_have_run_once_it_did() {
    // The bug: `scout: Ran make` as the command began, and still while it ran.
    let (ui, frames) = fake_ui();
    let output = quiet().in_ui(Some(ui));
    let watch = Watch {
        output: &output,
        id: "s1",
        name: "scout",
        written: Written::default(),
        patches: AtomicUsize::new(0),
        journal: None,
        call_started: Mutex::default(),
        wal_error: Mutex::default(),
        failed_steps: Mutex::default(),
    };
    let call = ToolCall {
        id: "c1".into(),
        name: "bash".into(),
        arguments: json!({"command": "make"}),
    };
    watch.call(&call);
    assert!(steps(&frames).is_empty(), "it runs still");
    watch.result(&call, &Ok(ToolOutput::from("Exit code: 0".to_string())));
    assert_eq!(steps(&frames), ["scout: Ran make"]);
}
