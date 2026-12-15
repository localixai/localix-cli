use std::io::Write as _;
use std::net::TcpListener;
use std::time::{Duration, Instant};

use contracts::web::{Method, Part, Request};

use super::*;

/// A server answering one request with `answer` and closing.
fn answering(answer: &'static str) -> (String, std::thread::JoinHandle<()>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/mcp", server.local_addr().unwrap());
    let thread = std::thread::Builder::new()
        .name("answering".into())
        .spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let mut seen = vec![];
            let mut piece = [0_u8; 4096];
            while !seen.windows(4).any(|four| four == b"\r\n\r\n") || !seen.ends_with(b"{}") {
                let read = std::io::Read::read(&mut socket, &mut piece).unwrap();
                if read == 0 {
                    break;
                }
                seen.extend_from_slice(&piece[..read]);
            }
            socket.write_all(answer.as_bytes()).unwrap();
        })
        .unwrap();
    (address, thread)
}

fn parts(answer: &'static str) -> (Result<(), WebError>, Vec<String>) {
    asked(answer, &[("Content-Type", "application/json")], 4096)
}

/// The parts of `answer` to a request with `headers`, taking events of `limit` bytes at most.
fn asked(
    answer: &'static str,
    headers: &[(&str, &str)],
    limit: usize,
) -> (Result<(), WebError>, Vec<String>) {
    let (address, server) = answering(answer);
    let mut seen = vec![];
    let request = Request {
        method: Method::Post,
        address: &address,
        headers,
        body: b"{}",
        deadline: Instant::now() + Duration::from_secs(5),
        limit,
    };
    let sent = Mcp::new().exchange(&request, &mut |part| {
        seen.push(match part {
            Part::Sent => "sent".to_owned(),
            Part::Head { status, .. } => format!("head {status}"),
            Part::Body(bytes) => format!("body {}", String::from_utf8_lossy(bytes)),
            Part::Event(text) => format!("event {text}"),
            Part::Closed { last_id, retry_ms } => format!("closed {last_id:?} {retry_ms:?}"),
        });
        true
    });
    server.join().unwrap();
    (sent, seen)
}

#[test]
fn an_event_stream_is_read_into_its_events_then_where_it_closed() {
    let (sent, seen) = parts(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\n\r\n\
         id: e0\nretry: 500\ndata: \n\nid: e1\ndata: {\"jsonrpc\":\"2.0\"}\n\n",
    );
    assert_eq!(sent, Ok(()));
    assert_eq!(
        seen,
        [
            "sent",
            "head 200",
            "event {\"jsonrpc\":\"2.0\"}",
            "closed Some(\"e1\") Some(500)"
        ]
    );
}

#[test]
fn any_other_body_is_handed_on_as_it_is() {
    let (sent, seen) =
        parts("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\ncontent-length: 2\r\n\r\n[]");
    assert_eq!(
        (sent, seen),
        (
            Ok(()),
            vec![
                "sent".to_owned(),
                "head 200".to_owned(),
                "body []".to_owned()
            ]
        )
    );
}

/// A stream resumed from an event keeps its id until the stream names another.
#[test]
fn a_resumed_stream_closes_at_the_event_it_resumed_from_when_it_names_none() {
    let (sent, seen) = asked(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"n\":1}\n\n",
        &[("Last-Event-ID", "e-7")],
        4096,
    );
    assert_eq!(sent, Ok(()));
    assert_eq!(
        seen,
        [
            "sent",
            "head 200",
            "event {\"n\":1}",
            "closed Some(\"e-7\") None"
        ]
    );
}

/// An event past the caller's limit breaks the answer off before it is held whole.
#[test]
fn an_event_past_the_limit_breaks_the_answer_off() {
    let (sent, seen) = asked(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: 0123456789abcdef\n\n",
        &[],
        8,
    );
    assert!(matches!(sent, Err(WebError::Unanswered(_))), "{sent:?}");
    assert_eq!(seen, ["sent", "head 200"]);
}

/// A head that names two types for its body says no one thing: it is not read as a stream, and
/// its body is handed on for the caller to refuse.
#[test]
fn a_body_of_two_types_is_not_read_as_a_stream() {
    let (sent, seen) = parts(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
         Content-Type: application/json\r\ncontent-length: 2\r\n\r\n[]",
    );
    assert_eq!(
        (sent, seen),
        (
            Ok(()),
            vec![
                "sent".to_owned(),
                "head 200".to_owned(),
                "body []".to_owned()
            ]
        )
    );
}

/// Only a 200 is an answer's event stream: a body that comes with any other status is handed on
/// as it is, for the caller to judge, whatever type it names.
#[test]
fn a_body_with_another_status_is_handed_on_as_it_is() {
    let (sent, seen) = parts(
        "HTTP/1.1 202 Accepted\r\nContent-Type: text/event-stream\r\n\
         content-length: 7\r\n\r\n: hi\n\n\n",
    );
    assert_eq!(sent, Ok(()));
    assert_eq!(seen, ["sent", "head 202", "body : hi\n\n\n"]);
}
