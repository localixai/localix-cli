use std::time::Duration;

use super::*;
use crate::shell::{query, shell};
use crate::testing::Scratch;

const WAIT: Duration = Duration::from_secs(20);

/// Words a shell, or Git's bash on its own, would make something else of.
const WORDS: [&str; 8] = ["a b", "it's", "$HOME", "", "/c", "*", "`id`", r"c:\x\\"];

/// A script that prints each word it was given in brackets.
fn script(dir: &Scratch) -> std::path::PathBuf {
    let path = dir.file("a dir/check.sh", "#!/bin/sh\nprintf '<%s>' \"$@\"\n");
    #[cfg(unix)]
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    path
}

fn printed(command: Command) -> String {
    String::from_utf8(query(command, WAIT).unwrap()).unwrap()
}

#[test]
fn a_script_runs_by_its_first_line_with_its_words_as_they_are() {
    let dir = Scratch::new();
    let (script, args) = (script(&dir), WORDS.map(String::from));
    let expected = WORDS.map(|word| format!("<{word}>")).concat();
    assert_eq!(printed(led(&script, &args).unwrap()), expected);
    // As Windows starts it, through a shell.
    let mut through = shell(&launched(&script, &args)).unwrap();
    literal(&mut through);
    assert_eq!(printed(through), expected);
}

#[test]
fn a_bare_name_is_found_on_the_path() {
    let line = "exec npx -y 'a b'";
    assert_eq!(launched("npx".as_ref(), &["-y".into(), "a b".into()]), line);
}

#[test]
fn a_shell_script_starts_a_native_program_by_its_own_folder() {
    // Git is a native program on Windows, where the folder is `/c/...` to the script.
    let dir = Scratch::new();
    let script = dir.file(
        "a dir/check.sh",
        "#!/bin/sh\ngit hash-object \"$(cd \"$(dirname \"$0\")\" && pwd)/check.sh\"\n",
    );
    #[cfg(unix)]
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert_eq!(printed(led(&script, &[]).unwrap()).trim().len(), 40);
}

#[test]
fn a_shell_script_is_known_by_its_first_line() {
    let dir = Scratch::new();
    for (text, shell) in [
        ("#!/bin/sh\n", true),
        ("#!/usr/bin/env bash\r\necho", true),
        ("#! /bin/bash -e\n", true),
        ("#!/usr/bin/env node\n// sh\n", false),
        ("#!/usr/bin/python3\n", false),
        ("MZ /bin/sh", false),
        ("", false),
    ] {
        assert_eq!(shell_script(&dir.file("program", text)), shell, "{text:?}");
    }
    assert!(!shell_script("npx".as_ref()));
}
