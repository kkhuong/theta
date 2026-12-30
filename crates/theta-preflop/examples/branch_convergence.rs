//! Sampling below a node, HRC's way against the fixed one (README "HRC bugs fixed": HRC's
//! per-player sampling skips the player's first decision half the time). Both start from
//! the same solved hand and get the same number of deals below the node, from several seeds;
//! the result of each run is compared with long reference runs of both modes.
//!
//! usage: cargo run --release --example branch_convergence -- [deals] [seeds] [reference factor]
//!        (`POSTFLOP=1` for the hand with betting after the flop)
//!
//! Per run: the distance of the node's average strategy from the reference (total variation,
//! averaged over the hand classes weighted by how often the player holds them there), the
//! same over every decision below the node (weighted by both players' reach), HRC's
//! convergence indicator for the run, the updates the node got and the time taken.

use theta_preflop::betting::{ActionKind, HandSetup};
use theta_preflop::compat::{self, Compat};
use theta_preflop::hands::{combos, NUM_CLASSES};
use theta_preflop::mc::{ClassBuckets, Convergence, McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::{BasicPostflop, CheckRules, PostflopRules, SimpleRules, Sizings, TreeRules};
use std::time::Instant;

const BASE_DEALS: u64 = 20_000;

/// A heads-up hand 20bb deep with a 2.5bb open, a 7bb 3-bet and all-in above, one flat call
/// allowed, checked down after the flop (with `POSTFLOP` set in the environment: basic
/// postflop rules, with the hand classes as buckets, a game of imperfect recall), solved for
/// `BASE_DEALS` deals in HRC mode (the same hand for every run).
fn base() -> McSolver {
    compat::set(Compat::Hrc);
    let setup = HandSetup::new(vec![200_000, 200_000], 10_000, 5_000, 0).with_compat(theta_preflop::compat::mode());
    let sizes = vec![Some(Sizings::parse("2.5bb").unwrap()), Some(Sizings::parse("7bb").unwrap()), None, None];
    let rules = TreeRules::Simple(SimpleRules { sizes, sb_complete: true, flats: vec![1, 1, 0, 0, 0], ..SimpleRules::default() });
    let mut mc = McSolver::with_postflop(
        setup,
        EquityModel::ChipEv { rake: None },
        2,
        &rules,
        &if std::env::var("POSTFLOP").is_ok() { PostflopRules::Basic(BasicPostflop::default()) } else { PostflopRules::Off },
        CheckRules::default(),
        Box::new(ClassBuckets),
        Sampling::Pruned,
        Rng::new([3, 1, 4, 1]),
    )
    .unwrap();
    mc.run(BASE_DEALS);
    mc
}

/// The big blind facing the open.
fn node_of(mc: &McSolver) -> usize {
    (0..mc.nodes.len())
        .find(|&i| {
            let path = &mc.nodes[i].path;
            mc.nodes[i].decision().is_some() && path.len() == 1 && path[0].kind == ActionKind::Raise && path[0].amount < 200_000
        })
        .unwrap()
}

fn subtree(mc: &McSolver, root: usize) -> Vec<usize> {
    let (mut out, mut stack) = (Vec::new(), vec![root]);
    while let Some(i) = stack.pop() {
        if let Some(d) = mc.nodes[i].decision() {
            out.push(i);
            stack.extend(&d.children);
        }
    }
    out
}

struct Run {
    strategies: Vec<Vec<Vec<f64>>>,
    ci: f64,
    updates: u64,
    seconds: f64,
}

fn run(mode: Compat, deals: u64, seed: u64) -> Run {
    let mut mc = base();
    let node = node_of(&mc);
    mc.set_rng(Rng::new([seed, seed * 7 + 1, seed * 13 + 2, seed * 31 + 3]));
    compat::set(mode);
    let branch = mc.branch(node).unwrap();
    assert!(branch.per_player());
    let mut convergence = Convergence::new(&mc, node);
    let before = mc.nodes[node].decision().unwrap().visits();
    let started = Instant::now();
    mc.run_branch(&branch, deals).unwrap();
    let seconds = started.elapsed().as_secs_f64();
    convergence.update(&mc);
    let updates = mc.nodes[node].decision().unwrap().visits() - before;
    let strategies = subtree(&mc, node)
        .iter()
        .map(|&i| {
            let d = mc.nodes[i].decision().unwrap();
            (0..d.buckets()).map(|b| d.average(b)).collect()
        })
        .collect();
    Run { strategies, ci: convergence.ci, updates, seconds }
}

/// Per decision below the node: the weight of each class for its player (reach times
/// combos) times the opponent's reach mass, with the reference strategies below the node
/// (and the solved hand's above it).
fn weights(reference: &Run) -> Vec<Vec<f64>> {
    let mc = base();
    let node = node_of(&mc);
    let nodes = subtree(&mc, node);
    let mut per_class = [0.0; NUM_CLASSES];
    for &c in &combos().class {
        per_class[c as usize] += 1.0;
    }
    let reach = |target: usize, player: usize| -> Vec<f64> {
        let mut range = vec![1.0; NUM_CLASSES];
        for (parent, action) in mc.line_to(target) {
            let d = mc.nodes[parent].decision().unwrap();
            if d.actor != player {
                continue;
            }
            let strategy: Vec<f64> = match nodes.iter().position(|&n| n == parent) {
                Some(k) => reference.strategies[k].iter().map(|s| s[action]).collect(),
                None => mc.action_strategy(parent, action),
            };
            for (r, s) in range.iter_mut().zip(strategy) {
                *r *= s;
            }
        }
        range
    };
    nodes
        .iter()
        .map(|&i| {
            let d = mc.nodes[i].decision().unwrap();
            let own = reach(i, d.actor);
            let other = reach(i, 1 - d.actor);
            let mass: f64 = other.iter().zip(&per_class).map(|(r, n)| r * n).sum();
            own.iter().zip(&per_class).map(|(r, n)| r * n * mass).collect()
        })
        .collect()
}

/// Weighted total variation distance between two runs, at the node alone and over all.
fn distance(a: &Run, b: &Run, w: &[Vec<f64>]) -> (f64, f64) {
    let (mut sum, mut total) = (0.0, 0.0);
    let mut root = 0.0;
    for (k, ((sa, sb), wk)) in a.strategies.iter().zip(&b.strategies).zip(w).enumerate() {
        let (mut s, mut t) = (0.0, 0.0);
        for ((x, y), &wc) in sa.iter().zip(sb).zip(wk) {
            let tv: f64 = x.iter().zip(y).map(|(p, q)| (p - q).abs()).sum::<f64>() / 2.0;
            s += wc * tv;
            t += wc;
        }
        if k == 0 {
            root = s / t;
        }
        sum += s;
        total += t;
    }
    (root, sum / total)
}

fn mean_sd(v: &[f64]) -> (f64, f64) {
    let m = v.iter().sum::<f64>() / v.len() as f64;
    let var = v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() as f64 - 1.0).max(1.0);
    (m, var.sqrt())
}

