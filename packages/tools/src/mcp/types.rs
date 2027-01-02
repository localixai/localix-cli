//! The type of a value, as TypeScript writes it: of what a tool takes, read from its JSON Schema,
//! and of what its answers were seen to be, truer with each answer. It holds the names of fields
//! and the kinds of their values, never a value: what a server answered stays in its session.

mod schema;

use std::collections::BTreeMap;
use std::mem::discriminant;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::seen::{Kind, visible};

/// How deep a value or a schema is read: past it a program finds out for itself.
const DEEP: usize = 8;
/// The most fields an object is said to have: with more, its keys are data.
const FIELDS: usize = 40;
/// The longest name a field has, and the most digits in one: a longer key, or an id, is data.
const NAME: usize = 40;
pub(super) const DIGITS: usize = 4;
/// The most a value may be one of, kinds or words, before it is said to be anything of its kind.
const KINDS: usize = 4;
const WORDS: usize = 12;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Type {
    /// Nothing says: an empty list's items, what a schema leaves open.
    #[default]
    Unknown,
    Null,
    Boolean,
    Number,
    String,
    /// A file's bytes in base64, known by them, which a program prints to have the model see it.
    Picture,
    Pdf,
    /// One of a schema's words; never learnt of an answer, whose words are its own.
    Words(Vec<String>),
    List(Box<Type>),
    Fields(BTreeMap<String, Field>),
    /// An object whose keys are data (ids, names), every value of one type.
    Keyed(Box<Type>),
    Either(Vec<Type>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Field {
    of: Type,
    /// It may be missing: a schema does not require it, or an answer came without it.
    optional: bool,
}

impl Type {
    /// The type of an answer.
    pub(super) fn of(value: &Value) -> Self {
        seen(value, DEEP)
    }

    /// The type a JSON Schema describes.
    pub(super) fn of_schema(schema: &Value) -> Self {
        schema::read(schema)
    }

    /// The type of a value that is of this one or of `other`.
    #[must_use]
    pub(super) fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unknown, known) | (known, Self::Unknown) => known,
            (one, same) if one == same => one,
            (Self::List(one), Self::List(other)) => Self::List(Box::new(one.join(*other))),
            (Self::Keyed(one), Self::Keyed(other)) => Self::Keyed(Box::new(one.join(*other))),
            (Self::Fields(one), Self::Fields(other)) => either_fields(one, other),
            (Self::Keyed(of), Self::Fields(fields)) | (Self::Fields(fields), Self::Keyed(of)) => {
                Self::Keyed(Box::new(any_of(fields).join(*of)))
            }
            (Self::Either(kinds), Self::Either(more)) => {
                more.into_iter().fold(Self::Either(kinds), Self::join)
            }
            (Self::Either(mut kinds), one) | (one, Self::Either(mut kinds)) => {
                match kinds.iter().position(|kind| kind.like(&one)) {
                    Some(at) => {
                        let kind = std::mem::take(&mut kinds[at]);
                        kinds[at] = kind.join(one);
                    }
                    None => kinds.push(one),
                }
                match kinds.len() <= KINDS {
                    true => Self::Either(kinds),
                    false => Self::Unknown,
                }
            }
            (one, other) => Self::Either(vec![one, other]),
        }
    }

    /// Whether it says anything a program could use.
    pub(super) fn says(&self) -> bool {
        match self {
            Self::Unknown => false,
            Self::Keyed(of) => of.says(),
            Self::Null
            | Self::Boolean
            | Self::Number
            | Self::String
            | Self::Picture
            | Self::Pdf
            | Self::Words(_)
            | Self::List(_)
            | Self::Fields(_)
            | Self::Either(_) => true,
        }
    }

    /// Whether the two are kinds of one thing, which join into one.
    fn like(&self, other: &Self) -> bool {
        let object = |of: &Self| matches!(of, Self::Fields(_) | Self::Keyed(_));
        discriminant(self) == discriminant(other) || (object(self) && object(other))
    }

    /// As TypeScript writes it, in `limit` characters: what is deepest is left out first, then the
    /// kinds of an object's fields, then what comes last, the fields that may be missing among it.
    pub(super) fn text(&self, limit: usize) -> String {
        let mut text = String::new();
        for deep in (1..=DEEP).rev() {
            text.clear();
            self.write(&mut text, deep);
            if text.len() <= limit {
                return text;
            }
        }
        if let Self::Fields(fields) = self {
            text.clear();
            named(&mut text, fields, "", &|_, _| {});
        }
        if text.len() > limit {
            cut(&mut text, limit);
            text.push('…');
        }
        text
    }

    fn write(&self, out: &mut String, deep: usize) {
        match self {
            Self::Unknown => out.push_str("unknown"),
            Self::Null => out.push_str("null"),
            Self::Boolean => out.push_str("boolean"),
            Self::Number => out.push_str("number"),
            Self::String => out.push_str("string"),
            Self::Picture => out.push_str("Picture"),
            Self::Pdf => out.push_str("Pdf"),
            Self::Words(words) if words.len() > WORDS => out.push_str("string"),
            Self::Words(words) if words.iter().any(|word| word.len() > NAME) => {
                out.push_str("string");
            }
            Self::Words(words) => each(out, words, " | ", |out, word| {
                out.push_str(&Value::from(word.as_str()).to_string());
            }),
            Self::List(of) => {
                let several = matches!(**of, Self::Either(_) | Self::Words(_));
                out.push_str(if several { "(" } else { "" });
                of.write(out, deep);
                out.push_str(if several { ")[]" } else { "[]" });
            }
            Self::Fields(fields) if fields.is_empty() => out.push_str("{}"),
            Self::Fields(_) | Self::Keyed(_) if deep == 0 => out.push_str("object"),
            Self::Fields(fields) => named(out, fields, ": ", &|out, field| {
                field.of.write(out, deep - 1);
            }),
            Self::Keyed(of) => {
                out.push_str("Record<string, ");
                of.write(out, deep - 1);
                out.push('>');
            }
            Self::Either(kinds) => each(out, kinds, " | ", |out, kind| kind.write(out, deep)),
        }
    }
}

