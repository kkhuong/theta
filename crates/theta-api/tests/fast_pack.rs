//! Fast packs (theta_study::packs) with the solve cache on: a pack run pins its answers, a Fast question about a
//! pack spot is answered by the exact (Default) answer from the cache, clear removes the pack's answers, and a pinned
//! entry survives the cache's size limit. One test: it turns the cache on for this process.

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

#[test]
fn pack_answers_fast_questions_from_the_cache() {
    let dir = TempDir::new("fast-pack");
    std::env::set_var("THETA_CACHE", "on");
    std::env::set_var("THETA_TUNE", "off");
    std::env::set_var("THETA_CACHE_DIR", &*dir);
    // A tiny limit: unpinned entries are evicted at once, pinned ones stay.
    std::env::set_var("THETA_CACHE_MB", "0");

    let river = json!({"pot": 20, "ante": 0, "stack": 80, "oop_range": "AA,KK,QQ,AK,76s", "ip_range": "AA,KK,JJ,AQ,98s",
                       "bets": {"river": {"bet": "75", "raise": "a"}}, "threads": 2});
    let pack = json!({"name": "test-pack", "title": "test", "items": [
        {"label": "river", "operation": "postflop_solve", "args": river, "boards": ["Kh7d2c5s3h", "Ah8d4c2s9h"]},
        {"label": "push/fold", "operation": "nash", "args": {"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0}}]});

    let st = call("fast_pack", &json!({"action": "status", "pack": pack}));
    assert_eq!((st["spots"].as_u64(), st["ready"].as_u64()), (Some(3), Some(0)));
    let run = call("fast_pack", &json!({"action": "run", "pack": pack}));
    assert_eq!(run["solved"].as_array().unwrap().len(), 3, "{run}");
    assert_eq!(run["ready"], 3, "pinned entries survive a 0 MB cache: {run}");
    assert!(run["quality"]["verdict"].is_string(), "{run}");
    let shown = call("fast_pack", &json!({"action": "show", "pack": pack}));
    assert!(shown["list"].as_array().unwrap().iter().all(|s| s["ready"] == true));
    assert!(shown["disk_bytes"].as_u64().unwrap() > 0);

    // A Fast question about a pack spot: the Default answer, from the cache.
    let mut q = shown["list"][0]["args"].clone();
    q["mode"] = json!("fast");
    q["handle"] = json!("q");
    let r = call("postflop_solve", &q);
    assert_eq!(r["cached"], true);
    assert_eq!(r["mode"], "default");
    assert_eq!(r["accuracy"]["default_from_cache"], true);
    assert_eq!(r["accuracy"]["exact_available"], false);
    assert!(r["exploitability_pct"].as_f64().unwrap() <= 0.5);
    // The spot is open under the handle asked for.
    assert!(call("postflop_node", &json!({"handle": "q", "line": ""}))["actions"].is_array());
    call("postflop_close", &json!({"handle": "q"}));
    let mut n = shown["list"][2]["args"].clone();
    n["mode"] = json!("fast");
    let r = call("nash", &n);
    assert_eq!((r["cached"].clone(), r["mode"].clone(), r["iterations"].clone()), (json!(true), json!("default"), json!(300)));

    // A Fast question not in the pack is solved in Fast mode (and, unpinned, not kept by a 0 MB cache).
    let mut other = shown["list"][0]["args"].clone();
    other["board"] = json!("Qh7d2c5s3h");
    other["mode"] = json!("fast");
    let r = call("postflop_solve", &other);
    assert_eq!(r["mode"], "fast");
    assert!(r.get("cached").is_none());
    call("postflop_close", &json!({"handle": r["handle"]}));

    let cleared = call("fast_pack", &json!({"action": "clear", "pack": pack}));
    assert_eq!(cleared["removed"], 3);
    assert_eq!(call("fast_pack", &json!({"action": "status", "pack": pack}))["ready"], 0);

    // Answers the cache had before the pack are the pack's too, and stay.
    std::env::set_var("THETA_CACHE_MB", "100");
    let hand = &shown["list"][2]["args"];
    call("nash", hand);
    let small = json!({"name": "small", "items": [{"operation": "nash", "args": hand}]});
    let run = call("fast_pack", &json!({"action": "run", "pack": small}));
    assert_eq!((&run["already"], run["solved"].as_array().unwrap().len(), run["failed"].as_array().unwrap().len()), (&json!(1), 0, 0), "{run}");
    assert!(call("fast_pack", &json!({"action": "status", "pack": small}))["disk_bytes"].as_u64().unwrap() > 0, "not pinned");
    // Items whose answers the cache does not keep, and a cache that is off: said, before anything is solved.
    let mut unkept = hand.clone();
    unkept["cache"] = json!(false);
    let mut written = hand.clone();
    written["json_export"] = json!({"output": dir.join("x.json").to_string_lossy()});
    let odd = json!({"name": "odd", "items": [{"operation": "nash", "args": unkept}, {"operation": "nash", "args": written}]});
    let run = call("fast_pack", &json!({"action": "run", "pack": odd}));
    assert_eq!((run["solved"].as_array().unwrap().len(), run["failed"].as_array().unwrap().len()), (0, 2), "{run}");
    assert!(run["failed"][0]["error"].as_str().unwrap().contains("cache: false") && run["failed"][1]["error"].as_str().unwrap().contains("json_export"), "{run}");
    std::env::set_var("THETA_CACHE", "off");
    let run = call("fast_pack", &json!({"action": "run", "pack": small}));
    std::env::set_var("THETA_CACHE", "on");
    assert_eq!((run["solved"].as_array().unwrap().len(), run["failed"].as_array().unwrap().len()), (0, 1), "{run}");
    // The built-in pack lists and expands.
    let list = call("fast_pack", &json!({}));
    assert!(list["packs"].as_array().unwrap().iter().any(|p| p["name"] == "mtt-40bb" && p["spots"].as_u64() == Some(26)));
}
