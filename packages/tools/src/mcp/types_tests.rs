use serde_json::json;

use super::*;

/// What answers `seen` one after another come to.
fn learnt(seen: &[Value]) -> String {
    let all = seen.iter().map(Type::of).fold(Type::Unknown, Type::join);
    all.text(usize::MAX)
}

fn taken(schema: &Value) -> String {
    Type::of_schema(schema).text(usize::MAX)
}

#[test]
fn an_answers_type_is_its_fields_and_kinds() {
    let order =
        json!({"id": "o1", "paid": true, "lines": [{"sku": "pen", "qty": 2}], "note": null});
    assert_eq!(
        learnt(&[order]),
        "{id: string, lines: {qty: number, sku: string}[], note: null, paid: boolean}"
    );
}

#[test]
fn each_answer_makes_the_type_truer() {
    let pages = [
        json!({"items": [], "next": 2}),
        json!({"items": [{"id": 1}, {"id": 2, "tag": "x"}], "next": null}),
    ];
    assert_eq!(
        learnt(&pages),
        "{items: {id: number, tag?: string}[], next: number | null}"
    );
    // A field that was missing once is not taken for one that is always there.
    let again = [&pages[..], &[json!({"items": []})]].concat();
    assert_eq!(
        learnt(&again),
        "{items: {id: number, tag?: string}[], next?: number | null}"
    );
}

#[test]
fn an_object_keyed_by_data_shows_none_of_its_keys() {
    for held in [
        json!({"anna@lab.test": 1, "bo@lab.test": 2}),
        json!({"c1": 1, "c2": 2, "c3": 3}),
        json!({"src/main.rs": 1}),
        json!({"3f2a9c1e-77aa": 1}),
        json!({"Anna Smith": 1}),
        json!({"": 1}),
    ] {
        assert_eq!(learnt(&[held]), "Record<string, number>");
    }
    let names = json!({"content-type": 1, "$ref": 2, "@id": 3, "sha256": 4});
    assert_eq!(
        learnt(&[names]),
        r#"{"$ref": number, "@id": number, "content-type": number, sha256: number}"#
            .replace(r#""$ref""#, "$ref")
    );
}

#[test]
fn an_object_whose_fields_are_never_the_same_is_keyed_by_data_too() {
    let rows: Vec<Value> = (b'a'..=b'z')
        .map(|name| json!({"id": 1, (name as char).to_string(): 2}))
        .collect();
    assert_eq!(learnt(&rows), "Record<string, number>");
}

#[test]
fn no_value_is_ever_in_a_type() {
    let secret = "s3cr3t-value";
    let answer = json!({"token": secret, "all": [secret], (secret.repeat(9)): {"in": secret}});
    let kept = serde_json::to_string(&Type::of(&answer)).unwrap();
    assert!(!kept.contains(secret), "{kept}");
}

#[test]
fn what_a_tool_takes_is_read_from_its_schema() {
    assert_eq!(
        taken(
            &json!({"type": "object", "required": ["repo"], "properties": {
            "repo": {"type": "string"},
            "state": {"enum": ["open", "closed"]},
            "page": {"type": "integer"},
            "labels": {"type": "array", "items": {"type": ["string", "null"]}},
            "where": {"$ref": "#/$defs/Where"},
            "any": {},
            "meta": {"type": "object", "additionalProperties": {"type": "string"}},
        }, "$defs": {"Where": {"anyOf": [{"type": "object", "properties": {
            "line": {"type": "number"}}}, {"type": "null"}]}}})
        ),
        "{repo: string, any?: unknown, labels?: (string | null)[], meta?: Record<string, string>, \
         page?: number, state?: \"open\" | \"closed\", where?: {line?: number} | null}"
    );
    assert_eq!(taken(&json!({"type": "object"})), "Record<string, unknown>");
    assert_eq!(taken(&json!({"type": "object", "properties": {}})), "{}");
}

#[test]
fn a_schema_that_names_itself_ends() {
    let tree = json!({"$defs": {"Node": {"type": "object", "properties": {
        "next": {"$ref": "#/$defs/Node"}}}}, "$ref": "#/$defs/Node"});
    assert!(taken(&tree).starts_with("{next?: {next?:"));
    assert_eq!(taken(&json!({"$ref": "#"})), "unknown");
    // Each of sixty fields the whole again: read in full it would be thousands of millions of parts.
    let fields: Map<String, Value> = (0..60)
        .map(|at| (format!("f{at}"), json!({"$ref": "#"})))
        .collect();
    let began = std::time::Instant::now();
    let wide = Type::of_schema(&json!({"type": "object", "properties": fields}));
    assert!(began.elapsed() < std::time::Duration::from_secs(1));
    assert!(wide.text(400).len() < 410);
}

#[test]
fn a_type_too_long_to_show_loses_its_depths_first() {
    let deep = Type::of(&json!({"id": 1, "a": {"b": {"c": {"d": [1, 2]}}}}));
    assert_eq!(deep.text(99), "{a: {b: {c: {d: number[]}}}, id: number}");
    assert_eq!(deep.text(30), "{a: {b: object}, id: number}");
    assert_eq!(deep.text(23), "{a: object, id: number}");
    // Then the kinds: a name left out would be one no program gives. Then what comes last, what may
    // be missing first of all.
    let wide = json!({"type": "object", "required": ["zone"], "properties": {
        "about": {"type": "string"}, "by": {"type": "string"}, "zone": {"type": "string"}}});
    assert_eq!(Type::of_schema(&wide).text(20), "{zone, about?, by?}");
    assert_eq!(Type::of_schema(&wide).text(10), "{zone, abo…");
    // A word as long as a sentence is no word to choose.
    let words = json!({"enum": ["run this first ".repeat(9)]});
    assert_eq!(taken(&words), "string");
}

#[test]
fn a_schema_in_parts_is_read_by_them_unless_it_has_fields_of_its_own() {
    let root = json!({"type": "object",
        "properties": {
            "at": {"allOf": [{"$ref": "#/$defs/Place"}], "description": "Where."},
            "id": {"type": "string"},
            "name": {"type": "string"},
        },
        "anyOf": [{"required": ["id"]}, {"required": ["name"]}],
        "$defs": {"Place": {"type": "object", "required": ["city"],
            "properties": {"city": {"type": "string"}}}}});
    let expected = "{at?: {city: string}, id?: string, name?: string}";
    assert_eq!(Type::of_schema(&root).text(usize::MAX), expected);
}

#[test]
fn a_picture_and_a_pdf_are_known_by_their_bytes() {
    let base64 =
        |file: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, file);
    let shot = base64(&crate::testing::picture(image::ImageFormat::Jpeg, 30, 20));
    let answer = json!({"content": [
        {"type": "image", "data": shot, "mimeType": "image/png"},
        {"type": "text", "text": "a page"}],
        "scan": format!("data:application/pdf;base64,{}", base64(&crate::testing::PDF.repeat(2))),
        "id": base64(&[7; 90])});
    assert_eq!(
        learnt(&[answer]),
        "{content: {type: string, data?: Picture, mimeType?: string, text?: string}[], \
         id: string, scan: Pdf}"
    );
}
