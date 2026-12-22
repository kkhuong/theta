//! Trains the leaf net (`theta_preflop::realize::leafnet`) on the spots of `leafnet_data` and writes it as a
//! theta data file.
//!
//!   cargo run --release -p theta-preflop --example leafnet_train -- DATA.jsonl OUT.tdat [EPOCHS] [NETS] [HIDDEN]
//!
//! With spots that carry tournament payouts (`icm` in the line, `leafnet_data` with LEAFNET_ICM=1)
//! it trains the ICM net (`leafnet::INPUTS_ICM` inputs: the two players' `icm_features` added; chip
//! spots among the data get features 0).
//!
//! Rows: every player and hand class of every spot (inputs `leafnet::rows`, target the class's
//! postflop minus check-down value, share of the pot), weighted by the class's weight on the board
//! plus 0.02 (classes outside a range carry the floor weight of the solves: their values decide
//! whether a preflop solve brings them in). Held-out positions (`leafnet::split`: a position is
//! the pair of ranges; it is held out when any of its spots has `n % 10 == 9`; exact repeats count
//! once; no switch turns this off) measure the error; the report compares it with the check-down model (a delta of 0) and with a weighted
//! least-squares fit on the same inputs. Adam, minibatches of 512, each net from its own seed.

use rayon::prelude::*;
use std::io::BufRead;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::leafnet::{rows_icm, rows_tour, split, tournament_features_icm, LeafNet, Mlp, INPUTS, INPUTS_ICM, INPUTS_TOUR};

struct Row {
    x: Vec<f32>,
    y: f32,
    w: f32,
    holdout: bool,
    /// The row of a spot under tournament payouts (ICM net data).
    icm: bool,
    /// The chip net's prediction for this row (ICM rows only: the baseline the ICM net must beat).
    chip: f32,
}

/// The tournament features of a data line (postflop order): carried (`tour.features`), from its
/// ICM table (`icm`), or 0 (a chip spot).
fn tour_features(l: &serde_json::Value) -> [[f64; 4]; 2] {
    let f64s = |v: &serde_json::Value| -> Vec<f64> { v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default() };
    if let Some(t) = l["tour"]["features"].as_array().filter(|a| a.len() == 2) {
        let (a, b) = (f64s(&t[0]), f64s(&t[1]));
        if a.len() == 4 && b.len() == 4 {
            return [[a[0], a[1], a[2], a[3]], [b[0], b[1], b[2], b[3]]];
        }
    }
    let i = &l["icm"];
    let behind = f64s(&i["behind"]);
    if behind.len() == 2 {
        let pot = l["pot"].as_f64().unwrap_or(10.0);
        return tournament_features_icm(pot, [behind[0], behind[1]], &f64s(&i["others"]), &f64s(&i["payouts"]));
    }
    [[0.0; 4]; 2]
}

