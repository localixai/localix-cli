//! The client the official MCP conformance suite runs (`conformance/mcp`, run by
//! `scripts/checks/mcp.sh`): the session's `bash` MCP action, called as a model calls it, on the
//! one server the suite starts. The suite passes that server's URL as the last argument and names
//! its scenario in `MCP_CONFORMANCE_SCENARIO`. What this client does comes from the scenario, as
//! the suite's own reference client does; nothing in llx's MCP client knows of the suite.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use contracts::gate::Open;
use contracts::tool::{Input, Tool, ToolError, ToolOutput, ToolSpec};
use contracts::web::Web;
use serde_json::{Value, json};
use tools::mcp::{Bash, Pool, parse};
use tools::workspace::Workspace;

/// The server's name in the session: the action names it as a model would.
const SERVER: &str = "suite";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            // The suite keeps the client's standard error beside each scenario's checks.
            let _ = writeln!(std::io::stderr(), "mcp-conformance: {why}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let usage = "usage: MCP_CONFORMANCE_SCENARIO=<scenario> mcp_conformance <server-url>";
    let url = std::env::args().nth(1).ok_or(usage)?;
    let scenario = std::env::var("MCP_CONFORMANCE_SCENARIO").map_err(|_unset| usage)?;
    // The server as an editor hands it over in an ACP session (`mcpServers`), parsed the same way.
    let server = json!({"type":"http","name":SERVER,"url":url,"headers":[]});
    let pool = Pool::default();
    pool.replace(parse(vec![server], true)?, false)?;
    let here = std::env::current_dir().map_err(|error| error.to_string())?;
    let workspace = Workspace::new(here).map_err(|error| error.to_string())?;
    let hidden = Vec::new;
    let stopped = || false;
    // The network as the app reaches it: the provider kit's client, through the web port.
    let web: Arc<dyn Web> = Arc::new(llx::web::Mcp::new());
    let bash = Bash {
        shell: &NoShell,
        pool: &pool,
        workspace: &workspace,
        gate: &Open,
        web: &web,
        hidden: &hidden,
        stopped: &stopped,
    };
    match scenario.as_str() {
        // The handshake alone: the server offers no tools, so llx asks it for none.
        "initialize" => connected(&bash),
        // The server's one tool adds the numbers: what comes back must be their sum.
        "tools_call" => {
            let result = call(&bash, "add_numbers", &json!({"a":2,"b":3}))?;
            let sum = |item: &Value| item["text"].as_str().is_some_and(|text| text.contains('5'));
            let result = serde_json::from_str::<Value>(&result).unwrap_or_default();
            match result["content"].as_array() {
                Some(content) if content.iter().any(sum) => Ok(()),
                Some(_) | None => Err(format!("no sum in the tool's result: {result}")),
            }
        }
        // Connects, lists the tools and calls the first, as the suite's reference client does.
        "sse-retry" => basic(&bash),
        _ if scenario.starts_with("auth/") => basic(&bash),
        // A tool whose schema names a URI: listed, never fetched (SEP-2106).
        "json-schema-ref-no-deref" => tools(&bash).map(drop),
        // The tool that asks the client a question with defaults; the person accepts them.
        "elicitation-sep1034-client-defaults" => {
            call(&bash, "test_client_elicitation_defaults", &json!({})).map(drop)
        }
        _ => Err(format!("no flow for the scenario {scenario}")),
    }
}

/// The server's tools listed, then the first called with the numbers the suite's tools add.
fn basic(bash: &Bash<'_>) -> Result<(), String> {
    let listed = tools(bash)?;
    let first = (listed.first()).and_then(|tool| tool.get("name")?.as_str());
    match first {
        Some(name) => call(bash, name, &json!({"a":2,"b":3})).map(drop),
        None => Ok(()),
    }
}

/// The server started and its handshake made: asked for its tools (which a server that offers none
/// is not, and the use is refused), then listed with the session's servers, connected and with no
/// error kept.
fn connected(bash: &Bash<'_>) -> Result<(), String> {
    let _offered = act(bash, &json!({"server":SERVER}));
    let report = act(bash, &json!({}))?;
    let servers = serde_json::from_str::<Value>(&report).unwrap_or_default();
    let ours = |server: &&Value| server["name"] == SERVER;
    match servers["servers"]
        .as_array()
        .and_then(|all| all.iter().find(ours))
    {
        Some(server) if server["connected"] == true && server["error"].is_null() => Ok(()),
        Some(_) | None => Err(format!("not connected: {report}")),
    }
}

fn tools(bash: &Bash<'_>) -> Result<Vec<Value>, String> {
    let report = act(bash, &json!({"server":SERVER}))?;
    let mut listed = serde_json::from_str::<Value>(&report).unwrap_or_default();
    match listed.get_mut("tools").map(Value::take) {
        Some(Value::Array(tools)) => Ok(tools),
        _ => Err(format!("the tools' listing has no list: {report}")),
    }
}

fn call(bash: &Bash<'_>, tool: &str, arguments: &Value) -> Result<String, String> {
    act(
        bash,
        &json!({"server":SERVER,"tool":tool,"arguments":arguments}),
    )
}

/// One call of the `bash` tool's MCP action, its report as the model would read it.
fn act(bash: &Bash<'_>, action: &Value) -> Result<String, String> {
    match bash.call(&json!({ "mcp": action })) {
        Ok(output) => Ok(output.report),
        Err(ToolError::Failed(why) | ToolError::Fatal(why)) => Err(why),
    }
}

/// The shell the action stands beside: the suite's scenarios run no command.
struct NoShell;

impl Tool for NoShell {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "bash".into(),
            description: "Runs no command.".into(),
            input: Input::Json(json!({"type":"object"})),
        }
    }

    fn call(&self, _input: &Value) -> Result<ToolOutput, ToolError> {
        Err(ToolError::Failed(
            "the conformance client runs no command".into(),
        ))
    }
}
