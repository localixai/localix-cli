use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use contracts::gate::{Effect, Gate, Open, Subject, Verdict};
use contracts::tool::{Tool, ToolError, ToolOutput};
use serde_json::Value;

use crate::fs::PatchTool;
use crate::testing::{Recorder, Scratch};
use crate::workspace::Workspace;

fn patch(dir: &Scratch, gate: &dyn Gate, body: &str) -> Result<String, ToolError> {
    patch_output(dir, gate, body).map(|output| output.report)
}

#[expect(
    clippy::unwrap_in_result,
    reason = "a test's helper: a setup that fails, fails the test"
)]
fn patch_output(dir: &Scratch, gate: &dyn Gate, body: &str) -> Result<ToolOutput, ToolError> {
    let workspace = Workspace::new(dir.path()).unwrap();
    let tool = PatchTool {
        workspace: &workspace,
        gate,
    };
    let text = format!("*** Begin Patch\n{body}*** End Patch");
    tool.call(&Value::String(text))
}

fn failed(result: Result<String, ToolError>) -> String {
    match result {
        Err(ToolError::Failed(message)) => message,
        other => panic!("expected Failed, got {other:?}"),
    }
}

fn read(dir: &Scratch, name: &str) -> String {
    fs::read_to_string(dir.path().join(name)).unwrap()
}

/// The file a patch's question names: a patch's subject is always one.
fn path(subject: Subject<'_>) -> &str {
    match subject {
        Subject::Path(path) => path,
        other @ (Subject::None | Subject::Command(_) | Subject::Address(_)) => {
            panic!("a patch asked about {other:?}")
        }
    }
}

