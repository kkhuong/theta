//! Arguments that are objects, held to it: serde reads a list where an object belongs by the order of its fields, so that `"rake": [0.05, 3]` was a rake and
//! `"river": [33, 75]` a bet of 33 % and a raise of 75 %. A call's arguments are held to it all
//! the way down by [`held`]; for a part that is read otherwise there is `#[serde(default, deserialize_with = "..")]`.

use serde::de::value::{MapDeserializer, SeqDeserializer};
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
    let text: String = v.to_string().chars().take(60).collect();
    E::custom(format!("an object with names is needed, not {text}"))
}

/// `v` as a `T`, with no list where a struct belongs, however deep. (Not seen in what serde keeps aside before it reads it: below `flatten`, `untagged` and an
/// enum's variants.)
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

/// A value as serde_json reads it, its lists and objects with this reader inside.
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

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.0.is_null() { visitor.visit_none() } else { visitor.visit_some(self) }
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &'static str, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(self, name: &'static str, variants: &'static [&'static str], visitor: V) -> Result<V::Value, Self::Error> {
        self.0.deserialize_enum(name, variants, visitor)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf unit unit_struct seq tuple tuple_struct map identifier ignored_any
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
    }

    /// Everything serde_json reads is read alike and refused in the same words, but for a list where a struct belongs, at any depth.
    #[test]
    fn a_list_is_no_struct() {
        let inner = json!({"a": 1, "b": null});
        for v in [
            json!({"one": inner}), json!({"one": {"a": 2.5, "b": "x"}, "maybe": null, "many": [inner, inner], "pair": [1, 2], "any": {"x": [1, {"y": 2}]}}),
            json!({"one": {"b": "x"}}), json!({"one": {"a": "1"}}), json!({"one": {"a": 1, "b": 4}}), json!({"one": inner, "pair": [1]}), json!({"one": 3}), json!(null), json!("x"), json!({}),
        ] {
            assert_eq!(held::<Outer>(&v).map_err(|e| e.to_string()), serde_json::from_value::<Outer>(v.clone()).map_err(|e| e.to_string()), "{v}");
        }
        for v in [json!([inner]), json!({"one": [1, null]}), json!({"one": inner, "maybe": [1, null]}), json!({"one": inner, "many": [inner, [1, null]]})] {
            assert!(serde_json::from_value::<Outer>(v.clone()).is_ok(), "{v}");
            assert!(held::<Outer>(&v).unwrap_err().to_string().starts_with("an object with names is needed, not ["), "{v}");
        }
    }

    /// The operations read their arguments so.
    #[test]
    fn a_call_is_no_list() {
        for (name, refused) in [
            ("postflop_save", crate::spots::save(&json!(["x", "/x.theta"])).err()),
            ("postflop_close", crate::spots::close(&json!(["x"])).err()),
            ("report_queue", crate::report_queue::run(&json!(["list", null, null, null, false])).err()),
            ("postflop_solve", crate::spots::solve(&json!({"board": "Kh7d2c5s9h", "pot": 6, "stack": 7, "ante": 0, "oop_range": "AA", "ip_range": "KK", "caps": [2]})).err()),
        ] {
            assert!(refused.as_ref().is_some_and(|e| e.contains("an object with names is needed")), "{name}: {refused:?}");
        }
    }
}
