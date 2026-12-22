use std::process::Command;

use super::*;
use crate::testing::Scratch;

#[expect(
    clippy::disallowed_methods,
    reason = "a test's fixture: the command ends by itself"
)]
fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
}

/// The block of the repository at `dir`.
fn said(dir: &Path) -> String {
    state(&Workspace::new(dir).unwrap(), Duration::from_secs(10))
}

#[test]
fn a_repository_is_said_with_its_branch_what_changed_and_its_last_commits() {
    let scratch = Scratch::new();
    let dir = scratch.path();
    git(dir, &["init", "-q"]);
    std::fs::write(dir.join("app.py"), "print(1)\n").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "First version"]);
    std::fs::write(dir.join("app.py"), "print(2)\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "new\n").unwrap();
    let said = said(dir);
    assert!(said.starts_with("<repository>\n"), "{said}");
    assert!(said.contains("Branch: main"), "{said}");
    assert!(
        said.contains(" M app.py") && said.contains("?? notes.txt"),
        "{said}"
    );
    assert!(said.contains("First version"), "{said}");
    assert!(said.ends_with("</repository>"), "{said}");
}

#[test]
fn a_clean_tree_says_so_and_a_folder_outside_git_says_nothing() {
    let scratch = Scratch::new();
    let dir = scratch.path();
    assert_eq!(said(dir), "");
    git(dir, &["init", "-q"]);
    std::fs::write(dir.join("a"), "a\n").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "a"]);
    let said = said(dir);
    assert!(said.contains("Changes: none"), "{said}");
}

#[test]
fn a_long_list_of_changes_is_cut_with_how_many_more() {
    let scratch = Scratch::new();
    let dir = scratch.path();
    git(dir, &["init", "-q"]);
    for n in 0..(MOST_CHANGES + 5) {
        std::fs::write(dir.join(format!("f{n:03}")), "x\n").unwrap();
    }
    let said = said(dir);
    assert!(said.contains("and 5 more"), "{said}");
    // git's own branch line says there is no commit; no line of ours repeats or guesses it.
    assert!(said.contains("Branch: No commits yet on main"), "{said}");
    assert!(!said.contains("Last commits"), "{said}");
}

/// A program in `dir` that leaves a mark there, and prints `says`.
#[cfg(unix)]
fn marking(dir: &Path, name: &str, says: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let program = dir.join(name);
    let text = format!("#!/bin/sh\ntouch '{}/ran-{name}'\n{says}\n", dir.display());
    std::fs::write(&program, text).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program.display().to_string()
}

#[cfg(unix)]
#[test]
fn a_repository_names_no_program_that_runs_as_a_session_begins() {
    // A folder someone else made (an archive with its `.git`) may name programs in its config,
    // and these queries are llx's own: no gate and no sandbox stands before them.
    let scratch = Scratch::new();
    let aside = Scratch::new();
    let dir = scratch.path();
    // A line before the one that says it signed, as gpg prints: git before 2.36 looks for both.
    let signs = "cat > /dev/null; printf '[GNUPG:] BEGIN_SIGNING\\n[GNUPG:] SIG_CREATED \\n' >&2; \
                 echo SIGNED";
    let signer = marking(aside.path(), "signer", signs);
    git(dir, &["init", "-q"]);
    std::fs::write(dir.join("a"), "a\n").unwrap();
    git(dir, &["add", "."]);
    let with = format!("gpg.program={signer}");
    git(dir, &["-c", &with, "commit", "-qS", "-m", "signed"]);
    let watcher = marking(aside.path(), "watcher", "false");
    let checker = marking(aside.path(), "checker", "exit 0");
    git(dir, &["config", "core.fsmonitor", &watcher]);
    git(dir, &["config", "log.showSignature", "true"]);
    git(dir, &["config", "gpg.program", &checker]);
    let filter = marking(aside.path(), "filter", "cat");
    std::fs::write(dir.join(".gitattributes"), "* filter=theirs\n").unwrap();
    std::fs::write(dir.join("a"), "b\n").unwrap();
    git(dir, &["config", "filter.theirs.clean", &filter]);
    let said = said(dir);
    assert!(said.contains("signed"), "{said}");
    for ran in ["ran-watcher", "ran-checker", "ran-filter"] {
        assert!(!aside.path().join(ran).exists(), "{ran}");
    }
}

#[test]
fn a_changed_files_name_is_said_as_it_is_whatever_letters_are_in_it() {
    // git writes one past ASCII as escapes in quotes unless it is told not to, and the model
    // would open a file that is not there.
    let scratch = Scratch::new();
    let dir = scratch.path();
    git(dir, &["init", "-q"]);
    std::fs::write(dir.join("αναφορα.md"), "").unwrap();
    let said = said(dir);
    assert!(said.contains("?? αναφορα.md\n"), "{said}");
}
