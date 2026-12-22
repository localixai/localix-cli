use super::*;

#[test]
fn a_check_gives_up_at_the_second_pause_or_at_one_long_wait() {
    let busy = Tried::default();
    busy.waits("busy", Duration::from_millis(800));
    assert!(!busy.unwanted(), "a host's hiccup is no failed check");
    busy.waits("busy", Duration::from_millis(1600));
    assert!(busy.unwanted());
    let limited = Tried::default();
    limited.waits("rate limited", Duration::from_secs(240));
    assert!(limited.unwanted(), "minutes are not waited for a check");
}
