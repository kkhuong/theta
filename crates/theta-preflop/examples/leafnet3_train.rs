//! Trains the three-player leaf net (`theta_preflop::realize::leafnet3`) on the three-player lines of
//! `theta datagen export` (no others: `leafnet::refuse_other_kinds`) and writes it as a theta data file (the heads-up trainer is `leafnet_train.rs`).
//!
//!   cargo run --release -p theta-preflop --example leafnet3_train -- DATA.jsonl[,MORE.jsonl] OUT.tdat [EPOCHS] [NETS] [HIDDEN]
//!
//! Env: LEAF3_KIND_DATA (heads-up chip lines of `theta datagen export`; none: the baseline is 0): the
//! "kind mean" baseline, what a preflop solve uses at three-way ends today: per role (last to act or not) and
//! stack-to-pot class (< 1.5, < 4, more), the mean heads-up table of that kind. LEAF3_REPORT (a JSON file): the
//! errors by spot kind and the per-spot list of the held-out spots.
//!
//! Rows: every player and hand class of every spot (inputs `leafnet3::rows3`, target the class's postflop minus
//! check-down value, share of the pot), weighted by the class's weight on the board plus 0.02. A spot is held out
//! when its number `n % 10 == 9` (every spot draws its own three ranges, so a held-out spot shares no position with
//! training). The report gives, on the held-out spots, the weighted RMS error per class (share of the pot) and the
//! error of each player's whole-range value (|range-weighted mean difference|) for: the check-down (a delta of 0),
//! the kind means, the mean of the heads-up net's two pairwise values, and the net. Adam, minibatches of 512.

use rayon::prelude::*;
use std::io::BufRead;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::leafnet::{LeafNet, Mlp};
use theta_preflop::realize::leafnet3::{rows3, INPUTS3};

struct Row {
    x: Vec<f32>,
    y: f32,
    w: f32,
    holdout: bool,
    /// Spot index, player, class.
    spot: usize,
    player: usize,
    /// The baselines: kind mean, mean of the two heads-up priors.
    kind: f32,
    prior: f32,
}

fn f64s(v: &serde_json::Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default()
}

fn bucket(spr: f64) -> usize {
    if spr < 1.5 {
        0
    } else if spr < 4.0 {
        1
    } else {
        2
    }
}

