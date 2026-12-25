//! The type a JSON Schema describes, read within bounds: a small schema may stand for one without end.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{DEEP, Field, Type};

/// The most parts of a schema that are read.
const PARTS: usize = 5_000;
/// How many times one reference is followed inside itself.
const AGAIN: usize = 2;

pub(super) fn read(schema: &Value) -> Type {
    let mut reading = Reading {
        root: schema,
        followed: vec![],
        left: PARTS,
    };
    reading.read(schema, DEEP)
}

/// A schema as it is read.
struct Reading<'s> {
    /// Where its references are found.
    root: &'s Value,
    /// Those being followed, one that names itself more than once.
    followed: Vec<&'s str>,
    /// How many more parts of it are read.
    left: usize,
}

impl<'s> Reading<'s> {
    fn read(&mut self, schema: &'s Value, deep: usize) -> Type {
        if deep == 0 || self.left == 0 {
            return Type::Unknown;
        }
        self.left -= 1;
        if let Some(at) = schema["$ref"].as_str() {
            let to = at.strip_prefix('#').and_then(|at| self.root.pointer(at));
            let again = self.followed.iter().filter(|followed| **followed == at);
            let Some(to) = to.filter(|_| again.count() < AGAIN) else {
                return Type::Unknown;
            };
            self.followed.push(at);
            let of = self.read(to, deep - 1);
            self.followed.pop();
            return of;
        }
        if let Some(words) = schema["enum"].as_array() {
            let word = |word: &Value| word.as_str().map(str::to_owned);
            let words: Option<Vec<String>> = words.iter().map(word).collect();
            return words.map_or(Type::Unknown, Type::Words);
        }
        if let Some(word) = schema["const"].as_str() {
            return Type::Words(vec![word.to_owned()]);
        }
        // Beside fields of its own, they say which of those go together: more than a type says.
        let alone = !schema["properties"].is_object();
        for several in ["anyOf", "oneOf", "allOf"] {
            if let Some(of) = schema[several].as_array().filter(|_| alone) {
                let of = of.iter().map(|of| self.read(of, deep - 1));
                return of.fold(Type::Unknown, Type::join);
            }
        }
        let kinds: Vec<&str> = match &schema["type"] {
            Value::String(kind) => vec![kind],
            Value::Array(kinds) => kinds.iter().filter_map(Value::as_str).collect(),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => {
                vec![if alone { "" } else { "object" }]
            }
        };
        let kinds = kinds.into_iter().map(|kind| match kind {
            "null" => Type::Null,
            "boolean" => Type::Boolean,
            "integer" | "number" => Type::Number,
            "string" => Type::String,
            "array" => Type::List(Box::new(self.read(&schema["items"], deep - 1))),
            "object" => self.object(schema, deep - 1),
            _ => Type::Unknown,
        });
        kinds.fold(Type::Unknown, Type::join)
    }

    fn object(&mut self, schema: &'s Value, deep: usize) -> Type {
        let Some(properties) = schema["properties"].as_object() else {
            return Type::Keyed(Box::new(self.read(&schema["additionalProperties"], deep)));
        };
        let required = |name: &str| {
            let names = schema["required"].as_array();
            names.is_some_and(|names| names.iter().any(|given| given == name))
        };
        let mut fields = BTreeMap::new();
        for (name, of) in properties {
            let optional = !required(name);
            let of = self.read(of, deep);
            fields.insert(name.clone(), Field { of, optional });
        }
        Type::Fields(fields)
    }
}
