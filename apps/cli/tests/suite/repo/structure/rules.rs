//! What holds inside every crate, whatever it is for: no cycle between its modules, no type that
//! grows without end, no lint set aside unseen. Each gives the violations as they are now, for
//! the baseline to judge.

use std::collections::{BTreeMap, BTreeSet};

use super::baseline::Counts;
use super::source::Source;

/// How many methods a type may have over all its `impl`s: past it, it holds more than one thing
/// and is split by what each part owns, not over more files.
const MOST_METHODS: usize = 40;

/// Crates by the name a violation is told under.
pub(super) type Crates = BTreeMap<String, Source>;

/// The dependencies between modules that lie on a cycle, by crate and pair (LS-ARCH-3).
pub(super) fn cycles<'a>(crates: impl Iterator<Item = (&'a String, &'a Source)>) -> Counts {
    let mut found = Counts::new();
    for (name, source) in crates {
        let edges: BTreeSet<(&str, &str)> = (source.taken.iter())
            .map(|taken| (taken.from.as_str(), taken.to.as_str()))
            .collect();
        for (from, to) in &edges {
            if reaches(&edges, to, from) {
                found.insert(format!("{name}: {from} -> {to}"), 1);
            }
        }
    }
    found
}

/// Whether a walk along `edges` leads from `from` to `to`.
fn reaches(edges: &BTreeSet<(&str, &str)>, from: &str, to: &str) -> bool {
    let mut seen = BTreeSet::from([from]);
    let mut next = vec![from];
    while let Some(at) = next.pop() {
        if at == to {
            return true;
        }
        let ahead = edges.iter().filter(|(from, _)| *from == at);
        next.extend(ahead.map(|(_, to)| *to).filter(|to| seen.insert(to)));
    }
    false
}

/// The types with more than [`MOST_METHODS`] (LS-REPO-2).
pub(super) fn methods(crates: &Crates) -> Counts {
    (crates.iter())
        .flat_map(|(name, source)| source.methods.iter().map(move |(of, n)| (name, of, *n)))
        .filter(|(_, _, n)| *n > MOST_METHODS)
        .map(|(name, of, n)| (format!("{name}: {of}"), n))
        .collect()
}

/// The lints set aside in working code, by crate (LS-GATE-5).
pub(super) fn set_aside(crates: &Crates) -> Counts {
    (crates.iter())
        .flat_map(|(name, source)| source.exceptions.iter().map(move |(of, n)| (name, of, *n)))
        .map(|(name, of, n)| (format!("{name}: {of}"), n))
        .collect()
}

#[test]
fn a_longer_cycle_is_one_too_and_what_only_leads_to_it_is_not() {
    let edges = BTreeSet::from([("a", "b"), ("b", "c"), ("c", "a"), ("d", "a")]);
    assert!(reaches(&edges, "b", "a"));
    assert!(!reaches(&edges, "a", "d"));
}
