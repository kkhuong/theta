//! The 3-way showdown kernel on the terminals of a real solve: builds the spot, runs ITERS iterations,
//! collects every terminal evaluation of one full walk per traverser (with the reaches the solver
//! would pass, current strategies), then times the evaluators on them by kind of terminal and checks
//! them against the reference kernel (`Terminal::fast_reference`, the evaluator before 2026-12-16).
//!
//! `cargo run --release -p theta-api --example multiway_kernel_bench -- spot.json [ITERS] [REPS] [MAX_CASES]`
//!
//! One thread (the kernel's own cost; the solver runs terminals in parallel).
use std::time::Instant;
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::showdown::{Kind, Terminal};
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::Node;

struct Case {
    trav: usize,
    pay: usize,
    river: u32,
    board: u64,
    reach: Vec<Vec<f32>>,
}

fn walk(g: &Game, node: &Node, trav: usize, reach: &[Vec<f32>], board: u64, out: &mut Vec<Case>) {
    if reach.iter().enumerate().any(|(p, r)| p != trav && r.iter().all(|&x| x == 0.0)) {
        return;
    }
    match node {
        Node::Terminal(t) => out.push(Case { trav, pay: t.pay as usize, river: t.river, board, reach: reach.to_vec() }),
        Node::Chance(c) => {
            for (child, &card) in c.children.iter().zip(c.cards.iter()) {
                let mut r = reach.to_vec();
                for p in 0..g.ctx.n {
                    for &h in &g.ctx.card_hands[p][card as usize] {
                        r[p][h as usize] = 0.0;
                    }
                }
                walk(g, child, trav, &r, board | 1 << card, out);
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = g.ctx.hands[p].len();
            let s = a.current_strategy(nh);
            for (child, srow) in a.children.iter().zip(s.chunks(nh)) {
                let mut r = reach.to_vec();
                if p != trav {
                    for (x, &q) in r[p].iter_mut().zip(srow) {
                        *x *= q;
                    }
                }
                walk(g, child, trav, &r, board, out);
            }
        }
    }
}

fn sides<'a>(ctx: &'a theta_postflop::multiway::solver::Ctx, c: &Case) -> (&'a [u16], usize, Option<&'a [Vec<u32>]>) {
    if c.river == u32::MAX {
        (&ctx.zero_strength[..], 1, Some(&ctx.natural[..]))
    } else {
        let r = &ctx.rivers[c.river as usize];
        (&r.strength[..], r.n_strength, Some(&r.order[..]))
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("spot.json");
    let iters: usize = std::env::args().nth(2).and_then(|x| x.parse().ok()).unwrap_or(10);
    let reps: usize = std::env::args().nth(3).and_then(|x| x.parse().ok()).unwrap_or(3);
    let max_cases: usize = std::env::args().nth(4).and_then(|x| x.parse().ok()).unwrap_or(20_000);
    let args: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let p = parse(&args).unwrap();
    let mut g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 34).unwrap();
    for _ in 0..iters {
        g.iterate();
    }
    let mut cases = vec![];
    for trav in 0..g.ctx.n {
        walk(&g, &g.root, trav, &g.ctx.init, g.ctx.board_mask, &mut cases);
    }
    let total = cases.len();
    if cases.len() > max_cases {
        // An even sample.
        let step = cases.len() as f64 / max_cases as f64;
        cases = (0..max_cases).map(|i| (i as f64 * step) as usize).map(|i| std::mem::replace(&mut cases[i], Case { trav: 0, pay: 0, river: 0, board: 0, reach: vec![] })).collect();
    }
    println!("hands per player {:?}; terminal evaluations per walk {total}, timed {}", g.ctx.hands.iter().map(|h| h.len()).collect::<Vec<_>>(), cases.len());
    let ctx = &g.ctx;
    // One thread for the timings (the old ICM kernels split a terminal over threads).
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    // Category of each case.
    let cat = |c: &Case| -> &'static str {
        let f = &ctx.folded[c.pay];
        let live = f.iter().filter(|x| !**x).count();
        if c.river == u32::MAX {
            "fold (one left)"
        } else if live == ctx.n {
            "showdown, all in"
        } else if f[c.trav] {
            "showdown, traverser folded"
        } else {
            "showdown, opponent folded"
        }
    };
    let names = ["fold (one left)", "showdown, all in", "showdown, opponent folded", "showdown, traverser folded"];
    let mut t_ref = vec![0f64; names.len()];
    let mut t_new = vec![0f64; names.len()];
    let mut count = vec![0usize; names.len()];
    let mut worst_abs = vec![0f64; names.len()];
    let mut worst_rel = vec![0f64; names.len()];
    let mut zero_flips = 0usize;
    let mut out_a = vec![];
    let mut out_b = vec![];
    for c in &cases {
        let refs: Vec<&[f32]> = c.reach.iter().map(|v| v.as_slice()).collect();
        let (strength, ns, order) = sides(ctx, c);
        let t = Terminal { trav: c.trav, hands: &ctx.hands, strength, n_strength: ns, reach: &refs, table: &ctx.payoffs[c.pay], folded: &ctx.folded[c.pay], board: c.board, order };
        let k = names.iter().position(|n| *n == cat(c)).unwrap();
        count[k] += 1;
        let n = ctx.hands[c.trav].len();
        out_a.resize(n, 0f32);
        out_b.resize(n, 0f32);
        pool.install(|| {
            let t0 = Instant::now();
            for _ in 0..reps {
                t.eval_reference(&mut out_a);
            }
            t_ref[k] += t0.elapsed().as_secs_f64();
            let t0 = Instant::now();
            for _ in 0..reps {
                t.eval(Kind::Fast, &mut out_b);
            }
            t_new[k] += t0.elapsed().as_secs_f64();
        });
        let scale = out_a.iter().fold(0f32, |m, x| m.max(x.abs())) as f64;
        for (h, (a, b)) in out_a.iter().zip(&out_b).enumerate() {
            if (*a == 0.0) != (*b == 0.0) {
                zero_flips += 1;
                if std::env::var("SHOW").is_ok() {
                    println!("zero flip: {} trav {} hand {} ref {:e} new {:e} pay {} river {}", cat(c), c.trav, h, a, b, c.pay, c.river);
                }
            }
            let d = (*a as f64 - *b as f64).abs();
            worst_abs[k] = worst_abs[k].max(d);
            if scale > 0.0 {
                worst_rel[k] = worst_rel[k].max(d / scale);
            }
        }
    }
    println!("| terminal kind | evaluations | reference us | new us | speed-up | max abs diff | max diff / max abs value |");
    println!("|---|---|---|---|---|---|---|");
    let (mut sa, mut sb) = (0.0, 0.0);
    for k in 0..names.len() {
        if count[k] == 0 {
            continue;
        }
        let (a, b) = (t_ref[k] / (count[k] * reps) as f64 * 1e6, t_new[k] / (count[k] * reps) as f64 * 1e6);
        sa += t_ref[k];
        sb += t_new[k];
        println!("| {} | {} | {:.2} | {:.2} | {:.2}x | {:.3e} | {:.3e} |", names[k], count[k], a, b, a / b, worst_abs[k], worst_rel[k]);
    }
    println!("values exactly 0 in one kernel but not the other: {zero_flips}");
    println!("| all | {} | {:.3} s | {:.3} s | {:.2}x | | |", cases.len(), sa / reps as f64, sb / reps as f64, sa / sb);
}
