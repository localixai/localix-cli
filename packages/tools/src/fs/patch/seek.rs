//! Where a hunk's old lines are in a file: exact first, then with less and less strictness, as a
//! model that copies a file's lines slips: trailing spaces, indentation, typographic punctuation.

/// The index of the first run of `lines` at or after `start` that is `pattern`. With `eof`, the
/// end of the file is tried first. An empty pattern is found where it starts.
pub(super) fn seek(lines: &[&str], pattern: &[String], start: usize, eof: bool) -> Option<usize> {
    if pattern.is_empty() {
        return Some(start);
    }
    let last = lines.len().checked_sub(pattern.len())?;
    // An end-of-file pattern is looked for at the end first, then anywhere.
    let first = if eof { last.max(start) } else { start };
    // Then anywhere; when that is where it began, the same passes are not run twice.
    let mut starts = std::iter::once(first).chain((first != start).then_some(start));
    let trimmed_end: Vec<&str> = pattern.iter().map(|line| line.trim_end()).collect();
    let trimmed: Vec<&str> = pattern.iter().map(|line| line.trim()).collect();
    let mut normalized: Option<Vec<String>> = None;
    starts.find_map(|from| {
        if let Some(at) = find_run(lines, from, last, pattern, |a, b| a == b) {
            return Some(at);
        }
        if let Some(at) = find_run(lines, from, last, &trimmed_end, |a, b| a.trim_end() == *b) {
            return Some(at);
        }
        if let Some(at) = find_run(lines, from, last, &trimmed, |a, b| a.trim() == *b) {
            return Some(at);
        }
        let plain_pat = normalized
            .get_or_insert_with(|| pattern.iter().map(|line| plain(line).collect()).collect());
        find_run(lines, from, last, plain_pat, |a, b| plain(a).eq(b.chars()))
    })
}

/// Find the first index in `from..=last` where every line matches `pattern`, short-circuiting on
/// the first line before inspecting the rest of the hunk.
fn find_run<T>(
    lines: &[&str],
    from: usize,
    last: usize,
    pattern: &[T],
    same: impl Fn(&str, &T) -> bool,
) -> Option<usize> {
    let first_pat = pattern.first()?;
    (from..=last).find(|&at| {
        lines.get(at).is_some_and(|line| same(line, first_pat))
            && lines
                .get(at + 1..at + pattern.len())
                .is_some_and(|run| run.iter().zip(&pattern[1..]).all(|(a, b)| same(a, b)))
    })
}

/// Where the run of `lines` most like `pattern` starts: the most of its lines the same, trimmed,
/// the first of equals; `None` when not one is.
pub(super) fn nearest(lines: &[&str], pattern: &[String]) -> Option<usize> {
    let span = pattern.len().min(lines.len());
    (0..=lines.len() - span)
        .map(|at| {
            let run = lines.get(at..at + span).unwrap_or_default();
            let alike = (run.iter().zip(pattern)).filter(|(a, b)| a.trim() == b.trim());
            (alike.count(), at)
        })
        .filter(|&(alike, _)| alike > 0)
        .max_by_key(|&(alike, at)| (alike, std::cmp::Reverse(at)))
        .map(|(_, at)| at)
}

/// `line` trimmed, its typographic dashes, quotes and spaces made the ASCII ones: compared as it
/// comes, as this pass runs for every line the hunk could start at.
fn plain(line: &str) -> impl Iterator<Item = char> + '_ {
    line.trim().chars().map(|c| match c {
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        '\u{2018}'..='\u{201B}' => '\'',
        '\u{201C}'..='\u{201F}' => '"',
        '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => ' ',
        other => other,
    })
}

#[cfg(test)]
#[path = "seek_tests.rs"]
mod tests;
