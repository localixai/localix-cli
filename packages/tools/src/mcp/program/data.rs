//! What a server's answer is to a program, and what a program gives a server back.

use serde_json::{Map, Value};

/// The largest whole number a program holds as it is: past it JavaScript rounds without a word.
const EXACT: u64 = 1 << 53;

/// The data of a `CallToolResult`: what it holds as such, else its text, read where it is JSON, or
/// null for none. A result with anything else in it (a picture, a link) is whole, but for the fields
/// that say nothing.
pub(super) fn data(mut result: Value) -> Value {
    let texts = texts(&result);
    if let (None, Some(fields)) = (&texts, result.as_object_mut()) {
        fields.retain(|name, field| name != "isError" && !field.is_null());
        exact(&mut result);
        return result;
    }
    let given = result.get_mut("structuredContent").map(Value::take);
    let mut data = match (given.filter(|given| !given.is_null()), texts) {
        (Some(given), _) => given,
        (None, Some(texts)) if !texts.is_empty() => {
            let text = texts.join("\n");
            match serde_json::from_str(&text) {
                Ok(data @ (Value::Object(_) | Value::Array(_))) => data,
                Ok(_) | Err(_) => Value::String(text),
            }
        }
        (None, _) => Value::Null,
    };
    exact(&mut data);
    data
}

/// Why the tool failed, by the `CallToolResult` that says so: all it holds of that.
pub(super) fn fault(mut result: Value) -> String {
    let given = result.get_mut("structuredContent").map(Value::take);
    let given = given.filter(|given| !given.is_null());
    let mut said = texts(&result).unwrap_or_else(|| vec![result.to_string()]);
    said.extend(given.map(|given| given.to_string()));
    said.dedup();
    said.join("\n")
}

/// The texts `result` holds, when it holds nothing else.
fn texts(result: &Value) -> Option<Vec<String>> {
    if result["content"].is_null() {
        return Some(vec![]);
    }
    let text = |item: &Value| match item["type"] == "text" {
        true => item["text"].as_str().map(str::to_owned),
        false => None,
    };
    result["content"].as_array()?.iter().map(text).collect()
}

/// Each whole number a program could not hold as it is, an id most likely, made the text it was
/// written as: rounded, it would be another's.
fn exact(value: &mut Value) {
    match value {
        Value::Number(number) => {
            let whole = number.as_i64().map(i64::unsigned_abs).or(number.as_u64());
            if whole.is_some_and(|whole| whole > EXACT) {
                *value = Value::String(number.to_string());
            }
        }
        Value::Array(items) => items.iter_mut().for_each(exact),
        Value::Object(fields) => fields.values_mut().for_each(exact),
        Value::Null | Value::Bool(_) | Value::String(_) => {}
    }
}

/// A program's `arguments` as the tool that takes `schema` is to get them: such a text ([`exact`]) a
/// number again where it takes one.
pub(super) fn numbered(arguments: &mut Map<String, Value>, schema: &Value) {
    for (name, value) in arguments {
        let takes = |kind: &str| schema["properties"][name.as_str()]["type"] == kind;
        let whole = value
            .as_str()
            .filter(|_| takes("integer") || takes("number"));
        let whole = whole.and_then(|text| text.parse::<serde_json::Number>().ok());
        if let Some(whole) = whole {
            *value = Value::Number(whole);
        }
    }
}

#[cfg(test)]
#[path = "data_tests.rs"]
mod tests;
