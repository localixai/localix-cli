//! The calls of a reply, as the agent takes them: each with an id of its own and the name its tool
//! has, a patch's text taken out of its one argument. The hosts of chat completions differ in how
//! they say a call, and one read wrong costs a turn, or the task.

use contracts::chat::{Completion, Ending, ToolCall};
use contracts::tool::{Input, ToolSpec};
use serde_json::Value;

/// How some models name a function: under the namespace their training put the tools in.
const NAMESPACE: &str = "functions.";

/// A call as a message holds it. One with no id is a call too: left out, the reply would read as
/// an answer and end the task. Arguments that are not JSON stay as their text: the agent tells the
/// model they were incomplete instead of running the tool with none.
pub(crate) fn read_call(call: &Value) -> Option<ToolCall> {
    let function = call.get("function")?;
    let raw = function["arguments"].as_str().unwrap_or("{}");
    Some(ToolCall {
        id: call["id"].as_str().unwrap_or_default().to_string(),
        name: function.get("name")?.as_str()?.to_string(),
        arguments: provider_kit::arguments::read(raw),
    })
}

/// A reply's calls as the agent takes them, the reply to a conversation of `len` messages. The
/// last of a reply the output limit cut off keeps what it wrote when its tool takes text
/// (`apply_patch` writes the files that are whole, B7); any other stays the raw text it is, and is
/// not run.
pub(crate) fn arrived(mut completion: Completion, tools: &[ToolSpec], len: usize) -> Completion {
    let mut ids: Vec<String> = Vec::with_capacity(completion.calls.len());
    for (at, call) in completion.calls.iter_mut().enumerate() {
        if call.id.is_empty() || ids.contains(&call.id) {
            call.id = format!("call_{len}_{at}");
        }
        ids.push(call.id.clone());
        if let Some(spec) = named(&call.name, tools) {
            call.name.clone_from(&spec.name);
        }
    }
    if completion.ending == Ending::Cut
        && let Some(call) = completion.calls.last_mut()
        && let Value::String(raw) = &call.arguments
        && (tools.iter()).any(|spec| spec.name == call.name && matches!(spec.input, Input::Text(_)))
        && let Some(closed) = provider_kit::cut::closed(raw)
    {
        call.arguments = closed;
    }
    completion.calls = (completion.calls.into_iter())
        .map(|call| incoming(call, tools))
        .collect();
    completion
}

/// The tool `name` can only mean: its own name, in any case, with or without the namespace.
fn named<'t>(name: &str, tools: &'t [ToolSpec]) -> Option<&'t ToolSpec> {
    let bare = name.strip_prefix(NAMESPACE).unwrap_or(name);
    (tools.iter().find(|spec| spec.name == name))
        .or_else(|| (tools.iter()).find(|spec| spec.name.eq_ignore_ascii_case(bare)))
}

/// A call the model made, as the agent takes it: a patch's text taken out of its one argument.
fn incoming(mut call: ToolCall, tools: &[ToolSpec]) -> ToolCall {
    if let Some(spec) = tools.iter().find(|spec| spec.name == call.name) {
        call.arguments = spec.input.from_function(call.arguments);
    }
    call
}
