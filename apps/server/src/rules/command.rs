//! A command line as rules read it: split into the commands it runs, wrappers looked through.
//! An allow rule needs every part to be one it can read for sure; a deny rule looks at every part
//! it can find, inside substitutions and past `sudo` too, by the program's name as well as by what
//! was written.

use super::glob::{self, Wild};
use super::nested;
use super::script;
use super::split::split;
use super::words::{self, name};
use super::wrappers::{Before, WRAPPERS, grouped, privileged, unwrapped};

/// The shells `-c` makes run a command.
const SHELLS: [&str; 9] = [
    "sh", "bash", "zsh", "dash", "fish", "ksh", "ash", "csh", "tcsh",
];

/// The commands of `line` an allow rule may judge, or `None` when it cannot be read for sure: a
/// substitution or another word the shell builds (`$X`, `{a,b}`), a here-document, a write to a
/// file, an unclosed quote, a dangling operator, or a command that runs another (`eval`, `sh -c`).
pub(super) fn sure(line: &str) -> Option<Vec<String>> {
    let split = split(&script::read(line).commands);
    if split.unsure || split.parts.iter().any(String::is_empty) {
        return None;
    }
    (split.parts.iter())
        .map(|part| {
            // What it runs is judged as the program gets it, without the redirects among its words.
            let runs = plain(&words::undirected(part))?;
            plain(part).filter(|_| !runs_another(&runs))
        })
        .collect()
}

/// Every command of `line` a deny rule looks at, past any assignment and wrapper (`sudo` too):
/// each layer (as written, unwrapped, past each `sudo`) as written, with its words unquoted, and
/// with its program by name (`/usr/bin/git` is `git`), and a git command without git's own options
/// (`git -C dir push` is `git push`). The line is read as it is, again with its comments and
/// here-documents apart, each line of these a line of its own, and each of these again with its
/// substitutions apart: what the one reading would miss, the other finds.
pub(super) fn every(line: &str) -> Vec<String> {
    let script = script::read(line);
    let documents = script.documents.iter().map(|line| script::read(line));
    let mut texts = vec![line.to_string()];
    texts.extend(documents.map(|document| document.commands));
    if script.commands != line {
        texts.push(script.commands);
    }
    let nested: Vec<String> = (texts.iter())
        .flat_map(|text| nested::readings(text))
        .collect();
    let parts = (texts.iter().chain(&nested)).flat_map(|text| split(text).parts);
    let parts = parts.flat_map(|part| {
        let undirected = Some(words::undirected(&part)).filter(|bare| *bare != part);
        undirected.into_iter().chain([part])
    });
    let spellings = |command: String| {
        let mut words = words::words(&command);
        let unquoted = words.join(" ");
        if let Some(program) = words.first_mut() {
            *program = name(program).into_owned();
        }
        let named = words.join(" ");
        let git = (words.first().is_some_and(|program| program == "git"))
            .then(|| format!("git {}", super::git::command(&words).join(" ")));
        [command, unquoted, named].into_iter().chain(git)
    };
    parts
        .filter(|part| !part.is_empty())
        .flat_map(|part| layers(&part))
        .flat_map(spellings)
        .collect()
}

/// A part as written, past the words of a group or a control structure, its assignments and
/// wrappers, and past each `sudo` or `doas` in turn: a rule may name the wrapper (`bash(sudo *)`)
/// or what it runs. And what a `find` in it runs.
fn layers(part: &str) -> Vec<String> {
    let mut layers = vec![part.to_string()];
    layers.extend(found(part));
    let mut command = unwrapped(grouped(part)).0;
    loop {
        let inner = privileged(&command).map(|(inner, _)| inner.to_string());
        layers.push(command);
        match inner.filter(|inner| !inner.is_empty()) {
            Some(inner) => {
                command = unwrapped(&inner).0;
                layers.push(inner);
            }
            None => return layers,
        }
    }
}

/// Each command `find` runs on the files it finds: the words after its `-exec` and the like.
fn found(part: &str) -> Vec<String> {
    let words = words::words(part);
    if !words.iter().any(|word| name(word) == "find") {
        return vec![];
    }
    (words.iter().enumerate())
        .filter(|(_, word)| ["-exec", "-execdir", "-ok", "-okdir"].contains(&word.as_str()))
        .filter_map(|(at, _)| Some(words.get(at + 1..)?.join(" ")))
        .collect()
}

/// `text` matched by deny `pattern`, where `*` stands for any text, spaces too. A pattern whose
/// one `*` ends it after a space also matches the bare command: `ls *` matches `ls`. The older
/// `ls:*` reads as `ls *`.
pub(super) fn matches(pattern: &str, text: &str) -> bool {
    matches_for(pattern, text, cfg!(windows))
}

/// Platform-parameterized deny [`matches`]: on Windows a deny pattern whose leading executable has
/// no glob is also matched with its executable basename normalized via [`words::name_for`] so
/// path-qualified and `.exe` spellings fail closed against deny rules.
pub(super) fn matches_for(pattern: &str, text: &str, windows: bool) -> bool {
    let pattern = pattern
        .strip_suffix(":*")
        .map_or_else(|| pattern.to_string(), |head| format!("{head} *"));
    if matches_one(&pattern, text) {
        return true;
    }
    if !windows {
        return false;
    }
    let Some((head, rest)) = words::first_executable(&pattern) else {
        return false;
    };
    if head.contains('*') {
        return false;
    }
    let normalized = format!("{}{rest}", words::name_for(&head, true));
    normalized != pattern && matches_one(&normalized, text)
}

/// `text` matched by allow `pattern`: on Windows normalizes case, path separators, and `.exe`
/// suffix symmetrically on both pattern and command executables WITHOUT ever stripping directory
/// prefixes (P1-07).
pub(super) fn matches_allow(pattern: &str, text: &str) -> bool {
    matches_allow_for(pattern, text, cfg!(windows))
}

