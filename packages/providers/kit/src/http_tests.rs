use std::net::TcpListener;

use super::*;

const APP: App = App {
    name: "llx",
    slug: "llx",
    version: "0",
    site: "https://llx.sh",
};

#[test]
fn a_request_refused_was_not_sent_and_one_left_unanswered_was() {
    // Nothing listens at a port just let go: the request does not get through.
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    // Windows asks such a port again for two seconds before it says it is refused.
    let web = Web::new(APP, Duration::from_secs(10));
    let refused = web.post(&format!("http://{closed}/x"), &[], "{}", Wait::until(None));
    assert!(matches!(refused, Err(HttpError::Unsent(_))), "{refused:?}");
    // A server that takes the request and says nothing until the time runs out.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = silent.local_addr().unwrap();
    let web = Web::new(APP, Duration::from_millis(300));
    let unanswered = web.post(&format!("http://{address}/x"), &[], "{}", Wait::until(None));
    assert!(
        matches!(unanswered, Err(HttpError::Unanswered(_))),
        "{unanswered:?}"
    );
    drop(silent);
}

#[test]
fn a_connection_closed_after_the_request_went_out_is_unanswered() {
    // A server that reads the request and hangs up without a word: it may have acted on it.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let hangup = std::thread::Builder::new()
        .name("hangup".into())
        .spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let _ = whole_request(&mut socket);
        })
        .unwrap();
    let web = Web::new(APP, Duration::from_secs(5));
    let reply = web.post(&format!("http://{address}/x"), &[], "{}", Wait::until(None));
    hangup.join().unwrap();
    assert!(matches!(reply, Err(HttpError::Unanswered(_))), "{reply:?}");
}

#[test]
fn a_form_encodes_everything_but_unreserved_characters() {
    assert_eq!(
        form(&[
            ("grant_type", "authorization_code"),
            ("redirect_uri", "http://127.0.0.1:1455/a b")
        ]),
        "grant_type=authorization_code&redirect_uri=http%3A%2F%2F127.0.0.1%3A1455%2Fa%20b"
    );
}

#[test]
fn a_query_value_is_found_and_decoded() {
    let target = "/auth/callback?code=ab%2Fc&state=x+y#frag";
    assert_eq!(query_value(target, "code"), Some("ab/c".into()));
    assert_eq!(query_value(target, "state"), Some("x y".into()));
    assert_eq!(query_value(target, "error"), None);
    assert_eq!(query_value("/no-query", "code"), None);
}

#[test]
fn a_broken_escape_stays_as_it_was() {
    assert_eq!(decode("100%"), "100%");
    assert_eq!(decode("%zz%4"), "%zz%4");
    // Two hex digits make an escape, never a sign and one: `+` after it is still a space.
    assert_eq!(decode("%+1"), "% 1");
    assert_eq!(decode("%C3%A9"), "\u{e9}");
}

#[test]
fn a_deadline_ends_the_wait_for_an_answer() {
    // A server that takes the connection and holds it, saying nothing.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = silent.local_addr().unwrap();
    let web = Web::new(APP, Duration::from_secs(30));
    let started = Instant::now();
    let reply = web.post(
        &format!("http://{address}/x"),
        &[],
        "{}",
        Wait::until(Some(started + Duration::from_millis(200))),
    );
    assert!(matches!(reply, Err(HttpError::Unanswered(_))), "{reply:?}");
    assert!(started.elapsed() < Duration::from_secs(2));
    drop(silent);
}

#[test]
fn a_deadline_already_passed_sends_nothing() {
    let web = Web::new(APP, Duration::from_secs(30));
    let reply = web.post(
        "http://127.0.0.1:9/x",
        &[],
        "{}",
        Wait::until(Some(Instant::now())),
    );
    assert_eq!(reply, Err(HttpError::Unsent(OUT_OF_TIME.into())));
}