/// An object of `fields`, those it always has first, and after the name of each `then` what `write`
/// says of it.
fn named(
    out: &mut String,
    fields: &BTreeMap<String, Field>,
    then: &str,
    write: &dyn Fn(&mut String, &Field),
) {
    out.push('{');
    let always = fields.iter().filter(|(_, field)| !field.optional);
    let maybe = fields.iter().filter(|(_, field)| field.optional);
    each(out, always.chain(maybe), ", ", |out, (name, field)| {
        match identifier(name) {
            true => out.push_str(name),
            false => out.push_str(&Value::from(name.as_str()).to_string()),
        }
        out.push_str(if field.optional { "?" } else { "" });
        out.push_str(then);
        write(out, field);
    });
    out.push('}');
}

/// Each of `items` written by `write`, `between` them.
fn each<T>(
    out: &mut String,
    items: impl IntoIterator<Item = T>,
    between: &str,
    write: impl Fn(&mut String, T),
) {
    for (at, item) in items.into_iter().enumerate() {
        out.push_str(if at == 0 { "" } else { between });
        write(out, item);
    }
}

/// `text` cut to `limit` bytes at most, where a character ends.
pub(super) fn cut(text: &mut String, limit: usize) {
    let mut end = (0..=limit.min(text.len())).rev();
    let end = end.find(|end| text.is_char_boundary(*end));
    text.truncate(end.unwrap_or(0));
}

/// Whether `name` stands in a program as it is.
pub(super) fn identifier(name: &str) -> bool {
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '$';
    !name.is_empty() && name.chars().all(part) && !name.starts_with(|c: char| c.is_ascii_digit())
}

fn seen(value: &Value, deep: usize) -> Type {
    let any = |values: &mut dyn Iterator<Item = &Value>| {
        let of = values.map(|value| seen(value, deep - 1));
        Box::new(of.fold(Type::Unknown, Type::join))
    };
    match value {
        Value::Null => Type::Null,
        Value::Bool(_) => Type::Boolean,
        Value::Number(_) => Type::Number,
        Value::String(text) => match visible(text) {
            Some(Kind::Pdf) => Type::Pdf,
            Some(Kind::Picture(_) | Kind::Other(_)) => Type::Picture,
            None => Type::String,
        },
        Value::Array(_) | Value::Object(_) if deep == 0 => Type::Unknown,
        Value::Array(items) => Type::List(any(&mut items.iter())),
        Value::Object(map) if by_data(map) => Type::Keyed(any(&mut map.values())),
        Value::Object(map) => {
            let mut fields = BTreeMap::new();
            for (name, value) in map {
                let of = seen(value, deep - 1);
                let optional = false;
                fields.insert(name.clone(), Field { of, optional });
            }
            Type::Fields(fields)
        }
    }
}

/// Whether an object's keys are data, not the names of its fields: too many of them, one that no
/// field is named (an address, a path, an id), or all of them numbered.
fn by_data(map: &Map<String, Value>) -> bool {
    let digits = |key: &str| key.bytes().filter(u8::is_ascii_digit).count();
    let named = |key: &str| {
        let plain = key.strip_prefix('@').unwrap_or(key);
        plain.len() <= NAME && digits(plain) <= DIGITS && identifier(&plain.replace('-', "_"))
    };
    map.len() > FIELDS
        || map.keys().any(|key| !named(key))
        || (map.len() > 2 && map.keys().all(|key| digits(key) > 0))
}

/// The fields of either object: one that only one of them has may be missing. Objects that share
/// next to none of their fields are keyed by data.
fn either_fields(mut one: BTreeMap<String, Field>, other: BTreeMap<String, Field>) -> Type {
    for (name, field) in &mut one {
        field.optional |= !other.contains_key(name);
    }
    for (name, mut field) in other {
        match one.remove(&name) {
            Some(known) => {
                field.of = known.of.join(field.of);
                field.optional |= known.optional;
            }
            None => field.optional = true,
        }
        one.insert(name, field);
    }
    let optional = one.values().filter(|field| field.optional).count();
    let always = one.len() - optional;
    match one.len() > FIELDS || (optional > FIELDS / 4 && optional > 3 * always) {
        true => Type::Keyed(Box::new(any_of(one))),
        false => Type::Fields(one),
    }
}

fn any_of(fields: BTreeMap<String, Field>) -> Type {
    let types = fields.into_values().map(|field| field.of);
    types.fold(Type::Unknown, Type::join)
}

#[cfg(test)]
#[path = "types_tests.rs"]
mod tests;