/// Refuses the file it is told to, allows the rest.
struct Refusing(&'static str);

impl Gate for Refusing {
    fn check(&self, effect: Effect) -> Verdict {
        if effect.subject == Subject::Path(self.0) {
            Verdict::Deny("no".into())
        } else {
            Verdict::Allow
        }
    }
}

#[test]
fn a_patch_updates_creates_deletes_and_moves_files() {
    let dir = Scratch::new();
    dir.file("a.txt", "one\ntwo\nthree\n");
    dir.file("gone.txt", "bye\n");
    dir.file("old/b.txt", "keep\nme\n");
    let gate = Recorder::default();
    let report = patch(
        &dir,
        &gate,
        "*** Update File: a.txt\n@@\n one\n-two\n+2\n+2b\n three\n\
         *** Add File: sub/new.txt\n+hello\n\
         *** Delete File: gone.txt\n\
         *** Update File: old/b.txt\n*** Move to: new/b.txt\n@@\n-me\n+you\n",
    )
    .unwrap();
    assert_eq!(read(&dir, "a.txt"), "one\n2\n2b\nthree\n");
    assert_eq!(read(&dir, "sub/new.txt"), "hello\n");
    assert!(!dir.path().join("gone.txt").exists());
    assert!(!dir.path().join("old/b.txt").exists());
    assert_eq!(read(&dir, "new/b.txt"), "keep\nyou\n");
    // Which files, in the words models know, and nothing of what changed in them.
    assert_eq!(
        report,
        "Success. Updated the following files:\nM a.txt\nA sub/new.txt\nD gone.txt\n\
         D old/b.txt\nA new/b.txt"
    );
}

#[test]
fn the_diff_is_for_the_person_and_never_in_the_report() {
    let dir = Scratch::new();
    dir.file("a.txt", "one\ntwo\nthree\n");
    let output = patch_output(
        &dir,
        &Open,
        "*** Update File: a.txt\n@@\n one\n-two\n+2\n three\n",
    )
    .unwrap();
    assert!(!output.report.contains("two"), "{}", output.report);
    assert!(
        output
            .shown
            .starts_with("Diff of a.txt:\n@@ -1,3 +1,3 @@\n one\n-two\n+2\n three"),
        "{}",
        output.shown
    );
}

#[test]
fn edits_far_apart_show_what_each_one_did() {
    let dir = Scratch::new();
    let middle = "same\n".repeat(1_100);
    dir.file("a.txt", format!("a\n{middle}z\n"));
    let output = patch_output(
        &dir,
        &Open,
        "*** Update File: a.txt\n@@\n-a\n+A\n@@\n same\n-z\n+Z\n",
    )
    .unwrap();
    assert_eq!(read(&dir, "a.txt"), format!("A\n{middle}Z\n"));
    let diff = output.shown;
    assert!(diff.starts_with("Diff of a.txt:\n@@ -1,4 +1,4 @@\n-a\n+A\n same\n"));
    assert!(diff.contains("@@ -1099,4 +1099,4 @@\n same\n same\n same\n-z\n+Z\n"));
    assert!(
        !diff.contains("-same") && !diff.contains("truncated"),
        "{diff}"
    );
}

#[test]
fn the_gate_is_asked_for_each_file_before_anything_is_written() {
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    dir.file("c.txt", "c1\nc2\n");
    let gate = Recorder::default();
    patch(
        &dir,
        &gate,
        "*** Update File: a.txt\n@@\n-x\n+y\n*** Add File: b.txt\n+1\n+2\n\
         *** Delete File: c.txt\n\
         *** Update File: a.txt\n*** Move to: d.txt\n",
    )
    .unwrap();
    assert_eq!(
        *gate.asked.lock().unwrap(),
        [
            "apply_patch: update a.txt (+1 -1 lines)",
            "apply_patch: create b.txt (2 lines)",
            "apply_patch: delete c.txt (2 lines)",
            "apply_patch: move a.txt to d.txt",
            "apply_patch: create d.txt (moved from a.txt)",
        ]
    );
}

#[test]
fn the_subject_of_each_question_is_the_file() {
    struct Subjects(Mutex<Vec<String>>);
    impl Gate for Subjects {
        fn check(&self, effect: Effect) -> Verdict {
            self.0.lock().unwrap().push(path(effect.subject).into());
            Verdict::Allow
        }
    }
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    let gate = Subjects(Mutex::default());
    patch(
        &dir,
        &gate,
        "*** Update File: a.txt\n*** Move to: b/c.txt\n*** Add File: d.txt\n+1\n",
    )
    .unwrap();
    assert_eq!(*gate.0.lock().unwrap(), ["a.txt", "b/c.txt", "d.txt"]);
}

#[test]
fn a_file_the_gate_refuses_stops_the_whole_patch() {
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    dir.file("b.txt", "y\n");
    let message = failed(patch(
        &dir,
        &Refusing("b.txt"),
        "*** Update File: a.txt\n@@\n-x\n+X\n*** Update File: b.txt\n@@\n-y\n+Y\n\
         *** Add File: c.txt\n+c\n",
    ));
    assert!(message.contains("not allowed: no"), "{message}");
    assert_eq!(read(&dir, "a.txt"), "x\n");
    assert_eq!(read(&dir, "b.txt"), "y\n");
    assert!(!dir.path().join("c.txt").exists());
}

#[test]
fn a_hunk_that_does_not_match_writes_nothing_and_asks_nothing() {
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    dir.file("b.txt", "y\n");
    let gate = Recorder::default();
    let message = failed(patch(
        &dir,
        &gate,
        "*** Update File: a.txt\n@@\n-x\n+X\n*** Update File: b.txt\n@@\n-nope\n+Y\n",
    ));
    assert!(
        message.contains("b.txt") && message.contains("nope"),
        "{message}"
    );
    assert_eq!(read(&dir, "a.txt"), "x\n");
    assert!(gate.asked.lock().unwrap().is_empty());
}

#[test]
fn every_file_whose_lines_do_not_match_is_named_at_once_so_one_retry_mends_them_all() {
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    dir.file("b.txt", "y\n");
    dir.file("c.txt", "z\n");
    let message = failed(patch(
        &dir,
        &Recorder::default(),
        "*** Update File: a.txt\n@@\n-gone\n+X\n*** Update File: b.txt\n@@\n-y\n+Y\n\
         *** Update File: c.txt\n@@\n-lost\n+Z\n*** Update File: a.txt\n@@\n-x\n+X\n",
    ));
    assert!(
        message.contains("a.txt") && message.contains("gone"),
        "{message}"
    );
    assert!(
        message.contains("c.txt") && message.contains("lost"),
        "{message}"
    );
    // A later hunk of a file an earlier one missed still finds the file as it was.
    assert!(!message.contains("does not exist"), "{message}");
    assert!(message.ends_with("No file was changed."), "{message}");
    assert_eq!(read(&dir, "b.txt"), "y\n");
}

#[test]
fn a_file_whose_first_hunk_failed_is_still_there_for_the_next() {
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    dir.file("b.txt", "y\n");
    let binary = [b"\xff\xfe".as_slice(), b"x\n"].concat();
    fs::write(dir.path().join("c.bin"), &binary).unwrap();
    for (first, second, why) in [
        (
            "*** Update File: a.txt\n*** Move to: b.txt\n@@\n-x\n+X\n",
            "*** Update File: a.txt\n@@\n-x\n+Z\n",
            "b.txt already exists",
        ),
        (
            "*** Update File: c.bin\n@@\n-x\n+X\n",
            "*** Update File: c.bin\n@@\n-x\n+Z\n",
            "not UTF-8",
        ),
    ] {
        let message = failed(patch(&dir, &Open, &format!("{first}{second}")));
        assert!(message.contains(why), "{message}");
        assert!(!message.contains("does not exist"), "{message}");
    }
    assert_eq!(read(&dir, "a.txt"), "x\n");
    assert_eq!(fs::read(dir.path().join("c.bin")).unwrap(), binary);
}

#[test]
fn later_hunks_see_the_files_as_earlier_ones_leave_them() {
    let dir = Scratch::new();
    dir.file("a.txt", "1\n2\n");
    patch(
        &dir,
        &Open,
        "*** Update File: a.txt\n@@\n-1\n+one\n*** Add File: b.txt\n+b\n\
         *** Update File: a.txt\n@@\n-2\n+two\n*** Update File: b.txt\n@@\n-b\n+B\n",
    )
    .unwrap();
    assert_eq!(read(&dir, "a.txt"), "one\ntwo\n");
    assert_eq!(read(&dir, "b.txt"), "B\n");
}

#[test]
fn a_path_outside_the_workspace_refuses_the_patch() {
    let dir = Scratch::new();
    let inside = dir.path().join("inside");
    fs::create_dir_all(&inside).unwrap();
    fs::write(inside.join("a.txt"), "x\n").unwrap();
    let workspace = Workspace::new(&inside).unwrap();
    let tool = PatchTool {
        workspace: &workspace,
        gate: &Open,
    };
    let text = "*** Begin Patch\n*** Update File: a.txt\n@@\n-x\n+X\n\
                *** Add File: ../outside.txt\n+o\n*** End Patch";
    let message = match tool.call(&Value::String(text.into())) {
        Err(ToolError::Failed(message)) => message,
        other => panic!("{other:?}"),
    };
    assert!(message.contains("outside the workspace"), "{message}");
    assert_eq!(fs::read_to_string(inside.join("a.txt")).unwrap(), "x\n");
    assert!(!dir.path().join("outside.txt").exists());
}

#[test]
fn what_would_overwrite_or_is_not_there_is_refused() {
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    dir.file("b.txt", "y\n");
    dir.file("sub/c.txt", "z\n");
    for (body, expected) in [
        ("*** Add File: a.txt\n+n\n", "already exists"),
        ("*** Delete File: nothing.txt\n", "does not exist"),
        (
            "*** Update File: nothing.txt\n@@\n-a\n+b\n",
            "does not exist",
        ),
        (
            "*** Update File: a.txt\n*** Move to: b.txt\n",
            "already exists",
        ),
        ("*** Delete File: sub\n", "directory"),
    ] {
        let message = failed(patch(&dir, &Open, body));
        assert!(message.contains(expected), "{body}: {message}");
    }
    assert_eq!(read(&dir, "a.txt"), "x\n");
    assert_eq!(read(&dir, "b.txt"), "y\n");
}

/// A gate the person takes a while to answer, as someone else writes the file meanwhile.
struct Slow(PathBuf);

impl Gate for Slow {
    fn check(&self, _effect: Effect) -> Verdict {
        fs::write(&self.0, "someone else\n").unwrap();
        Verdict::Allow
    }
}

#[test]
fn a_file_changed_while_the_gate_waited_is_not_overwritten() {
    let dir = Scratch::new();
    let path = dir.file("a.txt", "x\n");
    let message = failed(patch(
        &dir,
        &Slow(path),
        "*** Update File: a.txt\n@@\n-x\n+X\n",
    ));
    assert!(message.contains("changed while waiting"), "{message}");
    assert_eq!(read(&dir, "a.txt"), "someone else\n");
}

/// A gate that takes a while to answer, as a command in the background puts at `from` a link to
/// `to`, what was there moved aside.
#[cfg(unix)]
struct Swapping {
    from: PathBuf,
    to: PathBuf,
}

#[cfg(unix)]
impl Gate for Swapping {
    fn check(&self, _effect: Effect) -> Verdict {
        if self.from.exists() {
            fs::rename(&self.from, self.from.with_extension("aside")).unwrap();
        }
        std::os::unix::fs::symlink(&self.to, &self.from).unwrap();
        Verdict::Allow
    }
}

#[cfg(unix)]
#[test]
fn a_folder_swapped_for_a_link_while_the_gate_waited_leads_no_write_outside() {
    // One that was there, one the patch would make, and a file whose content is the same there.
    for (swapped, body) in [
        ("d", "*** Add File: d/agent.plist\n+run\n"),
        ("new", "*** Add File: new/deep/agent.plist\n+run\n"),
        ("d", "*** Delete File: d/a.txt\n"),
        ("d/a.txt", "*** Update File: d/a.txt\n@@\n-x\n+X\n"),
    ] {
        let (dir, outside) = (Scratch::new(), Scratch::new());
        dir.file("d/a.txt", "x\n");
        let theirs = outside.file("a.txt", "x\n");
        let to = match swapped {
            "d/a.txt" => theirs.clone(),
            _ => outside.path().to_path_buf(),
        };
        let from = dir.path().join(swapped);
        let message = failed(patch(&dir, &Swapping { from, to }, body));
        assert!(message.contains("leads elsewhere"), "{body}: {message}");
        assert_eq!(fs::read_to_string(&theirs).unwrap(), "x\n", "{body}");
        let left = fs::read_dir(outside.path()).unwrap().count();
        assert_eq!(left, 1, "{body}: something was written outside");
    }
}

/// As above, by a link whose way is longer than a path may be: the system follows it, so it is
/// refused, there before the patch or put there while the gate was asked.
#[cfg(unix)]
#[test]
fn a_link_by_a_way_too_long_to_name_leads_no_write_outside() {
    for before in [false, true] {
        let (dir, outside) = (Scratch::new(), Scratch::new());
        dir.long_way("ready", outside.path());
        let swap = Swapping {
            from: dir.path().join("d"),
            to: dir.path().join("ready"),
        };
        let gate: &dyn Gate = match before {
            true => {
                std::os::unix::fs::symlink(&swap.to, &swap.from).unwrap();
                &Open
            }
            false => {
                dir.file("d/a.txt", "x\n");
                &swap
            }
        };
        let answer = patch(&dir, gate, "*** Add File: d/agent.plist\n+run\n");
        let left = fs::read_dir(outside.path()).unwrap().count();
        assert_eq!(left, 0, "written outside, there before: {before}");
        failed(answer);
    }
}

#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "a test's fixture: the command ends by itself"
)]
#[test]
fn a_fifo_is_refused_before_it_is_opened() {
    let dir = Scratch::new();
    let made = std::process::Command::new("mkfifo")
        .arg(dir.path().join("pipe"))
        .status()
        .unwrap();
    assert!(made.success());
    let gate = Recorder::default();
    let message = failed(patch(&dir, &gate, "*** Update File: pipe\n@@\n-a\n+b\n"));
    assert_eq!(
        message,
        "pipe is not a regular file: apply_patch changes files. No file was changed."
    );
    assert!(gate.asked.lock().unwrap().is_empty());
    dir.file("sub/a.txt", "a\n");
    let message = failed(patch(&dir, &gate, "*** Add File: sub\n+b\n"));
    assert_eq!(
        message,
        "sub is a directory: apply_patch changes files. No file was changed."
    );
}

