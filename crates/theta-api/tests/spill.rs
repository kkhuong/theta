//! The resource manager's memory budget for open postflop spots (refactor phase 4): over
//! `THETA_OPEN_SOLVES_MB`, the spot used longest ago goes to a `.theta` file and comes back on use with the
//! same numbers. Its own process (the budget is read once): nextest runs each test file's tests apart, and
//! this file has one test.

use theta_runtime::tempdir::TempDir;
use serde_json::{json, Value};

fn solve(handle: &str, pot: u32) -> Value {
    theta_api::call(
        "postflop_solve",
        &json!({"board": "Ks7s2h5h", "pot": pot, "ante": 0, "stack": 200, "oop_range": "AA,KK,QQ,AK,AQ,KQ,K7s,76s,55", "ip_range": "QQ-22,AQ,AJ,KJ,QJ,JT,98s",
                "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}}, "max_iterations": 40, "accuracy": 0, "handle": handle, "threads": 2}),
    )
    .unwrap()
    .json
}

fn node(handle: &str, line: &str) -> Value {
    theta_api::call("postflop_node", &json!({"handle": handle, "line": line, "hands": true})).unwrap().json
}

fn registry(name: &str) -> theta_runtime::registry::Stats {
    theta_runtime::registry::report().into_iter().find(|s| s.name == name).expect("registered")
}

#[test]
fn idle_spots_spill_and_come_back_the_same() {
    std::env::set_var("THETA_OPEN_SOLVES_MB", "1");
    // As on a machine of 11 cores, whatever this one has: what a spot needs goes with its threads, and these ask for 2.
    if std::env::var_os("THETA_THREADS").is_none() {
        std::env::set_var("THETA_THREADS", "11");
    }
    std::env::set_var("THETA_CACHE", "off");
    std::env::set_var("THETA_TUNE", "off");
    let cache = TempDir::new("spill");
    std::env::set_var("THETA_CACHE_DIR", &*cache);
    solve("a", 100);
    let before = [node("a", ""), node("a", "check"), node("a", "bet 50")];
    // A second spot over the budget: "a" is idle, so it goes to disk.
    solve("b", 120);
    let s = registry("postflop.spots");
    assert!(s.spilled >= 1, "{s:?}");
    assert_eq!(s.entries, 2);
    // Reading "a" brings it back (and "b" goes out in its place).
    let after = [node("a", ""), node("a", "check"), node("a", "bet 50")];
    assert_eq!(before, after, "the same numbers after a spill and a reload");
    // It keeps solving from where it was: a lock and a resolve work on the reloaded tree.
    let r = theta_api::call("postflop_resolve", &json!({"handle": "a", "max_iterations": 5, "accuracy": 0}));
    assert!(r.is_ok(), "{r:?}");
    // Two names that are one file name after every sign in it became "_": each comes back as itself.
    for (one, other) in [("BTN vs BB", "BTN_vs_BB"), ("K♠7♦2♣", "K♥7♦2♣")] {
        solve(one, 140);
        solve(other, 160);
        let read = || [node(one, ""), node(one, "bet 50"), node(other, ""), node(other, "bet 50")];
        let before = read();
        node("a", "");
        assert!(registry("postflop.spots").spilled >= 3, "both are set aside");
        assert_eq!(before, read(), "{one}, {other}");
        for h in [one, other] {
            theta_api::call("postflop_close", &json!({"handle": h})).unwrap();
        }
    }
    // Less memory than its storage needs when it is read back: a smaller one, said, and the exact numbers stay while it is open.
    let wide = |more: Value| {
        let range = "22+,A2s+,K8s+,Q9s+,J9s+,T9s,98s,87s,A9o+,KTo+,QJo";
        let mut a = json!({"board": "Ks7s2h5h", "pot": 100, "ante": 0, "stack": 300, "oop_range": range, "ip_range": range, "handle": "wide", "threads": 2,
                           "bets": {"turn": {"bet": [50, 100]}, "river": {"bet": [50, 100]}}, "max_iterations": 10, "accuracy": 0, "storage": "f32"});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::call("postflop_solve", &a).unwrap().json
    };
    let size = |storage: &str| wide(json!({"storage": storage, "estimate_only": true}))["estimate"]["memory_bytes"].as_f64().unwrap() / 1048576.0;
    let (f32, sixteen) = (size("f32"), size("16bit"));
    // Read back where there is room for it with the threads and the limit it was asked with, and only just: as it was.
    for (what, more, room) in [("its threads", json!({}), f32.ceil()), ("its memory limit", json!({"memory_mb": 1000}), sixteen.floor())] {
        wide(more);
        node("a", "");
        std::env::set_var("THETA_MEMORY_MB", room.to_string());
        let n = node("wide", "");
        std::env::remove_var("THETA_MEMORY_MB");
        assert!(n["results"].get("storage_note").is_none_or(Value::is_null), "{what}, {room} MB: {}", n["results"]);
    }
    let between = ((f32 + sixteen) / 2.0).round();
    assert!(sixteen < between && between < f32, "{sixteen} {f32}");
    wide(json!({}));
    node("a", "");
    std::env::set_var("THETA_MEMORY_MB", between.to_string());
    let n = node("wide", "");
    std::env::remove_var("THETA_MEMORY_MB");
    let note = n["results"]["storage_note"].as_str().unwrap_or_else(|| panic!("{}", n["results"]));
    let exact = note.split(" are in ").nth(1).and_then(|n| n.split(" until ").next()).unwrap_or("");
    assert!(note.contains("16bit") && std::path::Path::new(exact).is_file(), "{note}");
    // The change goes into its next file, with the iteration.
    let file = cache.join("wide.theta").to_string_lossy().into_owned();
    theta_api::call("postflop_save", &json!({"handle": "wide", "save": file})).unwrap();
    theta_api::call("postflop_close", &json!({"handle": "wide"})).unwrap();
    let change = theta_api::call("postflop_load", &json!({"file": file, "handle": "wide"})).unwrap().json["file_info"]["changes"][0].clone();
    assert_eq!((&change["what"], &change["from"], &change["to"], &change["at_iteration"]), (&json!("storage"), &json!("f32"), &json!("16bit"), &json!(10)));
    theta_api::call("postflop_close", &json!({"handle": "wide"})).unwrap();
    assert!(!std::path::Path::new(exact).exists());
    let open = theta_api::call("postflop_close", &json!({"handle": ""})).unwrap().json;
    assert_eq!(open["open"], json!(["a", "b"]));
    theta_api::call("postflop_close", &json!({"handle": "all"})).unwrap();
    assert_eq!(registry("postflop.spots").entries, 0);
    // Every storage counts for what it holds: one spot of 16 bits, compact or low memory is over the limit too, says its size, and comes back the same.
    solve("a", 100);
    for more in [json!({"storage": "16bit"}), json!({"storage": "compact"}), json!({"storage": "f32", "low_memory": true})] {
        let r = wide(more.clone());
        let (said, needs) = (r["tree"]["memory_mb"].as_f64().unwrap(), r["run"]["estimate"]["memory_bytes"].as_f64().unwrap() / 1e6);
        assert!(said > 1.0 && said < needs, "{more}: {said} MB of {needs}");
        let before = node("wide", "");
        let spilled = registry("postflop.spots").spilled;
        node("a", "");
        let s = registry("postflop.spots");
        assert!(s.resident_bytes < 4 << 20 && s.spilled > 0, "{more}: {s:?}, {spilled} before");
        assert_eq!(node("wide", ""), before, "{more}");
    }
}
