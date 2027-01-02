//! Where a 3-way solve's time goes (results/3way_speed_2026-12-21): builds the spot as the operation does (16-bit
//! storage and suit isomorphism as the JSON asks), times ITERS solver iterations on THREADS threads (default one), then walks the tree
//! once per traverser with the reaches the solver passes (current strategies) and times every terminal evaluation
//! by kind (not sampled). The terminals' share of an iteration is their total over the iteration's time; the rest is
//! the walk (regret matching, 16-bit decode / encode, the regret update, dealing cards, buffers).
//!
//! `cargo run --release -p theta-api --example multiway_profile -- spot.json [ITERS] [THREADS] [times]`
//! (`times`: the iterations and a check, without the walk that times the terminals one by one)
//!
//! Prints the iterations' times, the terminal counts and microseconds per evaluation by kind, the kernels' total
//! per walk and their share, and a fingerprint of the regrets after the iterations (to check that two builds agree).
use std::time::Instant;
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::showdown::{Kind, Terminal};
use theta_postflop::multiway::solver::{estimate, Build, Game};
use theta_postflop::multiway::tree::Node;

/// By kind of end; the third only with four players (with three, one folded is the fourth).
const NAMES: [&str; 5] =
    ["fold (one left)", "showdown, all in", "showdown, two opponents in", "showdown, one opponent in", "showdown, traverser folded"];

struct Acc {
    count: [usize; 5],
    secs: [f64; 5],
    hands: [usize; 5],
}

fn walk(g: &Game, node: &Node, trav: usize, reach: &[Vec<f32>], board: u64, acc: &mut Acc, out: &mut Vec<f32>) {
    let ctx = &g.ctx;
    if reach.iter().enumerate().any(|(p, r)| p != trav && r.iter().all(|&x| x == 0.0)) {
        return;
    }
    match node {
        Node::Terminal(t) => {
            let (strength, ns, order) = if t.river == u32::MAX {
                (&ctx.zero_strength[..], 1, Some(&ctx.natural[..]))
            } else {
                let r = &ctx.rivers[t.river as usize];
                (&r.strength[..], r.n_strength, Some(&r.order[..]))
            };
            let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
            let pay = t.pay as usize;
            let term = Terminal { trav, hands: &ctx.hands, strength, n_strength: ns, reach: &refs, table: &ctx.payoffs[pay], folded: &ctx.folded[pay], board, order };
            let f = &ctx.folded[pay];
            let live = f.iter().filter(|x| !**x).count();
            let k = if t.river == u32::MAX {
                0
            } else if live == ctx.n {
                1
            } else if f[trav] {
                4
            } else if live == 3 {
                2
            } else {
                3
            };
            out.resize(ctx.hands[trav].len(), 0.0);
            let t0 = Instant::now();
            term.eval_routed(&ctx.routes[pay * ctx.n + trav], out);
            acc.secs[k] += t0.elapsed().as_secs_f64();
            acc.count[k] += 1;
            acc.hands[k] += ctx.hands[trav].len();
        }
        Node::Chance(c) => {
            for (child, &card) in c.children.iter().zip(c.cards.iter()) {
                let mut r = reach.to_vec();
                for (p, rp) in r.iter_mut().enumerate().take(ctx.n) {
                    for &h in &ctx.card_hands[p][card as usize] {
                        rp[h as usize] = 0.0;
                    }
                }
                walk(g, child, trav, &r, board | 1 << card, acc, out);
            }
        }
        Node::Action(a) => {
            let p = a.player;
            let nh = ctx.hands[p].len();
            let s = a.current_strategy(nh);
            for (child, srow) in a.children.iter().zip(s.chunks(nh)) {
                let mut r = reach.to_vec();
                if p != trav {
                    for (x, &q) in r[p].iter_mut().zip(srow) {
                        *x *= q;
                    }
                }
                walk(g, child, trav, &r, board, acc, out);
            }
        }
    }
}

