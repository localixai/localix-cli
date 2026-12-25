use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[test]
fn a_context_is_gathered_when_first_read_and_once() {
    static GATHERED: AtomicUsize = AtomicUsize::new(0);
    let late = Late::new(|| {
        GATHERED.fetch_add(1, Ordering::SeqCst);
        Gathered {
            text: "the context".into(),
            left_out: None,
        }
    });
    let shared = late.clone();
    assert_eq!(
        GATHERED.load(Ordering::SeqCst),
        0,
        "set up, and not gathered"
    );
    assert_eq!(late.get(), "the context");
    assert_eq!(shared.get(), "the context");
    assert_eq!(
        GATHERED.load(Ordering::SeqCst),
        1,
        "once for all that share it"
    );
}

#[test]
fn a_session_that_did_nothing_goes_on_with_the_same_context() {
    let fresh = Late::said("fresh".into());
    let root = std::env::temp_dir();
    assert_eq!(fresh.resumed(&Session::default(), &root).get(), "fresh");
}
