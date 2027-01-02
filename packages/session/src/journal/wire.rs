//! A line as it is written and read: one JSON object that says what it is first,
//! `{"type":"title",...}`. serde's own `tag` reads such an object into a buffer of values and the
//! line out of the buffer: a second copy of every decoder in the binary, whose size has a budget, and
//! an allocation a field. Here the kind is read, then the fields, straight from the text.

use std::borrow::Cow;

use serde::de::value::CowStrDeserializer;
use serde::de::{DeserializeSeed, Deserializer, EnumAccess, Error as _, VariantAccess, Visitor};
use serde::{Deserialize, forward_to_deserialize_any};
use serde_json::{Error, Result};

use super::line::Line;

#[derive(Deserialize)]
struct Kind<'a> {
    #[serde(rename = "type", borrow)]
    kind: Cow<'a, str>,
}

impl<'a> Line<'a> {
    /// The line `text` holds, and nothing after it.
    pub(crate) fn read(text: &'a str) -> Result<Self> {
        // The whole of the text is read here, so what follows the object is refused.
        let Kind { kind } = serde_json::from_str(text)?;
        Self::deserialize(Tagged { kind, text })
    }

    /// As `read`, of bytes that may be no text.
    pub(crate) fn read_bytes(bytes: &'a [u8]) -> Result<Self> {
        Self::read(std::str::from_utf8(bytes).map_err(Error::custom)?)
    }

    /// The line as its file holds it, without the line's end.
    pub(crate) fn written(&self) -> Result<String> {
        // serde writes `{"title":{...}}`: the kind goes inside, before the fields. Every kind has a
        // field it always writes, so a comma always follows.
        let outer = serde_json::to_string(self)?;
        let (kind, fields) = outer
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'))
            .and_then(|rest| rest.split_once(":{"))
            .ok_or_else(|| Error::custom("a line is an object of its kind"))?;
        Ok(format!("{{\"type\":{kind},{fields}"))
    }
}

/// An object that names its kind, given to serde as an enum whose variant is that kind.
struct Tagged<'a> {
    kind: Cow<'a, str>,
    text: &'a str,
}

impl<'de> Deserializer<'de> for Tagged<'de> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        visitor.visit_enum(self)
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option
        unit unit_struct newtype_struct seq tuple tuple_struct map struct enum identifier ignored_any
    }
}

impl<'de> EnumAccess<'de> for Tagged<'de> {
    type Error = Error;
    type Variant = Fields<'de>;

    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Fields<'de>)> {
        let kind = seed.deserialize(CowStrDeserializer::new(self.kind))?;
        Ok((kind, Fields(self.text)))
    }
}

/// The same object, read as the kind's fields: `type` among them is one it does not know.
struct Fields<'a>(&'a str);

impl<'de> VariantAccess<'de> for Fields<'de> {
    type Error = Error;

    fn unit_variant(self) -> Result<()> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value> {
        seed.deserialize(&mut serde_json::Deserializer::from_str(self.0))
    }

    fn tuple_variant<V: Visitor<'de>>(self, _: usize, _: V) -> Result<V::Value> {
        Err(Error::custom("a line's fields have names"))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value> {
        serde_json::Deserializer::from_str(self.0).deserialize_struct("Line", fields, visitor)
    }
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod tests;
