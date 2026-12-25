use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};

use serde_json::json;

use super::environment::reserved;
use super::*;
use crate::mcp::config::Transport;
use crate::mcp::fakes::{SOON, list, never};
use crate::mcp::parse;
use crate::mcp::peer::{LATE, PING, Peer, STOPPED};
use crate::mcp::spec::Ask;
use crate::mcp::tests::{SERVER, server};
use crate::testing::Scratch;
use crate::workspace::Workspace;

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

fn start(dir: &Scratch, mode: &str, deadline: Duration) -> Result<Peer, Failure> {
    starting(dir, mode, deadline, &never)
}

fn starting(
    dir: &Scratch,
    mode: &str,
    deadline: Duration,
    stopped: &dyn Fn() -> bool,
) -> Result<Peer, Failure> {
    let script = dir.file("server.sh", SERVER);
    let workspace = Workspace::new(dir.path()).map_err(|_why| Failure::Broken("no workspace"))?;
    let at = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
    let (log, ended, count) = (at("log"), at("ended"), at("launches"));
    let files = [("LOG", log.as_str()), ("ENDED", &ended), ("COUNT", &count)];
    let servers = server(&script, mode, &files);
    let configured = parse(vec![servers], true).map_err(Failure::Broken)?;
    let deadline = Instant::now() + deadline;
    Peer::stdio(
        &configured[0],
        &workspace,
        &[],
        Scope::Open,
        deadline,
        stopped,
    )
}

/// A call of the fake server's tool `t`.
fn call() -> Ask {
    Ask::CallTool {
        name: "t".into(),
        arguments: serde_json::Map::new(),
    }
}

/// What the server wrote to `name` in `dir`.
fn file(dir: &Scratch, name: &str) -> String {
    std::fs::read_to_string(dir.path().join(name)).unwrap_or_default()
}

#[cfg(unix)]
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
    let Transport::Stdio { command, args, .. } = &configured.unwrap()[0].transport else {
        panic!("not a stdio server");
    };
    let script = format!("exec {}", shell::argv(command, args));
    let output = within(Duration::from_secs(10), move || {
        let child = Command::new("/bin/sh")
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

/// How many messages the reader takes of `input`, and why it stops.
fn frames(input: &[u8]) -> (usize, &'static str) {
    let (back, _written) = sync_channel(16);
    let mut messages = vec![];
    let input = Cursor::new(input.to_vec());
    let why = read(input, &mut |message| messages.push(message), &back);
    (messages.len(), why)
}

#[test]
fn the_reader_takes_whole_json_rpc_lines_and_stops_at_the_first_bad_one() {
    let closed = "MCP server closed stdout";
    let odd = "MCP server wrote on its stdout what is no MCP message";
    let two = b"{\"jsonrpc\":\"2.0\",\"id\":1}\n{\"jsonrpc\":\"2.0\",\"id\":2}\n";
    assert_eq!(frames(two), (2, closed));
    let unfinished = b"{\"jsonrpc\":\"2.0\",\"id\":1}\n{\"jsonrpc\":\"2.0\",\"id\":2}";
    assert_eq!(frames(unfinished), (1, closed));
    let old = b"{\"jsonrpc\":\"1.0\",\"id\":1}\n{\"jsonrpc\":\"2.0\",\"id\":2}\n";
    assert_eq!(frames(old), (0, odd));
    let garbage = b"{\"jsonrpc\":\"2.0\",\"id\":1}\nnot json\n{\"jsonrpc\":\"2.0\",\"id\":3}\n";
    assert_eq!(frames(garbage), (1, odd));
    let mut huge = b"{\"jsonrpc\":\"2.0\",\"pad\":\"".to_vec();
    huge.extend(std::iter::repeat_n(b'a', MAX_FRAME));
    huge.extend(b"\"}\n");
    let long = "MCP server sent more than 8 MB at once";
    assert_eq!(frames(&huge), (0, long));
}

#[test]
fn a_server_that_never_answers_is_given_up_at_the_deadline_and_initialize_never_cancelled() {
    let (error, log) = within(Duration::from_secs(5), || {
        let dir = Scratch::new();
        let error = start(&dir, "silent", Duration::from_millis(300)).err();
        (error, file(&dir, "log"))
    });
    assert_eq!(error, Some(Failure::Abandoned(LATE)));
    assert!(
        log.contains("initialize") && !log.contains("cancelled"),
        "{log}"
    );
}

#[test]
fn a_server_that_exits_or_writes_garbage_is_told_by_what_it_did() {
    for (mode, why) in [
        ("exit", "MCP server closed stdout"),
        (
            "garbage",
            "MCP server wrote on its stdout what is no MCP message",
        ),
    ] {
        let dir = Scratch::new();
        let error = start(&dir, mode, SOON).err();
        assert_eq!(error, Some(Failure::Broken(why)), "{mode}");
    }
}

#[test]
fn a_server_that_answers_one_at_a_time_is_not_late_while_it_goes_on_answering() {
    let dir = Scratch::new();
    let peer = start(&dir, "steady", SOON).unwrap();
    // Eight at once, 300 ms each and more: the last is answered after the 2 s each has, no answer
    // being near that far from the one before it, however busy the machine.
    let answered = Mutex::new(vec![]);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            let thread = std::thread::Builder::new().name("call".into());
            let slow = || {
                let deadline = Instant::now() + Duration::from_secs(2);
                let answer = peer.request(call(), deadline, &never);
                answered.lock().unwrap().push(answer);
            };
            thread.spawn_scoped(scope, slow).unwrap();
        }
    });
    let answered = answered.into_inner().unwrap();
    assert!(answered.iter().all(Result::is_ok), "{answered:?}");
}

