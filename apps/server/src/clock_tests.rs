use std::time::Duration;

use super::*;

#[test]
fn dates_are_civil() {
    assert_eq!(date(0), "1970-01-01");
    assert_eq!(date(951_782_400), "2000-02-29");
    assert_eq!(date(1_792_627_200 + 86_399), "2026-10-22");
}

#[test]
fn a_stamp_is_the_instant_in_utc_to_the_millisecond() {
    let at = |ms| stamp(UNIX_EPOCH + Duration::from_millis(ms));
    assert_eq!(at(1_793_112_659_042), "2026-10-27T14:50:59.042Z");
    assert_eq!(at(951_868_799_999), "2000-02-29T23:59:59.999Z");
    let before = UNIX_EPOCH - Duration::from_secs(1);
    assert_eq!(
        stamp(before),
        "1970-01-01T00:00:00.000Z",
        "no time before the epoch"
    );
}
