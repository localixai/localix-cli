use serde_json::json;

use super::*;

#[test]
fn a_refusal_of_a_conversation_too_long_is_told_from_any_other() {
    // As the hosts word it, each its own way.
    for said in [
        "This model's maximum context length is 131072 tokens. However, you requested 140000",
        "This endpoint's maximum context length is 128000 tokens",
        "prompt is too long: 214000 tokens > 200000 maximum",
        "input length and `max_tokens` exceed context limit: 190000 + 32000 > 200000",
        "Your input exceeds the context window of this model",
        "The input token count (1200000) exceeds the maximum number of tokens allowed (1048576)",
        "This model's maximum prompt length is 131072 but the request contains 140000 tokens",
        "Please reduce the length of the messages or completion",
        "Invalid request: Your request exceeded model token limit: 262144",
        "the request exceeds the available context size, try increasing it",
        "Input is too long for requested model.",
    ] {
        assert!(too_long(400, said), "{said}");
    }
    assert!(too_long(413, "Request Entity Too Large"));
    for (status, said) in [
        (400, "max_tokens is too large: 64000"),
        (
            400,
            "Invalid 'messages[3].tool_calls[0].id': string too long",
        ),
        (
            429,
            "Rate limit reached: too many tokens per minute, reduce the length of your input",
        ),
        (500, "context length"),
    ] {
        assert!(!too_long(status, said), "{said}");
    }
}

#[test]
fn a_request_larger_than_a_minutes_tokens_is_too_long_whenever_it_is_asked() {
    // An account of a low tier: no wait makes the one request fit, a shorter one does.
    let over = "Request too large for gpt-6-sol on tokens per min (TPM): Limit 30000, Requested \
        41000. The input or output tokens must be reduced in order to run successfully.";
    assert!(too_long(429, over));
    let used = "Rate limit reached for gpt-6-sol on tokens per min (TPM): Limit 30000, Used 28000, \
        Requested 4000. Please try again in 4s.";
    assert!(!too_long(429, used));
}

#[test]
fn a_reply_is_left_the_room_the_prompt_leaves_and_never_less_than_the_reserve() {
    let body = |chars: usize| json!({"messages": [{"content": "x".repeat(chars)}]});
    assert_eq!(
        room(0, &body(900_000)),
        u64::MAX,
        "a window not known bounds nothing"
    );
    let left = room(200_000, &body(300_000));
    assert!((99_000..=100_000).contains(&left), "{left}");
    // What the history keeps free of any window is there, whatever this estimate says.
    assert_eq!(room(200_000, &body(900_000)), 20_000);
    assert_eq!(room(8_192, &body(900_000)), 1_638);
}

#[test]
fn a_picture_counts_as_a_picture_and_not_as_its_text() {
    let data = "A".repeat(900_000);
    let openai = json!({"image_url": {"url": format!("data:image/png;base64,{data}")}});
    let anthropic = json!({"source": {"type": "base64", "media_type": "image/png", "data": data}});
    for picture in [openai, anthropic] {
        let left = room(200_000, &picture);
        assert!(left > 190_000, "{left}");
    }
}
