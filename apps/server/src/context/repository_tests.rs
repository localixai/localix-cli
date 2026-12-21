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
    let said = state(dir, Duration::from_secs(10));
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
    assert_eq!(state(dir, Duration::from_secs(10)), "");
    git(dir, &["init", "-q"]);
    std::fs::write(dir.join("a"), "a\n").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "a"]);
    let said = state(dir, Duration::from_secs(10));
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
    let said = state(dir, Duration::from_secs(10));
    assert!(said.contains("and 5 more"), "{said}");
    // git's own branch line says there is no commit; no line of ours repeats or guesses it.
    assert!(said.contains("Branch: No commits yet on main"), "{said}");
    assert!(!said.contains("Last commits"), "{said}");
}
