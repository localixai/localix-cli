use serde_json::json;

use super::*;

#[test]
fn nothing_is_carried_for_a_plain_turn() {
    let message = json!({"content": "Done.", "tool_calls": [{"id": "c1",
        "function": {"name": "read", "arguments": "{}"}}]});
    assert_eq!(carried(&message, "m"), None);
}

/// A thought that fell into a loop: the words of a person's `head`, the same few over and over,
/// then `tail`.
fn looped(head: &str, tail: &str) -> String {
    let round = "the closure — hmm — the visit — the recursion — ";
    format!("{head}\n\n{}\n\n{tail}", round.repeat(300))
}

#[test]
fn a_loop_in_the_reasoning_does_not_go_back_to_the_model() {
    let thought = looped("Guard the visit first.", "So the guard goes in `resolve`.");
    let message = json!({"content": null, "reasoning_content": thought});
    let kept = carried(&message, "m").unwrap();
    let kept = kept["fields"]["reasoning_content"].as_str().unwrap();
    assert!(kept.starts_with("Guard the visit first."), "{kept}");
    assert!(kept.ends_with("So the guard goes in `resolve`."), "{kept}");
    assert!(kept.len() < 200, "{} bytes went back", kept.len());
}

#[test]
fn a_loop_in_an_unsigned_part_is_left_out_and_a_signed_part_goes_back_as_it_came() {
    let thought = looped("Guard the visit first.", "");
    let message = json!({"content": null, "reasoning_details": [
        {"type": "reasoning.text", "text": thought, "signature": null, "index": 0},
        {"type": "reasoning.text", "text": thought, "signature": "s", "index": 1},
    ]});
    let kept = carried(&message, "m").unwrap();
    let parts = &kept["fields"]["reasoning_details"];
    assert!(parts[0]["text"].as_str().unwrap().len() < 200);
    // The host checks a signed part against its signature: a changed one is refused.
    assert_eq!(parts[1], message["reasoning_details"][1]);
}
