//! Random preflop hands through the API (`results/preflop_fuzz_2026-12-24`): a Monte Carlo hand written to a file and
//! read back is the same hand (settings, money, strategies, and how it goes on); and the two engines agree.
//! `THETA_FUZZ_SEEDS` for more.

use serde_json::{json, Value};
use theta_runtime::tempdir::TempDir;

struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
    fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())].clone()
    }
}

/// A random hand's arguments, big blind 100.
fn hand(d: &mut Dice, players: usize) -> Value {
    let n = 2 + d.below(players - 1);
    let stacks: Vec<f64> = (0..n).map(|_| d.pick(&[30.0, 100.0, 101.5, 250.0, 799.99, 1000.0, 2000.0, 5000.0, 20000.0])).collect();
    let (skip, straddle) = (n > 2 && d.below(5) == 0, n > 2 && d.below(6) == 0);
    let bounty = |d: &mut Dice| match d.below(3) {
        0 => Value::Null,
        1 => json!({"type": "knockout", "amount": 7.5}),
        _ => json!({"type": "progressive", "bounties": (0..n).map(|k| 3.25 * k as f64).collect::<Vec<_>>(), "factor": d.pick(&[0.0, 0.3, 1.0])}),
    };
    let equity = match d.below(7) {
        0 | 1 => json!({"model": "chip_ev"}),
        2 => json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 300, "type": d.pick(&["full", "gg_network", "no_flop_no_drop"])}}),
        3 => json!({"model": "icm", "payouts": [50, 30.5, 20], "bounty": bounty(d)}),
        4 => json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10.25], "other_stacks": [700, 1234.56], "bounty": bounty(d), "other_bounty": 4.5}),
        5 => json!({"model": "satellite", "seats": 2, "seat_value": 100, "extra": [40], "milestone": {"target": 3000}}),
        _ => json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1, "depth_3way": 1, "bounty": bounty(d)}),
    };
    let tree = d.pick(&[
        json!({"type": "push_fold"}),
        json!({"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1], "allow_sb_complete": true}),
        json!({"type": "general", "sizes_open_others": "2.2bb", "max_bet": 5000}),
    ]);
    json!({
        "stacks": stacks, "big_blind": 100, "small_blind": d.pick(&[50, 40, 100]), "ante": d.pick(&[0.0, 12.5, 100.0]),
        "ante_type": d.pick(&["regular", "bb_blind_first", "bb_ante_first"]), "skip_sb": skip, "moving_button": d.below(4) == 0,
        "straddle": if straddle { "single" } else { "off" }, "splash": d.pick(&[0.0, 0.0, 250.0]), "equity": equity, "tree": tree, "cache": false,
    })
}

/// (Null: a hand the solve never came to there.)
fn floats(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(-1.0)).collect()
}

fn seeds(default: u64) -> u64 {
    std::env::var("THETA_FUZZ_SEEDS").ok().and_then(|x| x.parse().ok()).unwrap_or(default)
}

