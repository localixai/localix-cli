use std::time::Instant;

use contracts::web::{Method, WebError};
use serde_json::json;

use crate::mcp::failure::Failure;
use crate::mcp::fakes::{JSON, SOON, STREAM, Says, connect, head, list, never, serving, tools};

/// What is no answer breaks the request: a server not reached or gone silent, a status of
/// failure, a session the server ended, a body or an event that is not JSON, a stream that ends
/// with none and no id to resume from.
#[test]
fn what_is_no_answer_breaks_the_request() {
    let answer = json!({"jsonrpc":"2.0","id":2,"result":tools()}).to_string();
    let cases: [(Vec<Says>, &str); 12] = [
        (
            vec![Says::Fail(WebError::Unsent("refused".into()))],
            "MCP server could not be reached",
        ),
        (
            vec![Says::Fail(WebError::Unanswered("reset".into()))],
            "MCP server did not answer",
        ),
        (vec![head(500, &[])], "MCP server failed the request"),
        (vec![head(404, &[])], "MCP session expired"),
        (vec![head(401, &[])], "MCP server refused access"),
        (
            vec![
                head(200, &[("Content-Type", "application/json")]),
                Says::Body("{".into()),
            ],
            "invalid MCP answer",
        ),
        (
            vec![
                head(200, &[("Content-Type", "text/event-stream")]),
                Says::Event("nope".into()),
            ],
            "invalid MCP event",
        ),
        (
            vec![
                head(200, &[("Content-Type", "text/event-stream")]),
                Says::Closed(None, None),
            ],
            "MCP server ended its answer without one",
        ),
        // A whole answer in a body cut short is no answer.
        (
            vec![
                head(200, &[JSON]),
                Says::Body(answer.clone()),
                Says::Fail(WebError::Unanswered("reset".into())),
            ],
            "MCP server did not answer",
        ),
        // A request is answered, never only taken; and in JSON or an event stream alone.
        (
            vec![head(202, &[])],
            "MCP server took a request without answering it",
        ),
        (
            vec![
                head(200, &[("Content-Type", "text/html")]),
                Says::Body(answer.clone()),
            ],
            "MCP server answered in a type it may not",
        ),
        // Two types say no one thing.
        (
            vec![head(200, &[JSON, STREAM]), Says::Body(answer)],
            "MCP server answered in a type it may not",
        ),
    ];
    for (answer, why) in cases {
        let web = serving(move |_| answer.clone());
        let mut peer = connect(&web).unwrap();
        let failed = peer.request(list(), Instant::now() + SOON, &never);
        assert_eq!(failed, Err(Failure::Broken(why)), "{why}");
    }
}

/// A stream is resumed with a GET only the server may answer with a stream: one that will not
/// (405), or answers in another type, ends the request.
#[test]
fn a_stream_resumed_is_answered_with_a_stream_or_not_at_all() {
    let cases: [(Vec<Says>, &str); 2] = [
        (
            vec![head(405, &[])],
            "MCP server does not let its stream be resumed",
        ),
        (
            vec![
                head(200, &[JSON]),
                Says::Body(json!({"jsonrpc":"2.0","id":2,"result":tools()}).to_string()),
            ],
            "MCP server answered in a type it may not",
        ),
    ];
    for (resumed, why) in cases {
        let web = serving(move |sent| match sent.method {
            Method::Post => vec![
                head(200, &[STREAM]),
                Says::Closed(Some("e-0".into()), Some(10)),
            ],
            Method::Get | Method::Delete => resumed.clone(),
        });
        let mut peer = connect(&web).unwrap();
        let failed = peer.request(list(), Instant::now() + SOON, &never);
        assert_eq!(failed, Err(Failure::Broken(why)), "{why}");
    }
}
