//! How a turn's end reaches the editor, on both versions: the stop reasons are a public
//! contract, and a failed turn says why instead of ending as if it were done.

use serde_json::{Value, json};

use super::{Client, Home, Model, Reply, prompt};

/// The turn's end as the client sees it: v1 answers the prompt request, v2 reports `idle`.
fn ended(client: &Client, version: u16) -> Value {
    if version == 1 {
        client.response(3)
    } else {
        client.wait(|message| {
            message["params"]["update"]["sessionUpdate"] == "state_update"
                && message["params"]["update"]["state"] == "idle"
        })["params"]["update"]
            .clone()
    }
}

fn run(model: &Model, args: &[&str], version: u16) -> Value {
    let home = Home::new();
    let mut client = Client::with_args(&home, model, args);
    client.initialize(version);
    let session = client.open(&home);
    client.call(3, "session/prompt", prompt(&session, "Work.", "only"));
    if version == 2 {
        assert!(client.response(3)["result"]["messageId"].is_string());
    }
    ended(&client, version)
}

#[test]
fn running_out_of_turns_is_max_turn_requests_on_both_versions() {
    for version in [1, 2] {
        let model = Model::start(vec![
            Reply::call("bash", json!({"command":"true"})),
            Reply::call("bash", json!({"command":"true"})),
        ]);
        let end = run(&model, &["--max-turns", "1"], version);
        let reason = if version == 1 {
            &end["result"]["stopReason"]
        } else {
            &end["stopReason"]
        };
        assert_eq!(reason, "max_turn_requests", "v{version}: {end}");
    }
}

#[test]
fn a_refused_provider_fails_the_turn_with_its_reason_on_both_versions() {
    for version in [1, 2] {
        let model = Model::start(vec![Reply::Refused(401)]);
        let end = run(&model, &[], version);
        let error = if version == 1 {
            assert!(end.get("result").is_none(), "v1 did not fail: {end}");
            &end["error"]
        } else {
            assert_eq!(end["stopReason"], "error", "v2: {end}");
            &end["error"]
        };
        assert_eq!(error["code"], -32603, "v{version}: {end}");
        let said = error["message"].as_str().unwrap_or_default();
        assert!(said.contains("refused the key"), "v{version}: {said}");
    }
}
