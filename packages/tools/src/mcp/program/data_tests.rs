use serde_json::json;

use super::*;

fn text(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

#[test]
fn a_results_data_is_what_a_program_can_use() {
    let picture = json!({"content": [{"type": "image", "data": "aGk=", "mimeType": "image/png"}]});
    let cases = [
        (
            json!({"content": [text("{}")], "structuredContent": {"n": 1}}),
            json!({"n": 1}),
        ),
        (
            json!({"content": [text("[1, 2]")], "structuredContent": null}),
            json!([1, 2]),
        ),
        (json!({"content": [text("{\"n\": 1}")]}), json!({"n": 1})),
        // A text that is no object or list stays one: an id of digits is no number.
        (json!({"content": [text("0012")]}), json!("0012")),
        (
            json!({"content": [text("one"), text("two")]}),
            json!("one\ntwo"),
        ),
        (json!({"content": []}), Value::Null),
        (json!({"structuredContent": {"n": 1}}), json!({"n": 1})),
        (picture.clone(), picture.clone()),
        // What comes beside a picture comes with it: neither is let go for the other.
        (
            json!({"content": picture["content"], "structuredContent": {"n": 1},
                "isError": false, "_meta": null}),
            json!({"content": picture["content"], "structuredContent": {"n": 1}}),
        ),
    ];
    for (result, expected) in cases {
        assert_eq!(data(result.clone()), expected, "{result}");
    }
}

#[test]
fn a_whole_number_a_program_would_round_is_its_text_until_the_server_gets_it_back() {
    let exact = json!({"id": 9_007_199_254_740_993_u64, "n": 9_007_199_254_740_992_u64, "x": 1.5,
        "of": [-9_007_199_254_740_993_i64]});
    let read = data(json!({"content": [], "structuredContent": exact}));
    let expected = json!({"id": "9007199254740993", "n": 9_007_199_254_740_992_u64, "x": 1.5,
        "of": ["-9007199254740993"]});
    assert_eq!(read, expected);
    let schema = json!({"properties": {"id": {"type": "integer"}, "name": {"type": "string"}}});
    let mut back = json!({"id": "9007199254740993", "name": "12", "other": "7"});
    numbered(back.as_object_mut().unwrap(), &schema);
    let expected = json!({"id": 9_007_199_254_740_993_u64, "name": "12", "other": "7"});
    assert_eq!(back, expected);
}

#[test]
fn a_failed_tool_says_all_it_said() {
    let both = json!({"isError": true, "content": [text("Order o1 was already shipped")],
        "structuredContent": {"code": 409}});
    assert_eq!(fault(both), "Order o1 was already shipped\n{\"code\":409}");
    let same = json!({"isError": true, "content": [text("{\"code\":409}")],
        "structuredContent": {"code": 409}});
    assert_eq!(fault(same), "{\"code\":409}");
}
