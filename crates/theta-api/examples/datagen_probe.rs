//! Where the leaf-net training data's time goes, and how much accuracy its labels need
//! (results/datagen_fast_2026-12-20). For each spot of `leafnet_data` (same numbers, same draws) it solves the
//! spot's flop with the FGS or ICM payoffs far past the data's stopping rule, recording the CPU time of every
//! phase (`theta_postflop::realize::FlopTrace`; run it with THETA_THREADS=1 so process CPU = solve CPU) and
//! the labels (`delta`, postflop minus check-down per class, share of the pot's swing) at every exploitability
//! check. Each line: the spot, the phase times, the tree's memory, and per check the iteration, the
//! exploitability (% pot) and the labels' distance from the last check (weighted RMS and max over classes and
//! both players, weights the classes' combo weights on the board).
//!
//!   THETA_THREADS=1 datagen_probe OUT.jsonl FIRST COUNT [STEP]
//!
//! Env: PROBE_MODE fgs (default) / icm; PROBE_MAXIT (the reference's iterations, 200); PROBE_FLOPS (K > 0:
//! also solve the spot on K more flops (realization's systematic sample) at the data's settings and give the
//! labels' spread across flops: the one-flop-per-spot label noise); PROBE_STORAGE=1 (instead: the spot's bet game
//! built with 16-bit storage, as the data does, and with f32 storage, PROBE_MAXIT iterations each in alternating
//! blocks of 20, giving each storage's CPU per iteration, memory and the largest hand-EV difference between them);
//! LEAFNET_SPR_MAX (15), LEAFNET_FGS_DEPTH (2).

use std::io::Write;
use std::sync::Mutex;
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::{aggregate, equity_vs, flops, solve_flops, FlopEvs, FlopRequest, Settings, Spot};

#[path = "leafnet_spots/mod.rs"]
mod spots;
use spots::fgs_curve;

fn bets(r: &FlopRequest) -> theta_postflop::realize::FlopBets {
    let b = &r.bets;
    theta_postflop::realize::FlopBets { flop: b.flop.clone(), turn: b.turn.clone(), river: b.river.clone(), raise: b.raise.clone(), donk: b.donk.clone(), allin: b.allin, cap: b.cap }
}

