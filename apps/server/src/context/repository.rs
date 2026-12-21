//! The repository's state as a session begins: its branch, what changed and its last commits.
//! A model that sees what changed in the working tree starts where the work is, instead of
//! spending its first turns finding out (a turn re-reads the whole conversation). Read once,
//! without locks git could take on the index, each query held to a deadline (R10).

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use tools::shell::Unanswered;

/// Rows of changes said at most: past them, how many more.
const MOST_CHANGES: usize = 20;
/// The last commits said.
const COMMITS: &str = "5";

/// The `<repository>` block of `root`, each git query given `wait` (C2: a test sets it); empty
/// outside git, or when git does not answer.
pub(crate) fn state(root: &Path, wait: Duration) -> String {
    let git = |command: &str| -> Result<String, Unanswered> {
        let mut git = tools::shell::shell(command);
        git.current_dir(root);
        let printed = tools::shell::query(git, wait)?;
        Ok(String::from_utf8_lossy(&printed).into_owned())
    };
    let Ok(status) =
        git("git --no-optional-locks status --short --branch --untracked-files=normal")
    else {
        return String::new();
    };
    let mut rows = status.lines();
    let branch = rows.next().unwrap_or_default().trim_start_matches("## ");
    let changes: Vec<&str> = rows.collect();
    let commits = git(&format!("git log --oneline --no-decorate -{COMMITS}"))
        .ok()
        .filter(|log| !log.trim().is_empty());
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
