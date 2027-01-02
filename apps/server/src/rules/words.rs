//! A command's words as the shell gives them to the program: quotes and backslashes taken out
//! (`--receive'-pack'=x` is `--receive-pack=x`, `'sh'` is `sh`), a quoted text one word. What a
//! rule must see is what runs, not how the model spelled it.

use std::borrow::Cow;

/// Whether `c` stands between words: a space, a tab or a line's end, and no other white space. To a
/// shell a vertical tab or a no-break space is a character of its word, so `\u{b}#` is no comment.
pub(super) const fn blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

/// The first word of `text`, unquoted, and the text after it; `None` when there is none.
pub(super) fn first(text: &str) -> Option<(String, &str)> {
    scan(text).map(|(word, _, after)| (word, after))
}

/// The first word of `text`, unquoted, where in it its first unquoted glob starts (`*`, `?`, or a
/// `[` closed by a `]`: `[ -f x ]` is no glob), and the text after it.
fn scan(text: &str) -> Option<(String, Option<usize>, &str)> {
    let text = text.trim_start_matches(blank);
    if text.is_empty() {
        return None;
    }
    let (mut word, mut quote, mut glob, mut bracket) = (String::new(), None, None, None);
    let earliest = |glob: Option<usize>, at: usize| Some(glob.map_or(at, |glob| at.min(glob)));
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match (quote, c) {
            (None, c) if blank(c) => {
                return Some((word, glob, text.get(at..).unwrap_or("")));
            }
            (None, '\'' | '"') => quote = Some(c),
            (Some(open), c) if c == open => quote = None,
            (None | Some('"'), '\\') => word.extend(chars.next().map(|(_, c)| c)),
            (None, '*' | '?' | '[' | ']') => {
                match c {
                    '[' => bracket = bracket.or(Some(word.len())),
                    ']' => glob = bracket.map_or(glob, |open| earliest(glob, open)),
                    _ => glob = earliest(glob, word.len()),
                }
                word.push(c);
            }
            _ => word.push(c),
        }
    }
    Some((word, glob, ""))
}

/// Every word of `text`, unquoted.
pub(super) fn words(text: &str) -> Vec<String> {
    let mut words = vec![];
    let mut rest = text;
    while let Some((word, after)) = first(rest) {
        words.push(word);
        rest = after;
    }
    words
}

/// `part` without its redirects (`2>&1`, `> file`), which may stand before the command or among its
/// words: the shell takes them out before the program sees any. Its words stay as written.
pub(super) fn undirected(part: &str) -> String {
    let mut kept = vec![];
    let mut rest = part.trim_start_matches(blank);
    while let Some((_, after)) = first(rest) {
        // As written: a `<` in quotes is text.
        let word = rest.strip_suffix(after).unwrap_or(rest);
        rest = after.trim_start_matches(blank);
        let operator = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '&');
        if !operator.starts_with(['<', '>']) {
            kept.push(word);
        } else if operator.chars().all(|c| "<>".contains(c)) {
            // An operator alone has its file in the next word.
            rest = first(rest).map_or("", |(_, after)| after.trim_start_matches(blank));
        }
    }
    kept.join(" ")
}

/// The words of a command that may be options, up to the `--` that ends them. A `--` right after
/// an option is read as that option's value, as git and ripgrep read it (`rg -e -- --pre sh`
/// searches for `--` and still runs `sh`), so the options go on past it.
pub(super) fn options(words: &[String]) -> &[String] {
    let value = |before: &String| before.starts_with('-') && !before.contains('=');
    let end = (words.windows(2))
        .position(|pair| matches!(pair, [before, word] if word == "--" && !value(before)));
    end.and_then(|end| words.get(..=end)).unwrap_or(words)
}

/// For each word of `text`, whether the shell could put a file name there that reads as an option:
/// an unquoted glob with nothing before it, or only an option's name (`*`, `-*`, `--p*`). One after
/// a value or a path (`--glob=*.rs`, `src/*`, `./*`) gives names that start with it.
pub(super) fn spilled(text: &str) -> Vec<bool> {
    let mut spilled = vec![];
    let mut rest = text;
    while let Some((word, glob, after)) = scan(rest) {
        let head = glob.and_then(|glob| word.get(..glob));
        spilled.push(
            head.is_some_and(|head| {
                head.is_empty() || (head.starts_with('-') && !head.contains('='))
            }),
        );
        rest = after;
    }
    spilled
}

/// Whether the first word of `text` has an unquoted glob: the shell, not the line, picks the
/// program (`b*` may be `bash`).
pub(super) fn glob_first(text: &str) -> bool {
    scan(text).is_some_and(|(_, glob, _)| glob.is_some())
}

/// A program by its name, wherever it is: `/bin/sh` is `sh`. On Windows, backslashes are
/// directory separators too, names are normalized ASCII-case-insensitively, and any `.exe` suffix
/// is stripped (`C:\Git\bin\GIT.EXE` is `git`).
pub(super) fn name(word: &str) -> Cow<'_, str> {
    name_for(word, cfg!(windows))
}

/// Platform-parameterized [`name`] so Windows case and `.exe` normalization are tested on Unix.
pub(super) fn name_for(word: &str, windows: bool) -> Cow<'_, str> {
    let base = match windows {
        true => word.rsplit(['/', '\\']).next().unwrap_or(word),
        false => word.rsplit('/').next().unwrap_or(word),
    };
    if !windows {
        return Cow::Borrowed(base);
    }
    let lowered = base.to_ascii_lowercase();
    Cow::Owned(lowered.strip_suffix(".exe").unwrap_or(&lowered).to_owned())
}

/// Split the leading executable token for Windows allow-rule matching without stripping raw
/// Windows backslashes (unlike POSIX unquoting in [`first`], which consumes unquoted `\`).
pub(super) fn first_executable(text: &str) -> Option<(String, &str)> {
    let trimmed = text.trim_start_matches(blank);
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with(['\'', '"']) {
        return first(trimmed);
    }
    let end = trimmed.find(blank).unwrap_or(trimmed.len());
    let head = trimmed.get(..end).unwrap_or(trimmed).replace("\\\\", "\\");
    let rest = trimmed.get(end..).unwrap_or("");
    Some((head, rest))
}

/// Normalize a Windows executable for **allow** rules without dropping its directory prefix:
/// replaces `\` with `/`, ASCII-lowercases the path, and strips `.exe` only from the final file
/// name (`C:\Approved\Tool.EXE` -> `c:/approved/tool`, `GIT.EXE` -> `git`). Preserving the
/// directory prevents directory-scoped allow rules from widening to bare names or other folders
/// (P1-07).
pub(super) fn allow_program_for(word: &str, windows: bool) -> Cow<'_, str> {
    if !windows {
        return Cow::Borrowed(word);
    }
    let slashed = word.replace('\\', "/").to_ascii_lowercase();
    match slashed.rsplit_once('/') {
        Some((dir, base)) => {
            let base = base.strip_suffix(".exe").unwrap_or(base);
            Cow::Owned(format!("{dir}/{base}"))
        }
        None => Cow::Owned(slashed.strip_suffix(".exe").unwrap_or(&slashed).to_owned()),
    }
}