/// Weighted RMS and max of the label difference a - b over both players' classes.
fn diff(a: &[Vec<f64>], b: &[Vec<f64>], w: &[Vec<f64>; 2]) -> (f64, f64) {
    let (mut s, mut sw, mut mx) = (0.0, 0.0, 0.0f64);
    for p in 0..2 {
        for c in 0..NUM_CLASSES {
            if w[p][c] <= 0.0 {
                continue;
            }
            let d = a[p][c] - b[p][c];
            s += w[p][c] * d * d;
            sw += w[p][c];
            mx = mx.max(d.abs());
        }
    }
    ((s / sw.max(1e-300)).sqrt(), mx)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_path = args.first().expect("OUT.jsonl").clone();
    let first: usize = args.get(1).and_then(|x| x.parse().ok()).expect("FIRST");
    let count: usize = args.get(2).and_then(|x| x.parse().ok()).unwrap_or(1);
    let step: usize = args.get(3).and_then(|x| x.parse().ok()).unwrap_or(1);
    let envf = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let fgs = std::env::var("PROBE_MODE").map(|m| m != "icm").unwrap_or(true);
    let maxit = envf("PROBE_MAXIT", 200.0) as u32;
    let extra_flops = envf("PROBE_FLOPS", 0.0) as usize;
    let spr_max = envf("LEAFNET_SPR_MAX", 15.0);
    let depth = envf("LEAFNET_FGS_DEPTH", 2.0) as usize;
    let strength = equity_vs(&vec![1.0; NUM_CLASSES], theta_preflop::compat::mode());
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&a, &b| strength[b].total_cmp(&strength[a]));
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&out_path).expect("open output");
    let data = Settings { flops: 1, ..Default::default() };
    for n in (first..first + count * step).step_by(step) {
        let d = spots::draw(n, &order, spr_max, true);
        let pot = 10.0;
        let (icm, kind) = d.tour.clone().expect("tournament");
        let c0 = theta_runtime::os::process_cpu_seconds();
        let curve = if fgs {
            match fgs_curve(&icm, pot, depth) {
                Ok(c) => Some(c),
                Err(e) => {
                    eprintln!("{n}: FGS curve: {e}");
                    continue;
                }
            }
        } else {
            None
        };
        let curve_s = theta_runtime::os::process_cpu_seconds() - c0;
        let spot = Spot { node: 0, path: format!("leafnet-{n}"), players: vec![0, 1], order: vec![0, 1], pot, behind: vec![d.spr * pot, d.spr * pot], reach: vec![d.oop.clone(), d.ip.clone()], frequency: 1.0 };
        if std::env::var("PROBE_STORAGE").is_ok_and(|v| v == "1") {
            let line = storage_ab(n, &d, &spot, &data, curve.as_ref(), &icm, maxit);
            writeln!(file, "{line}").expect("write");
            file.flush().ok();
            eprintln!("{n}: {line}");
            continue;
        }
        let trace = Mutex::new(theta_postflop::realize::FlopTrace { snapshots: true, ..Default::default() });
        // The traced solver: the data's request, but run to `maxit` with no target.
        let traced = |r: &FlopRequest| -> Result<FlopEvs, String> {
            let mut t = trace.lock().unwrap();
            let e = match &curve {
                Some(c) => theta_postflop::realize::solve_flop_evs_curve_traced(&r.board, r.pot, r.eff_stack, &bets(r), [&r.ranges[0], &r.ranges[1]], 0.0, maxit, c, &mut t)?,
                None => theta_postflop::realize::solve_flop_evs_icm_traced(&r.board, r.pot, r.eff_stack, &bets(r), [&r.ranges[0], &r.ranges[1]], 0.0, maxit, &icm, &mut t)?,
            };
            Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, iterations: e.iterations })
        };
        let flop = vec![(d.flop.to_string(), 1.0)];
        let t0 = std::time::Instant::now();
        let c1 = theta_runtime::os::process_cpu_seconds();
        let solves = match solve_flops(&spot, &flop, &data, &traced) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{n}: {e}");
                continue;
            }
        };
        let solve_cpu = theta_runtime::os::process_cpu_seconds() - c1;
        let wall = t0.elapsed().as_secs_f64();
        let t = trace.into_inner().unwrap();
        let weight = solves[0].weight.clone();
        // Labels at every check, through the same aggregation as the data.
        let label = |e: &theta_postflop::realize::FlopEvs| -> Vec<Vec<f64>> {
            let fixed = |_: &FlopRequest| -> Result<FlopEvs, String> { Ok(FlopEvs { hands: e.hands.clone(), exploitability: e.exploitability, iterations: e.iterations }) };
            let s = solve_flops(&spot, &flop, &data, &fixed).expect("relabel");
            aggregate(&spot, &s, &[1.0], 0.0).delta
        };
        let labels: Vec<Vec<Vec<f64>>> = t.at.iter().map(|(_, _, e)| label(e)).collect();
        let reference = labels.last().expect("a check").clone();
        let checks: Vec<serde_json::Value> = t
            .at
            .iter()
            .zip(&labels)
            .map(|((it, expl, _), l)| {
                let (rms, max) = diff(l, &reference, &weight);
                // Signed: each player's range-weighted mean label minus the reference's (a bias would not average out).
                let mean = [0, 1].map(|p| {
                    let w: f64 = weight[p].iter().sum();
                    (0..NUM_CLASSES).map(|c| weight[p][c] * (l[p][c] - reference[p][c])).sum::<f64>() / w.max(1e-300)
                });
                let round = |v: &Vec<f64>| v.iter().map(|x| (x * 1e5).round() / 1e5).collect::<Vec<f64>>();
                serde_json::json!({"it": it, "expl_pct": expl / pot * 100.0, "rms": rms, "max": max, "mean": mean,
                    "labels": [round(&l[0]), round(&l[1])]})
            })
            .collect();
        let mut line = serde_json::json!({
            "n": n, "mode": if fgs { "fgs" } else { "icm" }, "kind": kind, "flop": d.flop, "spr": d.spr,
            "cpu": {"curve": curve_s, "build": t.build, "iterate": t.iterate, "check": t.check, "checkdown": t.checkdown,
                    "evs": t.evs, "solve_total": solve_cpu}, "wall": wall, "memory_mb": t.memory as f64 / 1e6,
            "peak_rss_mb": theta_runtime::os::peak_rss_bytes().unwrap_or(0) as f64 / 1e6,
            "checks": checks, "reference": reference, "weight": weight,
        });
        if extra_flops > 0 {
            // The labels on K more flops at the data's settings, and their spread around their mean.
            let more = flops(extra_flops);
            let plain = |r: &FlopRequest| -> Result<FlopEvs, String> {
                let e = match &curve {
                    Some(c) => theta_postflop::realize::solve_flop_evs_curve(&r.board, r.pot, r.eff_stack, &bets(r), [&r.ranges[0], &r.ranges[1]], r.target_pct, r.max_iterations, c)?,
                    None => theta_postflop::realize::solve_flop_evs_icm(&r.board, r.pot, r.eff_stack, &bets(r), [&r.ranges[0], &r.ranges[1]], r.target_pct, r.max_iterations, &icm)?,
                };
                Ok(FlopEvs { hands: e.hands, exploitability: e.exploitability, iterations: e.iterations })
            };
            let per: Vec<(Vec<Vec<f64>>, [Vec<f64>; 2])> = more
                .iter()
                .filter_map(|f| {
                    let one = vec![(f.0.clone(), 1.0)];
                    let s = solve_flops(&spot, &one, &data, &plain).ok()?;
                    Some((aggregate(&spot, &s, &[1.0], 0.0).delta, s[0].weight.clone()))
                })
                .collect();
            // Per class: the combo-weighted mean over flops; spread = weighted RMS of each flop's label around it.
            let mut mean = vec![vec![0.0; NUM_CLASSES]; 2];
            let mut wsum = vec![vec![0.0; NUM_CLASSES]; 2];
            for (l, w) in &per {
                for p in 0..2 {
                    for c in 0..NUM_CLASSES {
                        mean[p][c] += w[p][c] * l[p][c];
                        wsum[p][c] += w[p][c];
                    }
                }
            }
            for p in 0..2 {
                for c in 0..NUM_CLASSES {
                    if wsum[p][c] > 0.0 {
                        mean[p][c] /= wsum[p][c];
                    }
                }
            }
            let spreads: Vec<f64> = per.iter().map(|(l, w)| diff(l, &mean, w).0).collect();
            let rms = (spreads.iter().map(|x| x * x).sum::<f64>() / spreads.len().max(1) as f64).sqrt();
            line["flop_noise"] = serde_json::json!({"flops": per.len(), "rms": rms, "per_flop": spreads});
        }
        writeln!(file, "{line}").expect("write");
        file.flush().ok();
        let last = t.at.last().map(|x| x.0).unwrap_or(0);
        eprintln!(
            "{n}: {} spr {:.2} cpu curve {curve_s:.2} build {:.2} iterate {:.2} ({last} it) check {:.2} checkdown {:.2} evs {:.2}; mem {:.0} MB",
            d.flop, d.spr, t.build, t.iterate, t.check, t.checkdown, t.evs, t.memory as f64 / 1e6
        );
    }
}