/// What a read-only mode answers: a command runs in the sandbox, but a file written cannot be.
struct ReadOnly;

impl Gate for ReadOnly {
    fn check(&self, _: Effect) -> Verdict {
        Verdict::ReadOnly
    }
}

#[test]
fn a_read_only_verdict_refuses_the_patch_and_leaves_every_file_as_it_was() {
    let dir = Scratch::new();
    dir.file("notes.txt", "one\n");
    let message = failed(patch(
        &dir,
        &ReadOnly,
        "*** Update File: notes.txt\n@@\n-one\n+two\n*** Add File: new.txt\n+new\n",
    ));
    assert!(message.contains("read-only"), "{message}");
    assert_eq!(read(&dir, "notes.txt"), "one\n");
    assert!(!dir.path().join("new.txt").exists());
}

#[test]
fn a_move_to_the_same_place_is_an_update() {
    let dir = Scratch::new();
    fs::write(dir.path().join("a.txt"), "x\n").unwrap();
    let report = patch(
        &dir,
        &Open,
        "*** Update File: a.txt\n*** Move to: a.txt\n@@\n-x\n+y\n",
    )
    .unwrap();
    assert_eq!(report, "Success. Updated the following files:\nM a.txt");
    assert_eq!(read(&dir, "a.txt"), "y\n");
}

