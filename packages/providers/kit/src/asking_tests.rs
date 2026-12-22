use std::sync::Mutex;

use serde_json::json;

use super::*;

/// An `Http` that gives each request the next of its answers, then the last again and again, and
/// counts them.
struct Scripted {
    answers: Mutex<Vec<Result<Reply, HttpError>>>,
    asked: Mutex<usize>,
}

impl Http for Scripted {
    #[expect(
        clippy::unwrap_in_result,
        reason = "a test's fake: a poisoned lock fails the test"
    )]
    fn post(&self, _: &str, _: &[(&str, &str)], _: &str, _: Wait<'_>) -> Result<Reply, HttpError> {
        *self.asked.lock().unwrap() += 1;
        let mut answers = self.answers.lock().unwrap();
        match answers.len() {
            1 => answers[0].clone(),
            _ => answers.remove(0),
        }
    }
}

/// `body` answered with `status`, and with the wait asked for, when there is one.
#[expect(
    clippy::unnecessary_wraps,
    reason = "listed beside the answers that did not come"
)]
fn answered(status: u16, body: &str, wait: Option<&str>) -> Result<Reply, HttpError> {
    let wait = wait.map(|wait| ("retry-after".into(), wait.into()));
    Ok(Reply {
        status,
        headers: wait.into_iter().collect(),
        body: body.into(),
    })
}

fn reply(status: u16, body: &str) -> Result<Reply, HttpError> {
    answered(status, body, None)
}

/// A wire whose streams are one word: how each ended.
fn assembled(body: &str) -> Option<Streamed> {
    let failed = |written| Streamed::Failed {
        error: json!({"code": 502, "message": "upstream died"}),
        written,
    };
    match body {
        "whole" => Some(Streamed::Whole(json!({"ok": 1}))),
        "cut" => Some(Streamed::Cut),
        "failed" => Some(failed(false)),
        "failed midway" => Some(failed(true)),
        _ => None,
    }
}

/// What a host that gives `answers` comes to, and how often it was asked.
fn asked(
    answers: Vec<Result<Reply, HttpError>>,
    patient: bool,
) -> (Result<Value, ApiError>, usize) {
    let http = Scripted {
        answers: Mutex::new(answers),
        asked: Mutex::new(0),
    };
    let asking = Asking {
        http: &http,
        address: "http://lab.test",
        headers: &[],
        assembled,
        patient,
        resends: 3,
        pause: Duration::ZERO,
    };
    let answer = asking.answer("{}", Wait::until(None), &mut Reading::none());
    let times = *http.asked.lock().unwrap();
    (answer.map(|(value, _)| value), times)
}

