use serde_json::json;

use super::*;

#[test]
fn a_rate_limit_and_the_statuses_every_host_means_so_may_be_mended_by_a_wait() {
    assert!(transient(429) && transient(503) && transient(529));
    assert!(!transient(400) && !transient(401) && !transient(402));
}

#[test]
fn an_account_with_nothing_left_is_told_from_a_limit_of_a_minute() {
    let openai = "You exceeded your current quota, please check your plan and billing details. For \
        more information on this error, read the docs.";
    assert!(spent(openai) && spent("Insufficient Balance"));
    // Gemini's limit of requests a minute begins with the same words, and names its wait.
    let gemini = "You exceeded your current quota, please check your plan and billing details. \
        \n* Quota exceeded for metric: generate_content_free_tier_requests, limit: 10\n\
        Please retry in 33.4s.";
    assert!(!spent(gemini));
}

#[test]
fn an_error_sent_in_a_list_is_read_as_one_sent_alone() {
    // Gemini's endpoint of chat completions wraps its refusals so.
    let failed = json!([{"error": {"code": 429, "message": "slow down"}}]);
    assert_eq!(reported(&failed).map(message_of), Some("slow down".into()));
    assert_eq!(reported(&json!([])), None);
}
