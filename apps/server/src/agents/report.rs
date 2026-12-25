//! What a check says, as a part of a split reads it: data (C5), and each thing once. A suite whose
//! code is not written yet says the same of every test, each time with the whole path of its file.

use std::collections::HashMap;
use std::path::Path;

/// Characters of a check's report a part is told, two thirds of them its end, where the failures are
/// counted: a check of what is not written yet fails at every step, and says little by it.
const MOST_TOLD: usize = 12_000;
/// Lines in a row said before that are left out the next time: fewer (a diff's, a bracket) mean what
/// they do by where they stand.
const AGAIN: usize = 3;
/// Earlier places a line is looked up at: one said hundreds of times is not compared with each.
const PLACES: usize = 20;

/// `report`, of a check run in the workspace at `root`, as a part reads it. Cut before its repeats are
/// left out, so what stands for one is always there to be read.
pub(super) fn told(report: &str, root: &Path) -> String {
    crate::arrivals::given("check", &once(&short(&near(report, root))))
}

/// `report` with the places it names in the workspace's files told from its `root`.
fn near(report: &str, root: &Path) -> String {
    if root.parent().is_none() {
        return report.to_string();
    }
    let own = format!("{}{}", root.display(), std::path::MAIN_SEPARATOR);
    from_root(
        &from_root(report, &own),
        &format!("{}/", tools::workspace::written(root)),
    )
}

/// `report` without `prefix` where a place follows it (`src/a.ts:3:9`): elsewhere a path may be what a
/// test compares.
fn from_root(report: &str, prefix: &str) -> String {
    let place = |after: &str| {
        let ends = |c: char| c.is_whitespace() || "\"'`()<>[],;".contains(c);
        let named = after.split(ends).next().unwrap_or_default();
        named
            .split_once(':')
            .is_some_and(|(_, line)| line.starts_with(|c: char| c.is_ascii_digit()))
    };
    let mut pieces = report.split(prefix);
    let mut out = pieces.next().unwrap_or_default().to_string();
    for after in pieces {
        if !place(after) {
            out.push_str(prefix);
        }
        out.push_str(after);
    }
    out
}

/// A run of lines that stands above already.
struct Repeat {
    lines: usize,
    /// Where it stands above.
    of: usize,
}

/// `report` with each run of lines that stands above told once: marked there, and named by its mark
/// where it comes again.
fn once(report: &str) -> String {
    let lines: Vec<&str> = report.lines().collect();
    let repeats = repeats(&lines);
    let mut marks: Vec<usize> = repeats.iter().flatten().map(|repeat| repeat.of).collect();
    marks.sort_unstable();
    marks.dedup();
    let mark = |of: usize| marks.binary_search(&of).ok().map(|at| at + 1);
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut skip = 0;
    for (at, (line, repeat)) in lines.iter().zip(&repeats).enumerate() {
        if skip > 0 {
            skip -= 1;
            continue;
        }
        if let Some(repeat) = repeat
            && let Some(mark) = mark(repeat.of)
        {
            out.push(format!("[#{mark} again: {} lines]", repeat.lines));
            skip = repeat.lines - 1;
            continue;
        }
        out.extend(mark(at).map(|mark| format!("[#{mark}]")));
        out.push((*line).to_string());
    }
    out.join("\n")
}

/// For each of `lines`, the repeat that begins there. One is of lines that stand above as they are,
/// never of what is itself told as a repeat.
fn repeats(lines: &[&str]) -> Vec<Option<Repeat>> {
    let mut found: Vec<Option<Repeat>> = Vec::with_capacity(lines.len());
    let mut stands: Vec<bool> = Vec::with_capacity(lines.len());
    let mut places: HashMap<&str, Vec<usize>> = HashMap::new();
    while let Some(line) = lines.get(found.len()) {
        let at = found.len();
        let as_at = |of: usize| {
            let above = lines.iter().zip(&stands).skip(of);
            let here = lines.iter().skip(at);
            let same = above
                .zip(here)
                .take_while(|((above, stands), here)| **stands && above == here);
            same.count()
        };
        let earlier = places.get(line).into_iter().flatten().take(PLACES);
        // The first of the longest: a mark is read from the top.
        let best = earlier.map(|of| (as_at(*of), *of));
        let best = best.max_by_key(|(lines, of)| (*lines, std::cmp::Reverse(*of)));
        match best.filter(|(lines, _)| *lines >= AGAIN) {
            Some((again, of)) => {
                found.push(Some(Repeat { lines: again, of }));
                found.extend((1..again).map(|_| None));
                stands.extend((0..again).map(|_| false));
            }
            None => {
                places.entry(line).or_default().push(at);
                found.push(None);
                stands.push(true);
            }
        }
    }
    found
}

/// `report` whole, or its first and its last lines when it is long.
fn short(report: &str) -> String {
    if report.len() <= MOST_TOLD {
        return report.to_string();
    }
    let lines: Vec<&str> = report.lines().collect();
    // How many of `lines`, taken in their order, come to `most` characters.
    let within = |lines: &mut dyn Iterator<Item = &&str>, most: usize| {
        let mut left = most;
        lines
            .take_while(|line| {
                let fits = line.len() < left;
                left = left.saturating_sub(line.len() + 1);
                fits
            })
            .count()
    };
    let start = within(&mut lines.iter(), MOST_TOLD / 3);
    let end = lines.len() - within(&mut lines.iter().rev(), MOST_TOLD * 2 / 3);
    let (first, last) = (lines.get(..start), lines.get(end..));
    let (first, last) = (first.unwrap_or_default(), last.unwrap_or_default());
    let cut = end.saturating_sub(start);
    format!(
        "{}\n[{cut} lines left out]\n{}",
        first.join("\n"),
        last.join("\n")
    )
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