#[test]
fn an_unknown_protocol_version_is_refused() {
    let dir = Scratch::new();
    let error = start(&dir, "badversion", SOON).err();
    assert_eq!(
        error,
        Some(Failure::Broken("incompatible MCP server initialization"))
    );
}

#[test]
fn a_stop_before_the_request_is_sent_sends_nothing() {
    let dir = Scratch::new();
    let peer = start(&dir, "slow", SOON).unwrap();
    let stopped = || true;
    let error = peer.request(call(), Instant::now() + SOON, &stopped);
    assert_eq!(error, Err(Failure::Abandoned(STOPPED)));
    drop(peer);
    let log = file(&dir, "log");
    assert!(
        !log.contains("tools/call") && !log.contains("cancelled"),
        "{log}"
    );
}

#[test]
fn a_stop_cancels_the_request_at_once_and_tells_the_server() {
    let (error, log) = within(Duration::from_secs(5), || {
        let dir = Scratch::new();
        let peer = start(&dir, "slow", SOON).unwrap();
        // The person stops once the server has the call.
        let stopped = || file(&dir, "log").contains("tools/call");
        let error = peer.request(call(), Instant::now() + SOON, &stopped);
        drop(peer);
        (error, file(&dir, "log"))
    });
    assert_eq!(error, Err(Failure::Abandoned(STOPPED)));
    let told = r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"reason":"MCP request cancelled","requestId":2}}"#;
    assert!(log.contains(told), "{log}");
    assert!(!log.contains("ping"), "a stop waits for nothing: {log}");
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the server's file has no event: it is looked at every 20 ms, for at most 5 s"
)]
fn the_servers_ping_between_calls_is_answered_after_any_number_of_notifications() {
    for mode in ["pinger", "chatty"] {
        let dir = Scratch::new();
        let peer = start(&dir, mode, SOON).unwrap();
        // No request of ours waits: the peer only lives, as it does between calls.
        let deadline = Instant::now() + Duration::from_secs(5);
        while file(&dir, "ended").is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(peer);
        let pong = file(&dir, "ended");
        assert!(
            pong.contains(r#""id":"p""#) && pong.contains(r#""result":{}"#),
            "{mode}: {pong:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_server_that_reads_nothing_more_is_sent_sigterm_at_once() {
    let dir = Scratch::new();
    let peer = start(&dir, "nolisten", SOON).unwrap();
    let pad = json!({"pad":"a".repeat(60_000)});
    // Each call goes out and is given up at once.
    let asked = AtomicBool::new(true);
    let stopped = || !asked.fetch_xor(true, Ordering::Relaxed);
    let big = || Ask::CallTool {
        name: "t".into(),
        arguments: pad.as_object().unwrap().clone(),
    };
    // Its input pipe fills, then the writer's queue: the end of its input could never reach it.
    let mut written = 0;
    while peer.request(big(), Instant::now() + SOON, &stopped) == Err(Failure::Abandoned(STOPPED)) {
        written += 1;
        assert!(written < 1000, "the queue never filled");
    }
    let began = Instant::now();
    drop(peer);
    assert!(began.elapsed() < GRACE, "{:?}", began.elapsed());
    assert_eq!(file(&dir, "ended"), "term\n");
}

#[test]
fn an_answer_with_both_a_result_and_an_error_breaks_the_peer() {
    let dir = Scratch::new();
    let peer = start(&dir, "both", SOON).unwrap();
    let call = peer.request(call(), Instant::now() + SOON, &never);
    assert!(matches!(call, Err(Failure::Broken(_))), "{call:?}");
}

#[test]
fn a_server_that_closes_its_output_first_is_waited_for_until_it_exits() {
    let dir = Scratch::new();
    drop(start(&dir, "lingering", SOON).unwrap());
    assert_eq!(file(&dir, "ended"), "cleaned\n");
}

// The stand-in answers each line with several programs, which on Windows take it past the ping's time.
#[cfg(unix)]
#[test]
fn a_late_request_is_cancelled_and_the_server_kept_while_it_answers_a_ping() {
    let dir = Scratch::new();
    let peer = start(&dir, "tardy", SOON).unwrap();
    let soon = Instant::now() + Duration::from_millis(200);
    let late = peer.request(call(), soon, &never);
    assert_eq!(late, Err(Failure::Abandoned(LATE)));
    let listed = peer.request(list(), Instant::now() + SOON, &never);
    assert_eq!(
        listed.unwrap()["tools"][0]["name"],
        "t1",
        "the late answer is never taken for the next request's"
    );
    drop(peer);
    let log = file(&dir, "log");
    assert!(log.contains(r#""requestId":2"#), "{log}");
    assert!(
        log.contains(r#""id":3,"jsonrpc":"2.0","method":"ping""#),
        "{log}"
    );
}

#[test]
fn a_late_request_to_a_server_that_answers_no_ping_breaks_it() {
    let error = within(Duration::from_secs(5) + PING, || {
        let dir = Scratch::new();
        let peer = start(&dir, "stuck", SOON).unwrap();
        let soon = Instant::now() + Duration::from_millis(200);
        peer.request(call(), soon, &never)
    });
    assert_eq!(error, Err(Failure::Broken(LATE)));
}

#[test]
fn an_ended_peer_closes_the_servers_input_and_lets_it_exit() {
    let dir = Scratch::new();
    drop(start(&dir, "normal", SOON).unwrap());
    assert_eq!(file(&dir, "ended"), "eof\n");
}

#[cfg(unix)]
#[test]
fn a_server_that_outlives_its_input_is_sent_sigterm_before_it_is_killed() {
    let dir = Scratch::new();
    drop(start(&dir, "stubborn", SOON).unwrap());
    assert_eq!(file(&dir, "ended"), "term\n");
}

#[cfg(unix)]
#[test]
fn a_server_that_ignores_both_is_killed_after_its_grace() {
    let dir = Scratch::new();
    let peer = start(&dir, "deaf", SOON).unwrap();
    let began = Instant::now();
    drop(peer);
    let took = began.elapsed();
    assert!(took >= GRACE * 2 && took < GRACE * 2 + SOON, "{took:?}");
    let pid: libc::pid_t = file(&dir, "ended").trim().parse().unwrap();
    // SAFETY: signal 0 sends nothing; it only asks whether the process exists.
    let found = unsafe { libc::kill(pid, 0) } == 0;
    assert!(!found, "{pid} still runs");
}

#[test]
fn the_servers_own_requests_get_ping_answered_and_others_refused() {
    let dir = Scratch::new();
    let peer = start(&dir, "ping", SOON).unwrap();
    assert!(peer.tools);
    let result = peer.request(call(), Instant::now() + SOON, &never);
    assert_eq!(result.unwrap()["content"][0]["text"], "answered");
}

#[test]
fn an_error_answer_is_the_servers_and_an_oversized_frame_breaks_the_peer() {
    let dir = Scratch::new();
    let peer = start(&dir, "error", SOON).unwrap();
    let rejected = peer.request(call(), Instant::now() + SOON, &never);
    let error =
        json!({"code":-32000,"message":"boom: s3cr3t-value","data":{"detail":"s3cr3t-value"}});
    assert_eq!(rejected, Err(Failure::Rejected(error)));
    let dir = Scratch::new();
    let peer = start(&dir, "huge", SOON).unwrap();
    let listed = peer.request(list(), Instant::now() + SOON, &never);
    let long = "MCP server sent more than 8 MB at once";
    assert_eq!(listed, Err(Failure::Broken(long)));
}

#[test]
fn a_request_larger_than_a_frame_is_not_sent() {
    let dir = Scratch::new();
    let peer = start(&dir, "normal", SOON).unwrap();
    let mut arguments = serde_json::Map::new();
    arguments.insert("text".into(), json!("a".repeat(MAX_FRAME)));
    let big = Ask::CallTool {
        name: "t".into(),
        arguments,
    };
    let refused = peer.request(big, Instant::now() + SOON, &never);
    assert_eq!(refused, Err(Failure::Broken("MCP request is too large")));
}

#[test]
fn a_start_stopped_or_late_before_the_launch_launches_nothing() {
    let dir = Scratch::new();
    let stopped = starting(&dir, "normal", SOON, &|| true).err();
    assert_eq!(stopped, Some(Failure::Abandoned(STOPPED)));
    let late = starting(&dir, "normal", Duration::ZERO, &never).err();
    assert_eq!(late, Some(Failure::Abandoned(LATE)));
    assert_eq!(file(&dir, "launches"), "", "nothing was launched");
}

#[test]
fn a_server_that_reads_none_of_its_answers_breaks_the_connection() {
    let error = within(Duration::from_secs(5), || {
        let dir = Scratch::new();
        let peer = start(&dir, "flood", SOON).unwrap();
        peer.request(list(), Instant::now() + SOON, &never)
    });
    let unread = Failure::Broken("MCP server is not reading its answers");
    let not_reading = Failure::Broken("MCP server is not reading requests");
    assert!(
        error == Err(unread) || error == Err(not_reading),
        "{error:?}"
    );
}
