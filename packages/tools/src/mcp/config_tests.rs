use serde_json::{Value, json};

use super::*;

/// How many servers were accepted: `Server` has no `Debug`, so its values are never printed.
fn one(server: Value, explicit: bool) -> Result<usize, &'static str> {
    many(vec![server], explicit)
}

fn many(servers: Vec<Value>, explicit: bool) -> Result<usize, &'static str> {
    parse(servers, explicit).map(|servers| servers.len())
}

fn stdio(name: &str) -> Value {
    json!({"type":"stdio","name":name,"command":"/bin/sh","args":["server.sh"],
        "env":[{"name":"TOKEN","value":"x"}]})
}

#[test]
fn v1_may_leave_the_transport_out_and_v2_must_say_stdio() {
    let untyped = json!({"name":"a","command":"/bin/sh"});
    assert_eq!(one(untyped.clone(), false).unwrap(), 1);
    assert_eq!(
        one(untyped, true),
        Err("only stdio MCP servers are supported")
    );
    assert_eq!(one(stdio("a"), true).unwrap(), 1);
    assert_eq!(one(stdio("a"), false).unwrap(), 1);
}

#[test]
fn remote_transports_are_refused_on_both_versions() {
    for explicit in [false, true] {
        for kind in ["http", "sse", "stdio2"] {
            let server =
                json!({"type":kind,"name":"a","url":"https://example.invalid","headers":[]});
            assert_eq!(
                one(server, explicit),
                Err("only stdio MCP servers are supported")
            );
        }
    }
}

#[test]
fn names_must_be_present_short_printable_and_unique() {
    for name in ["", "   ", "a\nb", &"n".repeat(129)] {
        let refused = one(stdio(name), true);
        assert_eq!(
            refused,
            Err("MCP server names must be nonempty and unique"),
            "{name:?}"
        );
    }
    assert_eq!(
        many(vec![stdio("a"), stdio("a")], true),
        Err("MCP server names must be nonempty and unique")
    );
    assert_eq!(many(vec![stdio("a"), stdio("b")], true).unwrap(), 2);
}

#[test]
fn a_command_that_could_be_read_as_an_option_or_carries_nul_is_refused() {
    for (command, args) in [
        ("", json!([])),
        ("  ", json!([])),
        ("-c", json!([])),
        ("/bin/s\u{0}h", json!([])),
        ("/bin/sh", json!(["ok", "bad\u{0}"])),
    ] {
        let server = json!({"type":"stdio","name":"a","command":command,"args":args});
        assert_eq!(
            one(server, true),
            Err("invalid MCP command or arguments"),
            "{command:?}"
        );
    }
}

#[test]
fn environment_names_must_be_valid_and_unique_and_values_free_of_nul() {
    for env in [
        json!([{"name":"","value":"x"}]),
        json!([{"name":"A=B","value":"x"}]),
        json!([{"name":"A\u{0}","value":"x"}]),
        json!([{"name":"A","value":"x\u{0}"}]),
        json!([{"name":"A","value":"x"},{"name":"A","value":"y"}]),
    ] {
        let server = json!({"type":"stdio","name":"a","command":"/bin/sh","env":env});
        let refused = one(server, true);
        assert_eq!(
            refused,
            Err("MCP environment variable names must be valid and unique")
        );
    }
    let many: Vec<Value> = (0..33)
        .map(|n| json!({"name":format!("V{n}"),"value":"x"}))
        .collect();
    let server = json!({"type":"stdio","name":"a","command":"/bin/sh","env":many});
    assert!(one(server, true).is_err());
}

#[test]
fn the_configuration_is_bounded_in_count_and_size() {
    let seventeen: Vec<Value> = (0..17).map(|n| stdio(&format!("s{n}"))).collect();
    assert_eq!(
        many(seventeen, true),
        Err("at most 16 stdio MCP servers can be configured")
    );
    let long = "x".repeat(200 * 1024);
    let big = |name: &str| json!({"type":"stdio","name":name,"command":"/bin/sh","args":[long]});
    assert_eq!(
        many(vec![big("a"), big("b")], true),
        Err("MCP configuration is too large")
    );
}

#[test]
fn malformed_entries_are_refused_without_echoing_them() {
    for server in [
        json!("not an object"),
        json!({"type":"stdio","name":"a"}),
        json!({"type":"stdio","name":"a","command":"/bin/sh","args":"one string"}),
        json!({"type":"stdio","name":"a","command":"/bin/sh","env":[{"name":"A"}]}),
        json!({"type":"stdio","name":"a","command":"/bin/sh","env":{"A":"secret-value"}}),
    ] {
        let refused = one(server, true).unwrap_err();
        assert!(!refused.contains("secret"), "{refused}");
    }
}