/// PROBE_STORAGE=1: the spot's bet game (realization's tree, payoffs and fast isomorphism) with 16-bit and with f32
/// storage, `iterations` each, run in alternating blocks of 20 so that load hits both alike.
fn storage_ab(
    n: usize,
    d: &spots::Drawn,
    spot: &Spot,
    data: &Settings,
    curve: Option<&theta_postflop::realize::FlopCurve>,
    icm: &theta_postflop::realize::FlopIcm,
    iterations: u32,
) -> serde_json::Value {
    use theta_postflop::solver::BuildOptions;
    use theta_postflop::{Game, StreetSizes, TreeConfig};
    // The request leafnet_data's solver gets (ranges per combo), through solve_flops.
    let request = Mutex::new(None);
    let grab = |r: &FlopRequest| -> Result<FlopEvs, String> {
        *request.lock().unwrap() = Some(r.clone());
        Err("grabbed".into())
    };
    let _ = solve_flops(spot, &[(d.flop.to_string(), 1.0)], data, &grab);
    let r = request.into_inner().unwrap().expect("request");
    let b = bets(&r);
    let donk = if b.donk.is_empty() { None } else { Some(b.donk.clone()) };
    let street = |bet: &Vec<f64>| StreetSizes { bet: bet.clone(), raise: b.raise.clone(), reraise: vec![], donk: donk.clone(), allin: b.allin };
    let one = [street(&b.flop), street(&b.turn), street(&b.river)];
    let cfg = TreeConfig {
        board: theta_postflop::cards::parse_board(&r.board).unwrap(),
        pot: r.pot,
        eff_stack: r.eff_stack,
        cap: b.cap,
        chip_unit: 0.01,
        sizes: [one.clone(), one],
        ..Default::default()
    };
    let ranges = [theta_postflop::range::Range(r.ranges[0].clone()), theta_postflop::range::Range(r.ranges[1].clone())];
    let build = |compressed: bool| -> Game {
        let mut g = Game::with_options(cfg.clone(), [&ranges[0], &ranges[1]], BuildOptions { compressed, isomorphic: true }).unwrap();
        g.set_fast_isomorphism(true);
        match curve {
            Some(c) => {
                let mut start = c.behind;
                for x in &mut start {
                    if *x < r.eff_stack && *x > r.eff_stack - 1e-3 {
                        *x = r.eff_stack;
                    }
                }
                let c = c.clone();
                g.set_utility(start, move |p, fin| c.value_at(p, fin[0])).unwrap();
            }
            None => g.set_icm(icm.behind, &icm.others, &icm.payouts).unwrap(),
        }
        g
    };
    let mut games = [build(true), build(false)];
    let bytes = [games[0].storage_bytes(), games[1].storage_bytes()];
    let mut cpu = [0.0f64; 2];
    while games[0].iteration < iterations {
        for k in 0..2 {
            let c0 = theta_runtime::os::process_cpu_seconds();
            for _ in 0..20 {
                games[k].iterate();
            }
            cpu[k] += theta_runtime::os::process_cpu_seconds() - c0;
        }
    }
    let expl = [0, 1].map(|k| games[k].exploitability_fast().0 / r.pot * 100.0);
    // Largest hand-EV difference between the storages, share of the pot.
    let mut max_diff = 0.0f64;
    for p in 0..2 {
        let (a, b) = (games[0].hand_evs_fast(p), games[1].hand_evs_fast(p));
        for (x, y) in a.iter().zip(&b) {
            max_diff = max_diff.max((x - y).abs() / r.pot);
        }
    }
    serde_json::json!({"n": n, "flop": d.flop, "spr": d.spr, "iterations": games[0].iteration,
        "cpu_per_iteration": {"16bit": cpu[0] / games[0].iteration as f64, "f32": cpu[1] / games[1].iteration as f64},
        "storage_mb": {"16bit": bytes[0] as f64 / 1e6, "f32": bytes[1] as f64 / 1e6},
        "expl_pct": {"16bit": expl[0], "f32": expl[1]}, "hand_ev_max_diff_pot": max_diff})
}