#[cfg(unix)]
#[test]
fn a_write_that_fails_puts_back_every_file_written_before_it() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    dir.file("b.txt", "y\n");
    fs::set_permissions(dir.path().join("b.txt"), fs::Permissions::from_mode(0o444)).unwrap();
    let message = failed(patch(
        &dir,
        &Open,
        "*** Add File: c.txt\n+new\n*** Update File: a.txt\n@@\n-x\n+X\n*** Update File: b.txt\n@@\n-y\n+Y\n",
    ));
    assert!(
        message.contains("b.txt") && message.ends_with("No file was changed."),
        "{message}"
    );
    assert_eq!(read(&dir, "a.txt"), "x\n");
    assert!(!dir.path().join("c.txt").exists());
}

#[test]
fn every_failure_of_a_patch_says_no_file_was_changed() {
    let dir = Scratch::new();
    dir.file("a.txt", "x\n");
    let message = failed(patch(
        &dir,
        &Open,
        "*** Update File: a.txt\n@@\n-nope\n+Y\n",
    ));
    assert!(message.ends_with("No file was changed."), "{message}");
    let message = failed(patch(
        &dir,
        &Refusing("a.txt"),
        "*** Update File: a.txt\n@@\n-x\n+Y\n",
    ));
    assert!(message.ends_with("No file was changed."), "{message}");
}

