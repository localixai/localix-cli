//! What 0.19 writes a line as is what every later llx reads: each kind by its own text.

use super::Line;

/// A line of each kind, every field of it written.
const LINES: [&str; 13] = [
    r#"{"type":"session","id":"1700000000-ab12","created":1,"workspace":"/w","turns_workspace":"/t","parent":"p","forked_from":"f","name":"n"}"#,
    r#"{"type":"turn","goal":"g","answer":"a","status":"done","at":7}"#,
    r#"{"type":"title","seq":3,"title":"Said \"so\" {here: [1]}","origin_seq":2}"#,
    r#"{"type":"task_begin","seq":1,"task_id":1,"goal":"né\n","model":"m","at":5}"#,
    r#"{"type":"step_start","seq":2,"task_id":1,"call_id":"c","step":{"what":"bash","detail":"ls","at_ms":1,"ms":0}}"#,
    r#"{"type":"step_end","seq":3,"task_id":1,"call_id":"c","ms":9,"failed":true}"#,
    r#"{"type":"task_end","seq":4,"task_id":1,"status":"done","answer":"}","at":6}"#,
    r#"{"type":"msg","seq":5,"message":{"User":"hi"}}"#,
    r#"{"type":"snapshot","seq":6,"messages":[{"System":"s"},{"User":"u"}],"places":[0,1],"next_place":2,"kind":"compaction","upto":1,"note_index":0}"#,
    r#"{"type":"active_turns","seq":7,"indices":[0,2],"places":[null,1]}"#,
    r#"{"type":"checkpoint","seq":8,"goal":"g","at":2}"#,
    r#"{"type":"rewound","seq":9,"to":0}"#,
    r#"{"type":"config","seq":10,"mode":"plan","lean":true,"workspace":"/w"}"#,
];

#[test]
fn a_line_of_each_kind_is_written_as_it_was_read() {
    for text in LINES {
        assert_eq!(Line::read(text).unwrap().written().unwrap(), text);
        let bytes = Line::read_bytes(text.as_bytes()).unwrap();
        assert_eq!(bytes.written().unwrap(), text);
    }
}

#[test]
fn its_kind_is_found_wherever_it_stands_and_a_field_of_a_later_llx_is_passed_over() {
    let text = r#" { "to": 4, "new": {"type": "title"}, "type": "re\u0077ound" } "#;
    let line = Line::read(text).unwrap();
    assert_eq!(
        line.written().unwrap(),
        r#"{"type":"rewound","seq":0,"to":4}"#
    );
}

#[test]
fn what_is_no_line_is_refused() {
    for text in [
        "",
        "null",
        "[]",
        r#"{"to":4}"#,
        r#"{"type":"later","to":4}"#,
        r#"{"type":4,"to":4}"#,
        r#"{"type":"rewound"}"#,
        r#"{"type":"rewound","to":"4"}"#,
        r#"{"type":"rewound","to":4"#,
        r#"{"type":"rewound","to":4}{"#,
        r#"{"rewound":{"to":4}}"#,
    ] {
        assert!(Line::read(text).is_err(), "{text}");
    }
    assert!(Line::read_bytes(b"{\"type\":\"rewound\",\"to\":4,\"x\":\"\xff\"}").is_err());
}
