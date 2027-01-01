//! The tournament leaf net against FGS-exact flop solves, without solving anything: reads the 2-way
//! ends that theta-api's `leafnet_fgs_eval` solved (results/leafnet_fgs_2026-12-20: real preflop ranges of 8-max
//! FGS spots, each solved on several flops with the FGS value of the stacks after the hand as payoffs) and
//! compares, per end and player, the nets' values with those solves: the ICM net (fed the end's ICM features), the
//! tournament net (fed `tournament_features` of the end's FGS curve, and of its ICM curve) and the check-down.
//!
//!   cargo run --release -p theta-preflop --example leafnet_tour_eval -- EVAL.jsonl[,MORE.jsonl] TOUR_NET.tdat
//!
//! Errors in % of the pot's prize-money swing: whole range (range-weighted mean error, RMS over end-players) and
//! single class (weighted mean absolute), as `leafnet_icm_eval` reports them.

use std::io::BufRead;
use theta_preflop::compat::Compat;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::leafnet::{shipped_icm, tournament_features, LeafNet};
use theta_preflop::realize::{EndCurve, Spot};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tour = LeafNet::from_bytes(&std::fs::read(&args[1]).expect("net")).expect("net");
    let icm_net = shipped_icm().expect("ICM net");
    let names = ["check-down", "ICM net (ICM features)", "tournament net (FGS curve)", "tournament net (ICM curve)", "chip exact, mapped"];
    let (mut whole, mut class, mut n) = ([0.0f64; 5], [0.0f64; 5], 0usize);
    let mut by_case: std::collections::BTreeMap<String, ([f64; 5], usize)> = Default::default();
    let f64s = |v: &serde_json::Value| -> Vec<f64> { v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default() };
    for path in args[0].split(',') {
        for l in std::io::BufReader::new(std::fs::File::open(path).expect("eval file")).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) else { continue };
            let curve = |k: &str| -> EndCurve { serde_json::from_value(v[k].clone()).expect("curve") };
            let (fgs, icm) = (curve("curve_fgs"), curve("curve_icm"));
            let order: Vec<usize> = v["order"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
            let spot = Spot {
                node: 0,
                path: v["path"].as_str().unwrap_or("").into(),
                players: vec![0, 1],
                order: order.clone(),
                pot: v["pot"].as_f64().unwrap(),
                behind: f64s(&v["behind"]),
                reach: vec![f64s(&v["reach"][0]), f64s(&v["reach"][1])],
                frequency: 1.0,
            };
            let feats = |c: &EndCurve| tournament_features(spot.pot, c.behind, |p, s| c.value_at(p, s));
            let icm_f = f64s(&v["icm_features"]);
            let preds = [
                vec![vec![0.0; NUM_CLASSES]; 2],
                icm_net.predict_icm(&spot, [icm_f[0], icm_f[1]], Compat::Fixed).delta,
                tour.predict_tour(&spot, feats(&fgs), Compat::Fixed).delta,
                tour.predict_tour(&spot, feats(&icm), Compat::Fixed).delta,
                (0..2).map(|i| f64s(&v["chip_mapped"][i])).collect(),
            ];
            for i in 0..2 {
                let (t, w) = (f64s(&v["fgs"][i]), f64s(&v["weight"][i]));
                let ws: f64 = w.iter().sum();
                if ws <= 0.0 {
                    continue;
                }
                n += 1;
                let case = by_case.entry(v["case"].as_str().unwrap_or("?").to_string()).or_insert(([0.0; 5], 0));
                case.1 += 1;
                for m in 0..5 {
                    let (mut e, mut a) = (0.0, 0.0);
                    for c in 0..NUM_CLASSES {
                        e += w[c] * (preds[m][i][c] - t[c]);
                        a += w[c] * (preds[m][i][c] - t[c]).abs();
                    }
                    whole[m] += (e / ws).powi(2);
                    class[m] += a / ws;
                    case.0[m] += (e / ws).powi(2);
                }
            }
        }
    }
    println!("{n} end-players, errors vs FGS-exact in % of the pot's prize-money swing (whole range RMS / single class mean abs):");
    for m in 0..5 {
        println!("  {:<28} {:6.2} / {:6.2}", names[m], 100.0 * (whole[m] / n.max(1) as f64).sqrt(), 100.0 * class[m] / n.max(1) as f64);
    }
    for (case, (sq, k)) in &by_case {
        let r = |m: usize| 100.0 * (sq[m] / (*k).max(1) as f64).sqrt();
        println!("  {case:<14} ({k}) whole range RMS: check-down {:.1}, ICM net {:.1}, tour net (FGS) {:.1}, (ICM) {:.1}, chip mapped {:.1}", r(0), r(1), r(2), r(3), r(4));
    }
}
