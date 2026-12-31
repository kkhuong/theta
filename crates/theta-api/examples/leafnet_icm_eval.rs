//! For the satellite work (paused): see datagen/README.md, "To remove".
//!
//! How close the leaf nets come to exact flop solves under tournament payouts (ICM): test spots
//! drawn as the shipped nets' training data was (other spot numbers; the generator was removed on 2026-12-31), each
//! solved exactly with ICM payoffs on FLOPS flops (`realize::flops`), the per-class values
//! averaged over the flops as a preflop solve uses them; then the shipped chip net (what theta
//! uses under ICM today: its share of the pot taken as a share of the pot's prize-money swing),
//! the ICM net (`LeafNet::predict_icm`, if a file is given) and the check-down (0) against them.
//!
//!   THETA_THREADS=4 cargo run --release -p theta-api --example leafnet_icm_eval -- TRUTH.jsonl COUNT FLOPS [ICM_NET.tdat]
//!
//! TRUTH.jsonl keeps the exact solves (resumable; a later run with another net reuses them).
//! Errors, in % of the pot: per spot and player, the range-weighted mean error over the classes
//! ("whole range", root mean square over spots and players) and the mean absolute error of a
//! class ("single class", weighted by the class's combos on the board). Env: LEAFNET_OFFSET
//! (first spot number, default 9,000,000), LEAFNET_TARGET / LEAFNET_MAXIT (the solves), LEAFNET_SPR_MAX (15).
//! Each truth line records the settings it was solved at; a run at other settings refuses to reuse it
//! (LEAFNET_LEGACY_TRUTH=1 reuses lines from before the settings were recorded, checked on their SPR and stop target).

use std::io::{BufRead, Write};
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::leafnet::{icm_features, shipped, tournament_features_icm, LeafNet};
use theta_preflop::realize::{aggregate, equity_vs, flops, solve_flops, FlopRequest, Settings, Spot};

