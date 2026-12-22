use std::fmt::Write as _;

use super::*;

#[test]
fn a_grid_of_numbers_is_no_loop() {
    assert_eq!(unlooped(&"0 0 1 0 | 1 0 0 0 |\n".repeat(400)), None);
}

#[test]
fn a_long_thought_in_its_own_words_is_kept_whole() {
    let mut text = String::new();
    for n in 0..200 {
        let _ = write!(
            text,
            "Case number{n} calls step{n} before the guard returns. "
        );
    }
    assert_eq!(unlooped(&text), None);
}

#[test]
fn a_short_repetition_is_kept() {
    assert_eq!(unlooped(&"wait — hmm — ".repeat(100)), None);
}

#[test]
fn two_loops_are_left_out_and_what_is_between_them_stays() {
    let round = "né — the visit — hmm — ".repeat(300);
    let mut between = String::new();
    for n in 0..600 {
        let _ = write!(between, "word{n} ");
    }
    let shown = unlooped(&format!("{round}\n{between}\n{round}")).unwrap();
    assert_eq!(shown.matches('…').count(), 2, "{shown}");
    assert!(shown.contains("word100 ") && shown.contains("word500 "));
    assert!(shown.len() < between.len() + 100);
}
