//! Experiment E1, part 2 (results/experiments_2026-12-14.md): ICM, FGS (depth 1 and 2) and the
//! continuation model on 3-handed final-table push/fold spots, each policy evaluated in the full
//! tournament model.
//!
//!   cargo run --release -p theta-preflop --example continuation_ft -- [STEPS_MODEL] [STEPS_EVAL] [THREADS] [OUT_DIR]
//!
//! Spots: 3 players left, 45 bb in play, every (BTN, SB, BB) stack vector with each stack in
//! 10..20 bb in steps of 2.5 bb; blinds 0.5 / 1 bb, ante 0.125 bb posted by every player from
//! the stack (regular ante); prizes 50 / 30 / 20 (a $100 pool). Push/fold.
//!
//! The full tournament model is a continuation table on a finer grid (`STEPS_EVAL`, default 90
//! steps of the 45 bb for 3 players, 240 heads-up); the continuation model under test uses a
//! coarser one (`STEPS_MODEL`, default 60 / 160, the model's default). For each spot and seat:
//! the focal seat plays the policy of a model (its equilibrium with that model's end values), the
//! others the evaluator's equilibrium; the seat's $EV in the evaluator minus its equilibrium $EV
//! is the policy's loss (<= 0 up to solve tolerance).

use std::io::Write;
use std::sync::Arc;

use theta_preflop::betting::HandSetup;
use theta_preflop::continuation::{Handle, Spec, Table};
use theta_preflop::hands::{class_weight, NUM_CLASSES};
use theta_preflop::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};

const BB: i64 = 100 * 100; // 1 bb = 100 chips, theta's units are hundredths

fn jam_freq(s: &[f64]) -> f64 {
    let (mut w, mut x) = (0.0, 0.0);
    for c in 0..NUM_CLASSES {
        w += class_weight(c) as f64;
        x += class_weight(c) as f64 * s[c];
    }
    x / w
}

fn setup(stacks: &[f64]) -> HandSetup {
    HandSetup::new(stacks.iter().map(|&b| (b * BB as f64) as i64).collect(), BB, BB / 2, BB / 8).with_compat(theta_preflop::compat::mode())
}

fn solve(setup: &HandSetup, model: EquityModel, tol: f64) -> (Solver, f64) {
    let mut s = Solver::new(setup.clone(), model, 3, AlgorithmKind::FictitiousPlay).unwrap();
    let (mut worst, mut done, mut chunk) = (f64::MAX, 0, 50);
    while done < 20_000 {
        s.iterate(chunk).unwrap();
        done += chunk;
        chunk = (chunk * 2).min(1000);
        worst = (0..3).map(|p| s.exploitability(p).unwrap()).fold(0.0, f64::max);
        if worst <= tol {
            break;
        }
    }
    (s, worst)
}

fn table(payouts: &[f64], steps: [usize; 2], threads: usize, max_active: usize) -> Arc<Table> {
    let t = total_bb();
    let probe = setup(&[t / 3.0; 3]);
    let mut spec = Spec::new(payouts, (t * BB as f64) as i64, &probe, 3);
    spec.steps = steps.to_vec();
    spec.hand_iters = 400;
    spec.max_active = max_active;
    let t0 = std::time::Instant::now();
    let t = Table::build(spec, threads, &mut |k, sweep, change| {
        eprintln!("[{:.0}s] steps {steps:?}: {k} players, sweep {sweep}, largest change {change:.5}", t0.elapsed().as_secs_f64());
    })
    .unwrap();
    eprintln!("table {steps:?}: {:?}", t.report.grids);
    Arc::new(t)
}

