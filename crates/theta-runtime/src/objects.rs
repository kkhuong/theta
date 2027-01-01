//! Arguments and words of a file that are objects, held to it: serde reads a list where an object belongs by the order of its fields, so that
//! `"rake": [0.05, 3]` was a rake and `"river": [33, 75]` a bet of 33 % and a raise of 75 %. Every call's arguments ([`call`], `words::part`) and
//! every file's words (`words::read`) are held to it all the way down by [`held`]; for a part that serde keeps aside there is
//! `#[serde(default, deserialize_with = "..")]`.
//!
//! Which is for when: an operation's arguments: [`call`], or `words::arguments` where every refusal says its place; arguments inside another call: [`placed`];
//! a part of a call or an answer: `words::part`; a file's words: `words::read`; an error with words of its own: [`held`]. On a field: [`one`], [`maybe`],
//! [`list`], [`maybe_list`] for objects, and always where the type has a `tag`.

use serde::de::value::{MapAccessDeserializer, MapDeserializer, SeqDeserializer};
use serde::de::{DeserializeOwned, Error, IntoDeserializer, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

fn read<T: DeserializeOwned, E: Error>(v: Value) -> Result<T, E> {
    if !v.is_object() {
        return Err(needed(&v));
    }
    held(&v).map_err(E::custom)
}

fn needed<E: Error>(v: &Value) -> E {
    E::custom(refusal(v))
}

const NEEDED: &str = "an object with names is needed";

/// What is said of `v` where an object belongs.
pub(crate) fn refusal(v: &Value) -> String {
    let text: String = v.to_string().chars().take(60).collect();
    format!("{NEEDED}, not {text}")
}

/// An operation's arguments into their type.
pub fn call<T: DeserializeOwned>(args: &Value) -> Result<T, String> {
    placed(args).map_err(invalid)
}

/// [`held`], and a refusal for want of an object says where (`locks[0]: ..`).
pub fn placed<T: DeserializeOwned>(v: &Value) -> Result<T, String> {
    held(v).or_else(|e| {
        let e = e.to_string();
        if e.starts_with(NEEDED) { crate::words::part(v) } else { Err(e) }
    })
}

/// Said of an operation's arguments: what asks for the reason, the plain words and the way out goes by this beginning.
pub fn invalid(e: String) -> String {
    format!("invalid arguments: {e}")
}

/// `v` as a `T`, with no list where a struct belongs, however deep. (Not seen in what serde keeps aside before it reads it: below `flatten`, `untagged` and
/// `tag`: there each part says it with [`one`], [`maybe`] or [`list`].)
pub fn held<T: DeserializeOwned>(v: &Value) -> Result<T, serde_json::Error> {
    T::deserialize(Held(v))
}

struct Held<'a>(&'a Value);

impl<'de> IntoDeserializer<'de, serde_json::Error> for Held<'de> {
    type Deserializer = Self;
    fn into_deserializer(self) -> Self {
        self
    }
}

/// A value as serde_json reads it, its lists and objects with this reader inside. (But for a map whose names are numbers: refused here, and no argument is one.)
impl<'de> Deserializer<'de> for Held<'de> {
    type Error = serde_json::Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.0 {
            Value::Array(l) => {
                let mut of = SeqDeserializer::new(l.iter().map(Held));
                let read = visitor.visit_seq(&mut of)?;
                of.end().map(|()| read)
            }
            Value::Object(m) => visitor.visit_map(MapDeserializer::new(m.iter().map(|(k, v)| (k.as_str(), Held(v))))),
            v => v.deserialize_any(visitor),
        }
    }

    fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, _: &'static [&'static str], visitor: V) -> Result<V::Value, Self::Error> {
        if self.0.is_array() { Err(needed(self.0)) } else { self.deserialize_any(visitor) }
    }

    /// (A struct with `flatten`, an enum's variant with fields, a map.)
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.0.is_array() { Err(needed(self.0)) } else { self.deserialize_any(visitor) }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.0.is_null() { visitor.visit_none() } else { visitor.visit_some(self) }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &'static str, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(self, name: &'static str, variants: &'static [&'static str], visitor: V) -> Result<V::Value, Self::Error> {
        match self.0 {
            // {"a variant's name": what it holds}: that too is held to it.
            Value::Object(m) if m.len() == 1 => MapAccessDeserializer::new(MapDeserializer::new(m.iter().map(|(k, v)| (k.as_str(), Held(v))))).deserialize_enum(name, variants, visitor),
            v => v.deserialize_enum(name, variants, visitor),
        }
    }

    /// (A name nobody reads: not walked through.)
    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_unit()
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf unit unit_struct seq tuple tuple_struct identifier
    }
}

