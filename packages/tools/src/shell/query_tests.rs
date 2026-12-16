use std::thread;
use std::time::{Duration, Instant};

use super::*;
use crate::shell::shell;
use crate::testing::Scratch;

const WAIT: Duration = Duration::from_secs(10);

#[test]
fn a_query_answers_with_what_it_printed_on_stdout_alone() {
    let answer = query(shell("echo hidden >&2; printf 'one\\ntwo\\n'"), WAIT).unwrap();
    assert_eq!(answer, b"one\ntwo\n");
}

#[test]
fn a_query_that_ends_badly_says_how() {
    let failed = query(shell("echo partial; exit 3"), WAIT).unwrap_err();
    assert_eq!(failed.to_string(), "exited 3");
    let killed = query(shell("kill -9 $$"), WAIT).unwrap_err();
    assert_eq!(killed.to_string(), "was killed by signal 9");
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test looks again until it is so, for a bounded time: there is no event to wait on"
)]
#[test]
fn a_late_query_is_killed_with_what_it_started() {
    let dir = Scratch::new();
    let mut command = shell("sleep 30 & echo $! > child.pid; wait");
    command.current_dir(dir.path());
    let started = Instant::now();
    let late = query(command, Duration::from_millis(300)).unwrap_err();
    assert!(matches!(late, Unanswered::Late(_)), "{late}");
    assert!(started.elapsed() < Duration::from_secs(5), "{late}");
    let pid: libc::pid_t = std::fs::read_to_string(dir.path().join("child.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // The orphan is reaped by init shortly after it dies.
    let deadline = Instant::now() + Duration::from_secs(2);
    // SAFETY: signal 0 only asks whether the process exists.
    while unsafe { libc::kill(pid, 0) } == 0 {
        assert!(
            Instant::now() < deadline,
            "the background sleep outlived the deadline"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// Past what is kept, the rest is read and dropped: the command ends as it would, not on a
/// pipe closed under it.
#[test]
fn a_query_that_prints_more_than_is_kept_still_ends_well() {
    // A MiB past it, more than a pipe holds: a reader gone at the cap would cut the command off.
    let printed = format!("head -c {} /dev/zero", MOST + (1 << 20));
    let answer = query(shell(&printed), WAIT).unwrap();
    assert_eq!(answer.len(), MOST);
}

#[test]
fn a_query_that_cannot_start_says_so() {
    let mut command = shell("true");
    command.current_dir("/nowhere/at/all");
    let failed = query(command, WAIT).unwrap_err();
    assert!(
        failed.to_string().starts_with("did not start: "),
        "{failed}"
    );
}

#[test]
fn a_fed_command_reads_its_input_and_ends_at_a_stop() {
    let answer = fed(shell("tr a-z A-Z"), Some(b"hook input"), WAIT, &|| false).unwrap();
    assert_eq!(answer, b"HOOK INPUT");
    let started = Instant::now();
    let stopped = fed(shell("sleep 30"), Some(b"{}"), WAIT, &|| true).unwrap_err();
    assert_eq!(stopped.to_string(), "was stopped");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn input_left_unread_by_what_the_command_started_never_holds_it() {
    // The command exits at once; what it left in the background holds its stdin and never reads
    // (its output elsewhere): the writer gives up at the command's end and is joined, so the
    // query ends.
    let big = vec![b'x'; 1 << 20];
    let started = Instant::now();
    let left = "sleep 3 > /dev/null & echo done";
    let answer = fed(shell(left), Some(&big), WAIT, &|| false).unwrap();
    assert_eq!(answer, b"done\n");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn a_fed_command_that_prints_more_than_is_kept_has_no_answer() {
    // A plugin's handler (Agent Plugins §7.3.2-3): output past the client's limit makes the
    // invocation a failure, never an answer read from what was kept of it.
    let printed = format!("printf '{{}}'; head -c {} /dev/zero | tr '\\0' ' '", MOST);
    let failed = fed(shell(&printed), Some(b"{}"), WAIT, &|| false).err();
    let failed = failed.map(|why| why.to_string());
    assert_eq!(failed.as_deref(), Some("printed more than 64 MiB"));
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test looks again until it is so, for a bounded time: there is no event to wait on"
)]
#[test]
fn a_fed_command_that_leaves_its_output_held_has_no_answer_and_what_it_left_is_stopped() {
    // A plugin's handler (Agent Plugins §7.3.2-3, G6): exited well, but a process it left still
    // holds its output, so what was read may not be all of it: no answer, and what it left is
    // stopped with all it started (R10).
    let dir = Scratch::new();
    let pid = dir.path().join("pid");
    let left = format!(
        "printf '{{}}'; sleep 30 & echo $! > {}; exit 0",
        pid.display()
    );
    let failed = fed(shell(&left), Some(b"{}"), WAIT, &|| false).err();
    let failed = failed.map(|why| why.to_string());
    assert_eq!(
        failed.as_deref(),
        Some("left a process that still holds its output")
    );
    let pid: libc::pid_t = std::fs::read_to_string(&pid)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let gone = (0..100).any(|_| {
        // SAFETY: signal 0 only asks whether the process is there.
        let there = unsafe { libc::kill(pid, 0) } == 0;
        if there {
            thread::sleep(Duration::from_millis(20));
        }
        !there
    });
    assert!(gone, "the process the handler left is still running");
}
