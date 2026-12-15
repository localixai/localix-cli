use std::io::Write as _;
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use super::*;
use crate::App;

const APP: App = App {
    name: "llx",
    slug: "llx",
    version: "0",
    site: "https://llx.sh",
};

/// A server that reads one request whole and answers with `answer`, then waits for `more` before
/// it closes; the request it read comes back from the join.
fn serving(
    answer: &'static str,
    more: Option<std::sync::mpsc::Receiver<()>>,
) -> (String, std::thread::JoinHandle<String>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/mcp", server.local_addr().unwrap());
    let thread = std::thread::Builder::new()
        .name("serving".into())
        .spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let seen = request(&mut socket);
            socket.write_all(answer.as_bytes()).unwrap();
            if let Some(more) = more {
                let _ = more.recv_timeout(Duration::from_secs(5));
            }
            String::from_utf8_lossy(&seen).into_owned()
        })
        .unwrap();
    (address, thread)
}

/// A request read to its end, its body by its `content-length`.
fn request(socket: &mut TcpStream) -> Vec<u8> {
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

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

#[test]
fn each_method_goes_out_with_its_headers_and_body() {
    for (verb, line) in [
        (Verb::Post, "POST /mcp "),
        (Verb::Get, "GET /mcp "),
        (Verb::Delete, "DELETE /mcp "),
    ] {
        let (address, server) = serving("HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\n\r\n", None);
        let body: &[u8] = if verb == Verb::Post {
            b"{\"x\":1}"
        } else {
            b""
        };
        let mut heads = vec![];
        let sent = Web::new(APP, Duration::from_secs(5)).exchange(
            verb,
            &address,
            &[("MCP-Session-Id", "s-1")],
            body,
            soon(),
            &mut |piece| {
                if let Piece::Head { status, .. } = piece {
                    heads.push(status);
                }
                true
            },
        );
        let seen = server.join().unwrap();
        assert_eq!(sent, Ok(()));
        assert_eq!(heads, [202]);
        assert!(seen.starts_with(line), "{seen}");
        assert!(
            seen.to_ascii_lowercase().contains("mcp-session-id: s-1"),
            "{seen}"
        );
        if verb == Verb::Post {
            assert!(seen.ends_with("{\"x\":1}"), "{seen}");
        }
    }
}

#[test]
fn a_redirect_is_an_answer_never_followed() {
    let (address, server) = serving(
        "HTTP/1.1 307 Temporary Redirect\r\nlocation: http://127.0.0.1:9/elsewhere\r\ncontent-length: 0\r\n\r\n",
        None,
    );
    let mut heads = vec![];
    let sent = Web::new(APP, Duration::from_secs(5)).exchange(
        Verb::Post,
        &address,
        &[],
        b"{}",
        soon(),
        &mut |piece| {
            if let Piece::Head { status, headers } = piece {
                heads.push((status, headers.iter().any(|(name, _)| name == "location")));
            }
            true
        },
    );
    server.join().unwrap();
    assert_eq!((sent, heads), (Ok(()), vec![(307, true)]));
}

#[test]
fn the_head_comes_first_then_each_piece_and_the_reader_may_stop_at_any() {
    // The server writes the head and one piece, then holds the connection open: the reader that
    // stops after that piece is back at once, not at the deadline.
    let (hold, held) = std::sync::mpsc::sync_channel(1);
    let (address, server) = serving(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n6\r\ndata: \r\n",
        Some(held),
    );
    let started = Instant::now();
    let mut parts = vec![];
    let sent = Web::new(APP, Duration::from_secs(30)).exchange(
        Verb::Post,
        &address,
        &[],
        b"{}",
        Instant::now() + Duration::from_secs(30),
        &mut |piece| {
            match piece {
                Piece::Sent => {}
                Piece::Head { status, .. } => parts.push(format!("head {status}")),
                Piece::Bytes(bytes) => parts.push(String::from_utf8_lossy(bytes).into_owned()),
            }
            parts.len() < 2
        },
    );
    let took = started.elapsed();
    hold.send(()).unwrap();
    server.join().unwrap();
    assert_eq!(sent, Ok(()));
    assert_eq!(parts, ["head 200", "data: "]);
    assert!(took < Duration::from_secs(5), "{took:?}");
}

#[test]
fn a_deadline_passed_sends_nothing() {
    let sent = Web::new(APP, Duration::from_secs(5)).exchange(
        Verb::Post,
        "http://127.0.0.1:9/mcp",
        &[],
        b"{}",
        Instant::now(),
        &mut |_| true,
    );
    assert!(matches!(sent, Err(HttpError::Unsent(_))), "{sent:?}");
}

/// A header whose value is not visible ASCII is handed on as it reads, never dropped: the reader
/// judges it.
#[test]
fn a_header_that_is_not_ascii_is_handed_on() {
    let (address, server) = serving(
        "HTTP/1.1 200 OK\r\nmcp-session-id: s\u{e9}\r\ncontent-length: 0\r\n\r\n",
        None,
    );
    let mut named = None;
    let sent = Web::new(APP, Duration::from_secs(30)).exchange(
        Verb::Post,
        &address,
        &[],
        b"{}",
        soon(),
        &mut |piece| {
            if let Piece::Head { headers, .. } = piece {
                named = (headers.iter())
                    .find(|(name, _)| name == "mcp-session-id")
                    .map(|(_, value)| value.clone());
            }
            false
        },
    );
    server.join().unwrap();
    assert_eq!(sent, Ok(()));
    assert_eq!(named.as_deref(), Some("s\u{e9}"));
}

/// A POST says when its request went out whole, before the server answers: a server that holds
/// its answer has it already.
#[test]
fn a_post_says_its_request_went_out_before_the_answer_comes() {
    let (go, gone) = std::sync::mpsc::sync_channel(1);
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/mcp", server.local_addr().unwrap());
    let thread = std::thread::Builder::new()
        .name("holding".into())
        .spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let seen = request(&mut socket);
            // The answer waits until the client said its request went out.
            let said = gone.recv_timeout(Duration::from_secs(5)).is_ok();
            let answer = "HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n";
            socket.write_all(answer.as_bytes()).unwrap();
            (said, String::from_utf8_lossy(&seen).into_owned())
        })
        .unwrap();
    let mut parts = vec![];
    let sent = Web::new(APP, Duration::from_secs(30)).exchange(
        Verb::Post,
        &address,
        &[],
        b"{\"id\":1}",
        soon(),
        &mut |piece| {
            match piece {
                Piece::Sent => {
                    parts.push("sent".to_owned());
                    let _ = go.try_send(());
                }
                Piece::Head { status, .. } => parts.push(format!("head {status}")),
                Piece::Bytes(_) => parts.push("bytes".to_owned()),
            }
            true
        },
    );
    let (said, seen) = thread.join().unwrap();
    assert_eq!(sent, Ok(()));
    assert!(
        said,
        "the server answered before the client said its request went out"
    );
    assert_eq!(parts, ["sent", "head 200"]);
    let seen = seen.to_ascii_lowercase();
    assert!(
        seen.contains("content-length: 8") && seen.ends_with("{\"id\":1}"),
        "{seen}"
    );
}