/// Platform-parameterized [`matches_allow`] so Windows allow-scoping rules are tested on Unix.
pub(super) fn matches_allow_for(pattern: &str, text: &str, windows: bool) -> bool {
    let pattern = pattern
        .strip_suffix(":*")
        .map_or_else(|| pattern.to_string(), |head| format!("{head} *"));
    if matches_one(&pattern, text) {
        return true;
    }
    if !windows {
        return false;
    }
    let Some((pat_head, pat_rest)) = words::first_executable(&pattern) else {
        return false;
    };
    if pat_head.contains('*') {
        return false;
    }
    let Some((txt_head, txt_rest)) = words::first_executable(text) else {
        return false;
    };
    let norm_pat = format!("{}{pat_rest}", words::allow_program_for(&pat_head, true));
    let norm_txt = format!("{}{txt_rest}", words::allow_program_for(&txt_head, true));
    matches_one(&norm_pat, &norm_txt)
}

fn matches_one(pattern: &str, text: &str) -> bool {
    let bare = pattern.strip_suffix(" *");
    if bare.is_some_and(|bare| !bare.contains('*') && text == bare) {
        return true;
    }
    glob::matches(pattern.as_bytes(), text.as_bytes(), Wild::Star)
}

/// A part with no assignment before it, its wrappers looked through (`sudo` and `doas` stay, as
/// the rule names them); `None` when an assignment or an option of `env` leads it (an allow rule
/// never reaches past one: `LD_PRELOAD=x npm test`, `env -C dir ./x`), or when `xargs` adds words
/// to a program an option can make run another: what it reads may be `--pre sh`.
fn plain(part: &str) -> Option<String> {
    let (command, before) = unwrapped(part);
    match before {
        Before::Nothing => Some(command),
        Before::Fed => (!armed(&command)).then_some(command),
        Before::Stop => None,
    }
}

/// Whether an option or a word fed by `xargs` could make `command` run another program or write
/// files. Fail-closed: only known read-only inspection utilities may be auto-allowed under `xargs`.
fn armed(command: &str) -> bool {
    const READ_ONLY: [&str; 16] = [
        "grep",
        "egrep",
        "fgrep",
        "wc",
        "head",
        "tail",
        "cat",
        "file",
        "stat",
        "basename",
        "dirname",
        "echo",
        "ls",
        "md5sum",
        "sha256sum",
        "shasum",
    ];
    let program = words::first(command).map(|(word, _)| name(&word).into_owned());
    program.is_none_or(|program| !READ_ONLY.contains(&program.as_str()))
}

/// Whether a part hands text to something that runs it, or writes a file through `tee`, or
/// `find` runs or deletes, or `rg` or `git` is told a program to run (or `git` a file to write),
/// or one of these, `sudo` or a shell has a glob where an option may be, or in its program: the
/// shell fills it with the workspace's file names, and one may be `--pre=sh`, `-delete` or `-s`.
/// What the rule names is not what runs.
///
/// The program is read unquoted and by its name, wherever it is (`'/bin/sh' -c` is `sh -c`), past
/// `sudo`; a wrapper that could not be looked through (`xargs -0`, `time -p`) runs another too.
fn runs_another(part: &str) -> bool {
    let words = words::words(part);
    let has = |flag: &str| words.iter().skip(1).any(|word| *word == flag);
    let spilled = words::spilled(part);
    let spills = |options: &[String]| (spilled.iter().take(options.len()).skip(1)).any(|s| *s);
    let options = words::options(&words);
    let first = words
        .first()
        .map_or(std::borrow::Cow::Borrowed(""), |word| name(word));
    match first.as_ref() {
        "eval" | "exec" | "source" | "." => true,
        _ if words::glob_first(part) => true,
        _ if first.starts_with('-') => true,
        "command"
            if words
                .get(1)
                .is_some_and(|word| word == "-v" || word == "-V") =>
        {
            false
        }
        _ if WRAPPERS.contains(&first.as_ref()) => words.len() > 1,
        // What follows them is judged as a part of its own: an assignment stops it too. A glob
        // among their own options may be `-s`.
        "sudo" | "doas" => privileged(part).is_some_and(|(inner, shell)| {
            let own = words.len().saturating_sub(words::words(inner).len());
            shell
                || spills(words.get(..own).unwrap_or_default())
                || plain(inner).is_none_or(|command| runs_another(&command))
        }),
        // `-c` alone or among other short options (`-lc`, `-ec`), plus `fish --command`.
        _ if SHELLS.contains(&first.as_ref()) => {
            (words.iter().skip(1)).any(|word| {
                (word.starts_with('-') && !word.starts_with("--") && word.contains('c'))
                    || word == "--command"
                    || word.starts_with("--command=")
            }) || spills(options)
        }
        "tee" => words
            .iter()
            .skip(1)
            .any(|word| !word.starts_with('-') && *word != "/dev/null"),
        "find" => {
            [
                "-exec", "-execdir", "-ok", "-okdir", "-delete", "-fprint", "-fprint0", "-fprintf",
                "-fls",
            ]
            .iter()
            .any(|flag| has(flag))
                || spills(&words)
        }
        // ripgrep runs `--pre`'s program on every file it searches, `--hostname-bin`'s once. `-z`
        // stays allowed: the decompressors it runs are the system's, not named by the line.
        "rg" => {
            (options.iter().skip(1)).any(|word| {
                ["--pre", "--hostname-bin"].iter().any(|flag| {
                    (word.strip_prefix(flag))
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
                })
            }) || spills(options)
        }
        "git" => super::git::runs_another(&words) || spills(options),
        _ => false,
    }
}
