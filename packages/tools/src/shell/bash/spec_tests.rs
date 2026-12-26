use super::super::super::background::{MAX_BACKGROUND_MS, WAIT_MS};
use super::super::MAX_TIMEOUT_MS;
use super::*;

#[test]
fn the_times_it_says_are_those_it_is_held_to() {
    let timeout = arguments().schema()["properties"]["timeout_ms"].clone();
    assert_eq!(timeout["maximum"], MAX_BACKGROUND_MS);
    for time in [WAIT_MS, MAX_TIMEOUT_MS, MAX_BACKGROUND_MS] {
        let said = timeout["description"].to_string();
        assert!(said.contains(&time.to_string()), "{time}: {said}");
    }
}
