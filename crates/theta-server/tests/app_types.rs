//! `types/server.d.ts`, the types the app's code is checked with (scripts/check-app-types.sh) of what the server answers beside the operations: a server is
//! asked for each, and its fields and their kinds are the ones written there. (The operations' own are made from their schemas and golden answers:
//! theta-api/tests/app_types.rs.)

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;
use theta_server::http::HttpServer;

mod common;
use common::ask;

/// The fields of `export interface NAME` in the file, one a line: name -> (may be missing, its type).
fn fields<'a>(types: &'a str, name: &str) -> BTreeMap<&'a str, (bool, &'a str)> {
    let start = types
        .find(&format!("export interface {name} "))
        .or(types.find(&format!("export interface {name}<")))
        .unwrap_or_else(|| panic!("no interface {name}"));
    let body = &types[start..];
    let body = &body[body.find("{\n").unwrap()..body.find("\n}").unwrap()];
    let field = |line: &'a str| {
        let (name, kind) = line.trim().strip_suffix(';')?.split_once(": ")?;
        Some((name.trim_end_matches('?'), (name.ends_with('?'), kind)))
    };
    body.lines()
        .filter(|l| !l.trim_start().starts_with("/"))
        .filter_map(field)
        .collect()
}

/// Whether a value may stand in a field of this type; the types that name another one only say "object" here.
fn fits(kind: &str, v: &Value) -> bool {
    kind.split(" | ").any(|k| match v {
        Value::Null => k == "null",
        Value::Bool(_) => k == "boolean",
        Value::Number(_) => k == "number",
        Value::String(_) => {
            k == "string" || k.starts_with(|c: char| c == '\'' || c.is_ascii_uppercase())
        }
        Value::Array(_) => k.ends_with("[]") || k.starts_with("Array<"),
        Value::Object(_) => k.starts_with(|c: char| c.is_ascii_uppercase() || c == '{'),
    }) || (v.is_object() && kind.contains('{'))
}

/// What of an answer is not as written, of the interface `name`.
fn faults(types: &str, name: &str, answer: &Value) -> Vec<String> {
    let (fields, answer) = (
        fields(types, name),
        answer
            .as_object()
            .unwrap_or_else(|| panic!("{name}: {answer}")),
    );
    let missing = fields
        .iter()
        .filter(|(k, (optional, _))| !optional && !answer.contains_key(**k))
        .map(|(k, _)| format!("{name}.{k}: not in the answer"));
    let wrong = answer
        .iter()
        .filter_map(|(k, v)| match fields.get(k.as_str()) {
            None => Some(format!("{name}.{k}: not in server.d.ts ({v})")),
            Some((_, kind)) => (!fits(kind, v)).then(|| format!("{name}.{k}: {v} is no {kind}")),
        });
    missing.chain(wrong).collect()
}

