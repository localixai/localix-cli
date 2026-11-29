use std::io::Cursor;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::mcp::parse;
use crate::mcp::tests::{SERVER, server};
use crate::testing::Scratch;
use crate::workspace::Workspace;

const SOON: Duration = Duration::from_secs(10);

fn never() -> bool {
    false
}

/// `work`'s answer, or a failure after `limit`: a broken deadline fails the test, not hangs it.
fn within<T: Send + 'static>(limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, receive) = sync_channel(1);
    let thread = std::thread::Builder::new().name("mcp-test-watchdog".into());
    thread
        .spawn(move || {
            let _ = send.send(work());
        })
        .unwrap();
    receive
        .recv_timeout(limit)
        .expect("no answer within the limit")
}

fn start(dir: &Scratch, mode: &str, deadline: Duration) -> Result<Peer, &'static str> {
    let script = dir.file("server.sh", SERVER);
    let workspace = Workspace::new(dir.path()).map_err(|_why| "no workspace")?;
    let servers = server(&script, mode, &[]);
    let configured = parse(vec![servers], true)?;
    let deadline = Instant::now() + deadline;
    Peer::start(
        &configured[0],
        &workspace,
        &[],
        Scope::Open,
        deadline,
        &never,
    )
}

#[test]
fn each_word_reaches_the_command_as_one_literal_argument() {
    let words = [
        "plain",
        "with space",
        "it's",
        "$HOME",
        "",
        "a\"b",
        "semi;colon",
        "-x",
        "*",
        "`id`",
    ];
    let mut args = vec!["<%s>".to_string()];
    args.extend(words.iter().map(|word| (*word).to_string()));
    let configured = parse(
        vec![json!({"name":"a","command":"printf","args":args})],
        false,
    );
    let script = format!("exec {}", argv(&configured.unwrap()[0]));
    let output = within(Duration::from_secs(10), move || {
        let child = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.wait_with_output().unwrap()
    });
    let expected = words.iter().fold(String::new(), |mut all, word| {
        all.push('<');
        all.push_str(word);
        all.push('>');
        all
    });
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
}

#[test]
fn variables_that_change_how_the_launcher_starts_are_never_passed() {
    for name in [
        "DYLD_INSERT_LIBRARIES",
        "LD_PRELOAD",
        "BASH_FUNC_x%%",
        "TMPDIR",
        "ENV",
        "BASH_ENV",
        "SHELLOPTS",
        "BASHOPTS",
    ] {
        assert!(reserved(name), "{name}");
    }
    for name in ["TOKEN", "PATH_EXTRA", "MY_LD", "ENVIRONMENT"] {
        assert!(!reserved(name), "{name}");
    }
}

fn frames(input: &[u8]) -> Vec<Value> {
    let (send, receive) = sync_channel(16);
    read(Cursor::new(input.to_vec()), &send);
    drop(send);
    receive.into_iter().collect()
}

#[test]
fn the_reader_takes_whole_json_rpc_lines_and_stops_at_the_first_bad_one() {
    let two = b"{\"jsonrpc\":\"2.0\",\"id\":1}\n{\"jsonrpc\":\"2.0\",\"id\":2}\n";
    assert_eq!(frames(two).len(), 2);
    let unfinished = b"{\"jsonrpc\":\"2.0\",\"id\":1}\n{\"jsonrpc\":\"2.0\",\"id\":2}";
    assert_eq!(frames(unfinished).len(), 1);
    let old = b"{\"jsonrpc\":\"1.0\",\"id\":1}\n{\"jsonrpc\":\"2.0\",\"id\":2}\n";
    assert!(frames(old).is_empty());
    let garbage = b"{\"jsonrpc\":\"2.0\",\"id\":1}\nnot json\n{\"jsonrpc\":\"2.0\",\"id\":3}\n";
    assert_eq!(frames(garbage).len(), 1);
    let mut huge = b"{\"jsonrpc\":\"2.0\",\"pad\":\"".to_vec();
    huge.extend(std::iter::repeat_n(b'a', MAX_FRAME));
    huge.extend(b"\"}\n");
    assert!(frames(&huge).is_empty());
}

#[test]
fn a_server_that_never_answers_is_given_up_at_the_deadline() {
    let error = within(Duration::from_secs(5), || {
        let dir = Scratch::new();
        start(&dir, "silent", Duration::from_millis(300)).err()
    });
    assert_eq!(error, Some("MCP server did not answer in time"));
}

#[test]
fn a_server_that_exits_or_writes_garbage_is_said_to_have_closed() {
    for mode in ["exit", "garbage"] {
        let dir = Scratch::new();
        assert_eq!(
            start(&dir, mode, SOON).err(),
            Some("MCP server closed stdout"),
            "{mode}"
        );
    }
}

#[test]
fn an_unknown_protocol_version_is_refused() {
    let dir = Scratch::new();
    let error = start(&dir, "badversion", SOON).err();
    assert_eq!(error, Some("incompatible MCP server initialization"));
}

#[test]
fn a_stop_cancels_the_request_at_once() {
    let error = within(Duration::from_secs(5), || {
        let dir = Scratch::new();
        let mut peer = start(&dir, "slow", SOON).unwrap();
        let stopped = || true;
        let call = json!({"name":"t"});
        peer.request("tools/call", &call, Instant::now() + SOON, &stopped)
    });
    assert_eq!(error, Err("MCP request cancelled"));
}

#[test]
fn the_servers_own_requests_get_ping_answered_and_others_refused() {
    let dir = Scratch::new();
    let mut peer = start(&dir, "ping", SOON).unwrap();
    assert!(peer.tools);
    let result = peer.request(
        "tools/call",
        &json!({"name":"t"}),
        Instant::now() + SOON,
        &never,
    );
    assert_eq!(result.unwrap()["content"][0]["text"], "answered");
}

#[test]
fn an_error_answer_and_an_oversized_frame_fail_the_request() {
    let dir = Scratch::new();
    let mut peer = start(&dir, "error", SOON).unwrap();
    let rejected = peer.request(
        "tools/call",
        &json!({"name":"t"}),
        Instant::now() + SOON,
        &never,
    );
    assert_eq!(rejected, Err("MCP server rejected the request"));
    let dir = Scratch::new();
    let mut peer = start(&dir, "huge", SOON).unwrap();
    let listed = peer.request("tools/list", &json!({}), Instant::now() + SOON, &never);
    assert_eq!(listed, Err("MCP server closed stdout"));
}

#[test]
fn a_request_larger_than_a_frame_is_not_sent() {
    let dir = Scratch::new();
    let mut peer = start(&dir, "normal", SOON).unwrap();
    let big = json!({"name":"t","arguments":{"text":"a".repeat(MAX_FRAME)}});
    let refused = peer.request("tools/call", &big, Instant::now() + SOON, &never);
    assert_eq!(refused, Err("MCP request is too large"));
}
