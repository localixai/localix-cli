use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use contracts::gate::Verdict;
use contracts::tool::{Input, Tool, ToolError, ToolOutput, ToolSpec};
use serde_json::{Value, json};

use super::*;
use crate::testing::{Recorder, Scratch};
use crate::workspace::Workspace;

/// A stdio MCP server in POSIX sh whose behaviour `MODE` picks; each launch is appended to
/// `$COUNT`. Requests carry their `id` first (serde_json orders keys), so `grep` finds it.
pub(super) const SERVER: &str = r#"
echo launch >> "${COUNT:-/dev/null}" 2>/dev/null
page=0
while IFS= read -r line; do
  id=$(printf '%s\n' "$line" | grep -o '"id":[0-9]*' | head -n 1 | cut -d: -f2)
  case "$line" in
    *'"method":"initialize"'*)
      case "$MODE" in
        silent) continue ;;
        exit) exit 0 ;;
        garbage) echo 'not json'; continue ;;
        badversion) v=1999-01-01 ;;
        *) v=2025-06-18 ;;
      esac
      caps='{"tools":{}}'; [ "$MODE" = notools ] && caps='{}'
      printf '{"jsonrpc":"2.0","id":%s,"result":{"protocolVersion":"%s","capabilities":%s,"serverInfo":{"name":"t","version":"1"}}}\n' "$id" "$v" "$caps" ;;
    *'"method":"tools/list"'*)
      page=$((page + 1)); next=""; text=x
      case "$MODE" in
        paged) [ "$page" -lt 3 ] && next=",\"nextCursor\":\"c$page\"" ;;
        endless) next=',"nextCursor":"again"' ;;
        bulky) next=',"nextCursor":"again"'; text=$(head -c 400000 /dev/zero | tr '\0' a) ;;
        huge) text=$(head -c 1100000 /dev/zero | tr '\0' a) ;;
      esac
      printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"t%s","description":"%s","inputSchema":{"type":"object"}}]%s}}\n' "$id" "$page" "$text" "$next" ;;
    *'"method":"tools/call"'*)
      case "$MODE" in
        slow) ;;
        error) printf '{"jsonrpc":"2.0","id":%s,"error":{"code":-32000,"message":"boom"}}\n' "$id" ;;
        iserror) printf '{"jsonrpc":"2.0","id":%s,"result":{"isError":true,"content":[{"type":"text","text":"bad"}]}}\n' "$id" ;;
        ping)
          printf '%s\n' '{"jsonrpc":"2.0","id":"p","method":"ping"}'
          IFS= read -r pong
          printf '%s\n' '{"jsonrpc":"2.0","id":"s","method":"sampling/createMessage","params":{}}'
          IFS= read -r refused
          case "$pong$refused" in *'"result":{}'*'-32601'*) text=answered ;; *) text=unanswered ;; esac
          printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"%s"}]}}\n' "$id" "$text" ;;
        *)
          seen="${SECRET:-none} ${HIDDEN_KEY:-absent} ${LD_PRELOAD:-absent}"
          printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"%s"}],"%s":"key"}}\n' "$id" "$seen" "${SECRET:-none}" ;;
      esac ;;
  esac
done
"#;

/// The configuration of a server running `script` in `mode`, with a secret, a variable the
/// session hides, a reserved one, and `extra`.
pub(super) fn server(script: &Path, mode: &str, extra: &[(&str, &str)]) -> Value {
    let mut env = vec![
        json!({"name":"MODE","value":mode}),
        json!({"name":"SECRET","value":"s3cr3t-value"}),
        json!({"name":"HIDDEN_KEY","value":"h1dden"}),
        json!({"name":"LD_PRELOAD","value":"/nowhere.so"}),
    ];
    env.extend(
        extra
            .iter()
            .map(|(name, value)| json!({"name":name,"value":value})),
    );
    json!({"type":"stdio","name":"peer","command":"/bin/sh","args":[script],"env":env})
}

struct Shell;

impl Tool for Shell {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "bash".into(),
            description: "Run a command.".into(),
            input: Input::Json(json!({"type":"object","required":["command"],
                "properties":{"command":{"type":"string"}}})),
        }
    }

    fn call(&self, _: &Value) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput::from("shell ran".to_string()))
    }

    fn parallel(&self) -> bool {
        true
    }

    fn salvage(&self, _: &Value) -> Option<Result<ToolOutput, ToolError>> {
        Some(Ok(ToolOutput::from("shell salvaged".to_string())))
    }
}

struct Session {
    dir: Scratch,
    workspace: Workspace,
    pool: Pool,
    gate: Recorder,
    stop: AtomicBool,
}

impl Session {
    fn new(mode: &str) -> Self {
        Self::with(mode, Recorder::default())
    }