/// The data files as the net's meta keeps them (it ships with theta): relative to the working folder, or the last
/// folder and the file name for a file outside it; never a home folder.
fn portable_paths(data: &str) -> String {
    let cwd = std::env::current_dir().unwrap_or_default();
    let one = |p: &str| {
        let path = std::path::Path::new(p);
        if path.is_relative() {
            return p.to_string();
        }
        match path.strip_prefix(&cwd) {
            Ok(inside) => inside.display().to_string(),
            Err(_) => {
                let parts: Vec<_> = path.iter().collect();
                parts[parts.len().saturating_sub(2)..].iter().collect::<std::path::PathBuf>().display().to_string()
            }
        }
    };
    data.split(',').map(one).collect::<Vec<_>>().join(",")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = &args[0];
    let out = &args[1];
    let epochs: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(40);
    let n_nets: usize = args.get(3).and_then(|x| x.parse().ok()).unwrap_or(3);
    let hidden: usize = args.get(4).and_then(|x| x.parse().ok()).unwrap_or(48);
    // DATA: one file or several, comma-separated. LEAFNET_FRACTION (0-1) keeps that share of the
    // training spots (a learning curve; the held-out spots stay the same).
    let mut lines: Vec<serde_json::Value> = Vec::new();
    for path in data.split(',') {
        let file = std::io::BufReader::new(std::fs::File::open(path).expect("data"));
        lines.extend(file.lines().map_while(Result::ok).filter_map(|l| serde_json::from_str::<serde_json::Value>(&l).ok()));
    }
    let fraction: f64 = std::env::var("LEAFNET_FRACTION").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0);
    let keep = |n: u64| fraction >= 1.0 || ((n.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 11) as f64 / (1u64 << 53) as f64) < fraction;
    let split = split(&lines, keep);
    eprintln!(
        "split: {} spots read, {} exact repeats dropped, {} positions, {} held out ({} spots; {} moved there because their position was held out), {} left out by LEAFNET_FRACTION",
        split.read, split.duplicates_dropped, split.positions, split.heldout_positions, split.heldout_spots, split.moved_to_heldout, split.subsampled_out
    );
    // The ICM net (`leafnet::INPUTS_ICM`) when any spot has tournament payouts (`icm`, from
    // `leafnet_data` with LEAFNET_ICM=1); chip spots then train it too, with features 0.
    let icm = lines.iter().any(|l| l.get("icm").is_some() || l.get("tour").is_some());
    // LEAFNET_TOUR=1: the tournament net (`leafnet::INPUTS_TOUR`, the generic `tournament_features`
    // of any valuation): FGS / MTT spots carry them (`tour.features`), ICM spots get them from their
    // table (`tournament_features_icm`), chip spots 0.
    let tour = std::env::var("LEAFNET_TOUR").is_ok_and(|v| v == "1");
    // LEAFNET_NET=chip|icm|tour names the net; without it, the data decides as before. Lines of another kind are
    // refused (3-way pots always; ICM / FGS lines in a chip net; FGS lines in the ICM net, which reads `icm` only).
    let net = std::env::var("LEAFNET_NET").unwrap_or_else(|_| (if tour { "tour" } else if icm { "icm" } else { "chip" }).into());
    let payoffs: &[&str] = match net.as_str() {
        "chip" => &["chip"],
        "icm" => &["chip", "icm"],
        "tour" => &["chip", "icm", "fgs"],
        other => panic!("LEAFNET_NET {other:?}: chip, icm or tour"),
    };
    if let Err(e) = theta_preflop::realize::leafnet::refuse_other_kinds(&lines, 2, payoffs) {
        eprintln!("{e}");
        std::process::exit(2);
    }
    assert!(tour || net != "tour", "LEAFNET_NET=tour needs LEAFNET_TOUR=1");
    let icm = net != "chip";
    let inputs = if tour { INPUTS_TOUR } else if icm { INPUTS_ICM } else { INPUTS };
    let lines: Vec<(serde_json::Value, bool)> = split.spots.iter().map(|&(i, h)| (lines[i].clone(), h)).collect();
    let f64s = |v: &serde_json::Value| -> Vec<f64> { v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default() };
    let chip_net = theta_preflop::realize::leafnet::shipped().expect("the shipped chip net");
    let tour_limit: f64 = std::env::var("LEAFNET_TOUR_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(3.0);
    let dropped = std::sync::atomic::AtomicUsize::new(0);
    let mut all: Vec<Row> = lines
        .par_iter()
        .flat_map_iter(|(l, holdout)| {
            let holdout = *holdout;
            let spr = l["spr"].as_f64().unwrap_or(1.0);
            let ranges = [f64s(&l["oop"]), f64s(&l["ip"])];
            let mut out = Vec::new();
            for p in 0..2 {
                let delta = f64s(&l["delta"][p]);
                let weight = f64s(&l["weight"][p]);
                if delta.len() != NUM_CLASSES {
                    continue;
                }
                // Tournament net: a player for whom the pot is worth almost nothing (a satellite seat all
                // but won, a tiny swing) has shares of it in the tens or thousands; such a spot-player teaches
                // nothing and swamps the squared error. Left out beyond LEAFNET_TOUR_LIMIT (3) of the swing.
                if tour && delta.iter().any(|d| d.abs() > tour_limit) {
                    dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    continue;
                }
                let f = f64s(&l["icm"]["features"]);
                let feat = if f.len() == 2 { [f[p], f[1 - p]] } else { [0.0, 0.0] };
                let mut xs = if tour {
                    let tf = tour_features(l);
                    rows_tour(&ranges[p], &ranges[1 - p], spr, p == 0, [tf[p], tf[1 - p]], theta_preflop::compat::mode())
                } else {
                    rows_icm(&ranges[p], &ranges[1 - p], spr, p == 0, feat, theta_preflop::compat::mode())
                };
                if !icm && !tour {
                    xs.iter_mut().for_each(|x| x.truncate(INPUTS));
                }
                for (c, x) in xs.into_iter().enumerate() {
                    let w = weight.get(c).copied().unwrap_or(0.0) + 0.02;
                    if !delta[c].is_finite() {
                        continue;
                    }
                    let is_icm = l.get("icm").is_some() || l.get("tour").is_some();
                    let chip = if is_icm { chip_net.predict_row(&x[..INPUTS]) } else { 0.0 };
                    out.push(Row { x, y: delta[c] as f32, w: w as f32, holdout, icm: is_icm, chip });
                }
            }
            out
        })
        .collect();
    let spots = lines.len();
    if tour {
        eprintln!("{} spot-players left out: a share of the swing beyond {tour_limit}", dropped.load(std::sync::atomic::Ordering::Relaxed));
    }
    eprintln!("{spots} spots, {} rows ({} held out)", all.len(), all.iter().filter(|r| r.holdout).count());
    // Normalisation from the training rows.
    let train: Vec<usize> = (0..all.len()).filter(|&i| !all[i].holdout).collect();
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
    let err = |pred: &dyn Fn(&[f32]) -> f32, holdout: bool| -> f64 {
        let (mut s, mut w) = (0.0, 0.0);
        for r in all.iter().filter(|r| r.holdout == holdout) {
            let e = (pred(&r.x) - r.y) as f64;
            s += r.w as f64 * e * e;
            w += r.w as f64;
        }
        (s / w.max(1e-12)).sqrt()
    };
    let zero = err(&|_| 0.0, true);
    // Weighted least squares on the same (normalised) inputs, as the linear baseline.
    let lin = {
        let k = inputs + 1;
        let mut a = vec![vec![0.0f64; k + 1]; k];
        for &i in &train {
            let r = &all[i];
            let mut x: Vec<f64> = r.x.iter().map(|&v| v as f64).collect();
            x.push(1.0);
            for p in 0..k {
                for q in 0..k {
                    a[p][q] += r.w as f64 * x[p] * x[q];
                }
                a[p][k] += r.w as f64 * x[p] * r.y as f64;
            }
        }
        for (p, row) in a.iter_mut().enumerate() {
            row[p] += 1e-6;
        }
        // Gauss-Jordan.
        for c in 0..k {
            let piv = (c..k).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs())).unwrap();
            a.swap(c, piv);
            let d = a[c][c];
            if d.abs() < 1e-18 {
                continue;
            }
            for j in c..=k {
                a[c][j] /= d;
            }
            for r in 0..k {
                if r != c {
                    let f = a[r][c];
                    for j in c..=k {
                        a[r][j] -= f * a[c][j];
                    }
                }
            }
        }
        (0..k).map(|p| a[p][k]).collect::<Vec<f64>>()
    };
    let linear = err(&|x: &[f32]| x.iter().zip(&lin).map(|(&v, &b)| v as f64 * b).sum::<f64>() as f32 + lin[inputs] as f32, true);
    eprintln!("held-out weighted RMS error (share of the pot): check-down {zero:.4}, linear fit {linear:.4}");
    // Train the ensemble.
    let sizes = [inputs, hidden, hidden, 1];
    let nets: Vec<Mlp> = (0..n_nets)
        .map(|seed| {
            let mut net = Mlp::new(&sizes, 0xA5A5_0000 + seed as u64 * 7919);
            let mut m: Vec<Vec<f32>> = net.params.iter().map(|p| vec![0.0; p.len()]).collect();
            let mut v = m.clone();
            let (b1, b2, eps) = (0.9f32, 0.999f32, 1e-8f32);
            let mut t = 0i32;
            let mut order = train.clone();
            let mut s = 0x1234_5678u64 + seed as u64;
            for epoch in 0..epochs {
                // Shuffle (xorshift Fisher-Yates).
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
                    let e = err(&|x: &[f32]| net.forward(x, &mut Vec::new()), true);
                    eprintln!("net {seed} epoch {}: held-out {e:.4}", epoch + 1);
                }
            }
            net
        })
        .collect();
    let ens = |x: &[f32]| nets.iter().map(|n| n.forward(x, &mut Vec::new())).sum::<f32>() / nets.len() as f32;
    let held = err(&ens, true);
    let trained = err(&ens, false);
    eprintln!("ensemble of {n_nets}: held-out {held:.4}, training {trained:.4} (check-down {zero:.4}, linear {linear:.4})");
    // Held-out spots under tournament payouts alone: the ICM net against the chip net (theta's
    // values under ICM without it) and the check-down.
    let icm_err = |pred: &dyn Fn(&Row) -> f32| -> f64 {
        let (mut s, mut w) = (0.0, 0.0);
        for r in all.iter().filter(|r| r.holdout && r.icm) {
            let e = (pred(r) - r.y) as f64;
            s += r.w as f64 * e * e;
            w += r.w as f64;
        }
        (s / w.max(1e-12)).sqrt()
    };
    let icm_report = icm.then(|| {
        let (n, c, z) = (icm_err(&|r: &Row| ens(&r.x)), icm_err(&|r: &Row| r.chip), icm_err(&|_| 0.0));
        eprintln!("held-out ICM spots ({} rows): ICM net {n:.4}, chip net {c:.4}, check-down {z:.4}", all.iter().filter(|r| r.holdout && r.icm).count());
        serde_json::json!({"icm_net": n, "chip_net": c, "checkdown": z})
    });
    let meta = serde_json::json!({
        "description": if icm { "theta's ICM leaf net: per hand class, postflop minus check-down value (share of what the pot is worth to the player in prize money) of a heads-up flop under tournament payouts, from exact single-flop ICM solves of random spots (and chip spots, ICM features 0)" } else { "theta's leaf net: per hand class, postflop minus check-down value (share of the pot) of a heads-up flop, from theta-realize's exact single-flop solves of random spots" },
        "icm": icm,
        "tournament_features": tour,
        "data": portable_paths(data), "spots": spots, "rows": all.len(), "epochs": epochs, "hidden": hidden,
        "solver": "theta-realize defaults: flop 33%, turn 75%, river check / all-in, all-in the only raise, cap 2, 2% pot or 60 iterations, 16-bit, floor 0.002",
        "split": split.report(),
        "holdout_rms": held, "training_rms": trained, "checkdown_rms": zero, "linear_rms": linear,
        "holdout_icm_rms": icm_report,
    });
    let net = LeafNet { mean, std, nets, meta };
    std::fs::write(out, net.to_bytes()).expect("write");
    eprintln!("wrote {out}");
}
