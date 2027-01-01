//! The types the app's code is checked with (scripts/check-app-types.sh), made here and never by hand: `crates/theta-server/types/operations.d.ts` holds
//! the arguments of every operation, from its JSON Schema, and its answer, from the shapes the golden tests record (`golden_api.rs`).
//!
//! Write it anew: APP_TYPES_UPDATE=1 cargo test --profile fast-test -p theta-api --test app_types
//! A field the app reads that no golden answer has is missing there: let a golden case (`tests/golden/cases`) show it, and record it.

mod shape;

use serde_json::Value;
use shape::{Answers, Object, Shape};
use std::path::{Path, PathBuf};

const WIDTH: usize = 160;

fn here(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// `{ a: x; b?: y }`, on one line where it fits.
fn object(fields: &[(String, bool, String)], indent: usize) -> String {
    let line = |(name, always, kind): &(String, bool, String)| {
        let name = if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            name.clone()
        } else {
            format!("{name:?}")
        };
        format!("{name}{}: {kind};", if *always { "" } else { "?" })
    };
    let lines: Vec<String> = fields.iter().map(line).collect();
    let short = lines.join(" ");
    if lines.is_empty() {
        return "{}".into();
    }
    if !short.contains('\n') && indent + short.len() < WIDTH {
        return format!("{{ {short} }}");
    }
    let pad = " ".repeat(indent + 2);
    format!(
        "{{\n{}{}}}",
        lines
            .iter()
            .map(|l| format!("{pad}{l}\n"))
            .collect::<String>(),
        " ".repeat(indent)
    )
}

fn one_of(mut kinds: Vec<String>) -> String {
    let mut seen = std::collections::BTreeSet::new();
    kinds.retain(|k| seen.insert(k.clone()));
    match kinds.len() {
        0 => "never".into(),
        _ => kinds.join(" | "),
    }
}

/// The type of an answer. Indented as its fields will be written.
fn answer(s: &Shape, indent: usize) -> String {
    let mut kinds = vec![];
    if let Some(o) = &s.object {
        kinds.push(match o {
            Object::Map(v) => format!("Record<string, {}>", answer(v, indent)),
            Object::Fields(f) => object(
                &f.iter()
                    .map(|(k, f)| (k.clone(), f.always, answer(&f.shape, indent + 2)))
                    .collect::<Vec<_>>(),
                indent,
            ),
        });
    }
    kinds.extend(
        s.list
            .iter()
            .map(|l| format!("Array<{}>", answer(l, indent))),
    );
    kinds.extend(s.plain.iter().cloned());
    one_of(kinds)
}

/// The type of an argument. A schema that says less than its operation takes (`{}`) is `unknown`.
fn argument(schema: &Value, indent: usize) -> String {
    let list = |k: &str| schema[k].as_array();
    if let Some(v) = schema.get("const") {
        return v.to_string();
    }
    if let Some(values) = list("enum") {
        return one_of(values.iter().map(Value::to_string).collect());
    }
    if let Some(variants) = list("oneOf").or(list("anyOf")) {
        return one_of(variants.iter().map(|v| argument(v, indent)).collect());
    }
    let kinds: Vec<&str> = match &schema["type"] {
        Value::String(k) => vec![k],
        Value::Array(ks) => ks.iter().map(|k| k.as_str().unwrap()).collect(),
        _ => return "unknown".into(),
    };
    let of = |k: &str| match k {
        "integer" => "number".to_string(),
        "array" => format!("Array<{}>", argument(&schema["items"], indent)),
        "object" => fields(schema, indent),
        k => k.to_string(),
    };
    one_of(kinds.into_iter().map(of).collect())
}

fn fields(schema: &Value, indent: usize) -> String {
    let required = |name: &str| {
        schema["required"]
            .as_array()
            .is_some_and(|r| r.iter().any(|x| x == name))
    };
    let known = schema["properties"].as_object().filter(|p| !p.is_empty());
    let more = match &schema["additionalProperties"] {
        Value::Bool(false) => None,
        s @ Value::Object(_) => Some(argument(s, indent)),
        _ => Some("unknown".into()),
    };
    match (known, more) {
        (Some(p), _) => {
            // (By name: which order serde_json keeps depends on what else is built.)
            let mut of: Vec<_> = p
                .iter()
                .map(|(k, s)| (k.clone(), required(k), argument(s, indent + 2)))
                .collect();
            of.sort();
            object(&of, indent)
        }
        (None, Some(value)) => format!("Record<string, {value}>"),
        (None, None) => "{}".into(),
    }
}

