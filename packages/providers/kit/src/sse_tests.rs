use serde_json::json;

use super::*;

#[test]
fn each_events_data_is_read_as_json() {
    let body = ": keep-alive\n\nevent: a\ndata: {\"n\":1}\n\n\
                event: b\r\ndata: {\"n\":\r\ndata: 2}\r\n\r\ndata: not json\n\ndata: [DONE]\n\n\
                data: {\"n\":3}";
    assert_eq!(
        events(body).collect::<Vec<_>>(),
        [json!({"n": 1}), json!({"n": 2}), json!({"n": 3})]
    );
}

#[test]
fn a_feed_reads_the_same_events_whatever_its_pieces_cut() {
    let body = ": keep-alive\n\nevent: a\ndata: {\"n\":\"é\"}\n\n\
                event: b\r\ndata: {\"n\":\r\ndata: 2}\r\n\r\ndata: not json\n\ndata: {\"n\":3}\n\n";
    let whole: Vec<_> = events(body).collect();
    for size in 1..body.len() {
        let mut feed = Feed::default();
        let mut read = vec![];
        for piece in body.as_bytes().chunks(size) {
            feed.push(piece, |event| read.push(event));
        }
        assert_eq!(read, whole, "pieces of {size} bytes");
    }
    assert_eq!(whole[0], json!({"n": "é"}));
}

/// What a stream says of itself (the HTML standard's last event ID and reconnection time), which
/// a client that resumes a broken stream needs: an event's id counts once the event ends, an
/// event with no data still carries it, and `retry` counts only as digits.
#[test]
fn a_feed_keeps_the_streams_last_event_id_and_reconnection_time() {
    let body = ": primed\nid: s1-0\nretry: 500\ndata: \n\nid: s1-1\ndata: {\"n\":1}\n\n\
                retry: 5x\nid: bad\0id\n\nid: s1-2\ndata: {\"n\":";
    let whole = {
        let mut feed = Feed::default();
        let mut read = vec![];
        feed.push(body.as_bytes(), |event| read.push(event));
        (read, feed.last_id().map(str::to_owned), feed.retry())
    };
    // The last event left open (cut by the stream's end) sets nothing.
    assert_eq!(
        whole,
        (vec![json!({"n": 1})], Some("s1-1".to_owned()), Some(500))
    );
    for size in 1..body.len() {
        let mut feed = Feed::default();
        let mut read = vec![];
        for piece in body.as_bytes().chunks(size) {
            feed.push(piece, |event| read.push(event));
        }
        let got = (read, feed.last_id().map(str::to_owned), feed.retry());
        assert_eq!(got, whole, "pieces of {size} bytes");
    }
}

#[test]
fn an_empty_id_clears_the_last_one() {
    let mut feed = Feed::default();
    feed.push(b"id: 4\ndata: {}\n\nid\ndata: {}\n\n", |_| {});
    assert_eq!(feed.last_id(), None);
}

/// A reader that judges an event's data itself (an MCP client, for which data that is not JSON is
/// an error) gets each event's text as it ends; an event with no data is not handed on.
#[test]
fn a_feed_hands_on_each_events_text() {
    let mut feed = Feed::default();
    let mut texts = vec![];
    feed.push_text(
        b"id: 1\ndata: \n\ndata: not json\n\ndata: {\"n\":\ndata: 2}\n\n",
        |text| {
            texts.push(text.to_owned());
        },
    );
    assert_eq!(texts, ["not json", "{\"n\":\n2}"]);
    assert_eq!(feed.last_id(), Some("1"));
}

/// A stream resumed from an event keeps that event's id as its own until a new one, and an empty
/// `id` clears it: "no new id" and "no id at all" are not the same.
#[test]
fn a_resumed_feed_keeps_the_id_it_resumed_from() {
    let mut feed = Feed::default().resuming("e-0");
    feed.push_text(b"data: {}\n\n", |_| {});
    assert_eq!(feed.last_id(), Some("e-0"));
    feed.push_text(b"id\ndata: {}\n\n", |_| {});
    assert_eq!(feed.last_id(), None);
}

/// A bounded feed never holds more than its bound: a line, or an event's data, that grows past
/// it stops the feed there, and says so, however the stream is cut.
#[test]
fn a_bounded_feed_stops_at_a_line_or_an_event_past_its_bound() {
    for body in [
        format!("data: {}", "x".repeat(100)),
        format!("data: {}\ndata: {}\n", "x".repeat(40), "y".repeat(40)),
        format!("id: {}", "i".repeat(100)),
    ] {
        for size in [1, 7, body.len()] {
            let mut feed = Feed::bounded(64);
            let mut texts = vec![];
            for piece in body.as_bytes().chunks(size) {
                feed.push_text(piece, |text| texts.push(text.to_owned()));
            }
            assert!(feed.overflowed(), "{body:?} in pieces of {size}");
            assert!(texts.is_empty());
        }
    }
    let mut fits = Feed::bounded(64);
    fits.push_text(b"data: {}\n\n", |_| {});
    assert!(!fits.overflowed());
}

/// Lines end at a CR and LF, an LF, or a CR alone, and a stream may open with a byte order mark,
/// as the HTML standard reads an event stream, whatever the pieces cut.
#[test]
fn a_feed_ends_lines_at_a_lone_cr_too_and_skips_a_leading_bom() {
    let body = "\u{feff}id: a\rdata: {\"n\":1}\r\rdata: {\"n\":\r\ndata: 2}\n\n";
    for size in 1..body.len() {
        let mut feed = Feed::default();
        let mut read = vec![];
        for piece in body.as_bytes().chunks(size) {
            feed.push(piece, |event| read.push(event));
        }
        let pieces = format!("pieces of {size} bytes");
        assert_eq!(read, [json!({"n": 1}), json!({"n": 2})], "{pieces}");
        assert_eq!(feed.last_id(), Some("a"), "{pieces}");
    }
}

/// An id longer than a header may carry it back stops the feed, as a line past its bound does.
#[test]
fn an_id_too_long_to_send_back_stops_the_feed() {
    let mut feed = Feed::default();
    let long = format!("id: {}\ndata: {{}}\n\n", "a".repeat(8 * 1024 + 1));
    feed.push_text(long.as_bytes(), |_| {});
    assert!(feed.overflowed());
    assert_eq!(feed.last_id(), None);
}

/// An LF that arrives alone right after a CR ends no line of its own, and the next LF still ends
/// one.
#[test]
fn an_lf_after_a_cr_in_a_piece_of_its_own_is_one_line_end() {
    let mut feed = Feed::default();
    let mut read = vec![];
    for piece in ["data: {}\r", "\n", "\n"] {
        feed.push(piece.as_bytes(), |event| read.push(event));
    }
    assert_eq!(read, [json!({})]);
}
