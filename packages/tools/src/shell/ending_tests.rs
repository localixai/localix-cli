use std::time::{Duration, Instant};

use super::*;
use crate::shell::{kill, led, spawn};

const SOON: Duration = Duration::from_secs(5);

#[test]
fn an_exit_is_seen_and_the_child_left_for_kill_to_reap() {
    let (mut child, _listed) = spawn(&mut led("true".as_ref(), &[]).unwrap()).unwrap();
    assert!(exits_by(&child, Instant::now() + SOON));
    // Still unreaped: seen again, its pid naming it until `kill` reaps it.
    assert!(exits_by(&child, Instant::now()));
    kill(&mut child);
    assert!(child.try_wait().unwrap().is_some(), "kill reaps it");
}

#[test]
fn a_running_child_is_not_seen_to_exit_until_sigterm_ends_it() {
    let (mut child, _listed) = spawn(&mut led("sleep".as_ref(), &["30".into()]).unwrap()).unwrap();
    assert!(!exits_by(
        &child,
        Instant::now() + Duration::from_millis(100)
    ));
    terminate(&child);
    assert!(exits_by(&child, Instant::now() + SOON));
    kill(&mut child);
    assert!(child.try_wait().unwrap().is_some(), "kill reaps it");
}
