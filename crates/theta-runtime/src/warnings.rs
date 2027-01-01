//! The warnings an answer has beside its numbers: `warnings`, each `{"code", "message"}`.

use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Warning {
    pub code: &'static str,
    pub message: String,
}

/// Puts `more` behind the warnings an answer has already; nothing to say leaves it as it is.
pub fn add(answer: &mut Map<String, Value>, more: Vec<Value>) {
    if more.is_empty() {
        return;
    }
    match answer.entry("warnings").or_insert(Value::Null) {
        Value::Array(list) => list.extend(more),
        none => *none = more.into(),
    }
}

/// [`add`] with their messages in the text, a line each.
pub fn say(more: &[Warning], answer: &mut Value) -> Vec<String> {
    if let Some(m) = answer.as_object_mut() {
        add(m, more.iter().map(|w| serde_json::json!(w)).collect());
    }
    more.iter().map(|w| format!("warning: {}", w.message)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_warning_goes_behind_those_that_are_there() {
        let said = [Warning { code: "x", message: "m".into() }];
        let with = |mut v: Value| {
            assert_eq!(say(&said, &mut v), ["warning: m"]);
            v
        };
        let ours = json!({"code": "x", "message": "m"});
        assert_eq!(with(json!({"ev": 1})), json!({"ev": 1, "warnings": [ours]}));
        assert_eq!(with(json!({"warnings": null})), json!({"warnings": [ours]}));
        assert_eq!(with(json!({"warnings": ["a"]})), json!({"warnings": ["a", ours]}));
        let mut v = json!({"ev": 1});
        assert!(say(&[], &mut v).is_empty() && v == json!({"ev": 1}));
    }
}
