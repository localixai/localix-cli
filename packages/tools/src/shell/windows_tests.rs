//! Real processes on a real Windows, with the Git for Windows it needs.

use std::path::Path;
use std::process::Stdio;
use std::time::Instant;

use super::*;
use crate::shell::{kill, query, spawn};
use crate::testing::Scratch;

const SOON: Duration = Duration::from_secs(20);

/// `command` started in `dir`, its output nobody's.
fn started(command: &str, dir: &Path) -> (Child, crate::shell::Tracked) {
    let mut shell = shell(command).unwrap();
    shell.current_dir(dir).stdin(Stdio::null());
    spawn(shell.stdout(Stdio::null()).stderr(Stdio::null())).unwrap()
}

/// Whether `path` is there within a while.
fn appears(path: &Path) -> bool {
    crate::shell::ending::watched(Instant::now() + SOON, || Some(path.exists()))
}

#[test]
fn a_posix_command_runs_whole_with_the_programs_of_git() {
    let command = "printf '%s\\n' 'c:\\\\x' \"it's\" '*' | sed -n '1,3p' | tr -d '\\r'";
    let printed = query(shell(command).unwrap(), SOON).unwrap();
    assert_eq!(String::from_utf8(printed).unwrap(), "c:\\\\x\nit's\n*\n");
}

#[test]
fn a_command_runs_where_it_is_told() {
    let root = Scratch::new();
    let (mut child, _listed) = started("echo here > made.txt", root.path());
    assert!(child.wait().unwrap().success());
    assert!(root.path().join("made.txt").exists());
}

#[test]
fn a_kill_ends_what_the_command_started_too() {
    let root = Scratch::new();
    let command = "(sleep 4; echo late > late.txt) & echo up > up.txt; wait";
    let (mut child, _listed) = started(command, root.path());
    assert!(appears(&root.path().join("up.txt")));
    assert!(kill(&mut child), "nothing of it is left");
    let late = Instant::now() + Duration::from_secs(6);
    let written = || Some(root.path().join("late.txt").exists());
    assert!(!crate::shell::ending::watched(late, written));
}

#[test]
fn what_a_command_left_running_goes_on_once_it_ended() {
    let root = Scratch::new();
    let command = "(sleep 2; echo late > late.txt) > /dev/null 2>&1 &";
    let (mut child, listed) = started(command, root.path());
    assert!(child.wait().unwrap().success());
    drop(listed);
    assert!(appears(&root.path().join("late.txt")));
}

#[test]
fn an_exit_is_seen_by_the_handle() {
    let mut command = Command::new("cmd");
    let (mut child, _listed) = spawn(command.args(["/c", "exit 3"])).unwrap();
    assert!(crate::shell::exits_by(&child, Instant::now() + SOON));
    assert_eq!(child.wait().unwrap().code(), Some(3));
}