/// Per (last to act, SPR class): the mean heads-up delta table of exported heads-up chip lines.
fn kind_means(path: &str) -> std::collections::BTreeMap<(bool, usize), Vec<f64>> {
    let mut sums: std::collections::BTreeMap<(bool, usize), (Vec<f64>, f64)> = Default::default();
    if !path.is_empty() {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let lines: Vec<serde_json::Value> = text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{path}: {e}"))).collect();
        theta_preflop::realize::leafnet::refuse_other_kinds(&lines, 2, &["chip"]).unwrap_or_else(|e| panic!("LEAF3_KIND_DATA {path}: {e}"));
        for v in lines {
            let spr = v["spr"].as_f64().unwrap_or(1.0);
            for p in 0..2 {
                let d = f64s(&v["delta"][p]);
                if d.len() != NUM_CLASSES {
                    continue;
                }
                let e = sums.entry((p == 1, bucket(spr))).or_insert((vec![0.0; NUM_CLASSES], 0.0));
                for c in 0..NUM_CLASSES {
                    e.0[c] += d[c];
                }
                e.1 += 1.0;
            }
        }
    } else {
        eprintln!("LEAF3_KIND_DATA not given; the kind-mean baseline is 0");
    }
    sums.into_iter().map(|(k, (s, n))| (k, s.iter().map(|x| x / n.max(1.0)).collect())).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = &args[0];
    let out = &args[1];
    let epochs: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(60);
    let n_nets: usize = args.get(3).and_then(|x| x.parse().ok()).unwrap_or(3);
    let hidden: usize = args.get(4).and_then(|x| x.parse().ok()).unwrap_or(48);
    let compat = theta_preflop::compat::mode();
    let mut lines: Vec<serde_json::Value> = Vec::new();
    for path in data.split(',') {
        let file = std::io::BufReader::new(std::fs::File::open(path).expect("data"));
        lines.extend(
            file.lines()
                .map_while(Result::ok)
                .filter(|l| !l.trim().is_empty())
                .map(|l| serde_json::from_str::<serde_json::Value>(&l).unwrap_or_else(|e| panic!("{path}: not a line of data: {e}"))),
        );
    }
    // A 3-way chip net: heads-up lines and ICM / FGS lines are refused.
    let made_for = theta_preflop::realize::leafnet::refuse_other_kinds(&lines, 3, &["chip"]).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2)
    });
    let kind_path = std::env::var("LEAF3_KIND_DATA").unwrap_or_default();
    let kinds = kind_means(&kind_path);
    eprintln!("{} spots; kind means from {kind_path}: {} kinds", lines.len(), kinds.len());
    let mut all: Vec<Row> = lines
        .par_iter()
        .enumerate()
        .flat_map_iter(|(s, l)| {
            let holdout = l["n"].as_u64().unwrap_or(0) % 10 == 9;
            let ranges: Vec<Vec<f64>> = (0..3).map(|p| f64s(&l["ranges"][p])).collect();
            let pot = l["pot"].as_f64().unwrap_or(10.0);
            let b = f64s(&l["behind"]);
            let behind = [b[0] / pot, b[1] / pot, b[2] / pot];
            let spr = behind.iter().cloned().fold(f64::INFINITY, f64::min);
            let mut out = Vec::new();
            for me in 0..3 {
                let delta = f64s(&l["delta"][me]);
                let weight = f64s(&l["weight"][me]);
                if delta.len() != NUM_CLASSES || ranges.iter().any(|r| r.len() != NUM_CLASSES) {
                    continue;
                }
                let xs = rows3([&ranges[0], &ranges[1], &ranges[2]], behind, me, compat);
                let km = kinds.get(&(me == 2, bucket(spr)));
                for (c, x) in xs.into_iter().enumerate() {
                    if !delta[c].is_finite() {
                        continue;
                    }
                    let w = weight.get(c).copied().unwrap_or(0.0) + 0.02;
                    let prior = x[INPUTS3 - 4];
                    out.push(Row { kind: km.map_or(0.0, |k| k[c] as f32), prior, x, y: delta[c] as f32, w: w as f32, holdout, spot: s, player: me });
                }
            }
            out
        })
        .collect();
    eprintln!("{} rows ({} held out)", all.len(), all.iter().filter(|r| r.holdout).count());
    let train: Vec<usize> = (0..all.len()).filter(|&i| !all[i].holdout).collect();
    let inputs = INPUTS3;
    let mut mean = vec![0.0f64; inputs];
    let mut sq = vec![0.0f64; inputs];
    for &i in &train {
        for (k, &v) in all[i].x.iter().enumerate() {
            mean[k] += v as f64;
            sq[k] += (v as f64) * (v as f64);
        }
    }
    let n = train.len().max(1) as f64;
    let mean: Vec<f32> = mean.iter().map(|m| (m / n) as f32).collect();
    let std: Vec<f32> = sq.iter().zip(&mean).map(|(s, &m)| ((s / n - (m as f64) * (m as f64)).max(1e-8).sqrt()) as f32).collect();
    for r in all.iter_mut() {
        for (k, v) in r.x.iter_mut().enumerate() {
            *v = (*v - mean[k]) / std[k];
        }
    }
    let sizes = [inputs, hidden, hidden, 1];
    let nets: Vec<Mlp> = (0..n_nets)
        .map(|seed| {
            let mut net = Mlp::new(&sizes, 0x3A3A_0000 + seed as u64 * 7919);
            let mut m: Vec<Vec<f32>> = net.params.iter().map(|p| vec![0.0; p.len()]).collect();
            let mut v = m.clone();
            let (b1, b2, eps) = (0.9f32, 0.999f32, 1e-8f32);
            let mut t = 0i32;
            let mut order = train.clone();
            let mut s = 0x1234_5678u64 + seed as u64;
            for epoch in 0..epochs {
                for i in (1..order.len()).rev() {
                    s ^= s << 13;
                    s ^= s >> 7;
                    s ^= s << 17;
                    order.swap(i, (s % (i as u64 + 1)) as usize);
                }
                let lr = 2e-3 * (0.5f32).powf(epoch as f32 / (epochs as f32 / 3.0).max(1.0));
                for batch in order.chunks(512) {
                    let grad = batch
                        .par_chunks(64)
                        .map(|part| {
                            let mut g: Vec<Vec<f32>> = net.params.iter().map(|p| vec![0.0; p.len()]).collect();
                            let mut acts = Vec::new();
                            for &i in part {
                                let r = &all[i];
                                let y = net.forward(&r.x, &mut acts);
                                net.backward(&acts, r.w * (y - r.y), &mut g);
                            }
                            g
                        })
                        .reduce_with(|mut a, b| {
                            for (x, y) in a.iter_mut().zip(b) {
                                for (p, q) in x.iter_mut().zip(y) {
                                    *p += q;
                                }
                            }
                            a
                        })
                        .unwrap();
                    let wsum: f32 = batch.iter().map(|&i| all[i].w).sum::<f32>().max(1e-6);
                    t += 1;
                    for l in 0..net.params.len() {
                        for j in 0..net.params[l].len() {
                            let g = grad[l][j] / wsum + 1e-5 * net.params[l][j];
                            m[l][j] = b1 * m[l][j] + (1.0 - b1) * g;
                            v[l][j] = b2 * v[l][j] + (1.0 - b2) * g * g;
                            let mh = m[l][j] / (1.0 - b1.powi(t));
                            let vh = v[l][j] / (1.0 - b2.powi(t));
                            net.params[l][j] -= lr * mh / (vh.sqrt() + eps);
                        }
                    }
                }
                if epoch % 10 == 9 || epoch + 1 == epochs {
                    let (mut se, mut sw) = (0.0f64, 0.0f64);
                    for r in all.iter().filter(|r| r.holdout) {
                        let e = (net.forward(&r.x, &mut Vec::new()) - r.y) as f64;
                        se += r.w as f64 * e * e;
                        sw += r.w as f64;
                    }
                    eprintln!("net {seed} epoch {}: held-out {:.4}", epoch + 1, (se / sw.max(1e-12)).sqrt());
                }
            }
            net
        })
        .collect();
    let ens = |x: &[f32]| nets.iter().map(|n| n.forward(x, &mut Vec::new())).sum::<f32>() / nets.len() as f32;
    let preds: Vec<f32> = all.par_iter().map(|r| ens(&r.x)).collect();
    // Errors: per class (weighted RMS) and per player's range (|weighted mean difference|, averaged over spot-players),
    // on held-out (or training) rows, optionally of one spot kind.
    let methods = ["checkdown", "kind_mean", "heads_up_pairs", "net"];
    let value = |m: usize, i: usize| -> f32 {
        match m {
            0 => 0.0,
            1 => all[i].kind,
            2 => all[i].prior,
            _ => preds[i],
        }
    };
    let errors = |holdout: bool, kind: Option<&str>| -> serde_json::Value {
        let mut out = serde_json::Map::new();
        for (m, name) in methods.iter().enumerate() {
            let (mut se, mut sw) = (0.0f64, 0.0f64);
            let mut range: std::collections::BTreeMap<(usize, usize), (f64, f64)> = Default::default();
            for (i, r) in all.iter().enumerate() {
                if r.holdout != holdout || kind.is_some_and(|k| lines[r.spot]["kind"].as_str() != Some(k)) {
                    continue;
                }
                let e = (value(m, i) - r.y) as f64;
                se += r.w as f64 * e * e;
                sw += r.w as f64;
                let w = (r.w as f64 - 0.02).max(0.0);
                let x = range.entry((r.spot, r.player)).or_insert((0.0, 0.0));
                x.0 += w * e;
                x.1 += w;
            }
            let per_range: Vec<f64> = range.values().filter(|x| x.1 > 0.0).map(|x| (x.0 / x.1).abs()).collect();
            out.insert(
                name.to_string(),
                serde_json::json!({
                    "class_rms_pct_pot": 100.0 * (se / sw.max(1e-12)).sqrt(),
                    "range_mean_abs_pct_pot": 100.0 * per_range.iter().sum::<f64>() / per_range.len().max(1) as f64,
                    "spot_players": per_range.len(),
                }),
            );
        }
        serde_json::Value::Object(out)
    };
    let held = errors(true, None);
    let trained = errors(false, None);
    let mut by_kind = serde_json::Map::new();
    // (`kind`: where a line's spots come from, as its recipe is tagged.)
    let kinds: std::collections::BTreeSet<&str> = lines.iter().filter_map(|l| l["kind"].as_str()).collect();
    for k in kinds {
        by_kind.insert(k.into(), errors(true, Some(k)));
    }
    eprintln!("held-out: {}", serde_json::to_string_pretty(&held).unwrap());
    eprintln!("training: {}", serde_json::to_string(&trained).unwrap());
    for (k, v) in &by_kind {
        eprintln!("held-out {k}: {}", serde_json::to_string(v).unwrap());
    }
    let heldout_spots = lines.iter().filter(|l| l["n"].as_u64().unwrap_or(0) % 10 == 9).count();
    let meta = serde_json::json!({
        "description": "theta's three-player leaf net: per hand class, postflop minus check-down value (share of the pot) of a three-way flop with chips behind, from exact single-flop 3-player solves of random spots (theta datagen)",
        "made_for": made_for,
        "players": 3,
        "data": data, "spots": lines.len(), "heldout_spots": heldout_spots, "rows": all.len(), "epochs": epochs, "hidden": hidden, "nets": n_nets,
        "tree": lines.first().map(|l| l["tree"].clone()).unwrap_or_default(),
        "split": "a spot is held out when n % 10 == 9 (each spot has its own random ranges)",
        "heldout": held, "training": trained, "heldout_by_kind": by_kind, "kind_data": kind_path,
    });
    if let Ok(path) = std::env::var("LEAF3_REPORT") {
        let mut per_spot = Vec::new();
        for (s, l) in lines.iter().enumerate().filter(|(_, l)| l["n"].as_u64().unwrap_or(0) % 10 == 9) {
            let mut e = [0.0f64; 4];
            let mut w = 0.0;
            for (i, r) in all.iter().enumerate().filter(|(_, r)| r.spot == s) {
                for (m, x) in e.iter_mut().enumerate() {
                    *x += r.w as f64 * ((value(m, i) - r.y) as f64).powi(2);
                }
                w += r.w as f64;
            }
            per_spot.push(serde_json::json!({"n": l["n"], "kind": l["kind"], "flop": l["flop"], "spr": l["spr"],
                "class_rms_pct_pot": e.iter().map(|x| 100.0 * (x / w.max(1e-12)).sqrt()).collect::<Vec<_>>()}));
        }
        let mut report = meta.clone();
        report["per_heldout_spot"] = serde_json::json!(per_spot);
        report["per_heldout_spot_columns"] = serde_json::json!(methods);
        std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap()).expect("report");
    }
    let net = LeafNet { mean, std, nets, meta };
    std::fs::write(out, net.to_bytes()).expect("write");
    eprintln!("wrote {out}");
}