fn fine() -> Result<Reply, HttpError> {
    reply(200, r#"{"ok":1}"#)
}

#[test]
fn an_overloaded_answer_is_asked_again_and_a_refused_key_or_request_is_not() {
    for busy in [
        reply(503, "{}"),
        reply(529, "busy"),
        reply(
            429,
            r#"{"error": {"message": "Rate limit reached, try again in 1s"}}"#,
        ),
        // Reported inside a reply that went well, by its code or its kind.
        reply(200, r#"{"error": {"code": 503, "message": "busy"}}"#),
        reply(
            200,
            r#"{"error": {"type": "overloaded_error", "message": "busy"}}"#,
        ),
        reply(200, r#"{"error": {"message": "no code"}}"#),
    ] {
        assert_eq!(asked(vec![busy, fine()], true), (Ok(json!({"ok": 1})), 2));
    }
    let refused = reply(401, r#"{"error":{"message":"User not found."}}"#);
    let error = ApiError::Auth("User not found.".into());
    assert_eq!(asked(vec![refused], true), (Err(error), 1));
    // A permission or a moderation flag, not a key refused: no /login to send the person to.
    let flagged = reply(403, r#"{"error":{"message":"Flagged by moderation."}}"#);
    let error = ApiError::Http(403, "Flagged by moderation.".into());
    assert_eq!(asked(vec![flagged], true), (Err(error), 1));
    let inside = reply(200, r#"{"error": {"code": 400, "message": "bad"}}"#);
    let error = ApiError::Http(400, "bad".into());
    assert_eq!(asked(vec![inside], true), (Err(error), 1));
}

#[test]
fn a_refusal_is_said_in_the_hosts_words_or_the_start_of_its_page() {
    let page = "<html>".repeat(100);
    let (error, _) = asked(vec![reply(400, &page)], true);
    let Err(ApiError::Http(400, said)) = error else {
        panic!("{error:?}");
    };
    assert_eq!(said.chars().count(), 300);
}

#[test]
fn a_reply_that_broke_off_is_asked_for_a_few_times_and_one_not_begun_for_longer() {
    // What was written of a reply is billed, so it is not asked for without end; given up at the
    // first break, the whole task is lost for it.
    let network = |why: &str| ApiError::Network(why.into());
    let upstream = || ApiError::Http(502, "upstream died".into());
    for (answer, error, times) in [
        (
            Err(HttpError::Unanswered("timed out".into())),
            network("timed out"),
            4,
        ),
        (
            reply(200, "cut"),
            network("the reply ended before it was complete"),
            4,
        ),
        (reply(200, "failed midway"), upstream(), 4),
        (reply(200, "failed"), upstream(), 10),
        // A proxy's empty 200, or its page: seen from hosts in a bad spell.
        (reply(200, ""), ApiError::Invalid("not JSON".into()), 4),
        (
            reply(200, "<html>"),
            ApiError::Invalid("not JSON".into()),
            4,
        ),
        (
            Err(HttpError::Unsent("refused".into())),
            network("refused"),
            10,
        ),
    ] {
        assert_eq!(asked(vec![answer.clone()], true), (Err(error), times));
        let mended = asked(vec![answer, reply(200, "whole")], true);
        assert_eq!(mended, (Ok(json!({"ok": 1})), 2), "asked again");
    }
}

#[test]
fn a_server_on_the_persons_machine_that_is_not_there_is_said_at_once() {
    // Nobody starts it while the task waits: the person does, once told.
    let refused = Err(HttpError::Unsent("connection refused".into()));
    let error = ApiError::Network("connection refused".into());
    assert_eq!(asked(vec![refused, fine()], false), (Err(error), 1));
}

#[test]
fn a_spending_limit_of_a_moment_is_waited_out_and_an_empty_account_is_said_at_once() {
    // OpenRouter's in-flight budget answers 402 with a Retry-After; credits run out, 402 with none.
    let in_flight = answered(402, r#"{"error":{"message":"in flight"}}"#, Some("0"));
    assert_eq!(asked(vec![in_flight, fine()], true).1, 2);
    for lasting in [
        reply(402, r#"{"error":{"message":"credits"}}"#),
        // Hosts answer 429 for a balance that ran out too: no wait mends it.
        reply(
            429,
            r#"{"error": {"message": "Insufficient balance. Please recharge."}}"#,
        ),
        // One request over a minute's tokens is too long a minute later as well.
        reply(
            429,
            r#"{"error": {"message": "Request too large (TPM): Limit 30000"}}"#,
        ),
    ] {
        let (answer, times) = asked(vec![lasting, fine()], true);
        assert!(
            matches!(answer, Err(ApiError::Http(402 | 429, _))),
            "{answer:?}"
        );
        assert_eq!(times, 1);
    }
}

#[test]
fn a_reply_with_a_null_error_is_the_reply_not_a_failure() {
    // A compatible host may say `"error": null` beside a completion that went well.
    let body = r#"{"ok":1,"error":null}"#;
    let (answer, times) = asked(vec![reply(200, body)], true);
    assert_eq!((answer.unwrap()["ok"].clone(), times), (json!(1), 1));
}