fn main() {
    let args: Vec<u64> = std::env::args().skip(1).map(|a| a.parse().unwrap()).collect();
    let deals = args.first().copied().unwrap_or(20_000);
    let seeds = args.get(1).copied().unwrap_or(8);
    let factor = args.get(2).copied().unwrap_or(25);

    eprintln!("references: {} deals in each mode", deals * factor);
    let ref_fixed = run(Compat::Fixed, deals * factor, 1000);
    let ref_hrc = run(Compat::Hrc, deals * factor, 2000);
    let w = weights(&ref_fixed);
    let between = distance(&ref_fixed, &ref_hrc, &w);
    let postflop = if std::env::var("POSTFLOP").is_ok() { "basic postflop rules, hand classes as buckets after the flop" } else { "checked down after the flop" };
    println!("hand: heads-up, 20bb, 2.5bb open, 7bb 3-bet, {postflop}; {BASE_DEALS} deals over the whole tree, then {deals} deals below the big blind facing the open, {seeds} seeds per mode");
    println!("references ({} deals each): node {:.4}, all {:.4} apart", deals * factor, between.0, between.1);
    println!("{:<6} {:>22} {:>22} {:>22} {:>22} {:>12} {:>10} {:>8}", "mode", "node vs fixed ref", "node vs HRC ref", "all vs fixed ref", "all vs HRC ref", "CI", "updates", "seconds");
    for mode in [Compat::Hrc, Compat::Fixed] {
        let mut cols: Vec<Vec<f64>> = vec![Vec::new(); 7];
        for s in 1..=seeds {
            let r = run(mode, deals, s);
            let (nf, af) = distance(&r, &ref_fixed, &w);
            let (nh, ah) = distance(&r, &ref_hrc, &w);
            for (c, v) in cols.iter_mut().zip([nf, nh, af, ah, r.ci, r.updates as f64, r.seconds]) {
                c.push(v);
            }
        }
        let cell = |v: &[f64]| {
            let (m, sd) = mean_sd(v);
            format!("{m:.4} ± {sd:.4}")
        };
        println!(
            "{:<6} {:>22} {:>22} {:>22} {:>22} {:>12.2} {:>10.0} {:>8.2}",
            format!("{mode:?}"),
            cell(&cols[0]),
            cell(&cols[1]),
            cell(&cols[2]),
            cell(&cols[3]),
            mean_sd(&cols[4]).0,
            mean_sd(&cols[5]).0,
            mean_sd(&cols[6]).0
        );
    }
}
