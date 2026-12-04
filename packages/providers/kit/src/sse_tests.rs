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
