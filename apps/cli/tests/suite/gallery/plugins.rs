//! A plugin's MCP server as a task uses it: the servers listed, one's tools listed, a tool called,
//! and a call it answers with an error.

use serde_json::json;

use super::{LONG, Scene};
use crate::common::model::{Model, Reply};
use crate::common::term::{Term, key};
use crate::suite::aps::kit::{Lab, connect, lookup};

#[test]
#[ignore = "the gallery: scripts/gallery"]
fn plugins() {
    let mut scene = Scene::new("plugins");
    let lab = Lab::new();
    let plugin = lab.plugin("weather-tools");
    let server = lab.server("weather");
    plugin.servers(&[("weather", &server)]);
    let model = Model::start(vec![
        Reply::call("bash", json!({"mcp": {}})),
        connect("weather"),
        lookup("weather"),
        lookup("no-such-server"),
        Reply::call("bash", json!({"command": "echo done"})),
        Reply::done("It is sunny."),
    ]);
    let mut term = Term::start(&model, &["-y", "--plugin-dir", plugin.path()]);
    term.type_text("what is the weather?").press(key::ENTER);
    term.wait_for("Worked for", LONG);
    scene.shot(&term, "mcp-calls");
}
