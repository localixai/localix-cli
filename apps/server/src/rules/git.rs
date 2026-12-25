//! What a git command line can run besides git: a program named by an option, by config given on
//! the command line or written by it, by an alias, or by a remote's address; and a file it is told
//! to write, wherever it is, or one inside a `.git`. A
//! rule that allows `git push *` allows pushing, not `git push --receive-pack='sh -c …'`, nor
//! `git log --output=~/.bashrc`, so such a line is never allowed by a pattern: the mode decides,
//! as for a command no rule names.

mod remote;

/// Global options (before the subcommand) that take the next word as their value.
const VALUED: [&str; 8] = [
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--super-prefix",
    "--config-env",
    "--attr-source",
];

/// Long options, of any subcommand, that hand git a program to run: the remote's `git-*-pack`
/// (`push`, `fetch`, `pull`, `ls-remote`, `archive`, `send-pack`), a tool (`difftool`) or a pager
/// (`grep`), `clone`'s config, and the hooks `init` and `clone` copy (`--template`); or a
/// file to write: the diff's (`diff`, `log`, `show`) and `archive`'s `--output`, `format-patch`'s
/// directory, `read-tree`'s index, the one `interpret-trailers` edits in place, and any that
/// `apply --unsafe-paths` finds outside the repository. Git takes any unambiguous start of a long
/// option, so `--rece` is `--receive-pack`: the start of a name counts.
const LONG: [&str; 12] = [
    "receive-pack",
    "upload-pack",
    "exec",
    "extcmd",
    "open-files-in-pager",
    "config",
    "template",
    "output",
    "output-directory",
    "index-output",
    "in-place",
    "unsafe-paths",
];

/// Short options that do the same, where a letter means that: `clone -u` (upload-pack) and `-c`
/// (config), `rebase -x` and `difftool -x` (a command), `grep -O` (a pager), `archive -o` and
/// `format-patch -o` (where to write). `push -u`, `cherry-pick -x` and `grep -o` mean something
/// else and are left alone.
const SHORT: [(&str, &str); 6] = [
    ("clone", "uc"),
    ("rebase", "x"),
    ("difftool", "x"),
    ("grep", "O"),
    ("archive", "o"),
    ("format-patch", "o"),
];

/// The subcommands a pattern may allow, git's own in every release a machine may still have: any
/// other may be an alias the repository's config makes a command, or a program beside git. Not every
/// one of git's is here. Left out are the ones an alias may take over (`whatchanged`, and
/// `maintenance` where git is older than it), those that only run programs the config names (`hook`,
/// `credential`, `mergetool`), those that write a file wherever they are told (`merge-file`,
/// `checkout-index`, `fast-export`), and plumbing no one was seen to need.
const OWN: &str = "add am annotate apply archive bisect blame branch bundle cat-file \
    check-attr check-ignore check-mailmap check-ref-format checkout cherry cherry-pick clean \
    clone commit commit-graph commit-tree config count-objects describe diff diff-files \
    diff-index diff-tree difftool fetch filter-branch for-each-ref format-patch fsck gc grep \
    hash-object help init interpret-trailers log ls-files ls-remote ls-tree merge merge-base \
    merge-tree mktree mv name-rev notes pack-refs patch-id prune pull push range-diff read-tree \
    rebase reflog remote repack replace rerere reset restore rev-list rev-parse revert rm \
    shortlog show show-branch show-ref sparse-checkout stage stash status stripspace submodule \
    switch symbolic-ref tag update-index update-ref update-server-info var verify-commit \
    verify-pack verify-tag version worktree write-tree";

/// The options of `git config` that choose where it looks or how it prints, none with a value.
const PLAIN: [&str; 9] = [
    "--global",
    "--system",
    "--local",
    "--worktree",
    "--show-origin",
    "--show-scope",
    "--name-only",
    "--null",
    "-z",
];

/// `words`, a command that starts with `git`, cut after git's global options: these, and the
/// subcommand with its own words.
fn cut(words: &[String]) -> (&[String], &[String]) {
    let args = words.get(1..).unwrap_or_default();
    let mut at = 0;
    while let Some(word) = args.get(at) {
        if VALUED.contains(&word.as_str()) {
            at += 2;
        } else if word.starts_with('-') {
            at += 1;
        } else {
            break;
        }
    }
    args.split_at(at.min(args.len()))
}

