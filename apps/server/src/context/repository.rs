//! The repository as llx itself asks git about it ([`asked`]), and its state as a session begins:
//! its branch, what changed and its last commits. A model that sees what changed in the working
//! tree starts where the work is, instead of spending its first turns finding out (a turn re-reads
//! the whole conversation). Read once, each query held to a deadline (R10).

use std::fmt::Write as _;
use std::path::Path;
use std::thread;
use std::time::Duration;

use tools::shell::{Held, Quiet, Scope, Unanswered};
use tools::workspace::Workspace;

/// git as llx runs it for itself: it takes no lock on the index, and heeds no program the
/// repository's config names for it (a watcher, a signature's checker, a bare repository's own).
/// A name past ASCII is written as it is, not as escapes no file is called by.
const GIT: &str = "git --no-optional-locks -c core.fsmonitor=false -c log.showSignature=false \
                   -c safe.bareRepository=explicit -c core.quotePath=false";

/// Rows of changes said at most: past them, how many more.
const MOST_CHANGES: usize = 20;
/// The last commits said.
const COMMITS: &str = "5";

/// The top of the repository `dir` is in: the nearest folder from it up with a `.git`. Where there
/// is none, llx runs no git: on a Mac without the developer tools it is a stub that opens a window
/// offering to install them.
pub(crate) fn top(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|dir| dir.join(".git").exists())
}

/// What `git <command>` prints in `workspace` within `wait`, asked by llx, not by the model: no
/// gate stands before it, and a folder someone else made (an archive with its `.git`) may still
/// name a program git runs, a filter for one, so it runs where it can change nothing (B3). Where
/// the system has no sandbox it runs as it is.
pub(crate) fn asked(
    workspace: &Workspace,
    command: &str,
    wait: Duration,
) -> Result<String, Unanswered> {
    let command = format!("{GIT} {command}");
    let confined = tools::shell::scoped(&command, Scope::ReadOnly, workspace, &[], Quiet::On);
    let open = || tools::shell::shell(&command).map(|git| (git, Held::default()));
    let (mut git, _held) = confined
        .or_else(|_none| open())
        .map_err(Unanswered::Start)?;
    git.current_dir(workspace.root());
    let printed = tools::shell::query(git, wait)?;
    Ok(String::from_utf8_lossy(&printed).into_owned())
}

/// The `<repository>` block of `workspace`, each git query given `wait` (C2: a test sets it);
/// empty outside git, or when git does not answer.
pub(crate) fn state(workspace: &Workspace, wait: Duration) -> String {
    if top(workspace.root()).is_none() {
        return String::new();
    }
    let git = |command: &str| asked(workspace, command, wait);
    // Both at once: each takes tens of milliseconds, and the first request waits for them.
    let (status, commits) = thread::scope(|scope| {
        let named = thread::Builder::new().name("llx-git-log".into());
        let log = format!("log --oneline --no-decorate -{COMMITS}");
        let log = named.spawn_scoped(scope, move || git(&log).ok());
        let status = git("status --short --branch --untracked-files=normal");
        let commits = log.ok().and_then(|log| log.join().ok().flatten());
        (status, commits)
    });
    let Ok(status) = status else {
        return String::new();
    };
    let mut rows = status.lines();
    let branch = rows.next().unwrap_or_default().trim_start_matches("## ");
    let changes: Vec<&str> = rows.collect();
    let commits = commits.filter(|log| !log.trim().is_empty());
    let mut block = format!("<repository>\nBranch: {branch}\n");
    if changes.is_empty() {
        block.push_str("Changes: none (as the session began)\n");
    } else {
        block.push_str("Changes (`git status --short`, as the session began):\n");
        for row in changes.iter().take(MOST_CHANGES) {
            block.push_str(row);
            block.push('\n');
        }
        if changes.len() > MOST_CHANGES {
            let _ = writeln!(block, "and {} more", changes.len() - MOST_CHANGES);
        }
    }
    // With no commit the branch line says so itself (`No commits yet on main`); a log that did
    // not answer in time says nothing, rather than that there is none.
    if let Some(log) = commits {
        block.push_str("Last commits:\n");
        block.push_str(log.trim_end());
        block.push('\n');
    }
    block.push_str("</repository>");
    block
}

#[cfg(test)]
#[path = "repository_tests.rs"]
mod tests;
