//! Break packs (theta_study::packs) with the solve cache on: a pack run pins its answers, a Break question about a
//! pack spot is answered by the exact (Home) answer from the cache, clear removes the pack's answers, and a pinned
//! entry survives the cache's size limit. One test: it turns the cache on for this process.

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

#[test]
fn pack_answers_break_questions_from_the_cache() {
    let dir = TempDir::new("break-pack");
    std::env::set_var("THETA_CACHE", "on");
    std::env::set_var("THETA_TUNE", "off");
    std::env::set_var("THETA_CACHE_DIR", &*dir);
    // A tiny limit: unpinned entries are evicted at once, pinned ones stay.
    std::env::set_var("THETA_CACHE_MB", "0");

    let river = json!({"pot": 20, "stack": 80, "oop_range": "AA,KK,QQ,AK,76s", "ip_range": "AA,KK,JJ,AQ,98s",
                       "bets": {"river": {"bet": "75", "raise": "a"}}, "threads": 2});
    let pack = json!({"name": "test-pack", "title": "test", "items": [
        {"label": "river", "operation": "postflop_solve", "args": river, "boards": ["Kh7d2c5s3h", "Ah8d4c2s9h"]},
        {"label": "push/fold", "operation": "nash", "args": {"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50}}]});

    let st = call("break_pack", &json!({"action": "status", "pack": pack}));
    assert_eq!((st["spots"].as_u64(), st["ready"].as_u64()), (Some(3), Some(0)));
    let run = call("break_pack", &json!({"action": "run", "pack": pack}));
    assert_eq!(run["solved"].as_array().unwrap().len(), 3, "{run}");
    assert_eq!(run["ready"], 3, "pinned entries survive a 0 MB cache: {run}");
    let shown = call("break_pack", &json!({"action": "show", "pack": pack}));
    assert!(shown["list"].as_array().unwrap().iter().all(|s| s["ready"] == true));
    assert!(shown["disk_bytes"].as_u64().unwrap() > 0);

    // A Break question about a pack spot: the Home answer, from the cache.
    let mut q = shown["list"][0]["args"].clone();
    q["mode"] = json!("break");
    q["handle"] = json!("q");
    let r = call("postflop_solve", &q);
    assert_eq!(r["cached"], true);
    assert_eq!(r["mode"], "home");
    assert_eq!(r["accuracy"]["home_from_cache"], true);
    assert_eq!(r["accuracy"]["exact_available"], false);
    assert!(r["exploitability_pct"].as_f64().unwrap() <= 0.5);
    // The spot is open under the handle asked for.
    assert!(call("postflop_node", &json!({"handle": "q", "line": ""}))["actions"].is_array());
    call("postflop_close", &json!({"handle": "q"}));
    let mut n = shown["list"][2]["args"].clone();
    n["mode"] = json!("break");
    let r = call("nash", &n);
    assert_eq!((r["cached"].clone(), r["mode"].clone(), r["iterations"].clone()), (json!(true), json!("home"), json!(300)));

    // A Break question not in the pack is solved in Break mode (and, unpinned, not kept by a 0 MB cache).
    let mut other = shown["list"][0]["args"].clone();
    other["board"] = json!("Qh7d2c5s3h");
    other["mode"] = json!("break");
    let r = call("postflop_solve", &other);
    assert_eq!(r["mode"], "break");
    assert!(r.get("cached").is_none());
    call("postflop_close", &json!({"handle": r["handle"]}));

    let cleared = call("break_pack", &json!({"action": "clear", "pack": pack}));
    assert_eq!(cleared["removed"], 3);
    assert_eq!(call("break_pack", &json!({"action": "status", "pack": pack}))["ready"], 0);
    // The built-in pack lists and expands.
    let list = call("break_pack", &json!({}));
    assert!(list["packs"].as_array().unwrap().iter().any(|p| p["name"] == "mtt-40bb" && p["spots"].as_u64() == Some(26)));
}
