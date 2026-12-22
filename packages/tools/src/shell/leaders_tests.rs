use std::process::Stdio;

use super::*;

fn start() -> (Child, Tracked) {
    let mut sleep = super::super::shell("sleep 60").unwrap();
    spawn(sleep.stdin(Stdio::null())).unwrap()
}

fn listed(pid: u32) -> bool {
    LIVE.lock().unwrap().iter().any(|(live, _)| *live == pid)
}

#[test]
fn a_session_is_listed_from_its_start_until_it_is_dropped() {
    let (mut child, tracked) = start();
    let pid = child.id();
    assert!(listed(pid));
    drop(tracked);
    assert!(!listed(pid));
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn killing_a_session_ends_the_command_and_leaves_another_running() {
    let ((mut doomed, _first), (mut spared, _second)) = (start(), start());
    end(&[(doomed.id(), tree(&doomed).unwrap())]);
    assert!(!doomed.wait().unwrap().success(), "killed");
    assert!(spared.try_wait().unwrap().is_none(), "still running");
    spared.kill().unwrap();
    spared.wait().unwrap();
}