fn total_bb() -> f64 {
    std::env::var("THETA_FT_TOTAL").map_or(45.0, |v| v.parse().unwrap())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let m: usize = args.first().map_or(60, |a| a.parse().unwrap());
    let e: usize = args.get(1).map_or(90, |a| a.parse().unwrap());
    let threads: usize = args.get(2).map_or(4, |a| a.parse().unwrap());
    let out = args.get(3).cloned().unwrap_or_else(|| ".".into());
    // THETA_FT_PAYOUTS (default 50,30,20), THETA_FT_STACKS (the stack grid, default 10..20 by
    // 2.5), THETA_FT_TOTAL (bb in play, default 45).
    let payouts: Vec<f64> = std::env::var("THETA_FT_PAYOUTS").map_or(vec![50.0, 30.0, 20.0], |v| v.split(',').map(|x| x.parse().unwrap()).collect());
    let total = total_bb();
    // Players in a pot in the tables' hands: the model 2 (THETA_CONT_ACTIVE), the evaluator 3
    // (THETA_CONT_EVAL_ACTIVE).
    let env = |k: &str, d: usize| std::env::var(k).map_or(d, |v| v.parse().unwrap());
    let model_table = table(&payouts, [m * 8 / 3, m], threads, env("THETA_CONT_ACTIVE", 2));
    let eval_table = table(&payouts, [e * 8 / 3, e], threads, env("THETA_CONT_EVAL_ACTIVE", 3));
    let models: Vec<(&str, EquityModel)> = vec![
        ("icm", EquityModel::Icm { payouts: payouts.clone(), bounty: None }),
        ("fgs1", EquityModel::Fgs { payouts: payouts.clone(), bounty: None, depth: 1, depth_3way: 1, next_level: None }),
        ("fgs2", EquityModel::Fgs { payouts: payouts.clone(), bounty: None, depth: 2, depth_3way: 1, next_level: None }),
        ("continuation", EquityModel::Continuation { payouts: payouts.clone(), options: Default::default(), table: Handle(Some(model_table.clone())) }),
    ];
    let eval = EquityModel::Continuation { payouts: payouts.clone(), options: Default::default(), table: Handle(Some(eval_table.clone())) };
    let tol = 0.002; // $ of the $100 pool
    let mut spots = vec![];
    let grid: Vec<f64> = std::env::var("THETA_FT_STACKS").map_or(vec![10.0, 12.5, 15.0, 17.5, 20.0], |v| v.split(',').map(|x| x.parse().unwrap()).collect());
    let (lo, hi) = (grid[0], grid[grid.len() - 1]);
    for &a in &grid {
        for &b in &grid {
            let c = total - a - b;
            if (lo - 1e-9..=hi + 1e-9).contains(&c) {
                spots.push([a, b, c]);
            }
        }
    }
    let mut f = std::fs::File::create(format!("{out}/ft_policies.tsv")).unwrap();
    writeln!(f, "btn\tsb\tbb\tmodel\tloss_btn\tloss_sb\tloss_bb\tbtn_jam\tsb_jam_first_in\tvalue_btn\tvalue_sb\tvalue_bb\tworst_expl").unwrap();
    let mut sum = vec![[0.0f64; 4]; models.len()];
    for st in &spots {
        let s = setup(st);
        let (eq, eq_worst) = solve(&s, eval.clone(), tol);
        let eq_ev: Vec<f64> = (0..3).map(|p| eq.ev(p).unwrap()).collect();
        for (mi, (name, model)) in models.iter().enumerate() {
            let (pol, worst) = solve(&s, model.clone(), tol);
            let mut loss = [0.0; 3];
            for p in 0..3 {
                let mut x = eq.clone();
                for (i, n) in pol.nodes.iter().enumerate() {
                    if let NodeKind::Decision(d) = &n.kind {
                        if d.actor == p && d.children.len() > 1 {
                            for a in 1..d.children.len() {
                                x.lock(i, a, &d.strategy[a].iter().map(|v| v.clamp(0.0, 1.0)).collect::<Vec<_>>()).unwrap();
                            }
                        }
                    }
                }
                loss[p] = x.ev(p).unwrap() - eq_ev[p];
            }
            // Button open-jam and SB first-in jam frequencies.
            let freq = |path_len: usize, actor: usize| {
                pol.nodes
                    .iter()
                    .find_map(|n| match &n.kind {
                        NodeKind::Decision(d) if d.actor == actor && n.path.len() == path_len && d.children.len() > 1 => Some(jam_freq(&d.strategy[1])),
                        _ => None,
                    })
                    .unwrap_or(f64::NAN)
            };
            let start = pol.start_equity().unwrap();
            writeln!(
                f,
                "{}\t{}\t{}\t{name}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.3}\t{:.3}\t{:.3}\t{:.4}",
                st[0], st[1], st[2], loss[0], loss[1], loss[2], freq(0, 0), freq(1, 1), start[0], start[1], start[2], worst.max(eq_worst)
            )
            .unwrap();
            for p in 0..3 {
                sum[mi][p] += loss[p];
            }
            sum[mi][3] += worst;
            eprintln!("{st:?} {name}: losses {loss:?}");
        }
    }
    println!("3-handed FT push/fold, {total} bb, blinds 0.5/1, ante 0.125 bb from every stack, prizes {payouts:?}, stacks {grid:?}; {} spots", spots.len());
    println!("evaluator: continuation table {} / {} steps, {} players in a pot; model table {} / {} steps, {} in a pot", e * 8 / 3, e, eval_table.spec.max_active, m * 8 / 3, m, model_table.spec.max_active);
    println!("model\tmean loss per seat-hand ($ of $100)\tBTN\tSB\tBB");
    for (mi, (name, _)) in models.iter().enumerate() {
        let n = spots.len() as f64;
        println!("{name}\t{:.4}\t{:.4}\t{:.4}\t{:.4}", (sum[mi][0] + sum[mi][1] + sum[mi][2]) / (3.0 * n), sum[mi][0] / n, sum[mi][1] / n, sum[mi][2] / n);
    }
    // ICM vs continuation start values over the grid.
    let mut diff = 0.0;
    let mut cnt = 0.0;
    for s in theta_preflop::continuation::states(3, e) {
        let st: Vec<f64> = s.iter().map(|&v| v as f64 * total / e as f64).collect();
        let icm = theta_preflop::equity::icm(&st, &payouts);
        let v = eval_table.value(&st.iter().map(|&b| (b * BB as f64) as i64).collect::<Vec<_>>()).unwrap();
        for p in 0..3 {
            diff += (icm[p] - v[p]).abs();
            cnt += 1.0;
        }
    }
    println!("mean |ICM - continuation| over the evaluator's grid: ${:.3} of $100", diff / cnt);
    // Discretisation: model table vs evaluator table at the evaluator's grid points.
    let mut d2 = 0.0f64;
    let mut mx = 0.0f64;
    for s in theta_preflop::continuation::states(3, e) {
        let st: Vec<i64> = s.iter().map(|&v| (v as f64 * total * BB as f64 / e as f64) as i64).collect();
        let a = model_table.value(&st).unwrap();
        let b = eval_table.value(&st).unwrap();
        for p in 0..3 {
            d2 += (a[p] - b[p]).abs();
            mx = mx.max((a[p] - b[p]).abs());
        }
    }
    println!("discretisation: mean |model table - evaluator table| ${:.4}, largest ${mx:.4}", d2 / (3.0 * theta_preflop::continuation::states(3, e).len() as f64));
}
