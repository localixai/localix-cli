//! A request as the Responses API takes it: the conversation as input items, the tools, the
//! level, and the prompt cache's key.

use std::borrow::Cow;

use contracts::catalog::{Effort, ModelEntry, Pdf, Selection};
use contracts::chat::{Calling, Message, Request};
use serde_json::{Value, json};

use super::offer::{Offer, picture};

/// The request body for `request`, its tools offered as `offer` says, the prompt cache keyed by
/// `name` ([`super::route::name`]).
pub(super) fn body(selection: &Selection, request: Request, offer: &Offer, name: &str) -> Value {
    let input: Vec<Value> = (request.conversation.iter())
        .flat_map(|message| items(message, selection.model(), offer))
        .collect();
    let mut body = json!({
        "model": selection.model().id,
        "store": false,
        "stream": true,
        "include": [],
        "prompt_cache_key": name,
    });
    // Moved, not copied: `json!` of a value serializes a second tree of it.
    body["input"] = Value::Array(input);
    // Off is said: a request without the field reasons at the backend's own default.
    if !selection.model().efforts.is_empty() {
        let effort = selection.effort();
        body["reasoning"] = json!({"effort": effort.wire_name()});
        // Its summary in words, for the person to read while it thinks.
        if effort != Effort::Off {
            body["reasoning"]["summary"] = json!("auto");
        }
        // The reasoning comes back sealed, to be sent with the next request (`items`).
        body["include"] = json!(["reasoning.encrypted_content"]);
    }
    if !request.tools.is_empty() {
        body["tools"] = request.tools.iter().map(|spec| offer.tool(spec)).collect();
        body["tool_choice"] = match request.calling {
            Calling::Any => json!("auto"),
            Calling::Nothing => json!("none"),
            Calling::Only(name) => json!({"type": "function", "name": name}),
        };
        // Several calls in one turn: independent reads and searches cost one turn, not many. The
        // agent runs together only the calls whose tools allow it, the rest in order.
        body["parallel_tool_calls"] = json!(true);
    }
    body
}

/// A message as the Responses API's input items, for `model`: a reasoning another model sealed
/// (before `/model` switched) is left out, as that model alone can open it.
pub(super) fn items(message: &Message, model: &ModelEntry, offer: &Offer) -> Vec<Value> {
    let text = |role: &str, kind: &str, text: &str| {
        json!({"type": "message", "role": role,
            "content": [{"type": kind, "text": text}]})
    };
    match message {
        Message::System(rules) => vec![text("developer", "input_text", rules)],
        Message::User(said) => vec![text("user", "input_text", said)],
        Message::Assistant {
            text: said,
            calls,
            carried,
        } => {
            // Only what this provider kept: another's (chat completions' fields) has no "item".
            let kept: Vec<Value> = (carried.iter())
                .filter(|kept| kept["model"] == model.id.as_str())
                .filter_map(|kept| kept.get("item").cloned())
                .collect();
            // The text goes back as the messages it came in, with their phase, when they were kept.
            let whole = kept.iter().any(|item| item["type"] == "message");
            let said = said.iter().filter(|_| !whole);
            (kept.into_iter())
                .chain(said.map(|said| text("assistant", "output_text", said)))
                .chain(calls.iter().map(|call| offer.call_item(call)))
                .collect()
        }
        // The person's own picture: one a call gave is in its answer.
        Message::Image { caption, image } => vec![json!({"type": "message", "role": "user",
            "content": [{"type": "input_text", "text": caption}, picture(image)]})],
        // The wire has no failure flag for a tool result: the text says it.
        Message::ToolResult {
            id,
            content,
            seen,
            failed,
        } => {
            let (seen, unseen) = model.sees(seen, Pdf::Taken);
            // Borrowed when there is nothing to add: every request sends every result again.
            let output: Cow<'_, str> = match (failed, unseen.as_str()) {
                (true, _) => format!("Error: {content}{unseen}").into(),
                (false, "") => content.into(),
                (false, _) => format!("{content}{unseen}").into(),
            };
            vec![offer.output_item(id, &output, &seen)]
        }
    }
}