#[test]
fn a_saved_hand_is_the_same_hand() {
    std::env::set_var("THETA_COMPAT", "fixed");
    let dir = TempDir::new("preflop-random");
    let (mut found, mut ran) = (Vec::new(), 0);
    for seed in 0..seeds(40) {
        let mut d = Dice(seed);
        let mut args = hand(&mut d, 4);
        let file = dir.join(format!("{seed}.theta")).to_string_lossy().into_owned();
        args.as_object_mut().unwrap().extend(json!({"engine": "monte_carlo", "iterations": 400, "threads": 1, "seed": 7, "save": file, "full": true}).as_object().unwrap().clone());
        let solved = match theta_api::call("nash", &args) {
            Ok(o) => o.json,
            Err(e) if e.contains("nobody has a decision") || e.contains("straddle") => continue,
            Err(e) => {
                found.push(format!("seed {seed}: {e}\n  {args}"));
                continue;
            }
        };
        ran += 1;
        let loaded = theta_api::call("load", &json!({"path": file, "full": true})).map(|o| o.json);
        let loaded = match loaded {
            Ok(x) => x,
            Err(e) => {
                found.push(format!("seed {seed}: does not open: {e}\n  {args}"));
                continue;
            }
        };
        let mut say = |what: &str, a: &Value, b: &Value| found.push(format!("seed {seed}: {what}: {} and read back {}\n  {args}", a.to_string().chars().take(300).collect::<String>(), b.to_string().chars().take(300).collect::<String>()));
        for key in ["seats", "start_equity"] {
            if !loaded[key].is_null() && solved[key] != loaded[key] {
                say(key, &solved[key], &loaded[key]);
            }
        }
        let (a, b) = (solved["nodes"].as_array().unwrap(), loaded["nodes"].as_array().unwrap());
        if a.len() != b.len() {
            say("nodes", &json!(a.len()), &json!(b.len()));
            continue;
        }
        for (x, y) in a.iter().zip(b) {
            if x["path"] != y["path"] || x["player"] != y["player"] || x["type"] != y["type"] {
                say("a node", x, y);
                break;
            }
            if let (Some(p), Some(q)) = (x["actions"].as_array(), y["actions"].as_array()) {
                let same = p.len() == q.len()
                    && p.iter().zip(q).all(|(p, q)| p["action"] == q["action"] && floats(&p["strategy"]).iter().zip(floats(&q["strategy"])).all(|(a, b)| (a - b).abs() < 2e-6));
                if !same {
                    say("a strategy", &json!([x["path"], p]), &json!(q));
                    break;
                }
            }
            if x["equity"].is_array() && x["equity"].to_string().len() < 1_000_000 {
                let flat = |v: &Value| -> Vec<f64> { v.as_array().unwrap().iter().flat_map(|r| if r.is_array() { floats(r) } else { vec![r.as_f64().unwrap()] }).collect() };
                let (p, q) = (flat(&x["equity"]), flat(&y["equity"]));
                let most = p.iter().fold(1.0f64, |a, b| a.max(b.abs()));
                if p.len() != q.len() || p.iter().zip(&q).any(|(a, b)| (a - b).abs() > 1e-6 * most) {
                    say("the money of an end", &json!([x["path"], x["equity"]]), &y["equity"]);
                    break;
                }
            }
        }
    }
    assert!(ran * 2 > seeds(40), "{ran} hands");
    assert!(found.is_empty(), "{} of {ran}:\n{}", found.len(), found.join("\n"));
}

/// Two players left, all-in or fold: the sampled solve lands on the enumerated one's EVs.
#[test]
fn both_engines_agree() {
    std::env::set_var("THETA_COMPAT", "fixed");
    let (mut found, mut ran) = (Vec::new(), 0);
    let count = seeds(40).min(400) / 2;
    for seed in 0..count {
        let mut d = Dice(seed ^ 0xe0);
        let mut args = hand(&mut d, 2);
        args["tree"] = json!({"type": "push_fold"});
        args["iterations"] = json!(400);
        args["bunching"] = json!("none");
        let exact = match theta_api::call("nash", &args) {
            Err(e) if e.contains("nobody has a decision") => continue,
            other => other.unwrap(),
        };
        args["engine"] = json!("monte_carlo");
        args["iterations"] = json!(400_000);
        args["threads"] = json!(1);
        args.as_object_mut().unwrap().remove("bunching");
        // A lone check is a decision to the enumerated engine only.
        let sampled = match theta_api::call("nash", &args) {
            Err(e) if e.contains("nobody has a decision") => continue,
            other => other.unwrap().json,
        };
        ran += 1;
        let (a, b) = (floats(&exact.json["ev"]), floats(&sampled["ev"]));
        let most = a.iter().sum::<f64>();
        if a.iter().zip(&b).any(|(a, b)| (a - b).abs() > 0.01 * most) {
            found.push(format!("seed {seed}: enumerated {a:?}, sampled {b:?}\n  {args}"));
        }
    }
    assert!(ran * 5 > count * 2, "{ran} of {count} hands compared");
    assert!(found.is_empty(), "{}", found.join("\n"));
}
