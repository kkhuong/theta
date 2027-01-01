//! Replays HRC's tracker database import as far as it goes without a database:
//! `tests/data/tracker.json` holds filters with the SQL text HRC's `C_pQ_` (HEM2) and `C_pR_`
//! (PT4) built for them, and rows with the hands HRC made of them through a stand-in
//! connection (`re/harness/compare_tracker.py --save`). The `tracker_import` operation must
//! give the same. Nothing here says the queries suit a real tracker database.

use serde_json::{json, Value};
use theta_runtime::recordings::Cases;

#[test]
fn tracker_import_matches_hrc() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/tracker.json");
    let answers = Cases::read(path).check(|case, want| {
        let out = theta_api::call("tracker_import", &case["args"]).unwrap().json;
        if want.get("sql").is_some() {
            return json!({"sql": out["sql"]});
        }
        let hand = |(hand, dates): (&Value, &Value)| {
            let t = &hand["tournament"];
            let stacks: Vec<i64> = hand["players"].as_array().unwrap().iter().map(|p| (p["stack"].as_f64().unwrap() * 100.0).round() as i64).collect();
            // (Winamax: table, hand of the table, time. HRC keeps the time, which hands of two tables can share.)
            let id = hand["id"].as_str().map(|id| if hand["site"] == "winamax" { id.rsplit('-').next().unwrap_or(id) } else { id });
            json!({
                "id": id, "date": dates["date"], "stacks": stacks, "hero": hand["hero"].as_i64().unwrap_or(-1),
                "tournament": {"id": t["id"], "first": dates["first"], "last": dates["last"], "buyIn": t["buy_in"], "fee": t["fee"], "runners": t["entrants"]},
            })
        };
        let hands: Vec<Value> = out["hands"].as_array().unwrap().iter().zip(out["dates"].as_array().unwrap()).map(hand).collect();
        json!({"hands": hands, "log": out["log"], "throws": null})
    });
    let hands: usize = answers.iter().filter_map(|a| a["hands"].as_array()).map(Vec::len).sum();
    let queries = answers.iter().filter(|a| a["sql"].is_string()).count();
    assert!(queries >= 14 && hands >= 12, "{queries} queries, {hands} hands");
}
