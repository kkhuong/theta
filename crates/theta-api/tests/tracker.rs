//! Replays HRC's tracker database import as far as it goes without a database:
//! `tests/data/tracker.json` holds filters with the SQL text HRC's `C_pQ_` (HEM2) and `C_pR_`
//! (PT4) built for them, and rows with the hands HRC made of them through a stand-in
//! connection (`re/harness/compare_tracker.py --save`). The `tracker_import` operation must
//! give the same. Nothing here says the queries suit a real tracker database.

use serde_json::{json, Value};

#[test]
fn tracker_import_matches_hrc() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/tracker.json");
    let cases: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let (mut queries, mut hands) = (0, 0);
    for case in cases.as_array().unwrap() {
        let out = theta_api::call("tracker_import", &case["args"]).unwrap().json;
        if let Some(sql) = case.get("sql") {
            queries += 1;
            assert_eq!(&out["sql"], sql, "{}", case["args"]);
            continue;
        }
        let hrc = &case["hrc"];
        assert!(hrc["throws"].is_null());
        assert_eq!(out["log"], hrc["log"]);
        let expected = hrc["hands"].as_array().unwrap();
        let got = out["hands"].as_array().unwrap();
        assert_eq!(expected.len(), got.len());
        for (i, (want, have)) in expected.iter().zip(got).enumerate() {
            hands += 1;
            let dates = &out["dates"][i];
            let stacks: Vec<i64> =
                have["players"].as_array().unwrap().iter().map(|p| (p["stack"].as_f64().unwrap() * 100.0).round() as i64).collect();
            let t = &want["tournament"];
            // (Winamax: table, hand of the table, time. HRC keeps the time, which hands of two tables can share.)
            let id = have["id"].as_str().map(|id| if have["site"] == "winamax" { id.rsplit('-').next().unwrap_or(id) } else { id });
            assert_eq!(
                json!([want["id"], want["date"], t["id"], t["first"], t["last"], want["stacks"]]),
                json!([id, dates["date"], have["tournament"]["id"], dates["first"], dates["last"], stacks]),
                "hand {i}"
            );
            assert_eq!(t["buyIn"].as_f64(), have["tournament"]["buy_in"].as_f64(), "hand {i}");
            assert_eq!(t["fee"].as_f64(), have["tournament"]["fee"].as_f64(), "hand {i}");
            assert_eq!(t["runners"].as_i64(), have["tournament"]["entrants"].as_i64(), "hand {i}");
            assert_eq!(want["hero"].as_i64().unwrap(), have["hero"].as_i64().unwrap_or(-1), "hand {i}");
        }
    }
    assert!(queries >= 14 && hands >= 12, "{queries} queries, {hands} hands");
}