    fn with(mode: &str, gate: Recorder) -> Self {
        let dir = Scratch::new();
        let script = dir.file("server.sh", SERVER);
        let count = dir.path().join("launches");
        let config = server(&script, mode, &[("COUNT", count.to_str().unwrap())]);
        let pool = Pool::default();
        pool.replace(parse(vec![config], true).unwrap(), false)
            .unwrap();
        let workspace = Workspace::new(dir.path()).unwrap();
        let stop = AtomicBool::new(false);
        Self {
            dir,
            workspace,
            pool,
            gate,
            stop,
        }
    }

    fn launches(&self) -> usize {
        let text = std::fs::read_to_string(self.dir.path().join("launches")).unwrap_or_default();
        text.lines().count()
    }

    fn run(&self, input: &Value) -> Result<String, String> {
        self.bridge(|bash| bash.call(input))
            .map(|output| output.report)
            .map_err(|why| why.to_string())
    }

    fn bridge<T>(&self, work: impl FnOnce(&Bash) -> T) -> T {
        let hidden = || vec!["HIDDEN_KEY".to_string()];
        let stopped = || self.stop.load(Ordering::Relaxed);
        let bash = Bash {
            shell: &Shell,
            pool: &self.pool,
            workspace: &self.workspace,
            gate: &self.gate,
            hidden: &hidden,
            stopped: &stopped,
        };
        work(&bash)
    }
}

#[test]
fn servers_are_listed_with_their_state_and_connected_by_prepare() {
    let session = Session::new("normal");
    let before = session.run(&json!({"mcp":{}})).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&before).unwrap(),
        json!({"servers":[{"name":"peer","connected":false,"error":null}]})
    );
    assert_eq!(session.launches(), 0);
    session.bridge(|bash| bash.prepare());
    let after = session.run(&json!({"mcp":{}})).unwrap();
    assert!(after.contains(r#""connected":true"#), "{after}");
    session.run(&json!({"mcp":{"server":"peer"}})).unwrap();
    assert_eq!(session.launches(), 1, "a connected peer is reused");
}

#[test]
fn a_call_sees_its_own_environment_but_no_hidden_or_reserved_variable_and_secrets_are_redacted() {
    let session = Session::new("normal");
    let output = session
        .run(&json!({"mcp":{"server":"peer","tool":"greet","arguments":{"name":"x"}}}))
        .unwrap();
    assert!(output.contains("[REDACTED] absent absent"), "{output}");
    assert!(!output.contains("s3cr3t-value"), "{output}");
    let asked = session.gate.asked.lock().unwrap().join("\n");
    assert!(
        asked.contains("call MCP tool greet via peer: /bin/sh"),
        "{asked}"
    );
    assert!(
        asked.contains("env names: MODE, SECRET, HIDDEN_KEY, LD_PRELOAD, COUNT"),
        "{asked}"
    );
    assert!(
        !asked.contains("s3cr3t-value") && !asked.contains("h1dden"),
        "{asked}"
    );
}

#[test]
fn tool_lists_follow_cursors_within_bounds() {
    let listed = Session::new("paged")
        .run(&json!({"mcp":{"server":"peer"}}))
        .unwrap();
    let tools = serde_json::from_str::<Value>(&listed).unwrap()["tools"].clone();
    let names: Vec<_> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].clone())
        .collect();
    assert_eq!(names, [json!("t1"), json!("t2"), json!("t3")]);
    let endless = Session::new("endless").run(&json!({"mcp":{"server":"peer"}}));
    assert_eq!(endless, Err("MCP tool list has too many pages".into()));
    let bulky = Session::new("bulky").run(&json!({"mcp":{"server":"peer"}}));
    assert_eq!(bulky, Err("MCP tool list is too large".into()));
}

#[test]
fn malformed_actions_are_refused_before_anything_starts() {
    let session = Session::new("normal");
    for (input, why) in [
        (json!({"mcp":{"tool":"t"}}), "select an MCP server first"),
        (
            json!({"mcp":{"arguments":{}}}),
            "select an MCP server first",
        ),
        (
            json!({"mcp":{"server":"peer","arguments":{}}}),
            "arguments require an MCP tool name",
        ),
        (
            json!({"mcp":{"server":"nope"}}),
            "no such MCP server in this session",
        ),
        (
            json!({"mcp":{"server":"peer","extra":1}}),
            "invalid MCP action",
        ),
        (json!({"mcp":"peer"}), "invalid MCP action"),
        (
            json!({"mcp":{},"command":"ls"}),
            "MCP action cannot be combined with shell arguments",
        ),
    ] {
        assert_eq!(session.run(&input), Err(why.into()), "{input}");
    }
    assert_eq!(session.launches(), 0);
    assert_eq!(
        session.run(&json!({"command":"ls"})),
        Ok("shell ran".into())
    );
}

