use std::time::{Duration, Instant};

use super::*;

const ALWAYS: Wait<'static> = Wait::until(None);

#[test]
fn a_failure_a_wait_may_mend_is_tried_for_minutes_then_said() {
    let mut tries = 0;
    let result: Result<(), u32> = retried(Duration::ZERO, ALWAYS, 0, || {
        tries += 1;
        Attempt::Again(tries)
    });
    assert_eq!((result, tries), (Err(ATTEMPTS), ATTEMPTS));
    // A provider's bad spell lasts a minute or two: given up sooner, it ends the task.
    let pauses = std::iter::successors(Some(PAUSE), |pause| Some(grown(*pause)));
    let waited: Duration = pauses.take(ATTEMPTS as usize - 1).sum();
    assert!(waited >= Duration::from_secs(120), "{waited:?}");
    assert!(waited <= Duration::from_secs(180), "{waited:?}");
}

#[test]
fn a_pause_ends_once_nobody_wants_the_answer() {
    let started = Instant::now();
    let unwanted = || started.elapsed() > Duration::from_millis(100);
    let wait = Wait {
        until: None,
        unwanted: Some(&unwanted),
        pausing: None,
    };
    let mut tries = 0;
    let result: Result<(), u32> = retried(Duration::from_secs(30), wait, 0, || {
        tries += 1;
        Attempt::Again(tries)
    });
    assert_eq!((result, tries), (Err(1), 1), "and it is not asked again");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn an_answer_or_a_lasting_failure_ends_the_attempts() {
    let mut tries = 0;
    let result: Result<u32, u32> = retried(Duration::ZERO, ALWAYS, 0, || {
        tries += 1;
        if tries == 2 {
            Attempt::Done(Ok(tries))
        } else {
            Attempt::Again(tries)
        }
    });
    assert_eq!(result, Ok(2));
    let mut tries = 0;
    let result: Result<(), &str> = retried(Duration::ZERO, ALWAYS, 0, || {
        tries += 1;
        Attempt::Done(Err("refused"))
    });
    assert_eq!((result, tries), (Err("refused"), 1));
}

#[test]
fn no_pause_is_slept_past_the_deadline() {
    let mut tries = 0;
    let started = Instant::now();
    let until = started + Duration::from_millis(100);
    let result: Result<(), u32> =
        retried(Duration::from_secs(30), Wait::until(Some(until)), 0, || {
            tries += 1;
            Attempt::Again(tries)
        });
    assert_eq!((result, tries), (Err(1), 1));
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_request_left_unanswered_is_sent_again_as_often_as_the_caller_says() {
    // It may have been acted on and billed: the caller says how often it takes that risk.
    let unanswered = |resends| {
        let mut tries = 0;
        let result: Result<(), u32> = retried(Duration::ZERO, ALWAYS, resends, || {
            tries += 1;
            Attempt::Unanswered(tries)
        });
        (result, tries)
    };
    assert_eq!(unanswered(0), (Err(1), 1));
    assert_eq!(unanswered(1), (Err(2), 2));
    assert_eq!(unanswered(3), (Err(4), 4));
}

#[test]
fn a_resend_counts_among_the_attempts() {
    let mut tries = 0;
    let result: Result<(), u32> = retried(Duration::ZERO, ALWAYS, 1, || {
        tries += 1;
        match tries {
            1 => Attempt::Unanswered(tries),
            _ => Attempt::Again(tries),
        }
    });
    assert_eq!((result, tries), (Err(ATTEMPTS), ATTEMPTS));
}

#[test]
fn the_wait_a_host_asks_for_is_kept_and_one_past_the_deadline_is_not_waited() {
    let started = Instant::now();
    let mut tries = 0;
    let result: Result<u32, u32> = retried(Duration::ZERO, ALWAYS, 0, || {
        tries += 1;
        match tries {
            1 => Attempt::After(tries, Duration::from_millis(40)),
            _ => Attempt::Done(Ok(tries)),
        }
    });
    assert_eq!(result, Ok(2));
    assert!(
        started.elapsed() >= Duration::from_millis(40),
        "the host's wait was kept"
    );
    // A wait that would end past the deadline: the failure at once.
    let until = Instant::now() + Duration::from_millis(50);
    let started = Instant::now();
    let result: Result<(), u32> = retried(Duration::ZERO, Wait::until(Some(until)), 0, || {
        Attempt::After(7, Duration::from_secs(30))
    });
    assert_eq!(result, Err(7));
    assert!(started.elapsed() < Duration::from_millis(50));
}

#[test]
fn a_retry_after_header_is_read_as_seconds() {
    assert_eq!(after(Some("2")), Some(Duration::from_secs(2)));
    assert_eq!(after(Some("1.5")), Some(Duration::from_millis(1500)));
    assert_eq!(after(Some("soon")), None);
    assert_eq!(after(None), None);
}

#[test]
fn a_wait_of_hours_is_said_at_once_and_a_pause_grows_to_half_a_minute() {
    let started = Instant::now();
    let result: Result<(), u32> = retried(Duration::ZERO, ALWAYS, 0, || {
        Attempt::After(9, Duration::from_secs(3600))
    });
    assert_eq!(result, Err(9));
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "an hour's limit is not slept"
    );
    assert_eq!(grown(Duration::from_secs(25)), Duration::from_secs(30));
}

#[test]
fn each_pause_is_told_with_what_it_is_for() {
    let told = std::sync::Mutex::new(vec![]);
    let pausing = |why: &str, pause: Duration| {
        told.lock()
            .unwrap()
            .push(format!("{why} {}", pause.as_millis()));
    };
    let wait = Wait {
        pausing: Some(&pausing),
        ..ALWAYS
    };
    let mut tries = 0;
    let result: Result<u32, &str> = retried(Duration::from_millis(2), wait, 0, || {
        tries += 1;
        match tries {
            1 => Attempt::Again("busy"),
            2 => Attempt::After("slow down", Duration::from_millis(9)),
            _ => Attempt::Done(Ok(tries)),
        }
    });
    assert_eq!(result, Ok(3));
    assert_eq!(*told.lock().unwrap(), ["busy 2", "slow down 9"]);
}

#[test]
fn a_wait_of_minutes_the_host_asks_for_is_waited_through() {
    let told = std::sync::Mutex::new(vec![]);
    let pausing = |_: &str, pause: Duration| told.lock().unwrap().push(pause);
    // Nobody wants the answer once the pause is said: the test does not sleep through it.
    let unwanted = || !told.lock().unwrap().is_empty();
    let wait = Wait {
        until: None,
        unwanted: Some(&unwanted),
        pausing: Some(&pausing),
    };
    let result: Result<(), u32> = retried(Duration::ZERO, wait, 0, || {
        Attempt::After(9, Duration::from_secs(240))
    });
    assert_eq!(result, Err(9));
    assert_eq!(*told.lock().unwrap(), [Duration::from_secs(240)]);
}
