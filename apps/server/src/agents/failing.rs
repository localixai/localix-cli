//! What a part is shown of a long test its check runs: the places the check failed at, as every
//! tool names them (`test/a.test.ts:12:3`), with the lines around each, and the test's start, which
//! says what it uses. The whole of it would be paid for by a part that needs a page.

use std::ops::Range;

/// Lines shown of a test's start.
const START: usize = 20;
/// Lines shown before a place, where its test begins, and after it.
const BEFORE: usize = 14;
const AFTER: usize = 6;

/// The lines of the file at `path`, of `count`, that `report` sends a reader to: none when it names
/// no place there but in its start, as for one that did not load, or when they come to most of the
/// file.
pub(super) fn shown(report: &str, path: &str, count: usize) -> Option<Vec<Range<usize>>> {
    let mut places: Vec<usize> = (report.match_indices(path))
        .filter_map(|(at, _)| {
            let after = report.get(at + path.len()..)?.strip_prefix(':')?;
            let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
            digits.parse().ok()
        })
        .filter(|line| (1..=count).contains(line))
        .collect();
    if places.iter().all(|line| *line <= START) {
        return None;
    }
    places.sort_unstable();
    let around = |line: usize| line.saturating_sub(BEFORE + 1)..(line + AFTER).min(count);
    let mut ranges: Vec<Range<usize>> = vec![];
    for near in std::iter::once(0..START.min(count)).chain(places.into_iter().map(around)) {
        match ranges.last_mut() {
            Some(last) if near.start <= last.end => last.end = last.end.max(near.end),
            Some(_) | None => ranges.push(near),
        }
    }
    let all: usize = ranges.iter().map(ExactSizeIterator::len).sum();
    (all * 4 <= count * 3).then_some(ranges)
}

#[cfg(test)]
#[path = "failing_tests.rs"]
mod tests;