/// A git command from its subcommand on, past git's global options: `push` of `git -C dir push`.
pub(super) fn command(words: &[String]) -> &[String] {
    cut(words).1
}

/// Whether `words`, a command that starts with `git`, can run another program or write a file.
pub(super) fn runs_another(words: &[String]) -> bool {
    let (globals, command) = cut(words);
    // Another repository's directory is another config, laid out in the workspace or anywhere.
    // `--bare` names one too, the folder itself, past `safe.bareRepository`.
    let config = |word: &String| {
        word == "-c"
            || word == "--bare"
            || ["--config-env", "--exec-path", "--git-dir", "--work-tree"]
                .iter()
                .any(|option| word.starts_with(option))
    };
    if globals.iter().any(config) || words.iter().any(|word| inside(word)) {
        return true;
    }
    let Some(sub) = command.first().map(String::as_str) else {
        return false;
    };
    if !OWN.split_whitespace().any(|own| own == sub) {
        return true;
    }
    let mut options = super::words::options(command).iter().skip(1);
    command.iter().any(|word| transport(word))
        || options.any(|word| program(sub, word))
        || runs_what_follows(sub, command)
        || remote::folder(command)
        || (sub == "config" && configures(command))
}

/// Whether a `git config` may do more than read, or set who commits: most of what else it can set
/// is a program for git to run (`alias.x`, `core.pager`, `core.hooksPath`).
fn configures(command: &[String]) -> bool {
    let words = command.iter().skip(1).map(String::as_str);
    let words: Vec<&str> = words.filter(|word| !PLAIN.contains(word)).collect();
    let who = |key: &str| matches!(key, "user.name" | "user.email");
    match words.as_slice() {
        [] => false,
        ["get" | "list" | "-l", ..] => false,
        [read, ..] if read.starts_with("--get") || *read == "--list" => false,
        // One key is read, but a glob may be a key and its value.
        [key] => key.starts_with('-') || !key.contains('.') || key.contains(['*', '?', '[']),
        [key, value] | ["set", key, value] => !who(key) || value.starts_with('-'),
        _ => true,
    }
}

/// Whether a word is a path to or through a `.git` (`-C .git`, `mv x .git/hooks/y`), whose config
/// and hooks run programs, or a glob the shell may make one (`.g*`). Written in any case: a disk may
/// not tell one from another.
fn inside(word: &str) -> bool {
    let value = word.split_once('=').map_or(word, |(_, value)| value);
    [word, value].iter().any(|text| {
        text.split('/').any(|name| {
            let name = name.to_ascii_lowercase();
            let glob = name.split_once(['*', '?', '[']);
            name == ".git"
                || glob.is_some_and(|(head, _)| head.starts_with('.') && ".git".starts_with(head))
        })
    })
}

/// A subcommand that runs the command it is given, or writes the file it is given: `bisect run`,
/// `submodule foreach`, `filter-branch`, whose filters all are, and `bundle create`.
fn runs_what_follows(sub: &str, command: &[String]) -> bool {
    let next = command
        .iter()
        .skip(1)
        .find(|word| !word.starts_with('-'))
        .map_or("", String::as_str);
    matches!(
        (sub, next),
        ("filter-branch", _) | ("bisect", "run") | ("submodule", "foreach") | ("bundle", "create")
    )
}

/// Whether an option of `sub` names a program to run, or a file to write.
fn program(sub: &str, word: &str) -> bool {
    if let Some(long) = word.strip_prefix("--") {
        let name = long.split('=').next().unwrap_or_default();
        return !name.is_empty() && LONG.iter().any(|option| option.starts_with(name));
    }
    let Some(short) = word.strip_prefix('-') else {
        return false;
    };
    SHORT
        .iter()
        .any(|(command, letters)| *command == sub && short.chars().any(|c| letters.contains(c)))
}

/// A remote's address (or an option's value) that names a program to run as the transport:
/// `ext::sh -c …` runs a command, `fd::17` talks over a descriptor.
fn transport(word: &str) -> bool {
    let value = word.split_once('=').map_or(word, |(_, value)| value);
    [word, value]
        .iter()
        .any(|text| text.starts_with("ext::") || text.starts_with("fd::"))
}
