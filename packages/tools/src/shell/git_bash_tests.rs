#[cfg(unix)]
use std::process::Command;

use super::*;

fn paths(all: &[&str]) -> Vec<PathBuf> {
    all.iter().map(PathBuf::from).collect()
}

/// Where bash is found with `files` on the disk, `dirs` on the `PATH`.
fn found(dirs: &[&str], files: &[&str]) -> Option<PathBuf> {
    let (files, installed) = (paths(files), paths(&["/Program Files/Git"]));
    let there = |at: &Path| files.iter().any(|file| file == at);
    find(
        &paths(dirs),
        &installed,
        Some(Path::new("/Windows")),
        &there,
    )
}

#[test]
fn the_bash_beside_git_comes_first() {
    let files = [
        "/tools/bash.exe",
        "/D/Git/cmd/git.exe",
        "/D/Git/bin/bash.exe",
        "/Program Files/Git/bin/bash.exe",
    ];
    let bash = Some(PathBuf::from("/D/Git/bin/bash.exe"));
    assert_eq!(found(&["/tools", "/D/Git/cmd"], &files), bash);
    let files = ["/D/Git/mingw64/bin/git.exe", "/D/Git/bin/bash.exe"];
    assert_eq!(found(&["/D/Git/mingw64/bin"], &files), bash);
}

#[test]
fn an_installed_git_is_found_without_the_path() {
    let bash = "/Program Files/Git/bin/bash.exe";
    assert_eq!(found(&["/tools"], &[bash]), Some(PathBuf::from(bash)));
}

#[test]
fn the_bash_of_wsl_is_never_taken() {
    let wsl = [
        "/windows/System32/bash.exe",
        "/Users/ann/AppData/Local/Microsoft/WindowsApps/bash.exe",
    ];
    let dirs = [
        "/windows/System32",
        "/Users/ann/AppData/Local/Microsoft/WindowsApps",
    ];
    assert_eq!(found(&dirs, &wsl), None);
    assert!(NONE.contains("Git for Windows"), "what to install is said");
    // Another one on the PATH is: MSYS2's, a package manager's.
    let own = ["/windows/System32/bash.exe", "/msys64/usr/bin/bash.exe"];
    let dirs = ["/windows/System32", "/msys64/usr/bin"];
    assert_eq!(
        found(&dirs, &own),
        Some(PathBuf::from("/msys64/usr/bin/bash.exe"))
    );
}

/// The command runs as it was written, whatever is in it: bash itself is asked (on Windows in
/// `windows_tests.rs`, by the bash found there).
#[cfg(unix)]
#[test]
fn a_command_reaches_bash_whole() {
    let command = "printf '%s\\n' \"a\\\\b\" 'c\\\\d' \"$((1+2))\" '*' '\u{43f}\u{440}\u{438}' \
                   \"it's\"\ncat <<'EOF'\n\"quoted\" \\n @x\nEOF\nexit 3";
    let run = |argument: &str| {
        let mut bash = Command::new("bash");
        #[expect(
            clippy::disallowed_methods,
            reason = "a test's command, which ends by itself"
        )]
        let ran = bash.arg("-c").arg(argument).output().unwrap();
        (String::from_utf8(ran.stdout).unwrap(), ran.status.code())
    };
    let script = script(command).unwrap();
    let plain = |c: char| c.is_ascii_alphanumeric() || " -_.,/:=+$'\\".contains(c);
    assert!(script.chars().all(plain), "{script}");
    assert!(!script.contains("\\\\"), "a doubled backslash: {script}");
    let (output, code) = run(&script);
    assert_eq!((output.as_str(), code), (run(command).0.as_str(), Some(3)));
    assert!(output.contains("a\\b\nc\\\\d\n3\n*\n\u{43f}\u{440}\u{438}\nit's\n\"quoted\""));
}

#[test]
fn a_command_that_cannot_be_started_says_why() {
    let long = script(&"\"".repeat(10_000)).unwrap_err();
    assert!(long.to_string().contains("write it to a file"), "{long}");
    assert!(script("echo \0").is_err());
}
