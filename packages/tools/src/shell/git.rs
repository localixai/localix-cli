//! Config given to every git a command starts, in its environment (`GIT_CONFIG_COUNT` and its
//! pairs): no word of the command line changes, and git reads it over a repository's own.

use std::process::Command;

use crate::workspace::Workspace;

const COUNT: &str = "GIT_CONFIG_COUNT";

/// What a command that names git is given: a folder laid out as a bare repository (`HEAD`,
/// `config`, `objects`, `refs`, with no `.git` for the sandbox, a patch or a rule to know it by) is
/// none unless the command names it (`--git-dir`), as its config may name a program for git to run.
const GUARD: (&str, &str) = ("safe.bareRepository", "explicit");

/// `shell`, which runs `line`, with the git it names kept from such a folder ([`GUARD`]). A program
/// that starts git itself is left alone: one may keep bare repositories of its own and run git
/// inside them (SwiftPM's dependencies), and a rule that allows it trusts it with what it runs.
pub(super) fn guarded(shell: &mut Command, line: &str, workspace: &Workspace) {
    if names_git(line) {
        configured(shell, workspace, [GUARD]);
    }
}

/// Whether `git` stands in `line` as a word or a path's name, as written or with its quotes and
/// backslashes out (`'gi't`). In any case, as a disk may not tell one from another; too often rather
/// than too seldom.
fn names_git(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let named = |text: &str| {
        text.match_indices("git").any(|(at, git)| {
            let before = text.get(..at).and_then(|text| text.chars().next_back());
            let after = (text.get(at + git.len()..)).and_then(|text| text.chars().next());
            !before.is_some_and(|c| part(c) || matches!(c, '-' | '.')) && !after.is_some_and(part)
        })
    };
    named(&line) || named(&line.replace(['\'', '"', '\\'], ""))
}

/// `command` with `config` for the git it starts, after any its environment gives already: what
/// was set on it, else `workspace`'s variables (a test's), else this process's.
pub fn configured<'a>(
    command: &mut Command,
    workspace: &Workspace,
    config: impl IntoIterator<Item = (&'a str, &'a str)>,
) {
    let own = (command.get_envs())
        .find(|(name, _)| *name == COUNT)
        .map(|(_, count)| count.map(std::ffi::OsStr::to_os_string));
    let count = own.unwrap_or_else(|| match workspace.env() {
        Some(_) => None,
        None => std::env::var_os(COUNT),
    });
    let count = count.and_then(|count| count.to_str()?.parse::<usize>().ok());
    let mut next = count.unwrap_or(0);
    for (key, value) in config {
        command
            .env(format!("GIT_CONFIG_KEY_{next}"), key)
            .env(format!("GIT_CONFIG_VALUE_{next}"), value);
        next = next.saturating_add(1);
    }
    command.env(COUNT, next.to_string());
}