/// One object.
pub fn one<'de, T: DeserializeOwned, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    read(Value::deserialize(d)?)
}

/// One, or null.
pub fn maybe<'de, T: DeserializeOwned, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::<Value>::deserialize(d)?.map(read).transpose()
}

/// A list of them.
pub fn list<'de, T: DeserializeOwned, D: Deserializer<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Vec::<Value>::deserialize(d)?.into_iter().map(read).collect()
}

/// A list of them, or null.
pub fn maybe_list<'de, T: DeserializeOwned, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<T>>, D::Error> {
    Option::<Vec<Value>>::deserialize(d)?.map(|l| l.into_iter().map(read).collect()).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Deserialize, Debug, PartialEq)]
    struct Inner {
        a: f64,
        b: Option<String>,
    }

    #[derive(Deserialize, Debug, PartialEq)]
    struct Outer {
        one: Inner,
        #[serde(default)]
        maybe: Option<Inner>,
        #[serde(default)]
        many: Vec<Inner>,
        #[serde(default)]
        pair: Option<(f64, f64)>,
        #[serde(default)]
        any: Value,
        #[serde(default)]
        step: Option<Step>,
    }

    #[derive(Deserialize, Debug, PartialEq)]
    #[serde(rename_all = "snake_case")]
    enum Step {
        Stop,
        Go(Inner),
        By(f64, f64),
        Of { a: f64, b: f64 },
    }

    /// Everything serde_json reads is read alike and refused in the same words, but for a list where a struct belongs, at any depth.
    #[test]
    fn a_list_is_no_struct() {
        let inner = json!({"a": 1, "b": null});
        for v in [
            json!({"one": inner}), json!({"one": {"a": 2.5, "b": "x"}, "maybe": null, "many": [inner, inner], "pair": [1, 2], "any": {"x": [1, {"y": 2}]}}),
            json!({"one": {"b": "x"}}), json!({"one": {"a": "1"}}), json!({"one": {"a": 1, "b": 4}}), json!({"one": inner, "pair": [1]}), json!({"one": 3}), json!({"one": inner, "step": "stop"}), json!({"one": inner, "step": {"stop": null}}), json!({"one": inner, "step": {"go": inner}}),
            json!({"one": inner, "step": {"by": [1, 2]}}), json!({"one": inner, "step": {"of": {"a": 1, "b": 2}}}), json!({"one": inner, "step": {"go": {"a": "1"}}}), json!({"one": inner, "step": {"no": 1}}), json!({"one": inner, "step": {}}),
            json!({"one": inner, "step": {"go": inner, "stop": null}}), json!({"one": inner, "step": 3}), json!(null), json!("x"), json!({}),
        ] {
            assert_eq!(held::<Outer>(&v).map_err(|e| e.to_string()), serde_json::from_value::<Outer>(v.clone()).map_err(|e| e.to_string()), "{v}");
        }
        for v in [json!([inner]), json!({"one": [1, null]}), json!({"one": inner, "maybe": [1, null]}), json!({"one": inner, "many": [inner, [1, null]]}), json!({"one": inner, "step": {"go": [1, null]}})] {
            assert!(serde_json::from_value::<Outer>(v.clone()).is_ok(), "{v}");
            assert!(held::<Outer>(&v).unwrap_err().to_string().starts_with("an object with names is needed, not ["), "{v}");
        }
    }

    #[test]
    fn a_list_for_an_enums_fields_is_refused_and_says_where() {
        let of = |step: Value| json!({"one": {"a": 1}, "step": step});
        assert_eq!(placed::<Outer>(&of(json!({"of": [1, 2]}))).unwrap_err(), "step.of: an object with names is needed, not [1,2]");
        assert_eq!(call::<Outer>(&json!({"one": {"a": 1}, "many": [{"a": 1}, [1, null]]})).unwrap_err(), "invalid arguments: many[1]: an object with names is needed, not [1,null]");
        // Every other refusal is serde's own.
        assert_eq!(call::<Outer>(&json!({"one": {"b": "x"}})).unwrap_err(), "invalid arguments: missing field `a`");
    }
}