/// FNV-1a over every decision's stored regrets and strategy sums (16-bit or f32), in walk order.
fn fingerprint(node: &Node, h: &mut u64) {
    let mut eat = |b: &[u8]| {
        for &x in b {
            *h ^= x as u64;
            *h = h.wrapping_mul(0x100000001b3);
        }
    };
    match node {
        Node::Action(a) => {
            let (r, s) = a.state();
            for x in r.iter().chain(s.iter()) {
                eat(&x.to_bits().to_le_bytes());
            }
            for c in a.children.iter() {
                fingerprint(c, h);
            }
        }
        Node::Chance(c) => {
            for ch in c.children.iter() {
                fingerprint(ch, h);
            }
        }
        Node::Terminal(_) => {}
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("spot.json");
    let iters: usize = std::env::args().nth(2).and_then(|x| x.parse().ok()).unwrap_or(3);
    let threads: usize = std::env::args().nth(3).and_then(|x| x.parse().ok()).unwrap_or(1);
    let args: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let p = parse(&args).unwrap();
    let compress = args.get("compress").and_then(|v| v.as_bool()).unwrap_or(true);
    let mut cfg = p.cfg.clone();
    if args.get("isomorphism").and_then(|v| v.as_bool()) == Some(false) {
        cfg.iso_swaps = [false; 6];
    }
    let said = estimate(&cfg, &p.ranges, &p.payoff, &Build::without_bunching(Kind::Fast, 1 << 34, Some(compress))).unwrap();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
    pool.install(|| {
        let t0 = Instant::now();
        let mut g = Game::new_with(cfg, &p.ranges, &p.payoff, Kind::Fast, 1 << 34, Some(compress)).unwrap();
        println!(
            "build {:.2} s; hands per player {:?}; decisions {}, terminals {}, rivers {}, state {} MB (16-bit {})",
            t0.elapsed().as_secs_f64(),
            g.ctx.hands.iter().map(|h| h.len()).collect::<Vec<_>>(),
            g.action_nodes,
            g.terminals,
            g.ctx.rivers.len(),
            g.memory_bytes >> 20,
            g.packed
        );
        let mut times = vec![];
        for _ in 0..iters {
            let t0 = Instant::now();
            g.iterate();
            times.push(t0.elapsed().as_secs_f64());
        }
        let mut h = 0xcbf29ce484222325u64;
        fingerprint(&g.root, &mut h);
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        println!("mean iteration {mean:.6} s; the estimate says {:.6} s of processor time before the computer's own speed (`theta tune`, postflop_estimate_scale)", said.cpu_seconds_per_iteration);
        println!("iterations (s, {threads} threads): {:?}, all {:.4}", times.iter().map(|t| format!("{t:.3}")).collect::<Vec<_>>(), times.iter().sum::<f64>());
        println!("fingerprint of the regrets and sums after {iters}: {h:016x}");
        let t0 = Instant::now();
        let (ev, gain) = g.exploitability();
        println!("exploitability check {:.3} s; ev {:?}; gain {:?}", t0.elapsed().as_secs_f64(), ev, gain);
        if std::env::args().nth(4).as_deref() == Some("times") {
            return;
        }
        let mut acc = Acc { count: [0; 5], secs: [0.0; 5], hands: [0; 5] };
        let mut out = vec![];
        let t0 = Instant::now();
        for trav in 0..g.ctx.n {
            walk(&g, &g.root, trav, &g.ctx.init, g.ctx.board_mask, &mut acc, &mut out);
        }
        let wall = t0.elapsed().as_secs_f64();
        let tot: f64 = acc.secs.iter().sum();
        let it = times.iter().cloned().fold(f64::MAX, f64::min);
        println!("| terminal kind | evaluations per iteration | us per evaluation | ns per traverser hand | s per iteration | share of an iteration |");
        println!("|---|---|---|---|---|---|");
        for (k, name) in NAMES.iter().enumerate() {
            if acc.count[k] == 0 {
                continue;
            }
            println!(
                "| {} | {} | {:.2} | {:.1} | {:.3} | {:.1} % |",
                name,
                acc.count[k],
                acc.secs[k] / acc.count[k] as f64 * 1e6,
                acc.secs[k] / acc.hands[k] as f64 * 1e9,
                acc.secs[k],
                100.0 * acc.secs[k] / it
            );
        }
        println!("| all terminals | {} | | | {:.3} | {:.1} % |", acc.count.iter().sum::<usize>(), tot, 100.0 * tot / it);
        println!("profiling walk {wall:.3} s (fastest iteration {it:.3} s)");
    });
}
