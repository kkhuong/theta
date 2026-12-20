//! Experiment E1 (results/experiments_2026-12-14.md): reproduce the 3-player jam/fold experiment
//! of "ICM Out!" (Li & Huang, arXiv 2608.09586) with theta's continuation tables.
//!
//!   cargo run --release -p theta-preflop --example continuation_icmout -- [TOTAL] [THREADS] [OUT_DIR]
//!
//! Their model: 3 players, 45 chips in play (every state with positive integer stacks: 946),
//! blinds 1 / 2 chips, no ante, positions rotate every hand, jam/fold with the 169 hand classes,
//! prizes $750,000 / $250,000 / $0. Strategic continuation (SC): value iteration over the
//! states with each hand solved (theirs: smoothed fictitious play; theta: Fictitious Play,
//! `nash::Solver`), heads-up states priced by the heads-up table. Compared: analytic ICM.
//!
//! Prints / writes: the mean absolute value error of ICM against SC over the 2,838 state-seat
//! entries; the mean relative change of each decision point's jam (call) frequency between the
//! hand solved with ICM ends and with SC ends; the matched gain of SC over ICM per hand
//! (`U_i(pi_SC_i, o_SC; C_SC) - U_i(pi_ICM_i, o_SC; C_SC)`: the focal seat plays the ICM-solved
//! strategy, the others the SC equilibrium, all valued by the SC table) and how many units
//! favour SC.

use std::io::Write;

use theta_preflop::betting::HandSetup;
use theta_preflop::continuation::{self, Handle, Spec, Table};
use theta_preflop::hands::{class_weight, NUM_CLASSES};
use theta_preflop::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};

fn jam_freq(strategy: &[f64]) -> f64 {
    let (mut w, mut s) = (0.0, 0.0);
    for c in 0..NUM_CLASSES {
        let cw = class_weight(c) as f64;
        w += cw;
        s += cw * strategy[c];
    }
    s / w
}