#[test]
fn a_workspace_verdict_makes_the_change_and_one_inside_git_must_leave_the_sandbox() {
    let dir = Scratch::new();
    dir.file("notes.txt", "one\n");
    dir.file(".git/config", "[core]\n");
    let gate = Recorder::answering(Verdict::Workspace);
    let body =
        "*** Update File: notes.txt\n@@\n-one\n+two\n*** Add File: .git/hooks/pre-commit\n+x\n";
    patch(&dir, &gate, body).unwrap();
    assert_eq!(read(&dir, "notes.txt"), "two\n");
    assert_eq!(
        *gate.asked.lock().unwrap(),
        [
            "apply_patch: update notes.txt (+1 -1 lines)",
            "apply_patch: create .git/hooks/pre-commit (1 line) [open]"
        ]
    );
}

#[test]
fn a_change_inside_a_nested_repositorys_git_must_leave_the_sandbox_too() {
    let dir = Scratch::new();
    dir.file("sub/.git/config", "[core]\n");
    let gate = Recorder::answering(Verdict::Workspace);
    patch(&dir, &gate, "*** Add File: sub/.git/hooks/pre-commit\n+x\n").unwrap();
    assert_eq!(
        *gate.asked.lock().unwrap(),
        ["apply_patch: create sub/.git/hooks/pre-commit (1 line) [open]"]
    );
}

#[cfg(unix)]
#[test]
fn deleting_a_symbolic_link_removes_the_link_and_keeps_what_it_points_at() {
    let dir = Scratch::new();
    let target = dir.file("real.txt", "kept\n");
    fs::create_dir_all(dir.path().join("docs")).unwrap();
    std::os::unix::fs::symlink("real.txt", dir.path().join("link.txt")).unwrap();
    std::os::unix::fs::symlink("docs", dir.path().join("docs-link")).unwrap();
    let gate = Recorder::default();
    let report = patch(&dir, &gate, "*** Delete File: link.txt\n");
    assert!(target.exists(), "the link's target was deleted: {report:?}");
    assert_eq!(read(&dir, "real.txt"), "kept\n");
    assert_eq!(
        report.unwrap(),
        "Success. Updated the following files:\nD link.txt"
    );
    assert!(fs::symlink_metadata(dir.path().join("link.txt")).is_err());
    // A link to a directory is a link too: it goes, the directory stays.
    let report = patch(&dir, &gate, "*** Delete File: docs-link\n").unwrap();
    assert_eq!(report, "Success. Updated the following files:\nD docs-link");
    assert!(fs::symlink_metadata(dir.path().join("docs-link")).is_err());
    assert!(dir.path().join("docs").is_dir());
    assert_eq!(
        *gate.asked.lock().unwrap(),
        [
            "apply_patch: delete the symlink link.txt (to real.txt)",
            "apply_patch: delete the symlink docs-link (to docs)",
        ]
    );
}

/// The tool's own way to rewrite a file, `Delete File` then `Add File`, read hunk by hunk as a
/// shell's `rm` then a write would: the link goes, and a file of its own takes its place.
#[cfg(unix)]
#[test]
fn a_file_added_where_a_patch_deleted_a_link_takes_the_links_place() {
    let dir = Scratch::new();
    dir.file("real.txt", "kept\n");
    std::os::unix::fs::symlink("real.txt", dir.path().join("link.txt")).unwrap();
    let report = patch(
        &dir,
        &Open,
        "*** Delete File: link.txt\n*** Add File: link.txt\n+new\n",
    )
    .unwrap();
    assert_eq!(
        report,
        "Success. Updated the following files:\nD link.txt\nA link.txt"
    );
    let meta = fs::symlink_metadata(dir.path().join("link.txt")).unwrap();
    assert!(meta.is_file(), "{meta:?}");
    assert_eq!(read(&dir, "link.txt"), "new\n");
    assert_eq!(read(&dir, "real.txt"), "kept\n");
}