#[path = "leafnet_spots/mod.rs"]
mod spots;
use spots::{label_version, range, solve_icm, tournament, truth_reusable, truth_settings, Rng};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let truth_path = args.first().expect("TRUTH.jsonl").clone();
    let count: usize = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(24);
    let n_flops: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(8);
    let icm_net = args.get(3).map(|p| LeafNet::from_bytes(&std::fs::read(p).expect("net")).expect("net"));
    // LEAFNET_TOUR_NET=file.tdat: a tournament net (`leafnet::INPUTS_TOUR`) too, fed each spot's
    // `tournament_features_icm`.
    let tour_net = std::env::var("LEAFNET_TOUR_NET").ok().map(|p| LeafNet::from_bytes(&std::fs::read(p).expect("net")).expect("net"));
    let envf = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let offset = envf("LEAFNET_OFFSET", 9_000_000.0) as usize;
    let mut settings = Settings { flops: n_flops, ..Default::default() };
    settings.target_pct = envf("LEAFNET_TARGET", settings.target_pct);
    settings.max_iterations = envf("LEAFNET_MAXIT", settings.max_iterations as f64) as u32;
    let spr_max = envf("LEAFNET_SPR_MAX", 15.0);
    let want = truth_settings(n_flops, spr_max, &settings);
    let legacy_ok = envf("LEAFNET_LEGACY_TRUTH", 0.0) > 0.0;
    let strength = equity_vs(&vec![1.0; NUM_CLASSES], theta_preflop::compat::mode());
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&a, &b| strength[b].total_cmp(&strength[a]));
    let flop_set = flops(n_flops);
    let weights: Vec<f64> = flop_set.iter().map(|f| f.1).collect();
    // Exact solves already made.
    let mut truth: std::collections::BTreeMap<usize, serde_json::Value> = Default::default();
    if let Ok(f) = std::fs::File::open(&truth_path) {
        for l in std::io::BufReader::new(f).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) {
                truth.insert(v["n"].as_u64().unwrap_or(0) as usize, v);
            }
        }
    }
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&truth_path).expect("truth file");
    let chip = shipped().expect("chip net");
    let f64s = |v: &serde_json::Value| -> Vec<f64> { v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default() };
    // Per model: sum of squared whole-range errors, sum of class errors, count.
    let names = ["check-down", "chip net", "ICM net", "tournament net"];
    let mut whole = [0.0f64; 4];
    let mut class = [0.0f64; 4];
    let mut by_kind: std::collections::BTreeMap<String, ([f64; 4], usize)> = Default::default();
    let mut cases = 0usize;
    let mut tally = spots::Tally::from_env(&truth_path);
    for n in offset..offset + count {
        // The draws of the shipped nets' data: a truth file's spot n stays the same spot.
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (n as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
        for _ in 0..4 {
            rng.next();
        }
        let oop = range(&mut rng, &order, 0.4);
        let ip = range(&mut rng, &order, 0.15);
        let spr = (0.6f64.ln() + rng.next() * (spr_max.max(0.7).ln() - 0.6f64.ln())).exp();
        let pot = 10.0;
        rng.next(); // that data's flop draw
        let (icm, kind) = tournament(&mut rng, spr * pot);
        let spot = Spot {
            node: 0,
            path: format!("leafnet-icm-eval-{n}"),
            players: vec![0, 1],
            order: vec![0, 1],
            pot,
            behind: vec![spr * pot, spr * pot],
            reach: vec![oop.clone(), ip.clone()],
            frequency: 1.0,
        };
        let line = match truth.get(&n) {
            Some(l) => {
                if let Err(e) = truth_reusable(l, spr, &want, legacy_ok) {
                    panic!("{truth_path}: {e}");
                }
                l.clone()
            }
            None => {
                let t = std::time::Instant::now();
                let solver = |r: &FlopRequest| solve_icm(r, &icm);
                let solves = match solve_flops(&spot, &flop_set, &settings, &solver) {
                    Ok(s) => s,
                    Err(e) => {
                        if tally.skip(n, &e) {
                            break;
                        }
                        continue;
                    }
                };
                let solved = aggregate(&spot, &solves, &weights, t.elapsed().as_secs_f64());
                let mut w = [vec![0.0; NUM_CLASSES], vec![0.0; NUM_CLASSES]];
                for (f, &fw) in solves.iter().zip(&weights) {
                    for p in 0..2 {
                        for c in 0..NUM_CLASSES {
                            w[p][c] += fw * f.weight[p][c];
                        }
                    }
                }
                let l = serde_json::json!({"n": n, "spr": spr, "kind": kind, "delta": solved.delta, "weight": w,
                    "icm": {"features": icm_features(pot, icm.behind, &icm.others, &icm.payouts), "behind": icm.behind, "others": icm.others, "payouts": icm.payouts},
                    "exploitability_pct": solved.exploitability_pct, "seconds": solved.seconds,
                    "label_version": label_version(theta_postflop::tree::rounding_name(), &settings), "truth_settings": want.clone()});
                writeln!(out, "{l}").expect("write");
                out.flush().ok();
                tally.written += 1;
                eprintln!("{n}: {kind} spr {spr:.2} {:.1}s {:.2}% pot", solved.seconds, solved.exploitability_pct);
                l
            }
        };
        let features = f64s(&line["icm"]["features"]);
        let preds = [
            vec![vec![0.0; NUM_CLASSES]; 2],
            chip.predict(&spot, theta_preflop::compat::mode()).delta,
            match &icm_net {
                Some(net) => net.predict_icm(&spot, [features[0], features[1]], theta_preflop::compat::mode()).delta,
                None => vec![vec![f64::NAN; NUM_CLASSES]; 2],
            },
            match &tour_net {
                Some(net) => {
                    let b = f64s(&line["icm"]["behind"]);
                    let tf = tournament_features_icm(pot, [b[0], b[1]], &f64s(&line["icm"]["others"]), &f64s(&line["icm"]["payouts"]));
                    net.predict_tour(&spot, tf, theta_preflop::compat::mode()).delta
                }
                None => vec![vec![f64::NAN; NUM_CLASSES]; 2],
            },
        ];
        for p in 0..2 {
            let t = f64s(&line["delta"][p]);
            let w = f64s(&line["weight"][p]);
            let wsum: f64 = w.iter().sum();
            if wsum <= 0.0 || t.len() != NUM_CLASSES {
                continue;
            }
            cases += 1;
            for m in 0..4 {
                let (mut e, mut a) = (0.0, 0.0);
                for c in 0..NUM_CLASSES {
                    if w[c] > 0.0 {
                        e += w[c] * (preds[m][p][c] - t[c]);
                        a += w[c] * (preds[m][p][c] - t[c]).abs();
                    }
                }
                whole[m] += (e / wsum).powi(2);
                class[m] += a / wsum;
                let k = by_kind.entry(line["kind"].as_str().unwrap_or("?").to_string()).or_insert(([0.0; 4], 0));
                k.0[m] += (e / wsum).powi(2);
                if m == 2 {
                    k.1 += 1;
                }
            }
        }
    }
    println!("{cases} spot-players ({count} spots x 2, {n_flops} flops each), errors in % of the pot:");
    for m in 0..4 {
        if (m == 2 && icm_net.is_none()) || (m == 3 && tour_net.is_none()) {
            continue;
        }
        println!(
            "  {:<11} whole range (RMS) {:6.2}   single class (mean abs) {:6.2}",
            names[m],
            100.0 * (whole[m] / cases.max(1) as f64).sqrt(),
            100.0 * class[m] / cases.max(1) as f64
        );
    }
    for (kind, (sq, k)) in &by_kind {
        let r = |m: usize| 100.0 * (sq[m] / (*k).max(1) as f64).sqrt();
        println!("  {kind:<16} ({k} spot-players) whole range RMS: check-down {:.2}, chip net {:.2}, ICM net {:.2}, tournament net {:.2}", r(0), r(1), r(2), r(3));
    }
    tally.finish();
}