/// The shapes of every case's answers, together.
fn recorded() -> Answers {
    let mut all = Answers::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(here("tests/golden/shapes"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    for file in files {
        for (op, s) in shape::from_json(
            &serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap(),
        ) {
            let had = all.remove(&op).unwrap_or_default();
            all.insert(op, had.or(s));
        }
    }
    all
}

fn typescript() -> String {
    let (ops, answers) = (theta_api::operations(), recorded());
    let table = |kind: &dyn Fn(&theta_api::Operation) -> String| {
        ops.iter()
            .map(|o| format!("  {}: {};\n", o.name, kind(o)))
            .collect::<String>()
    };
    format!(
        "// Made by crates/theta-api/tests/app_types.rs from the operations' schemas and the golden answers; do not edit by hand (that file says how).\n\n\
         /** What each operation is asked with. */\nexport interface Arguments {{\n{}}}\n\n\
         /** What each operation answers. `?`: not in every answer. */\nexport interface Answers {{\n{}}}\n",
        table(&|o| argument(&o.input_schema, 2)),
        table(&|o| answer(answers.get(o.name).unwrap_or(&Shape::default()), 2)),
    )
}

#[test]
fn the_apps_types_are_those_of_the_operations() {
    let path = here("../theta-server/types/operations.d.ts");
    let now = typescript();
    if std::env::var_os("APP_TYPES_UPDATE").is_some_and(|v| v == "1") {
        std::fs::write(&path, &now).unwrap();
    }
    let written = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace('\r', "");
    assert!(
        written == now,
        "crates/theta-server/types/operations.d.ts is not what the schemas and the golden answers say; write it anew:\n  \
         APP_TYPES_UPDATE=1 cargo test --profile fast-test -p theta-api --test app_types"
    );
}

/// A field that is missing once, a list that was empty, keys that are data, several kinds in one place.
#[test]
fn shapes_say_what_was_seen() {
    let of = |answers: &[Value]| {
        answers
            .iter()
            .map(Shape::of)
            .fold(Shape::default(), Shape::or)
    };
    let cases = [
        (
            vec![
                serde_json::json!({"a": 1, "b": "x"}),
                serde_json::json!({"a": null}),
            ],
            "{ a: null | number; b?: string; }",
        ),
        (
            vec![serde_json::json!([]), serde_json::json!([[1], []])],
            "Array<Array<number>>",
        ),
        (vec![serde_json::json!([])], "Array<never>"),
        (
            vec![serde_json::json!({"AKs": 1}), serde_json::json!({})],
            "Record<string, number>",
        ),
        (
            vec![
                serde_json::json!({"nit": {"n": 1}}),
                serde_json::json!({"My model": {"n": 2, "m": true}}),
            ],
            "Record<string, { m?: boolean; n: number; }>",
        ),
    ];
    for (answers, want) in cases {
        let s = of(&answers);
        assert_eq!(answer(&s, 0), want);
        assert_eq!(Shape::from_json(&s.to_json()), s, "read back");
        assert!(answers.iter().all(|a| Shape::of(a).is_in(&s)));
    }
    assert!(
        !Shape::of(&serde_json::json!({"a": 1, "c": 1})).is_in(&of(&[serde_json::json!({"a": 1})]))
    );
}

#[test]
fn schemas_say_what_an_argument_may_be() {
    let schema = serde_json::json!({"type": "object", "required": ["board"], "properties": {
        "board": {"type": "string"}, "side": {"enum": ["oop", "ip"]}, "n": {"type": ["integer", "null"]}, "any": {},
        "seats": {"type": "array", "items": {"oneOf": [{"const": 1}, {"type": "object", "additionalProperties": {"type": "number"}}]}}}});
    assert_eq!(argument(&schema, 0), "{ any?: unknown; board: string; n?: number | null; seats?: Array<1 | Record<string, number>>; side?: \"oop\" | \"ip\"; }");
}
