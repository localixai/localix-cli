use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;

/// An exchange told to stop before it sends never does: its message never went, and whoever waits
/// for it learns so at once.
#[test]
fn an_exchange_stopped_before_it_sends_never_does() {
    let halt = Halt::default();
    halt.halt();
    assert!(halt.dispatch().is_none());
    assert_eq!(
        halt.settled(Instant::now() + Duration::from_secs(5)),
        Went::Never
    );
}

/// One stopped after it sent keeps its word: its message went, and stopping does not undo that.
#[test]
fn the_first_word_on_where_a_message_went_stands() {
    let halt = Halt::default();
    drop(halt.dispatch().unwrap());
    halt.went(Went::Out);
    halt.halt();
    assert!(halt.dispatch().is_none());
    halt.went(Went::Never);
    assert_eq!(halt.settled(Instant::now()), Went::Out);
}

/// Whoever waits for a message's fate wakes when it is known, and at its deadline when it never is.
#[test]
fn a_wait_for_where_a_message_went_ends_when_it_is_known_or_at_its_deadline() {
    let halt = Arc::new(Halt::default());
    let started = Instant::now();
    assert_eq!(
        halt.settled(started + Duration::from_millis(100)),
        Went::Pending
    );
    assert!(started.elapsed() >= Duration::from_millis(100));
    let told = Arc::clone(&halt);
    let teller = std::thread::Builder::new().name("teller".into());
    let teller = teller.spawn(move || told.went(Went::Out)).unwrap();
    let started = Instant::now();
    assert_eq!(halt.settled(started + Duration::from_secs(5)), Went::Out);
    assert!(started.elapsed() < Duration::from_secs(1));
    teller.join().unwrap();
}

/// The session's end waits while a message is on its way, and no longer once it arrived.
#[test]
fn quiet_waits_for_every_message_on_its_way() {
    let halt = Halt::default();
    let mut sending = halt.dispatch().unwrap();
    let started = Instant::now();
    halt.quiet(started + Duration::from_millis(100));
    assert!(started.elapsed() >= Duration::from_millis(100));
    sending.arrived();
    let started = Instant::now();
    halt.quiet(started + Duration::from_secs(5));
    assert!(started.elapsed() < Duration::from_secs(1));
}
