//! Answers from before 2027-01-01, whose seats were UTG, UTG+1, BU, with the names seats have now.

use serde_json::Value;

/// Puts `ours[i]` for `old[i]` in every text and key that is a seat's name.
pub fn rename(v: &mut Value, old: &[String], ours: &[String]) {
    match v {
        Value::String(s) => if let Some(i) = old.iter().position(|o| o == s) { *s = ours[i].clone() },
        Value::Array(list) => list.iter_mut().for_each(|x| rename(x, old, ours)),
        Value::Object(map) => *map = std::mem::take(map).into_iter().map(|(k, mut x)| {
            rename(&mut x, old, ours);
            (old.iter().position(|o| *o == k).map_or(k, |i| ours[i].clone()), x)
        }).collect(),
        _ => {}
    }
}
