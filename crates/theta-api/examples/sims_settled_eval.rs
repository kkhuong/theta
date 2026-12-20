//! The early (settled) stop of the app's Sims solves against solving to the full target
//! (results/sims_settled_2026-12-20): for each spot and target, `postflop_solve` without the check (the full target,
//! as Sims solved before) and with `settle: "early"` (as Sims solves now), on the same arguments, then the nodes the
//! Sims screen shows first read from both: the root, the in-position player's first decision after a check, every
//! decision one step after those (the answers to the first bets), and on a flop or turn the first decision of the
//! next street after check-check on its first card (not tracked by the check: a control).
//!
//!   cargo run --release -p theta-api --example sims_settled_eval -- SPOTS.json OUT.json TARGET[,TARGET...] [REPS]
//!
//! SPOTS.json: [{"id", "args"}] (results/sims_settled_2026-12-20/spots.sn writes it). OUT.json: per spot and target,
//! both runs' wall time, iterations, exploitability, stop reason, game values, and per node the action frequencies and
//! EVs of both, with the largest frequency difference (percentage points) and EV difference (chips; the spots' chips
//! are big blinds except the toy). REPS: timing repeats per side (median kept; default 1), alternating the order.

use serde_json::{json, Value};
use std::time::Instant;

fn call(op: &str, args: &Value) -> Value {
    theta_api::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// One solve: (wall seconds, answer, nodes read). `paths` gives the nodes to read from the answer.
fn solve(args: &Value, paths: impl Fn(&Value) -> Vec<String>) -> (f64, Value, Vec<(String, Value)>) {
    let t = Instant::now();
    let r = call("postflop_solve", args);
    let wall = t.elapsed().as_secs_f64();
    let handle = r["handle"].clone();
    let paths = paths(&r);
    let nodes = paths
        .iter()
        .filter_map(|p| theta_api::call("postflop_node", &json!({"handle": handle, "line": p})).ok().map(|o| (p.clone(), o.json)))
        .collect();
    call("postflop_close", &json!({"handle": handle}));
    (wall, r, nodes)
}

/// The nodes to compare: the tracked decisions of the early run, plus the next street's first decision after
/// check-check on its first card (when there is a next street and that line exists).
fn control_path(args: &Value) -> Result<Option<String>, String> {
    // A 0-iteration solve builds the tree; its chance node lists the next street's cards.
    let cards = args["board"].as_str().unwrap_or("").split_whitespace().collect::<String>().len() / 2;
    if cards >= 5 {
        return Ok(None);
    }
    let probe = call("postflop_solve", &json!({"board": args["board"], "pot": args["pot"], "stack": args["stack"],
        "oop_range": args["oop_range"], "ip_range": args["ip_range"], "bets": args["bets"], "cap": args["cap"],
        "max_iterations": 0, "cache": false}));
    let h = probe["handle"].clone();
    let chance = theta_api::call("postflop_node", &json!({"handle": h, "line": "r:0:c:c"})).map(|o| o.json);
    call("postflop_close", &json!({"handle": h}));
    let card = chance.ok().and_then(|c| c["cards"].as_array().and_then(|a| a.first().and_then(Value::as_str).map(String::from)));
    Ok(card.map(|c| format!("r:0:c:c:{c}")))
}

fn actions(n: &Value) -> Vec<(String, f64, f64)> {
    n["actions"].as_array().map_or(vec![], |a| {
        a.iter().map(|x| (x["token"].as_str().unwrap_or("").to_string(), x["frequency"].as_f64().unwrap_or(f64::NAN), x["ev"].as_f64().unwrap_or(f64::NAN))).collect()
    })
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let spots: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&a[1]).expect("SPOTS.json")).expect("JSON");
    let targets: Vec<f64> = a[3].split(',').map(|x| x.parse().unwrap()).collect();
    let reps: usize = a.get(4).map_or(1, |x| x.parse().unwrap());
    let mut out = vec![];
    for s in &spots {
        let id = s["id"].as_str().unwrap();
        let control = control_path(&s["args"]).unwrap();
        for &t in &targets {
            let mut base = s["args"].clone();
            base["accuracy"] = json!(t);
            base["max_iterations"] = json!(4000);
            base["cache"] = json!(false);
            let mut early = base.clone();
            early["settle"] = json!("early");
            // The early run tells which decisions it tracked; both runs read those and the control node.
            let none = |_: &Value| vec![];
            let ctl = control.clone();
            let (we, re, ne) = solve(&early, |r| {
                let mut p: Vec<String> = r["run"]["settle"]["decisions"].as_array().map_or(vec![], |d| d.iter().filter_map(|x| x.as_str().map(String::from)).collect());
                p.extend(ctl.clone());
                p
            });
            let paths: Vec<String> = ne.iter().map(|x| x.0.clone()).collect();
            let (wf, rf, nf) = solve(&base, |_| paths.clone());
            let (mut walls_e, mut walls_f) = (vec![we], vec![wf]);
            for i in 1..reps {
                if i % 2 == 1 {
                    walls_f.push(solve(&base, none).0);
                    walls_e.push(solve(&early, none).0);
                } else {
                    walls_e.push(solve(&early, none).0);
                    walls_f.push(solve(&base, none).0);
                }
            }
            let mut nodes = vec![];
            let (mut worst_pp, mut worst_ev) = (0f64, 0f64);
            for ((p, x), (_, y)) in ne.iter().zip(nf.iter()) {
                let (ax, ay) = (actions(x), actions(y));
                let mut pp = 0f64;
                let mut ev = 0f64;
                for ((tx, fx, ex), (_, fy, ey)) in ax.iter().zip(ay.iter()) {
                    let _ = tx;
                    pp = pp.max((fx - fy).abs() * 100.0);
                    // An action's EV matters as far as the range takes it: weight by the larger frequency.
                    if fx.max(*fy) >= 0.01 {
                        ev = ev.max((ex - ey).abs());
                    }
                }
                let tracked = control.as_deref() != Some(p.as_str());
                if tracked {
                    worst_pp = worst_pp.max(pp);
                    worst_ev = worst_ev.max(ev);
                }
                nodes.push(json!({"path": p, "tracked": tracked, "player": x["player"], "max_pp": pp, "max_action_ev": ev,
                    "early": ax.iter().map(|(t, f, e)| json!([t, f, e])).collect::<Vec<_>>(),
                    "full": ay.iter().map(|(t, f, e)| json!([t, f, e])).collect::<Vec<_>>()}));
            }
            let gv = |r: &Value, k: &str| r["game_value"][k].as_f64().unwrap_or(f64::NAN);
            let row = json!({
                "id": id, "target_pct": t,
                "early": {"wall_s": median(walls_e.clone()), "walls": walls_e, "iterations": re["run"]["iterations"], "exploitability_pct": re["exploitability_pct"],
                          "stopped_by": re["run"]["stopped_by"], "settled": re["run"]["settle"]["settled"], "movement_pp": re["run"]["settle"]["movement_pp"],
                          "floor_pct": re["run"]["settle"]["floor_pct"], "game_value": re["game_value"]},
                "full": {"wall_s": median(walls_f.clone()), "walls": walls_f, "iterations": rf["run"]["iterations"], "exploitability_pct": rf["exploitability_pct"], "game_value": rf["game_value"]},
                "game_value_diff": {"oop": gv(&re, "oop") - gv(&rf, "oop"), "ip": gv(&re, "ip") - gv(&rf, "ip")},
                "pot": s["args"]["pot"],
                "max_pp_tracked": worst_pp, "max_action_ev_tracked": worst_ev,
                "nodes": nodes,
            });
            eprintln!("{id} {t}%: early {} it {:.2}s ({}) / full {} it {:.2}s; max {:.2} pp, EV {:.3}",
                re["run"]["iterations"], median(walls_e), re["run"]["stopped_by"], rf["run"]["iterations"], median(walls_f), worst_pp, worst_ev);
            out.push(row);
            std::fs::write(&a[2], serde_json::to_string_pretty(&out).unwrap()).unwrap();
        }
    }
}