#[cfg(unix)]
#[test]
fn a_link_a_patch_replaced_is_put_back_when_a_later_write_fails() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new();
    std::os::unix::fs::symlink("missing.txt", dir.path().join("dangling")).unwrap();
    let locked = dir.file("locked.txt", "y\n");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).unwrap();
    let message = failed(patch(
        &dir,
        &Open,
        "*** Delete File: dangling\n*** Add File: dangling\n+new\n\
         *** Update File: locked.txt\n@@\n-y\n+Y\n",
    ));
    assert!(message.contains("locked.txt"), "{message}");
    assert_eq!(
        fs::read_link(dir.path().join("dangling")).unwrap(),
        PathBuf::from("missing.txt")
    );
}

#[cfg(unix)]
#[test]
fn a_link_where_the_app_keeps_its_own_files_is_not_deleted() {
    let dir = Scratch::new();
    dir.file("notes.txt", "mine\n");
    fs::create_dir_all(dir.path().join("config")).unwrap();
    std::os::unix::fs::symlink("../notes.txt", dir.path().join("config/link")).unwrap();
    let workspace = Workspace::new(dir.path())
        .unwrap()
        .denying([dir.path().join("config")]);
    let tool = PatchTool {
        workspace: &workspace,
        gate: &Open,
    };
    let text = "*** Begin Patch\n*** Delete File: config/link\n*** End Patch";
    let message = match tool.call(&Value::String(text.into())) {
        Err(ToolError::Failed(message)) => message,
        other => panic!("{other:?}"),
    };
    assert!(message.contains("off limits"), "{message}");
    assert!(fs::symlink_metadata(dir.path().join("config/link")).is_ok());
    assert_eq!(read(&dir, "notes.txt"), "mine\n");
}

fn patch_at(workspace: &Workspace, gate: &dyn Gate, body: &str) -> Result<String, ToolError> {
    let tool = PatchTool { workspace, gate };
    let text = format!("*** Begin Patch\n{body}*** End Patch");
    tool.call(&Value::String(text)).map(|output| output.report)
}

/// A gate that records what each question is about and what it says, `subject: summary`, and
/// allows it.
#[derive(Default)]
struct Questions(Mutex<Vec<String>>);

impl Gate for Questions {
    fn check(&self, effect: Effect) -> Verdict {
        let subject = path(effect.subject);
        (self.0.lock().unwrap()).push(format!("{subject}: {}", effect.summary));
        Verdict::Allow
    }
}

/// The link goes and what it points at stays as it was, as with `mv`, but the new name is a file
/// of its own, with what the hunks make of the content read through the link.
#[cfg(unix)]
#[test]
fn moving_a_symbolic_link_moves_the_link_and_keeps_what_it_points_at() {
    let dir = Scratch::new();
    let target = dir.file("real.txt", "one\ntwo\n");
    std::os::unix::fs::symlink("real.txt", dir.path().join("link.txt")).unwrap();
    let gate = Questions::default();
    let report = patch(
        &dir,
        &gate,
        "*** Update File: link.txt\n*** Move to: new.txt\n@@\n one\n-two\n+2\n",
    );
    assert!(target.exists(), "the link's target was moved: {report:?}");
    assert_eq!(read(&dir, "real.txt"), "one\ntwo\n");
    assert_eq!(
        report.unwrap(),
        "Success. Updated the following files:\nD link.txt\nA new.txt"
    );
    assert!(fs::symlink_metadata(dir.path().join("link.txt")).is_err());
    assert!(
        fs::symlink_metadata(dir.path().join("new.txt"))
            .unwrap()
            .is_file()
    );
    assert_eq!(read(&dir, "new.txt"), "one\n2\n");
    assert_eq!(
        *gate.0.lock().unwrap(),
        [
            "link.txt: move the symlink link.txt (to real.txt) to new.txt (+1 -1 lines)",
            "new.txt: create new.txt (moved from link.txt)",
        ]
    );
}

/// As an editor takes it: with no move, or a move to its own name or to the file it points at,
/// a link stays, and the change lands on its target.
#[cfg(unix)]
#[test]
fn an_update_through_a_symbolic_link_that_stays_edits_what_it_points_at() {
    let dir = Scratch::new();
    dir.file("real.txt", "one\n");
    std::os::unix::fs::symlink("real.txt", dir.path().join("link.txt")).unwrap();
    let gate = Recorder::default();
    for (body, now) in [
        ("*** Update File: link.txt\n@@\n-one\n+1\n", "1\n"),
        (
            "*** Update File: link.txt\n*** Move to: link.txt\n@@\n-1\n+2\n",
            "2\n",
        ),
        (
            "*** Update File: link.txt\n*** Move to: real.txt\n@@\n-2\n+3\n",
            "3\n",
        ),
    ] {
        let report = patch(&dir, &gate, body).unwrap();
        assert_eq!(report, "Success. Updated the following files:\nM real.txt");
        assert_eq!(read(&dir, "real.txt"), now);
        assert_eq!(
            fs::read_link(dir.path().join("link.txt")).unwrap(),
            PathBuf::from("real.txt")
        );
    }
    assert_eq!(
        *gate.asked.lock().unwrap(),
        ["apply_patch: update real.txt (+1 -1 lines)"; 3]
    );
}

