//! An operation's schema as the door reads it: the words of JSON Schema, each in one place.

use serde::Deserialize;
use serde_json::{Map, Value};

/// The kinds of a value.
#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    Null,
    Boolean,
    Number,
    Integer,
    String,
    Array,
    Object,
}

pub(super) const OBJECT: &str = "an object with names";

impl Kind {
    pub(super) fn is_of(self, v: &Value) -> bool {
        match self {
            Kind::Null => v.is_null(),
            Kind::Boolean => v.is_boolean(),
            Kind::Number => v.is_number(),
            Kind::Integer => v.is_i64() || v.is_u64(),
            Kind::String => v.is_string(),
            Kind::Array => v.is_array(),
            Kind::Object => v.is_object(),
        }
    }

    /// For a person.
    pub(super) fn word(self) -> &'static str {
        match self {
            Kind::Null => "null",
            Kind::Boolean => "true or false",
            Kind::Number => "a number",
            Kind::Integer => "a whole number",
            Kind::String => "a text",
            Kind::Array => "a list",
            Kind::Object => OBJECT,
        }
    }
}

fn kind(v: &Value) -> Kind {
    Kind::deserialize(v).unwrap_or_else(|e| unreachable!("a schema's type: {e}"))
}

/// The kinds the schema takes; none named: all.
pub(super) fn kinds(schema: &Value) -> Vec<Kind> {
    match &schema["type"] {
        Value::Null => Vec::new(),
        Value::Array(l) => l.iter().map(kind).collect(),
        one => vec![kind(one)],
    }
}

/// The forms the schema names, of which a value has one.
pub(super) fn alternatives(schema: &Value) -> Option<&Vec<Value>> {
    schema["oneOf"].as_array().or_else(|| schema["anyOf"].as_array())
}

/// The schema itself and its forms.
pub(super) fn forms(schema: &Value) -> impl Iterator<Item = &Value> {
    std::iter::once(schema).chain(alternatives(schema).into_iter().flatten())
}

pub(super) fn properties(schema: &Value) -> Option<&Map<String, Value>> {
    schema["properties"].as_object()
}

/// What the field `name` may be, where the schema says so.
pub(super) fn field<'a>(schema: &'a Value, name: &str) -> Option<&'a Value> {
    properties(schema).and_then(|p| p.get(name)).or_else(|| schema.get("additionalProperties").filter(|s| s.is_object()))
}

/// What each entry of a list may be.
pub(super) fn entries(schema: &Value) -> Option<&Value> {
    schema.get("items")
}

/// The only value there is.
pub(super) fn constant(schema: &Value) -> Option<&Value> {
    schema.get("const")
}

/// The words to choose from.
pub(super) fn choices(schema: &Value) -> Option<&Vec<Value>> {
    schema["enum"].as_array()
}
