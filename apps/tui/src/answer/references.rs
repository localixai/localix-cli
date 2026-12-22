//! Links an answer names by a label whose definition has not come yet: `[text][label]` or
//! `[label]`, with `[label]: address` further on. Until it comes, the words read as brackets; once
//! it does, as a link with its address after it. A block that holds one is not final.

/// The text a block shows in its rows for each link whose label is not defined in `text` yet:
/// `[` and the words in its brackets.
pub(super) fn waiting(text: &str) -> Vec<String> {
    let mut defined = vec![];
    let mut named = vec![];
    let mut fence = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = !fence;
        }
        // Most lines hold no bracket, and are not read a character at a time.
        if fence || trimmed.starts_with('<') || !line.contains('[') {
            continue;
        }
        if let Some(label) = definition(line) {
            defined.push(label);
            continue;
        }
        named.extend(references(line));
    }
    named
        .into_iter()
        .filter(|(_, label)| !defined.contains(label))
        .map(|(shown, _)| shown)
        .collect()
}

/// `text` without its last line while that may be a definition still being written: its address
/// cut short would be drawn after the link that names it, and printed so.
pub(super) fn written(text: &str) -> &str {
    let start = text.rfind('\n').map_or(0, |end| end + 1);
    let last = text.get(start..).unwrap_or_default();
    let bracket = last.trim_start_matches(' ').strip_prefix('[');
    let defining = bracket.is_some_and(|rest| {
        rest.find(']').is_none_or(|end| {
            rest.get(end + 1..)
                .is_some_and(|after| after.is_empty() || after.starts_with(':'))
        })
    });
    if defining {
        text.get(..start).unwrap_or_default()
    } else {
        text
    }
}

/// A label as links compare them: in lower case, its spaces made one.
fn normal(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The label `line` defines, `[label]: address`, set in at most three spaces.
fn definition(line: &str) -> Option<String> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = line.get(indent..)?.strip_prefix('[')?;
    let (label, address) = rest.split_once("]:")?;
    let whole = indent <= 3 && !label.starts_with('^') && !label.trim().is_empty();
    // `[label]:` with no address yet is not a definition, and is drawn as words.
    (whole && !address.trim().is_empty()).then(|| normal(label))
}

/// The references in `line`, outside code, formulas and expressions: what each shows, and the
/// label it names.
fn references(line: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = vec![];
    let (mut code, mut math, mut braces) = (false, false, 0_usize);
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        match c {
            '`' => code = !code,
            '$' if !code => math = !math,
            '{' if !code => braces += 1,
            '}' if !code => braces = braces.saturating_sub(1),
            '[' if !code && !math && braces == 0 && !escaped(&chars, at) => {
                if let Some((found, end)) = reference(&chars, at) {
                    out.extend(found);
                    at = end;
                }
            }
            _ => {}
        }
        at += 1;
    }
    out
}

/// Whether the character at `at` follows a backslash or opens a picture's `![`.
fn escaped(chars: &[char], at: usize) -> bool {
    at.checked_sub(1)
        .and_then(|before| chars.get(before))
        .is_some_and(|c| *c == '\\' || *c == '!')
}

/// The reference that opens at `at`, if one does, and where it ends.
fn reference(chars: &[char], at: usize) -> Option<(Option<(String, String)>, usize)> {
    let close = (at + 1..chars.len()).find(|i| matches!(chars.get(*i), Some(']' | '[')))?;
    if chars.get(close) != Some(&']') {
        return None;
    }
    let inner: String = chars.get(at + 1..close)?.iter().collect();
    // A footnote, a form's marker, a task's box: not a link.
    let plain = inner.starts_with(['^', '!']) || matches!(inner.trim(), "" | "x" | "X");
    let shown = format!("[{inner}");
    match chars.get(close + 1) {
        // A link with its address, a definition, colored words: none waits.
        Some('(' | ':' | '{') => Some((None, close)),
        Some('[') => {
            let end = (close + 2..chars.len()).find(|i| chars.get(*i) == Some(&']'))?;
            let label: String = chars.get(close + 2..end)?.iter().collect();
            let label = if label.trim().is_empty() {
                inner
            } else {
                label
            };
            Some((Some((shown, normal(&label))), end))
        }
        _ if plain => Some((None, close)),
        _ => Some((Some((shown, normal(&inner))), close)),
    }
}

#[cfg(test)]
#[path = "references_tests.rs"]
mod tests;