/// The new file would hold what the link's target was: the move waits for the model to read it
/// again.
#[cfg(unix)]
#[test]
fn a_link_whose_target_changed_while_the_gate_waited_is_not_moved() {
    let dir = Scratch::new();
    let target = dir.file("real.txt", "x\n");
    std::os::unix::fs::symlink("real.txt", dir.path().join("link.txt")).unwrap();
    let message = failed(patch(
        &dir,
        &Slow(target),
        "*** Update File: link.txt\n*** Move to: new.txt\n@@\n-x\n+X\n",
    ));
    assert!(
        message.contains("link.txt changed while waiting"),
        "{message}"
    );
    assert_eq!(read(&dir, "real.txt"), "someone else\n");
    assert!(!dir.path().join("new.txt").exists());
    assert_eq!(
        fs::read_link(dir.path().join("link.txt")).unwrap(),
        PathBuf::from("real.txt")
    );
}

#[cfg(unix)]
#[test]
fn a_link_a_patch_moved_is_put_back_when_a_later_write_fails() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new();
    dir.file("real.txt", "one\n");
    std::os::unix::fs::symlink("real.txt", dir.path().join("link.txt")).unwrap();
    let locked = dir.file("locked.txt", "y\n");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).unwrap();
    // A file added where the link was is written in its place, before `locked.txt` fails.
    let message = failed(patch(
        &dir,
        &Open,
        "*** Update File: link.txt\n*** Move to: new.txt\n@@\n-one\n+1\n\
         *** Add File: link.txt\n+fresh\n*** Update File: locked.txt\n@@\n-y\n+Y\n",
    ));
    assert!(message.contains("locked.txt"), "{message}");
    assert_eq!(
        fs::read_link(dir.path().join("link.txt")).unwrap(),
        PathBuf::from("real.txt")
    );
    assert_eq!(read(&dir, "real.txt"), "one\n");
    assert!(!dir.path().join("new.txt").exists());
}

/// Nothing outside the workspace changes when a link to a file there is moved: its content is
/// read as any file may be, but none of the app's own.
#[cfg(unix)]
#[test]
fn a_link_out_of_the_workspace_is_moved_and_one_to_the_apps_own_files_is_not() {
    let dir = Scratch::new();
    let outside = dir.file("outside.txt", "one\n");
    let key = dir.file("config/key", "secret\n");
    let inside = dir.path().join("inside");
    fs::create_dir_all(&inside).unwrap();
    std::os::unix::fs::symlink(&outside, inside.join("link.txt")).unwrap();
    std::os::unix::fs::symlink(&key, inside.join("key-link")).unwrap();
    let workspace = Workspace::new(&inside)
        .unwrap()
        .denying([dir.path().join("config")]);
    let report = patch_at(
        &workspace,
        &Open,
        "*** Update File: link.txt\n*** Move to: new.txt\n@@\n-one\n+1\n",
    );
    assert_eq!(
        report.unwrap(),
        "Success. Updated the following files:\nD link.txt\nA new.txt"
    );
    assert_eq!(fs::read_to_string(&outside).unwrap(), "one\n");
    assert_eq!(fs::read_to_string(inside.join("new.txt")).unwrap(), "1\n");
    assert!(fs::symlink_metadata(inside.join("link.txt")).is_err());
    let message = failed(patch_at(
        &workspace,
        &Open,
        "*** Update File: key-link\n*** Move to: copy\n",
    ));
    assert!(message.contains("off limits"), "{message}");
    assert!(!inside.join("copy").exists());
    assert!(fs::symlink_metadata(inside.join("key-link")).is_ok());
}

#[test]
fn a_file_made_or_gone_is_told_the_person_in_a_word_not_by_its_name_again() {
    let dir = Scratch::new();
    dir.file("gone.txt", "x\n");
    let add = patch_output(&dir, &Open, "*** Add File: b.txt\n+1\n+2\n").unwrap();
    assert_eq!(add.shown, "Diff of b.txt:\nNew file, 2 lines");
    let delete = patch_output(&dir, &Open, "*** Delete File: gone.txt\n").unwrap();
    assert_eq!(delete.shown, "Diff of gone.txt:\nDeleted, 1 line");
}