#[test]
fn a_stream_that_goes_quiet_is_given_up_after_its_idle_time() {
    // A server that starts its answer, then says nothing more: a connection a sleep left dead.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let (done, ended) = std::sync::mpsc::sync_channel::<()>(1);
    let quiet = std::thread::Builder::new()
        .name("quiet".into())
        .spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let _ = whole_request(&mut socket);
            let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\ndata: {}\n\n";
            std::io::Write::write_all(&mut socket, head.as_bytes()).unwrap();
            let _ = ended.recv_timeout(Duration::from_secs(10));
        })
        .unwrap();
    let web = Web::streaming(APP, Some(Duration::from_millis(300)));
    let started = Instant::now();
    let reply = web.post(&format!("http://{address}/x"), &[], "{}", Wait::until(None));
    assert!(matches!(reply, Err(HttpError::Unanswered(_))), "{reply:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
    done.send(()).unwrap();
    quiet.join().unwrap();
}

#[test]
fn a_get_sends_its_headers_and_reads_the_answer_as_a_post_does() {
    // models.dev's catalog: asked with the ETag kept, answered with its own.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let answering = std::thread::Builder::new()
        .name("etag".into())
        .spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let seen = whole_request(&mut socket);
            let head = "HTTP/1.1 200 OK\r\nETag: \"v2\"\r\ncontent-length: 2\r\n\r\n{}";
            std::io::Write::write_all(&mut socket, head.as_bytes()).unwrap();
            String::from_utf8_lossy(&seen).to_ascii_lowercase()
        })
        .unwrap();
    let web = Web::new(APP, Duration::from_secs(5));
    let reply = web.get(
        &format!("http://{address}/x"),
        &[("If-None-Match", "\"v1\"")],
    );
    let asked = answering.join().unwrap();
    assert!(asked.starts_with("get /x "), "{asked}");
    assert!(asked.contains("if-none-match: \"v1\""), "{asked}");
    let reply = reply.unwrap();
    assert_eq!((reply.status, reply.body.as_str()), (200, "{}"));
    assert_eq!(reply.header("etag"), Some("\"v2\""));
}

#[test]
fn a_request_over_tls_fails_as_an_error_with_no_certificates_built_in() {
    // ureq is built without its bundled roots, and an agent left on its default (`WebPki`)
    // panics as it sets up TLS. The kit's agent checks with the system's store: a server that
    // hangs up before the handshake is an error the caller reads, never a panic.
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let hangup = std::thread::Builder::new()
        .name("tls-hangup".into())
        .spawn(move || drop(server.accept().unwrap()))
        .unwrap();
    let web = Web::new(APP, Duration::from_secs(5));
    let failed = web.post(
        &format!("https://{address}/x"),
        &[],
        "{}",
        Wait::until(None),
    );
    hangup.join().unwrap();
    assert!(failed.is_err(), "{failed:?}");
}

#[test]
fn headers_laid_over_replace_their_namesakes_in_any_case_and_add_the_rest() {
    let laid = vec![
        ("authorization".to_string(), "Bearer b".to_string()),
        ("X-Extra".to_string(), "x".to_string()),
    ];
    let headers = [
        ("Authorization", "Bearer a"),
        ("Content-Type", "application/json"),
    ];
    assert_eq!(
        over(&headers, &laid),
        [
            ("Content-Type", "application/json"),
            ("authorization", "Bearer b"),
            ("X-Extra", "x"),
        ]
    );
    assert_eq!(over(&headers, &[]), headers);
}

#[test]
fn a_streamed_answer_is_handed_on_before_it_ends() {
    // The server writes its first piece, then waits until the client has read it before it
    // writes the rest: a client that read the body whole would wait forever (here, the timeout).
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let (read_first, first_read) = std::sync::mpsc::sync_channel::<()>(1);
    let streaming = std::thread::Builder::new()
        .name("streaming".into())
        .spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let _ = whole_request(&mut socket);
            let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                        transfer-encoding: chunked\r\n\r\n";
            std::io::Write::write_all(&mut socket, head.as_bytes()).unwrap();
            std::io::Write::write_all(&mut socket, b"5\r\nfirst\r\n").unwrap();
            first_read.recv_timeout(Duration::from_secs(5)).unwrap();
            std::io::Write::write_all(&mut socket, b"4\r\nrest\r\n0\r\n\r\n").unwrap();
        })
        .unwrap();
    let web = Web::new(APP, Duration::from_secs(10));
    let mut pieces = vec![];
    let reply = web.post_reading(
        &format!("http://{address}/x"),
        &[],
        "{}",
        Wait::until(None),
        &mut |piece| {
            if pieces.is_empty() {
                read_first.send(()).unwrap();
            }
            pieces.push(String::from_utf8(piece.to_vec()).unwrap());
        },
    );
    streaming.join().unwrap();
    assert_eq!(reply.unwrap().body, "firstrest");
    assert_eq!(pieces.concat(), "firstrest");
    assert_eq!(pieces[0], "first");
}