#[test]
fn the_types_say_what_the_server_answers() {
    let types =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("types/server.d.ts"))
            .unwrap()
            .replace('\r', "");
    let dir = theta_runtime::tempdir::TempDir::new("app-types");
    let server = HttpServer::bind("127.0.0.1:0", false).unwrap();
    let addr = server.addr();
    let get = |path: &str| ask(addr, "GET", path, &Value::Null).1;
    let post = |path: &str, body: Value| ask(addr, "POST", path, &body).1;
    let mut seen: Vec<(&str, Value)> = vec![
        ("FolderInfo", get("/api/fs/info")),
        ("ServerStatus", get("/api/server")),
        ("UpdateStatus", get("/api/update")),
    ];

    let file = dir.join("a.txt");
    let at = |p: &Path| {
        p.display()
            .to_string()
            .replace('%', "%25")
            .replace(' ', "%20")
            .replace('\\', "%5C")
    };
    seen.push((
        "WrittenFile",
        post(&format!("/api/fs/upload?path={}", at(&file)), json!({})),
    ));
    seen.push(("FileStat", get(&format!("/api/fs/stat?path={}", at(&file)))));
    seen.push((
        "FileStat",
        get(&format!("/api/fs/stat?path={}", at(&dir.join("none")))),
    ));
    let list = get(&format!("/api/fs/list?path={}", at(&dir)));
    seen.extend([("FileEntry", list["entries"][0].clone()), ("Listing", list)]);
    seen.push((
        "OperationInfo",
        get("/api/operations")["operations"][0].clone(),
    ));

    // A job that is done and one that failed, each with the progress it had.
    let river = json!({"board": "Kh7d2c5s9h", "pot": 6, "stack": 97, "oop_range": "AK,QQ,88", "ip_range": "KQ,JJ,99", "threads": 2, "max_iterations": 20});
    let mut empty = river.clone();
    empty["oop_range"] = json!("");
    let settled = |path: String, busy: &[&str]| loop {
        let v = get(&path);
        if !busy.contains(&v["state"].as_str().unwrap()) {
            return v;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    for args in [river, empty] {
        let id = post("/api/jobs/postflop_solve", args)["job"].clone();
        seen.push((
            "JobStatus",
            settled(format!("/api/jobs/{id}"), &["running"]),
        ));
    }

    let listed = get("/api/jobs")["jobs"].as_array().unwrap().clone();
    seen.push(("Question", get(&format!("/api/jobs/{}/arguments", listed[0]["id"]))));
    seen.extend(listed.into_iter().map(|work| ("Work", work)));

    // (An ante that takes everything leaves no decision: the session fails as it builds.)
    let hand = |ante: u32| json!({"stacks": [1000, 1000, 1000], "big_blind": 100, "small_blind": 50, "ante": ante, "ante_type": "regular", "iterations": 5});
    for args in [hand(0), hand(5000)] {
        let id = post("/api/live", args)["session"]
            .as_str()
            .unwrap()
            .to_string();
        let status = settled(format!("/api/live/{id}"), &["building", "running"]);
        if status["state"] != "failed" {
            seen.push((
                "LiveResult",
                post(&format!("/api/live/{id}/result"), json!({})),
            ));
            seen.push((
                "LiveStatus",
                post(
                    &format!("/api/live/{id}/steps"),
                    json!({"steps": [{"iterate": {"iterations": 1}}], "wait": true}),
                ),
            ));
        }
        seen.push(("LiveStatus", status));
        ask(addr, "DELETE", &format!("/api/live/{id}"), &Value::Null);
    }
    seen.extend(
        seen.clone()
            .iter()
            .filter(|(_, a)| a["progress"].is_object())
            .map(|(_, a)| ("Progress", a["progress"].clone())),
    );
    assert!(
        seen.iter().filter(|(n, _)| *n == "Progress").count() >= 2,
        "a postflop and a preflop solve say how far they are"
    );

    let refusal = |a: &Value| a["error"].is_string();
    let mut bad: Vec<String> = vec![];
    for (name, answer) in &seen {
        // (What a refusal says beside its text is the same wherever one stands: `extends Partial<Refusal>`.)
        let mut own = answer.clone();
        if refusal(answer) {
            bad.extend(faults(
                &types,
                "Refusal",
                &["error", "code", "plain", "fix", "field"]
                    .iter()
                    .filter_map(|k| Some((k.to_string(), own.get(k)?.clone())))
                    .collect(),
            ));
            for k in ["code", "plain", "fix", "field"] {
                own.as_object_mut().unwrap().remove(k);
            }
            if *name == "JobStatus" {
                own.as_object_mut().unwrap().remove("error");
            }
        }
        bad.extend(faults(&types, name, &own));
    }
    assert!(
        seen.iter().filter(|(_, a)| refusal(a)).count() >= 2,
        "a job and a live session that failed"
    );
    bad.sort();
    bad.dedup();
    assert!(
        bad.is_empty(),
        "types/server.d.ts and the server differ:\n  {}",
        bad.join("\n  ")
    );
}

#[test]
fn a_field_too_many_too_few_or_of_another_kind_is_told() {
    let types = "export interface A {\n  /** Said: once. */\n  a: number | null;\n  b?: string;\n  c: { d: number };\n}\n";
    assert_eq!(
        faults(types, "A", &json!({"a": null, "c": {}})),
        Vec::<String>::new()
    );
    assert_eq!(
        faults(types, "A", &json!({"a": "x", "b": "y", "e": 1})).len(),
        3
    );
}
