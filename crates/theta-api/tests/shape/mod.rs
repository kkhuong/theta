//! The shape of an operation's answers, taken from the answers themselves: which fields an object has, of what kind, and which of them are not
//! always there. `golden_api.rs` records the shapes of its cases beside their answers (`tests/golden/shapes/<case>.json`), before anything in them is
//! masked or cut; `app_types.rs` writes them as TypeScript for the checker of the app's code (scripts/check-app-types.sh).
//!
//! As JSON: `"number"`, `"string"`, `"boolean"`, `"null"`; `{"[]": shape}` a list; `{"*": shape}` an object whose keys are data (hands, seats, lines);
//! `{"pot": shape, "note?": shape}` an object with fields, `?` behind one that may be missing; `[shape, ...]` one of several, `[]` nothing seen yet.
#![allow(dead_code)] // (Each of the two tests uses its half.)

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What was seen in one place; several kinds at once: one of them (`number | null`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub plain: BTreeSet<String>,
    pub list: Option<Box<Shape>>,
    pub object: Option<Object>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    /// Its keys are data.
    Map(Box<Shape>),
    Fields(BTreeMap<String, Field>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub always: bool,
    pub shape: Shape,
}

/// Fields are written in snake case in every answer; any other key (`AKs`, `BTN`, `r:0:c`, `12`) is data, and so is an action (`b33`).
fn is_field(key: &str) -> bool {
    let action = key.len() > 1
        && key.starts_with(['b', 'r'])
        && key[1..].chars().all(|c| c.is_ascii_digit());
    !action
        && key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn any_of(shapes: impl Iterator<Item = Shape>) -> Box<Shape> {
    Box::new(shapes.fold(Shape::default(), Shape::or))
}

impl Object {
    fn or(self, other: Object) -> Object {
        match (self, other) {
            (Object::Fields(mut a), Object::Fields(b)) => {
                a.iter_mut()
                    .filter(|(k, _)| !b.contains_key(*k))
                    .for_each(|(_, f)| f.always = false);
                for (k, f) in b {
                    let f = match a.remove(&k) {
                        Some(had) => Field {
                            always: had.always && f.always,
                            shape: had.shape.or(f.shape),
                        },
                        None => Field {
                            always: false,
                            shape: f.shape,
                        },
                    };
                    a.insert(k, f);
                }
                Object::Fields(a)
            }
            // (Data under a key that looks like a field, a player model called `nit`, or an object that was empty.)
            (a, b) => Object::Map(Box::new(a.value().or(b.value()))),
        }
    }

    /// Any of its values.
    fn value(self) -> Shape {
        match self {
            Object::Map(v) => *v,
            Object::Fields(f) => *any_of(f.into_values().map(|f| f.shape)),
        }
    }
}

impl Shape {
    fn plain(kind: &str) -> Shape {
        Shape {
            plain: BTreeSet::from([kind.to_string()]),
            ..Shape::default()
        }
    }

    fn object(o: Object) -> Shape {
        Shape {
            object: Some(o),
            ..Shape::default()
        }
    }

    pub fn of(v: &Value) -> Shape {
        match v {
            Value::Null => Shape::plain("null"),
            Value::Bool(_) => Shape::plain("boolean"),
            Value::Number(_) => Shape::plain("number"),
            Value::String(_) => Shape::plain("string"),
            Value::Array(items) => Shape {
                list: Some(any_of(items.iter().map(Shape::of))),
                ..Shape::default()
            },
            Value::Object(o) if o.keys().all(|k| is_field(k)) => Shape::object(Object::Fields(
                o.iter()
                    .map(|(k, x)| {
                        (
                            k.clone(),
                            Field {
                                always: true,
                                shape: Shape::of(x),
                            },
                        )
                    })
                    .collect(),
            )),
            Value::Object(o) => Shape::object(Object::Map(any_of(o.values().map(Shape::of)))),
        }
    }

    /// The shape of what may be either.
    pub fn or(mut self, other: Shape) -> Shape {
        self.plain.extend(other.plain);
        self.list = match (self.list, other.list) {
            (Some(a), Some(b)) => Some(Box::new(a.or(*b))),
            (a, b) => a.or(b),
        };
        self.object = match (self.object, other.object) {
            (Some(a), Some(b)) => Some(a.or(b)),
            (a, b) => a.or(b),
        };
        self
    }

    pub fn to_json(&self) -> Value {
        let mut kinds: Vec<Value> = self.plain.iter().map(|k| json!(k)).collect();
        kinds.extend(self.list.iter().map(|l| json!({"[]": l.to_json()})));
        kinds.extend(self.object.iter().map(|o| {
            match o {
                Object::Map(v) => json!({"*": v.to_json()}),
                Object::Fields(f) => f
                    .iter()
                    .map(|(k, f)| {
                        (
                            format!("{k}{}", if f.always { "" } else { "?" }),
                            f.shape.to_json(),
                        )
                    })
                    .collect(),
            }
        }));
        match kinds.len() {
            1 => kinds.remove(0),
            _ => Value::Array(kinds),
        }
    }

    pub fn from_json(v: &Value) -> Shape {
        match v {
            Value::String(kind) => Shape::plain(kind),
            Value::Array(kinds) => *any_of(kinds.iter().map(Shape::from_json)),
            Value::Object(o) => {
                if let Some(items) = o.get("[]") {
                    return Shape {
                        list: Some(Box::new(Shape::from_json(items))),
                        ..Shape::default()
                    };
                }
                if let Some(values) = o.get("*") {
                    return Shape::object(Object::Map(Box::new(Shape::from_json(values))));
                }
                let field = |(k, v): (&String, &Value)| {
                    let name = k.strip_suffix('?');
                    (
                        name.unwrap_or(k).to_string(),
                        Field {
                            always: name.is_none(),
                            shape: Shape::from_json(v),
                        },
                    )
                };
                Shape::object(Object::Fields(o.iter().map(field).collect()))
            }
            _ => panic!("not a shape: {v}"),
        }
    }

    /// Whether everything of `self` was seen in `known` already.
    pub fn is_in(&self, known: &Shape) -> bool {
        self.clone().or(known.clone()) == *known
    }
}

/// The shapes of a case's answers by operation.
pub type Answers = BTreeMap<String, Shape>;

pub fn add(answers: &mut Answers, op: &str, answer: &Value) {
    let had = answers.remove(op).unwrap_or_default();
    answers.insert(op.to_string(), had.or(Shape::of(answer)));
}

pub fn to_json(answers: &Answers) -> Value {
    answers
        .iter()
        .map(|(op, s)| (op.clone(), s.to_json()))
        .collect()
}

pub fn from_json(v: &Value) -> Answers {
    v.as_object()
        .expect("shapes by operation")
        .iter()
        .map(|(op, s)| (op.clone(), Shape::from_json(s)))
        .collect()
}