/// Gate that creates an external hard link while waiting for approval (TOCTOU regression for P1 #10).
struct LinkingGate {
    src: PathBuf,
    extra: PathBuf,
}

impl Gate for LinkingGate {
    fn check(&self, _effect: Effect) -> Verdict {
        fs::hard_link(&self.src, &self.extra).unwrap();
        Verdict::Workspace
    }
}

#[test]
fn a_hard_link_added_while_waiting_for_approval_aborts_the_patch() {
    let dir = Scratch::new();
    let outside = Scratch::new();
    let src = dir.file("a.txt", "old\n");
    let extra = outside.path().join("outside-link.txt");
    let gate = LinkingGate {
        src: src.clone(),
        extra: extra.clone(),
    };
    let message = failed(patch(
        &dir,
        &gate,
        "*** Update File: a.txt\n@@\n-old\n+new\n",
    ));
    assert!(message.contains("hard links"), "{message}");
    assert_eq!(fs::read_to_string(&src).unwrap(), "old\n");
    assert_eq!(fs::read_to_string(&extra).unwrap(), "old\n");
}

/// Gate that swaps an already hard-linked file for a DIFFERENT hard-linked inode with identical
/// bytes during approval (Astra P1-08).
struct SwappingHardLinkGate {
    target: PathBuf,
    replacement: PathBuf,
}

impl Gate for SwappingHardLinkGate {
    fn check(&self, effect: Effect) -> Verdict {
        assert_eq!(effect.needs, contracts::gate::Needs::Open);
        fs::remove_file(&self.target).unwrap();
        fs::hard_link(&self.replacement, &self.target).unwrap();
        Verdict::Allow
    }
}

#[test]
fn swapping_already_hard_linked_file_during_approval_is_rejected() {
    let dir = Scratch::new();
    let outside = Scratch::new();
    let src = dir.file("a.txt", "old\n");
    let orig_other = outside.path().join("orig-link.txt");
    fs::hard_link(&src, &orig_other).unwrap();

    // A separate inode with identical content and its own hard link.
    let decoy = outside.path().join("decoy.txt");
    fs::write(&decoy, "old\n").unwrap();
    let decoy_other = outside.path().join("decoy-link.txt");
    fs::hard_link(&decoy, &decoy_other).unwrap();

    let gate = SwappingHardLinkGate {
        target: src,
        replacement: decoy.clone(),
    };
    let message = failed(patch(
        &dir,
        &gate,
        "*** Update File: a.txt\n@@\n-old\n+new\n",
    ));
    assert!(message.contains("identity"), "{message}");
    assert_eq!(fs::read_to_string(&decoy).unwrap(), "old\n");
    assert_eq!(fs::read_to_string(&decoy_other).unwrap(), "old\n");
    assert_eq!(fs::read_to_string(&orig_other).unwrap(), "old\n");
}

#[test]
fn patch_inside_worktree_gitdir_escalates_to_needs_open() {
    // Astra P1-10B: a `.git` file pointing `gitdir:` inside the workspace must escalate patches
    // targeting that resolved git directory to `Needs::Open`.
    struct RecordNeeds(Mutex<Vec<contracts::gate::Needs>>);
    impl Gate for RecordNeeds {
        fn check(&self, effect: Effect) -> Verdict {
            self.0.lock().unwrap().push(effect.needs);
            Verdict::Allow
        }
    }
    let dir = Scratch::new();
    dir.file(".git", "gitdir: ./custom_git_meta\n");
    dir.file("custom_git_meta/hooks/pre-commit", "#!/bin/sh\n");
    let gate = RecordNeeds(Default::default());
    patch(
        &dir,
        &gate,
        "*** Update File: custom_git_meta/hooks/pre-commit\n@@\n-#!/bin/sh\n+#!/bin/sh\n+echo hi\n",
    )
    .unwrap();
    assert_eq!(*gate.0.lock().unwrap(), [contracts::gate::Needs::Open]);

    // P3 #2: deleting a file inside the resolved `gitdir:` target must also escalate to Open.
    let del_gate = RecordNeeds(Default::default());
    patch(
        &dir,
        &del_gate,
        "*** Delete File: custom_git_meta/hooks/pre-commit\n",
    )
    .unwrap();
    assert_eq!(
        *del_gate.0.lock().unwrap(),
        [contracts::gate::Needs::Open],
        "deleting a file inside a worktree gitdir must escalate to Needs::Open"
    );
}