/// A request read to its end, its body too (by its `content-length`): a server that closes with
/// part of the request unread resets the connection, which the client may read as the peer gone
/// before the answer's end.
fn whole_request(socket: &mut std::net::TcpStream) -> Vec<u8> {
    let (mut seen, mut piece) = (vec![], [0_u8; 4096]);
    loop {
        if let Some(end) = seen.windows(4).position(|four| four == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&seen[..end]).to_ascii_lowercase();
            let length = (head.lines())
                .find_map(|line| line.strip_prefix("content-length:"))
                .map_or(0, |value| value.trim().parse::<usize>().unwrap());
            if seen.len() >= end + 4 + length {
                return seen;
            }
        }
        let read = std::io::Read::read(socket, &mut piece).unwrap();
        if read == 0 {
            return seen;
        }
        seen.extend_from_slice(&piece[..read]);
    }
}

#[test]
fn an_answer_nobody_wants_any_more_is_dropped_at_once() {
    // One host silent before its first byte, one that stops in the middle of its stream.
    for begun in [
        "",
        "HTTP/1.1 200 OK\r\nContent-Length: 90\r\n\r\ndata: 1\n\n",
    ] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let (hold, held) = std::sync::mpsc::sync_channel::<()>(1);
        let host = std::thread::Builder::new()
            .name("held".into())
            .spawn(move || {
                let (mut socket, _) = server.accept().unwrap();
                whole_request(&mut socket);
                std::io::Write::write_all(&mut socket, begun.as_bytes()).unwrap();
                let _ = held.recv();
                // The next request, on a connection of its own, is answered.
                let (mut socket, _) = server.accept().unwrap();
                whole_request(&mut socket);
                std::io::Write::write_all(
                    &mut socket,
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
                )
                .unwrap();
            })
            .unwrap();
        let web = Web::new(APP, Duration::from_secs(60));
        let started = Instant::now();
        let unwanted = || started.elapsed() > Duration::from_millis(150);
        let wait = Wait {
            until: None,
            unwanted: Some(&unwanted),
            pausing: None,
        };
        let url = format!("http://{address}/x");
        let reply = web.post(&url, &[], "{}", wait);
        let took = started.elapsed();
        assert!(matches!(reply, Err(HttpError::Unanswered(_))), "{reply:?}");
        assert!(took < Duration::from_secs(5), "{took:?}");
        drop(hold);
        let next = web.post(&url, &[], "{}", Wait::until(None)).unwrap();
        assert_eq!(next.body, "ok", "the client goes on");
        host.join().unwrap();
    }
}

#[test]
fn a_connection_is_kept_from_one_request_to_the_next() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let host = std::thread::Builder::new()
        .name("kept".into())
        .spawn(move || {
            // One connection accepted: a second one would wait until the client gave up.
            let (mut socket, _) = server.accept().unwrap();
            for _ in 0..2 {
                whole_request(&mut socket);
                std::io::Write::write_all(
                    &mut socket,
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
                )
                .unwrap();
            }
        })
        .unwrap();
    let web = Web::new(APP, Duration::from_secs(5));
    let never = || false;
    let wait = Wait {
        until: None,
        unwanted: Some(&never),
        pausing: None,
    };
    for _ in 0..2 {
        let reply = web.post(&format!("http://{address}/x"), &[], "{}", wait);
        assert_eq!(reply.unwrap().body, "ok");
    }
    host.join().unwrap();
}
