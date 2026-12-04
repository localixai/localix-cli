use std::sync::Mutex;
use std::time::Duration;

use serde_json::Value;

use super::*;

/// The text of an event of this test's wire, `{"t": "…"}`.
fn text(event: &Value) -> Option<&str> {
    event["t"].as_str()
}

/// What went on, `+text` for more and `!` for again.
fn read(every: Duration, attempts: &[&[&str]]) -> Vec<String> {
    let seen = Mutex::new(vec![]);
    let to = |piece: Piece<'_>| {
        let said = match piece {
            Piece::More(text) => format!("+{text}"),
            Piece::Again => "!".into(),
        };
        seen.lock().unwrap().push(said);
    };
    let mut reading = Reading::new(text, &to).every(every);
    for events in attempts {
        reading.attempt();
        for event in *events {
            reading.arrived(format!("data: {event}\n\n").as_bytes());
        }
        reading.ended();
    }
    seen.into_inner().unwrap()
}

#[test]
fn each_piece_goes_on_as_it_comes_when_nothing_holds_it() {
    let events: &[&str] = &[r#"{"t":"Hel"}"#, r#"{"r":"thinking"}"#, r#"{"t":"lo"}"#];
    assert_eq!(read(Duration::ZERO, &[events]), ["+Hel", "+lo"]);
}

#[test]
fn the_first_piece_goes_at_once_and_the_rest_together_at_the_end() {
    let events: &[&str] = &[r#"{"t":"a"}"#, r#"{"t":"b"}"#, r#"{"t":"c"}"#];
    let long = Duration::from_secs(3600);
    assert_eq!(read(long, &[events]), ["+a", "+bc"]);
}

#[test]
fn a_reply_asked_again_after_some_text_went_on_says_so_once() {
    let cut: &[&str] = &[r#"{"t":"half"}"#];
    let refused: &[&str] = &[r#"{"error":"busy"}"#];
    let whole: &[&str] = &[r#"{"t":"whole"}"#];
    assert_eq!(
        read(Duration::ZERO, &[refused, cut, refused, whole]),
        ["+half", "!", "+whole"]
    );
}

#[test]
fn a_reply_nobody_reads_parses_nothing() {
    let mut reading = Reading::none();
    reading.attempt();
    reading.arrived(b"data: {\"t\":\"x\"}\n\n");
    reading.ended();
    assert!(reading.held.is_empty());
}
