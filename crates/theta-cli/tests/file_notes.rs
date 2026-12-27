//! `theta postflop node`, `lock` and `ladder` say on stderr what the opened file has to say; stdout is the answer alone.

use serde_json::{json, Value};
use std::process::Command;

fn theta(args: &[&str], memory: Option<&str>) -> (Value, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_theta"));
    c.args(args).arg("--json").env("THETA_CACHE", "off").env("THETA_TUNE", "off");
    if let Some(mb) = memory {
        c.env("THETA_MEMORY_MB", mb);
    }
    let out = c.output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{args:?}: {err}");
    (serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{args:?}: {e}")), err)
}

#[test]
fn a_file_opened_in_another_storage_is_said_on_stderr() {
    let d = theta_runtime::tempdir::TempDir::new("cli-file-notes");
    let file = d.join("spot.theta").to_string_lossy().into_owned();
    let range = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,A7o+,KTo+,QTo+,JTo";
    let spot = |more: Value| {
        let mut a = json!({"board": "Ks7d2c4h", "pot": 100, "ante": 0, "stack": 400, "oop_range": range, "ip_range": range, "bets": {"turn": {"bet": "33,66"}, "river": {"bet": "33,66,100"}},
            "max_iterations": 2, "accuracy": 0, "threads": 2, "device": "cpu", "storage": "f32"});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a.to_string()
    };
    let mb = |storage: &str| theta(&["call", "postflop_solve", &spot(json!({"storage": storage, "estimate_only": true}))], None).0["estimate"]["memory_bytes"].as_f64().unwrap() / 1048576.0;
    let between = format!("{:.0}", (mb("f32") + mb("16bit")) / 2.0);
    theta(&["call", "postflop_solve", &spot(json!({"save": file}))], None);
    let node = ["postflop", "node", file.as_str(), "--line", ""];
    assert!(!theta(&node, None).1.contains("note:"));
    let (answer, err) = theta(&node, Some(&between));
    assert!(err.contains("note: solved in storage f32 and opened in 16bit"), "{err}");
    assert!(answer["actions"].is_array());
}
