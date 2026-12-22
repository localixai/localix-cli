use serde_json::json;

use super::*;
use crate::testing::scripted;

fn messages(
    answers: Vec<(u16, String)>,
) -> (
    Messages,
    std::sync::Arc<std::sync::Mutex<Vec<crate::testing::Sent>>>,
) {
    let (http, sent) = scripted(answers);
    let client = Messages::over(
        http,
        "https://api.example.com/v1/",
        "sk-test".into(),
        "Anthropic",
    );
    (client.unpaused(), sent)
}

#[test]
fn a_request_goes_to_the_messages_address_with_the_key_and_the_version() {
    let (client, sent) = messages(vec![(200, json!({"content": []}).to_string())]);
    client.post(&json!({"model": "m"}), None).unwrap();
    let sent = sent.lock().unwrap();
    assert_eq!(sent[0].address, "https://api.example.com/v1/messages");
    let header = |name: &str| {
        (sent[0].headers.iter())
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(header("x-api-key"), Some("sk-test"));
    assert_eq!(header("anthropic-version"), Some(VERSION));
    assert_eq!(
        header("authorization"),
        None,
        "a key is never sent as a bearer token"
    );
}

#[test]
fn a_stream_that_failed_after_its_first_words_is_asked_for_a_few_times_more_at_most() {
    let body = crate::testing::stream(&[
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": "Hal"}}),
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "busy"}}),
    ]);
    let (client, sent) = messages(vec![(200, body); 9]);
    assert_eq!(
        client.unpaused().post(&json!({}), None),
        Err(ApiError::Http(529, "busy".into()))
    );
    assert_eq!(sent.lock().unwrap().len(), 4);
}

#[test]
fn headers_a_client_set_replace_the_key_and_go_with_each_request() {
    let (client, sent) = messages(vec![(200, json!({"content": []}).to_string())]);
    let client = client.with_headers(vec![
        ("X-Api-Key".into(), "sk-routed".into()),
        ("x-gateway".into(), "lab".into()),
    ]);
    client.post(&json!({"model": "m"}), None).unwrap();
    let sent = sent.lock().unwrap();
    let named = |name: &str| {
        (sent[0].headers.iter())
            .filter(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(named("x-api-key"), ["sk-routed"]);
    assert_eq!(named("x-gateway"), ["lab"]);
    assert_eq!(named("anthropic-version"), [VERSION]);
}
