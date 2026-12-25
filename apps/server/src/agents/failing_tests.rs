use super::*;

const PATH: &str = "test/a.test.ts";

#[test]
fn the_places_a_check_failed_at_are_shown_with_what_is_around_them() {
    let report = "at f (src/a.ts:300:1)\n  at <anonymous> (/work/test/a.test.ts:105:51)\n(fail) one\n\
                  test/a.test.ts:109: AssertionError\n(fail) two\nin test/a.test.ts:400:3";
    let ranges = shown(report, PATH, 900).unwrap();
    // Counted from none, as a slice is: the start, the two places near each other, the third.
    assert_eq!(ranges, [0..20, 90..115, 385..406]);
}

#[test]
fn a_test_with_no_place_named_or_with_most_of_it_failing_is_not_cut() {
    assert_eq!(shown("12 fail", PATH, 900), None);
    assert_eq!(shown("test/a.test.ts: not found", PATH, 900), None);
    let all: Vec<String> = (1..=30).map(|n| format!("{PATH}:{}:1", n * 20)).collect();
    assert_eq!(shown(&all.join(" "), PATH, 620), None);
    // One that did not load fails at its first lines, and not yet at any test.
    assert_eq!(shown("test/a.test.ts:1: in <module>", PATH, 900), None);
    // A place past its end is another version's.
    assert_eq!(shown("test/a.test.ts:901:1", PATH, 900), None);
}