/// Solve `setup` with `model` to `tol` (largest exploitability), at most `cap` iterations.
fn solve(setup: &HandSetup, model: EquityModel, tol: f64, cap: usize) -> (Solver, f64) {
    let mut s = Solver::new(setup.clone(), model, 3, AlgorithmKind::FictitiousPlay).unwrap();
    let mut worst = f64::MAX;
    let mut done = 0;
    while done < cap {
        s.iterate(50).unwrap();
        done += 50;
        worst = (0..setup.players()).map(|p| s.exploitability(p).unwrap()).fold(0.0, f64::max);
        if worst <= tol {
            break;
        }
    }
    (s, worst)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let total_chips: usize = args.first().map_or(45, |a| a.parse().unwrap());
    let threads: usize = args.get(1).map_or(4, |a| a.parse().unwrap());
    let out_dir = args.get(2).cloned().unwrap_or_else(|| ".".into());
    let payouts = vec![750_000.0, 250_000.0, 0.0];
    let chip = 100i64; // theta's units: hundredths of a chip
    let total = total_chips as i64 * chip;
    let probe = HandSetup::new(vec![total / 3; 3], 2 * chip, chip, 0).with_compat(theta_preflop::compat::mode());
    let mut spec = Spec::new(&payouts, total, &probe, 3);
    spec.steps = vec![total_chips, total_chips];
    // $100 of $1M: their acceptance levels were $250-500.
    spec.tol = 100.0;
    spec.hand_tol = 250.0;
    spec.hand_iters = 400;
    let t0 = std::time::Instant::now();
    let table = Table::build(spec.clone(), threads, &mut |k, sweep, change| {
        eprintln!("[{:.0}s] {k} players, sweep {sweep}: largest change ${change:.2}", t0.elapsed().as_secs_f64());
    })
    .unwrap();
    eprintln!("report {:?}", table.report);
    let table = std::sync::Arc::new(table);
    let sc_model = EquityModel::Continuation { payouts: payouts.clone(), options: Default::default(), table: Handle(Some(table.clone())) };
    let icm_model = EquityModel::Icm { payouts: payouts.clone(), bounty: None };
    let g3 = &table.grids[1];
    let states = continuation::states(3, total_chips);
    // Per-state work on `threads` threads.
    let chunk = states.len().div_ceil(threads);
    #[derive(Default, Clone)]
    struct Row {
        state: Vec<u16>,
        icm: Vec<f64>,
        sc: Vec<f64>,
        /// (node path, actor, jam/call freq under ICM ends, under SC ends)
        nodes: Vec<(String, usize, f64, f64)>,
        gain: Vec<f64>,
        expl: (f64, f64),
    }
    let rows: Vec<Row> = std::thread::scope(|scope| {
        let hs: Vec<_> = states
            .chunks(chunk)
            .map(|part| {
                let (sc_model, icm_model, spec, payouts) = (&sc_model, &icm_model, &spec, &payouts);
                scope.spawn(move || {
                    part.iter()
                        .map(|s| {
                            let setup = continuation::setup_of(spec, s, chip as f64);
                            let icm_v = theta_preflop::equity::icm(&theta_preflop::equity::to_chips(&setup.stacks), payouts);
                            let sc_v = g3.values[s].clone();
                            let (sc, e1) = solve(&setup, sc_model.clone(), spec.hand_tol, spec.hand_iters);
                            let (ic, e2) = solve(&setup, icm_model.clone(), spec.hand_tol, spec.hand_iters);
                            let mut nodes = vec![];
                            for (i, (a, b)) in sc.nodes.iter().zip(&ic.nodes).enumerate() {
                                if let (NodeKind::Decision(da), NodeKind::Decision(db)) = (&a.kind, &b.kind) {
                                    if da.children.len() < 2 {
                                        continue;
                                    }
                                    nodes.push((format!("{i}:{}", a.path_string()), da.actor, jam_freq(&db.strategy[1]), jam_freq(&da.strategy[1])));
                                }
                            }
                            let gain = (0..3)
                                .map(|p| {
                                    let mut m = sc.clone();
                                    for (i, n) in ic.nodes.iter().enumerate() {
                                        if let NodeKind::Decision(d) = &n.kind {
                                            if d.actor == p {
                                                for a in 1..d.children.len() {
                                                    m.lock(i, a, &d.strategy[a].iter().map(|x| x.clamp(0.0, 1.0)).collect::<Vec<_>>()).unwrap();
                                                }
                                            }
                                        }
                                    }
                                    sc.ev(p).unwrap() - m.ev(p).unwrap()
                                })
                                .collect();
                            Row { state: s.clone(), icm: icm_v, sc: sc_v, nodes, gain, expl: (e1, e2) }
                        })
                        .collect::<Vec<Row>>()
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    // Summaries.
    let entries: Vec<f64> = rows.iter().flat_map(|r| r.icm.iter().zip(&r.sc).map(|(a, b)| (a - b).abs())).collect();
    let mae = entries.iter().sum::<f64>() / entries.len() as f64;
    let mut rel = vec![];
    let mut rel_btn = vec![];
    let mut first_in = vec![];
    for r in &rows {
        for (path, actor, fi, fs) in &r.nodes {
            if *fi > 1e-9 {
                let x = (fs - fi).abs() / fi;
                rel.push(x);
                if *actor == 0 {
                    rel_btn.push(x);
                }
                if !path.contains('a') && !path.contains("j") {
                    first_in.push(x);
                }
            }
        }
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let gains: Vec<f64> = rows.iter().flat_map(|r| r.gain.clone()).collect();
    let favoured = gains.iter().filter(|&&g| g > 0.0).count();
    let states_fav = rows.iter().filter(|r| r.gain.iter().sum::<f64>() > 0.0).count();
    let worst_e = rows.iter().map(|r| r.expl.0.max(r.expl.1)).fold(0.0, f64::max);
    println!("ICM Out! reproduction: {total_chips} chips, blinds 1/2, no ante, payouts 750k/250k/0, 3 players");
    println!("states {}, state-seat entries {}", rows.len(), entries.len());
    println!("value iteration: {:?}", table.report.grids);
    println!("mean |ICM - SC| value error: ${mae:.0} (paper: $9,036)");
    println!("mean relative jam/call frequency change, all decision points: {:.2}% (paper: 14.08%)", 100.0 * mean(&rel));
    println!("  button decisions: {:.2}% (paper: 32.42%)", 100.0 * mean(&rel_btn));
    println!("matched gain SC over ICM: ${:.2} per hand per unit (paper: $214.33); units favouring SC {favoured} of {} (paper 2,433 of 2,838); states {states_fav} of {} (paper 903 of 946)", mean(&gains), gains.len(), rows.len());
    println!("largest hand exploitability in the comparison solves: ${worst_e:.1}");
    println!("seconds {:.0}", t0.elapsed().as_secs_f64());
    let mut f = std::fs::File::create(format!("{out_dir}/icmout_states.tsv")).unwrap();
    writeln!(f, "btn\tsb\tbb\ticm_btn\ticm_sb\ticm_bb\tsc_btn\tsc_sb\tsc_bb\tgain_btn\tgain_sb\tgain_bb").unwrap();
    for r in &rows {
        let s = &r.state;
        writeln!(
            f,
            "{}\t{}\t{}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{:.2}\t{:.2}\t{:.2}",
            s[0], s[1], s[2], r.icm[0], r.icm[1], r.icm[2], r.sc[0], r.sc[1], r.sc[2], r.gain[0], r.gain[1], r.gain[2]
        )
        .unwrap();
    }
    let mut f = std::fs::File::create(format!("{out_dir}/icmout_nodes.tsv")).unwrap();
    writeln!(f, "btn\tsb\tbb\tnode\tactor\tfreq_icm\tfreq_sc").unwrap();
    for r in &rows {
        for (path, actor, fi, fs) in &r.nodes {
            writeln!(f, "{}\t{}\t{}\t{path}\t{actor}\t{fi:.4}\t{fs:.4}", r.state[0], r.state[1], r.state[2]).unwrap();
        }
    }
    let g2 = &table.grids[0];
    let mut f = std::fs::File::create(format!("{out_dir}/icmout_headsup.tsv")).unwrap();
    writeln!(f, "btn\tbb\ticm_btn\tsc_btn").unwrap();
    for s in continuation::states(2, total_chips) {
        let icm_v = theta_preflop::equity::icm(&[s[0] as f64, s[1] as f64], &payouts);
        writeln!(f, "{}\t{}\t{:.1}\t{:.1}", s[0], s[1], icm_v[0], g2.values[&s][0]).unwrap();
    }
}