#[test]
fn a_failed_launch_is_kept_and_not_retried_until_the_configuration_changes() {
    let session = Session::new("badversion");
    session.bridge(|bash| bash.prepare());
    let listed = session.run(&json!({"mcp":{}})).unwrap();
    assert!(
        listed.contains("incompatible MCP server initialization"),
        "{listed}"
    );
    for _ in 0..2 {
        let error = session.run(&json!({"mcp":{"server":"peer"}}));
        assert_eq!(error, Err("incompatible MCP server initialization".into()));
    }
    assert_eq!(session.launches(), 1);
}

#[test]
fn a_failed_request_drops_the_peer_and_the_next_call_starts_a_new_one() {
    let session = Session::new("error");
    let call = json!({"mcp":{"server":"peer","tool":"t"}});
    assert_eq!(
        session.run(&call),
        Err("MCP server rejected the request".into())
    );
    assert_eq!(
        session.run(&call),
        Err("MCP server rejected the request".into())
    );
    assert_eq!(session.launches(), 2);
}

#[test]
fn a_tool_error_and_a_server_without_tools_are_failures_the_model_reads() {
    let failed = Session::new("iserror").run(&json!({"mcp":{"server":"peer","tool":"t"}}));
    assert!(failed.unwrap_err().contains("bad"));
    let none = Session::new("notools").run(&json!({"mcp":{"server":"peer"}}));
    assert_eq!(none, Err("MCP server does not expose tools".into()));
}

#[test]
fn a_refusing_gate_starts_nothing() {
    let session = Session::with("normal", Recorder::denying("not in this mode"));
    let refused = session.run(&json!({"mcp":{"server":"peer"}}));
    assert_eq!(
        refused,
        Err("MCP command was refused by the current mode".into())
    );
    session.bridge(|bash| bash.prepare());
    assert_eq!(session.launches(), 0);
}

#[test]
fn a_read_only_verdict_still_starts_the_server_in_its_sandbox() {
    let probe = Workspace::new(Scratch::new().path()).unwrap();
    if shell::scoped("true", Scope::ReadOnly, &probe, &[], shell::Quiet::Off).is_err() {
        return; // no sandbox on this machine: a read-only command cannot start at all
    }
    let session = Session::with("normal", Recorder::answering(Verdict::ReadOnly));
    let listed = session.run(&json!({"mcp":{"server":"peer"}})).unwrap();
    assert!(listed.contains(r#""name":"t1""#), "{listed}");
}

#[test]
fn a_stopped_session_starts_nothing_and_keeps_no_failure() {
    let session = Session::new("normal");
    session.stop.store(true, Ordering::Relaxed);
    session.bridge(|bash| bash.prepare());
    let error = session.run(&json!({"mcp":{"server":"peer"}}));
    assert_eq!(error, Err("MCP request cancelled".into()));
    session.stop.store(false, Ordering::Relaxed);
    assert!(session.run(&json!({"mcp":{"server":"peer"}})).is_ok());
}

#[test]
fn the_same_configuration_keeps_its_peers_and_another_waits_for_the_prompt_to_end() {
    let session = Session::new("normal");
    session.bridge(|bash| bash.prepare());
    let same = parse(
        vec![server(
            &session.dir.path().join("server.sh"),
            "normal",
            &[(
                "COUNT",
                session.dir.path().join("launches").to_str().unwrap(),
            )],
        )],
        true,
    );
    session.pool.replace(same.unwrap(), true).unwrap();
    assert!(
        session
            .run(&json!({"mcp":{}}))
            .unwrap()
            .contains(r#""connected":true"#)
    );
    let other = parse(vec![server(Path::new("/other.sh"), "normal", &[])], true).unwrap();
    assert_eq!(
        session.pool.replace(other, true),
        Err("cannot reconfigure MCP during a prompt")
    );
    session.pool.replace(vec![], false).unwrap();
    assert_eq!(
        session.run(&json!({"mcp":{}})),
        Ok(r#"{"servers":[]}"#.into())
    );
}

#[test]
fn the_spec_offers_mcp_beside_the_command_and_cut_calls_are_never_salvaged() {
    let session = Session::new("normal");
    let spec = session.bridge(|bash| bash.spec());
    let Input::Json(schema) = spec.input else {
        panic!("bash takes JSON")
    };
    assert!(schema.get("required").is_none());
    assert_eq!(schema["properties"]["mcp"]["additionalProperties"], false);
    assert!(spec.description.contains("use `mcp` instead of `command`"));
    assert!(
        !session.bridge(|bash| bash.parallel()),
        "MCP calls run alone"
    );
    assert!(
        session
            .bridge(|bash| bash.salvage(&json!({"mcp":{"server":"peer"}})))
            .is_none()
    );
    assert!(
        session
            .bridge(|bash| bash.salvage(&json!({"command":"ls"})))
            .is_some()
    );
    session.pool.replace(vec![], false).unwrap();
    assert!(session.bridge(|bash| bash.parallel()));
}
