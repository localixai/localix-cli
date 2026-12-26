use serde_json::json;

use super::*;
use crate::testing::Scratch;

fn shop() -> Known {
    let mut known = Known::default();
    known.listed(&[
        json!({"name": "list-orders", "description": "The orders,\n a page of them.",
            "inputSchema": {"type": "object", "properties": {"page": {"type": "integer"}}},
            "annotations": {"readOnlyHint": true}}),
        json!({"name": "get_order", "inputSchema": {"type": "object", "required": ["id"],
            "properties": {"id": {"type": "string", "description": "As `list-orders` gives it."}}},
            "outputSchema": {"type": "object", "properties": {"id": {"type": "string"}}}}),
        json!({"name": "ping", "inputSchema": {"type": "object", "properties": {}}}),
    ]);
    known
}

#[test]
fn a_tool_is_told_as_the_function_a_program_calls() {
    let mut known = shop();
    assert_eq!(
        known.told("shop", usize::MAX),
        "shop.list_orders({page?: number}) // The orders, a page of them.\n\
         shop.get_order({id: string}): {id?: string}\n\
         shop.ping()\n"
    );
    // What a tool was seen to give is told from then on, unless the server says it itself.
    assert!(known.learn("list-orders", Type::of(&json!(["o1"]))));
    assert!(known.learn("get_order", Type::of(&json!({"id": "o1", "paid": true}))));
    assert!(
        !known.learn("list-orders", Type::of(&json!(["o2"]))),
        "nothing new"
    );
    assert_eq!(
        known.told("shop", usize::MAX),
        "shop.list_orders({page?: number}): string[] // The orders, a page of them.\n\
         shop.get_order({id: string}): {id?: string}\n\
         shop.ping()\n"
    );
}

#[test]
fn with_little_room_the_tools_that_were_used_are_told_and_the_rest_named() {
    let mut known = shop();
    known.learn("get_order", Type::of(&json!({"id": "o1"})));
    let told = known.told("shop", 68);
    assert_eq!(
        told,
        "shop.get_order({id: string}): {id?: string}\n\
         shop also has list_orders, ping: `types(\"shop.list_orders\")` says what one takes, \
         `types(\"shop\")` gives a line for each.\n"
    );
    // More names than fit are counted.
    let told = known.told("shop", 47);
    assert!(
        told.contains("shop also has list_orders and 1 more: "),
        "{told}"
    );
}

#[test]
fn a_name_a_program_can_write_finds_the_tool_and_a_tool_no_longer_listed_is_forgotten() {
    let mut known = shop();
    known.learn("ping", Type::Null);
    for name in ["list-orders", "list_orders"] {
        assert_eq!(known.tool(name).unwrap(), "list-orders");
    }
    assert_eq!(known.tool("orders"), None);
    let list = known.tools.clone();
    assert!(!known.listed(&list), "the same list changes nothing");
    assert!(known.listed(&list[..2]));
    assert_eq!(known.tool("ping"), None);
    assert!(known.gives.is_empty());
}

#[test]
fn one_tool_is_explained_whole() {
    let said = shop().explained("shop", "get_order").unwrap();
    assert!(said.starts_with("shop.get_order({id: string})"), "{said}");
    assert!(said.contains("As `list-orders` gives it."), "{said}");
    assert_eq!(shop().explained("shop", "nope"), None);
}

#[test]
fn what_is_known_is_kept_for_the_next_session_and_a_spoiled_file_is_nothing_known() {
    let dir = Scratch::new();
    let path = dir.path().join("mcp/shop.json");
    assert!(Known::read(&path).tools.is_empty(), "nothing kept yet");
    let mut known = shop();
    known.learn("ping", Type::of(&json!({"ok": true})));
    known.clone().keep(&path).unwrap();
    let read = Known::read(&path);
    assert_eq!(
        read.told("shop", usize::MAX),
        known.told("shop", usize::MAX)
    );
    fs::write(&path, "{\"tools\": 1").unwrap();
    assert!(Known::read(&path).tools.is_empty());
}

#[test]
fn the_files_kept_do_not_grow_without_end() {
    let dir = Scratch::new();
    for n in 0..FILES + 5 {
        let path = dir.path().join(format!("{n}.json"));
        shop().keep(&path).unwrap();
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(1000 - n as u64);
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(past).unwrap();
    }
    shop().keep(&dir.path().join("last.json")).unwrap();
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), FILES);
    assert!(!dir.path().join("0.json").exists() && dir.path().join("last.json").exists());
}

#[test]
fn two_tools_one_identifier_would_name_are_told_apart() {
    let mut known = Known::default();
    let tool = |name: &str| json!({"name": name, "inputSchema": {"properties": {}}});
    known.listed(&[tool("get-order"), tool("get.order")]);
    let told = known.told("shop", usize::MAX);
    assert_eq!(told, "shop.get_order()\nshop[\"get.order\"]()\n");
    assert_eq!(known.tool("get_order"), Some("get-order"));
    assert_eq!(known.tool("get.order"), Some("get.order"));
}

#[test]
fn what_two_sessions_learnt_at_once_is_kept_of_both() {
    let folder = Scratch::new();
    let path = folder.path().join("shop.json");
    let (mut one, mut other) = (shop(), shop());
    one.learn("ping", Type::of(&json!({"up": true})));
    other.learn("list-orders", Type::of(&json!(["o1"])));
    one.keep(&path).unwrap();
    other.keep(&path).unwrap();
    let kept = Known::read(&path).told("shop", usize::MAX);
    assert!(kept.contains("shop.ping(): {up: boolean}"), "{kept}");
    assert!(
        kept.contains("list_orders({page?: number}): string[]"),
        "{kept}"
    );
}

#[test]
fn a_tool_reads_when_its_server_says_so_and_in_the_next_session_too() {
    let folder = Scratch::new();
    let path = folder.path().join("mcp/shop.json");
    let mut known = Known::default();
    let says =
        |name: &str, hint: Value| json!({"name": name, "annotations": {"readOnlyHint": hint}});
    let plain = json!({"name": "plain"});
    known.listed(&[says("get", true.into()), says("take", false.into()), plain]);
    known.keep(&path).unwrap();
    let known = Known::read(&path);
    let reads = ["get", "take", "plain", "none"].map(|tool| known.reads(tool));
    assert_eq!(reads, [true, false, false, false]);
}

#[test]
fn a_server_whose_address_has_an_id_of_its_own_each_time_is_the_same_one() {
    let at = |name: &str, address: &str| {
        let server = json!({"name": name, "type": "http", "url": address, "headers": []});
        let server = crate::mcp::parse(vec![server], true).unwrap().remove(0);
        file(&server, "shop")
    };
    let one = at("shop", "http://127.0.0.1:52341/new-4f1d9bb0e27c55aa/mcp");
    assert_eq!(
        one,
        at("shop", "http://127.0.0.1:49152/new-90c3e1a27bd04f61/mcp")
    );
    assert_ne!(
        one,
        at("shop", "http://127.0.0.1:52341/new-4f1d9bb0e27c55aa/other")
    );
    assert_ne!(
        one,
        at("other", "http://127.0.0.1:52341/new-4f1d9bb0e27c55aa/mcp")
    );
    assert_ne!(
        at("shop", "https://a.example/mcp"),
        at("shop", "https://b.example/mcp")
    );
}
