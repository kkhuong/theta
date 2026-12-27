//! The Advanced settings of Auto sizes, My hands, Play and the models, and the bonus and "solve further" requests
//! (`web/app/js/pagesettings.js`, `incentives.js`, `multiwaymodel.js`): the data alone (`tests/page_settings.mjs` in node),
//! then every setting as the page sends it, taken by the server; where it shows in the answer, it counts. Skipped with a
//! notice when node is missing.

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

fn node(args: &[&str]) -> Option<(String, String, bool)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match Command::new("node").arg(here.join("tests/page_settings.mjs")).arg(here.join("web/app/js")).args(args).output() {
        Ok(o) => Some((String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned(), o.status.success())),
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            None
        }
    }
}

/// The arguments of every setting of a page.
fn page(name: &str) -> Vec<(String, Value)> {
    static CASES: OnceLock<Option<Value>> = OnceLock::new();
    let all = CASES.get_or_init(|| {
        // As the app runs (a test process starts in HRC mode).
        theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
        let (out, err, ok) = node(&["--cases"])?;
        assert!(ok, "{err}");
        Some(serde_json::from_str(&out).unwrap())
    });
    all.as_ref().map_or_else(Vec::new, |a| a[name].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect())
}

fn with(base: &Value, more: &Value) -> Value {
    let mut a = base.clone();
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op} {args}: {e}")).json
}

fn river() -> Value {
    json!({"board": "Kh7d2c5s9h", "pot": 6, "stack": 20, "oop_range": "AA,KQs,QJs,76s,99:0.5", "ip_range": "KK,AKs,JTs,A5s,T9s",
           "bets": {"river": {"bet": "75,a", "raise": "a"}}, "cap": 2, "accuracy": 0.5, "threads": 1})
}

#[test]
fn the_settings_send_read_back_and_refuse() {
    if let Some((_, err, ok)) = node(&[]) {
        assert!(ok, "page settings checks failed:\n{err}");
    }
}

#[test]
fn auto_sizes_takes_every_setting() {
    let base = json!({"spot": river(), "streets": ["river"], "bets": "33,75,150,a", "raises": "55,a", "max_bets": 1});
    for (k, more) in page("auto") {
        let r = call("postflop_auto_sizing", &with(&base, &more));
        assert!(r["handle"].is_string(), "{k}");
    }
}

#[test]
fn my_hands_takes_every_setting() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../theta-api/tests/data/my_hands.txt")).unwrap();
    // One flop at a low accuracy: a setting must be taken, and seen in the answer.
    let base = json!({"text": text, "max_postflop": 1, "accuracy": 10, "max_iterations": 20});
    // Accuracy and iterations each count only when the other one does not stop the solve first.
    let free = with(&base, &json!({"max_iterations": 200}));
    let tight = with(&base, &json!({"accuracy": 0.05}));
    let losses = |r: &Value| r["decisions"].as_array().unwrap().iter().filter(|d| d["street"] != "preflop").map(|d| d["mix"].clone()).collect::<Vec<_>>();
    let cases = page("hands");
    if cases.is_empty() {
        return;
    }
    let plain = call("my_hands", &base);
    assert!(!losses(&plain).is_empty());
    for (k, more) in cases {
        let from = match k.as_str() {
            "accuracy" => &free,
            "maxIterations" => &tight,
            _ => &base,
        };
        let r = call("my_hands", &with(from, &more));
        let plain = if from == &base { plain.clone() } else { call("my_hands", from) };
        match k.as_str() {
            "why" => assert!(r["decisions"].as_array().unwrap().iter().all(|d| d["whys"].as_array().is_none_or(|w| w.is_empty())), "{k}"),
            _ => assert_ne!(losses(&r), losses(&plain), "{k} changes nothing"),
        }
    }
}

#[test]
fn a_match_takes_every_setting() {
    let base = json!({"stack_bb": 20, "ante": "none", "time_ms": 100, "stateless": true, "seed": 5});
    for (k, more) in page("play") {
        let r = call("play_new", &with(&base, &more));
        assert!(r["hand"].is_object(), "{k}: {r}");
    }
}

#[test]
fn a_vault_model_takes_every_setting() {
    // windows: not there on any system
    let base = json!({"db": "/no/such/vault.db"});
    for (k, more) in page("vault") {
        let e = theta_api::call("model_from_vault", &with(&base, &more)).err().unwrap();
        assert!(e.contains("vault.db"), "{k}: {e}");
    }
}

#[test]
fn a_model_and_a_bonus_change_the_solve() {
    let cases = page("model");
    if cases.is_empty() {
        return;
    }
    let handle = call("postflop_solve", &river())["handle"].clone();
    let base = json!({"handle": handle, "model": "nit", "player": "ip", "aggressor": "ip"});
    for (k, more) in cases {
        let r = theta_api::call("postflop_play_as_model", &with(&base, &more));
        // A river spot has no flop or turn decision to lock: said, not ignored.
        if k == "streets" {
            assert!(r.is_err() || r.unwrap().json["model"]["decisions"] == 0, "{k}");
        } else {
            assert!(r.unwrap().json["model"]["decisions"].as_u64().unwrap() > 0, "{k}");
        }
    }
    call("postflop_play_as_model", &json!({"handle": handle, "off": true}));
    // The bonus as the dialog sends it (incentives.js): the range takes the action it is on.
    call("postflop_resolve", &json!({"handle": handle, "accuracy": 0.5}));
    let bets = || call("postflop_node", &json!({"handle": handle, "line": "r:0"}))["actions"][1]["frequency"].as_f64().unwrap();
    let before = bets();
    call("postflop_incentives", &json!({"handle": handle, "line": "r:0", "incentives": [0, 2, 0]}));
    call("postflop_resolve", &json!({"handle": handle, "accuracy": 0.5}));
    assert!(bets() > before + 0.3, "{before} -> {}", bets());
}

/// A saved 3-way solve goes on from where it was ("Solve further").
#[test]
fn a_three_way_solve_goes_further() {
    let dir = theta_runtime::tempdir::TempDir::new("page-settings");
    let (a, b) = (dir.join("a.theta"), dir.join("b.theta"));
    let spot = json!({"board": "Kh7d2c5s9h", "pot": 9, "players": [
        {"name": "SB", "stack": 20, "range": "AA,KQs,76s"}, {"name": "BB", "stack": 20, "range": "KK,AKs,T9s"}, {"name": "BTN", "stack": 20, "range": "77,A5s,JTs"}],
        "bets": {"river": {"bet": [75], "raise": []}}, "iterations": 20, "target_exploitability": 0.0001, "ante": 0, "save": a});
    let first = call("postflop_solve_multiway", &spot)["iterations"].as_u64().unwrap();
    let r = call("postflop_load_multiway", &json!({"file": a, "iterations": 30, "target_exploitability": 0.0001, "save": b, "detail_depth": 1, "hand_evs": true}));
    assert_eq!((first, &r["iterations"]), (20, &json!(50)));
    assert!(b.exists());
}
