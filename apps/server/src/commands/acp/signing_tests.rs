use std::time::Duration;

use provider_kit::loopback::{self, Listen};

use super::*;

/// A sign-in at `stage`, waiting on a callback of its own.
fn sign_in(stage: Stage) -> (SignIn, loopback::Callback) {
    let listen = Listen {
        ports: &[0],
        path: "/back",
        state: None,
        provider: "test",
        app: "llx",
    };
    let callback = loopback::listen(listen).unwrap();
    let held = SignIn {
        number: number(),
        id: Some(Value::from(2)),
        stage: Arc::new(Mutex::new(stage)),
        abandon: callback.abandon(),
        worker: None,
    };
    (held, callback)
}

#[test]
fn a_cancel_before_the_browser_comes_back_ends_the_wait_and_keeps_nothing() {
    let (held, callback) = sign_in(Stage::Waiting);
    assert!(held.cancel());
    let ended = callback.wait(Duration::from_secs(5));
    assert!(matches!(ended, Some(Err(_))), "{ended:?}");
    assert!(!keeping(&held.stage), "a cancelled sign-in keeps no key");
}

#[test]
fn a_cancel_once_the_key_is_being_kept_changes_nothing() {
    let (held, callback) = sign_in(Stage::Waiting);
    assert!(keeping(&held.stage));
    assert!(!held.cancel(), "the sign-in answers as it ends");
    assert!(callback.wait(Duration::from_millis(50)).is_none());
}

#[test]
fn each_sign_in_has_a_number_of_its_own() {
    assert_ne!(number(), number());
}
