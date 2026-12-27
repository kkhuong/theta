//! Old generator, its lines are refused by the trainers; use `theta datagen` (datagen/README.md, "To remove").
//!
//! Leaf nets against the exact answers of `leafnet_situations`: per spot, player and net, how far the net is off. One JSON line each, so
//! that a script can group, weigh and compare them (results/leafnet_satellites_2026-12-26/table.mjs).
//!
//!   cargo run --release -p theta-api --example leafnet_situations_eval -- TRUTH.jsonl[,TRUTH2.jsonl] NAME=NET.tdat [NAME=NET.tdat ...] > errors.jsonl
//!
//! `chip`, `icm` and `shipped` name the nets theta ships. `off`: per net, the range-weighted mean error over the classes (the "whole range") and
//! the mean absolute error of a class, both in shares of what the pot is worth to that player. `swing`: what the pot is worth to the player, in seats.
//! `noise`: the standard error of the exact whole-range value from its few flops. `features`: the tournament features the net was fed (own, other).

use std::io::BufRead;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::leafnet::{shipped, shipped_icm, shipped_tour, tournament_features_icm, LeafNet, INPUTS, INPUTS_ICM};
use theta_preflop::realize::Spot;

fn f64s(v: &serde_json::Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default()
}

/// The weighted mean of `x` over the classes.
fn mean(x: &[f64], w: &[f64]) -> f64 {
    let s: f64 = w.iter().sum();
    x.iter().zip(w).filter(|(_, w)| **w > 0.0).map(|(x, w)| x * w).sum::<f64>() / s
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = theta_preflop::compat::mode();
    let nets: Vec<(String, Option<LeafNet>)> = args[1..]
        .iter()
        .map(|a| match a.split_once('=') {
            Some((name, path)) => (name.to_string(), Some(LeafNet::from_bytes(&std::fs::read(path).expect("net")).expect("net"))),
            None => (a.clone(), Some(match a.as_str() {
                "chip" => shipped().expect("chip net").clone(),
                "icm" => shipped_icm().expect("ICM net").clone(),
                "shipped" => shipped_tour().expect("tournament net").expect("tournament net").clone(),
                other => panic!("{other}: chip, icm, shipped or NAME=FILE"),
            })),
        })
        .chain([("checkdown".to_string(), None)])
        .collect();
    for path in args[0].split(',') {
        for text in std::io::BufReader::new(std::fs::File::open(path).expect("truth")).lines().map_while(Result::ok) {
            let l: serde_json::Value = serde_json::from_str(&text).expect("a truth line");
            // `leafnet_data`'s lines too (their table is in `icm` or `tour`; one flop, so no noise and no swing).
            let table = if l.get("behind").is_some() { &l } else if l.get("tour").is_some() { &l["tour"] } else { &l["icm"] };
            let (pot, behind) = (l["pot"].as_f64().expect("pot"), f64s(&table["behind"]));
            let eff = behind[0].min(behind[1]);
            let spot = Spot { node: 0, path: String::new(), players: vec![0, 1], order: vec![0, 1], pot, behind: vec![eff, eff], reach: vec![f64s(&l["oop"]), f64s(&l["ip"])], frequency: 1.0 };
            let features = match l["tour"]["features"].as_array() {
                Some(f) => [0, 1].map(|p| std::array::from_fn(|k| f[p][k].as_f64().expect("feature"))),
                None => tournament_features_icm(pot, [behind[0], behind[1]], &f64s(&table["others"]), &f64s(&table["payouts"])),
            };
            let preds: Vec<Vec<Vec<f64>>> = nets
                .iter()
                .map(|(_, net)| match net {
                    None => vec![vec![0.0; NUM_CLASSES]; 2],
                    Some(n) if n.inputs() == INPUTS => n.predict(&spot, mode).delta,
                    Some(n) if n.inputs() == INPUTS_ICM => {
                        assert!(l.get("tour").is_none(), "the ICM net has no inputs for FGS lines");
                        let f = f64s(&l["icm"]["features"]);
                        n.predict_icm(&spot, [f[0], f[1]], mode).delta
                    }
                    Some(n) => n.predict_tour(&spot, features, mode).delta,
                })
                .collect();
            for p in 0..2 {
                // Weighted by the range itself: the classes the solve only holds at its floor do not count.
                let own = f64s(&l[["oop", "ip"][p]]);
                let w: Vec<f64> = f64s(&l["weight"][p]).iter().zip(&own).map(|(w, r)| if *r > 0.0 { *w } else { 0.0 }).collect();
                let truth = f64s(&l["delta"][p]);
                let off: serde_json::Map<String, serde_json::Value> = nets
                    .iter()
                    .zip(&preds)
                    .map(|((name, _), pred)| {
                        let d: Vec<f64> = pred[p].iter().zip(&truth).map(|(a, b)| a - b).collect();
                        (name.clone(), serde_json::json!([mean(&d, &w), mean(&d.iter().map(|x| x.abs()).collect::<Vec<_>>(), &w)]))
                    })
                    .collect();
                // Flop to flop spread of the exact whole-range value.
                let per: Vec<f64> = l["parts"].as_array().map(|a| a.iter().filter(|x| x.get("delta").is_some()).map(|x| mean(&f64s(&x["delta"][p]), &f64s(&x["weight"][p]))).collect()).unwrap_or_default();
                let k = per.len() as f64;
                let m = per.iter().sum::<f64>() / k;
                let noise = (per.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (k - 1.0).max(1.0) / k.max(1.0)).sqrt();
                println!("{}", serde_json::json!({"n": l["n"], "source": l["source"], "kind": if l["kind"].is_null() { &table["kind"] } else { &l["kind"] }, "pot_type": l["pot_type"], "player": (["oop", "ip"][p]),
                    "covers": behind[p] > behind[1 - p], "spr": eff / pot, "swing": l["swing"][p], "gain_pct": l["gain_pct"][p], "exploitability_pct": l["exploitability_pct"], "truth": mean(&truth, &w),
                    "extreme": truth.iter().fold(0.0f64, |a, x| a.max(x.abs())), "noise": noise, "features": [features[p], features[1 - p]], "off": off}));
            }
        }
    }
}
