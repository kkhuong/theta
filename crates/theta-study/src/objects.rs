//! Arguments that are objects, held to it: serde reads a list where an object belongs by the order of its fields, so that `"rake": [0.05, 3]` was a rake and
//! `"river": [33, 75]` a bet of 33 % and a raise of 75 %. For `#[serde(default, deserialize_with = "..")]`.

use serde::de::{DeserializeOwned, Error};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

fn read<T: DeserializeOwned, E: Error>(v: Value) -> Result<T, E> {
    if !v.is_object() {
        let text: String = v.to_string().chars().take(60).collect();
        return Err(E::custom(format!("an object with names is needed, not {text}")));
    }
    serde_json::from_value(v).map_err(E::custom)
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
