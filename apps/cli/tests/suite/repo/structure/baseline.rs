//! What the code does not meet yet (LS-GATE-6): a file that counts each rule's violations as they
//! are, and only shrinks. A count that grew, a violation the file does not name and one it still
//! names after it was mended all fail; so does a file whose rule adds up to more than the commit
//! before allowed.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Violations by where they are.
pub(super) type Counts = BTreeMap<String, usize>;

/// Every rule's violations.
pub(super) type Rules = BTreeMap<String, Counts>;

/// The file, how it reads at the commit before, and how it is written anew.
pub(super) struct Baseline {
    pub(super) file: PathBuf,
    /// The file's text at the commit before: none when it had none, or outside a git checkout.
    pub(super) committed: fn(&Path) -> Option<String>,
    /// The command that writes it once violations went away.
    pub(super) record: &'static str,
}

impl Baseline {
    fn kept(&self) -> Rules {
        read(&std::fs::read_to_string(&self.file).unwrap())
    }

    fn committed(&self) -> Option<Rules> {
        (self.committed)(&self.file).map(|text| read(&text))
    }

    /// Holds `found`, what the code has of `rule`'s violations now, to the file.
    pub(super) fn hold(&self, rule: &str, found: &Counts) {
        let kept = self.kept().remove(rule).unwrap_or_default();
        let wrong = differences(&kept, found);
        assert!(
            wrong.is_empty(),
            "{rule}:\n{}\n{}",
            wrong.join("\n"),
            self.how()
        );
    }

    /// Holds the file itself to the commit before: no rule adds up to more.
    pub(super) fn only_shrinks(&self) {
        let now = self.kept();
        let raised = self
            .committed()
            .map_or_else(Vec::new, |before| raised(&before, &now));
        assert!(raised.is_empty(), "{raised:?}. {}", self.how());
    }

    /// Writes the file from the code; refuses to raise a rule.
    pub(super) fn write(&self, found: &Rules) {
        let raised = self
            .committed()
            .map_or_else(Vec::new, |before| raised(&before, found));
        assert!(raised.is_empty(), "not written, {raised:?}. {}", self.how());
        std::fs::write(&self.file, written(found)).unwrap();
    }

    fn how(&self) -> String {
        format!(
            "Mend the code, never the baseline (LS-GATE-7). Once violations went away, take them \
             out of it: {}",
            self.record
        )
    }
}

/// A rule's name in brackets, then a line for each place: `"where" = how many`.
fn read(text: &str) -> Rules {
    let mut rules = Rules::new();
    let mut rule = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            name.clone_into(&mut rule);
            rules.entry(rule.clone()).or_default();
        } else if let Some((place, count)) = line.rsplit_once(" = ") {
            let place = place.trim_matches('"').to_owned();
            let count = count.parse().unwrap();
            rules.entry(rule.clone()).or_default().insert(place, count);
        }
    }
    rules
}

fn written(rules: &Rules) -> String {
    let mut text = String::new();
    for (rule, counts) in rules {
        let gap = if text.is_empty() { "" } else { "\n" };
        writeln!(text, "{gap}[{rule}]").unwrap();
        for (place, count) in counts {
            writeln!(text, "\"{place}\" = {count}").unwrap();
        }
    }
    text
}

fn differences(kept: &Counts, found: &Counts) -> Vec<String> {
    let grown = found.iter().filter_map(|(place, now)| {
        let was = kept.get(place).copied().unwrap_or_default();
        (*now > was).then(|| format!("  {place}: {now}, the baseline allows {was}"))
    });
    let mended = kept.iter().filter_map(|(place, was)| {
        let now = found.get(place).copied().unwrap_or_default();
        (now < *was).then(|| format!("  {place}: {now}, the baseline still says {was}"))
    });
    grown.chain(mended).collect()
}

/// The rules whose violations add up to more in `now` than in `before`.
fn raised(before: &Rules, now: &Rules) -> Vec<String> {
    let total = |of: &Rules, rule: &str| -> usize {
        of.get(rule).map_or(0, |counts| counts.values().sum())
    };
    (now.keys())
        .filter(|rule| before.contains_key(*rule))
        .filter_map(|rule| {
            let (was, is) = (total(before, rule), total(now, rule));
            (is > was).then(|| format!("{rule}: {is} in all, {was} at the commit before"))
        })
        .collect()
}

#[test]
fn a_violation_added_and_one_mended_are_both_told() {
    let counts = |of: &[(&str, usize)]| -> Counts {
        of.iter().map(|(at, n)| ((*at).to_owned(), *n)).collect()
    };
    let kept = counts(&[("a", 2), ("b", 1)]);
    assert_eq!(differences(&kept, &kept), Vec::<String>::new());
    assert_eq!(differences(&kept, &counts(&[("a", 3), ("b", 1)])).len(), 1);
    assert_eq!(differences(&kept, &counts(&[("a", 2)])).len(), 1);
    assert_eq!(differences(&kept, &counts(&[("a", 2), ("c", 1)])).len(), 2);

    let rule = |of: &Counts| Rules::from([("rule".to_owned(), of.clone())]);
    let moved = counts(&[("a", 1), ("c", 2)]);
    assert_eq!(raised(&rule(&kept), &rule(&moved)), Vec::<String>::new());
    assert_eq!(raised(&rule(&kept), &rule(&counts(&[("a", 4)]))).len(), 1);
    assert_eq!(read(&written(&rule(&kept))), rule(&kept));
}
