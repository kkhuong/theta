//! Head starts for re-solves (results/warm_resolve_2026-12-22; GTOpen 1.62's "re-solves go on from the last
//! answer"): a solved flop, then (a) a nodelock and a re-solve, (b) the stacks edited by +-10 % and a re-solve,
//! (c) one bet size edited and a re-solve; each re-solve cold (from nothing) against head starts, all to the same
//! accuracy target, no other stop. Prints one JSON line per solve.
//!
//!   cargo run --release -p theta-postflop --example resolve_bench -- SPOT [--target PCT] [--every N] [--max N]
//!     [--cases lock,stack+,stack-,size] [--threads N] [--bunching]
//!
//! SPOT (BOARD: a flop, or a turn: the first street's menu is the flop menu below, then the river's): `chip:BOARD` (GTO Wizard MTTGeneral 40bb BTN vs BB ranges, results/compact_accuracy_2026-12-18: 8-max, ante
//! 0.125bb from every player taken from the stack, BTN opens 2.3bb, BB calls; pot 6.1bb = 610 chips, 37.7bb = 3,770
//! behind) or `icm:BOARD` (exp_bench's 6-max final table: payouts 40/25/15/10/6/4, BTN 25bb opens 2.5bb, SB folds,
//! BB 20bb calls, BB ante 1bb posted on top of the blind from the BB's stack; pot 6.5bb = 65 chips, BB 16.5bb and
//! BTN 22.5bb behind, others 30 / 14.5 / 40 / 12 bb; 1 chip = 0.1bb).
//!
//! The tree (both): flop OOP checks, IP 33 / 75 %, turn 66 %, river 75 %, all-in everywhere, raises all-in only
//! (cap 2; THETA_RESOLVE_TREE=full: OOP's 33 % lead and 60 % raises, cap 3). The size edit moves IP's flop 75 % bet to 100 %. The lock: IP's flop decision after OOP's check, the
//! solved strategy with half of every hand's checking moved to the 33 % bet.
//!
//! Accuracy: exploitability (mean of the two players' best-response gains, `exploitability_fast`) over the pot (ICM:
//! over the $ value of the pot), checked every `--every` iterations.

use std::time::Instant;

use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::warm::{carry, transfer, Method, WarmOptions, EDIT_CLOCK};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const ICM_PAYOUTS: [f64; 6] = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0];
const ICM_OTHERS: [f64; 4] = [300.0, 145.0, 400.0, 120.0];

#[derive(Clone)]
struct Spot {
    name: String,
    cfg: TreeConfig,
    ranges: (Range, Range),
    /// ICM: stacks behind (OOP, IP), chips.
    icm: Option<[f64; 2]>,
    /// `--bunching`: the six folded players of the 8-max charts (BTN vs BB, 40bb), the marginal method.
    bunching: Option<std::sync::Arc<Bunching>>,
}

fn sizes(bet: &[f64], raise: &[f64], allin: bool) -> StreetSizes {
    StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), reraise: vec![], donk: None, allin }
}

fn gtow_ranges() -> (Range, Range) {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json");
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("ranges file")).unwrap();
    let get = |k: &str| Range(v[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap() as f32).collect());
    (get("oop_bb"), get("ip_btn"))
}

fn spot(name: &str) -> Spot {
    let (kind, board) = name.split_once(':').expect("SPOT is chip:BOARD or icm:BOARD");
    let (pot, stack, ranges, icm) = match kind {
        // THETA_RESOLVE_RANGES=narrow: exp_bench's BB defend / BTN open (fewer hands: faster solves).
        "chip" if std::env::var("THETA_RESOLVE_RANGES").is_ok_and(|v| v == "narrow") => {
            (610.0, 3770.0, (Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap()), None)
        }
        "chip" => (610.0, 3770.0, gtow_ranges(), None),
        "icm" => (65.0, 165.0, (Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap()), Some([165.0, 225.0])),
        _ => panic!("unknown kind {kind}"),
    };
    // Light (the default, results/warm_resolve_2026-12-22): no flop lead, raises all-in only, cap 2. `THETA_RESOLVE_TREE=full`:
    // OOP's 33 % lead, 60 % raises, cap 3 (about 4.5 GB in f32 on the 40bb flops: too big for the shared machine).
    let full = std::env::var("THETA_RESOLVE_TREE").is_ok_and(|v| v == "full");
    let raise: &[f64] = if full { &[60.0] } else { &[] };
    let flop_oop = sizes(if full { &[33.0] } else { &[] }, raise, true);
    let flop_ip = sizes(&[33.0, 75.0], raise, true);
    let turn = sizes(&[66.0], &[], true);
    let river = sizes(&[75.0], &[], true);
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot,
        eff_stack: stack,
        sizes: {
            // The first street's menu on the board's street (a turn spot: the flop menu on the turn, 75 % river).
            let first = parse_board(board).unwrap().len() - 3;
            let none = StreetSizes::default();
            let menu = |p: usize| -> [StreetSizes; 3] {
                let lines = [if p == 0 { flop_oop.clone() } else { flop_ip.clone() }, turn.clone(), river.clone()];
                std::array::from_fn(|st| if st < first { none.clone() } else { lines[(st - first).min(2)].clone() })
            };
            let menus = [menu(0), menu(1)];
            if first == 1 {
                // turn spots: the river keeps 75 %, not the turn's 66 %
                let mut m = menus;
                m[0][2] = river.clone();
                m[1][2] = river.clone();
                m
            } else {
                menus
            }
        },
        cap: if full { 3 } else { 2 },
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        runout: Default::default(),
    };
    Spot { name: name.to_string(), cfg, ranges, icm, bunching: None }
}

/// $ value of the pot: half of (OOP's gain + IP's gain) between winning and losing it.
fn pot_value(start: [f64; 2], pot: f64) -> f64 {
    let st = |a: f64, b: f64| {
        let mut v = vec![a, b];
        v.extend_from_slice(&ICM_OTHERS);
        theta_postflop::payoff::icm_equity(&v, &ICM_PAYOUTS)
    };
    let o = st(start[0] + pot, start[1]);
    let i = st(start[0], start[1] + pot);
    ((o[0] - i[0]) + (i[1] - o[1])) / 2.0
}

/// The game and its accuracy unit (the pot, or its $ value).
fn build(s: &Spot) -> (Game, f64) {
    let mut g = Game::with_options(s.cfg.clone(), [&s.ranges.0, &s.ranges.1], BuildOptions { compressed: false, isomorphic: true }).unwrap();
    let unit = match s.icm {
        Some(start) => {
            g.set_icm(start, &ICM_OTHERS, &ICM_PAYOUTS).unwrap();
            pot_value(start, s.cfg.pot)
        }
        None => s.cfg.pot,
    };
    if let Some(b) = &s.bunching {
        g.set_bunching(b).unwrap();
    }
    (g, unit)
}

struct Run {
    iters: u32,
    gap: f64,
    secs_iter: f64,
    secs_check: f64,
    first_gap: f64,
    checks: Vec<(u32, f64)>,
}

/// Iterate until the gap is at most `pct` % of `unit` (checked first, then every `every`), at most `max` iterations.
fn solve(g: &mut Game, unit: f64, pct: f64, every: u32, max: u32) -> Run {
    let mut checks = vec![];
    let (mut secs_iter, mut secs_check) = (0.0, 0.0);
    let mut it = 0u32;
    let t = Instant::now();
    // A head-started game that already meets the target needs no iteration (GTOpen: no restart then).
    let first_gap = if g.iteration > 0 { g.exploitability_fast().0 / unit * 100.0 } else { f64::INFINITY };
    secs_check += t.elapsed().as_secs_f64();
    if first_gap <= pct {
        return Run { iters: 0, gap: first_gap, secs_iter, secs_check, first_gap, checks };
    }
    loop {
        let t = Instant::now();
        for _ in 0..every {
            g.iterate();
        }
        secs_iter += t.elapsed().as_secs_f64();
        it += every;
        let t = Instant::now();
        let e = g.exploitability_fast().0 / unit * 100.0;
        secs_check += t.elapsed().as_secs_f64();
        checks.push((it, e));
        if e <= pct || it >= max {
            return Run { iters: it, gap: e, secs_iter, secs_check, first_gap, checks };
        }
    }
}

/// A copy of a solved game (`transfer` with the same tree, weight 1 and the sums: a continuation bit for bit).
fn copy_of(s: &Spot, solved: &mut Game) -> Game {
    let (mut g, _) = build(s);
    let opts = WarmOptions { method: Method::Regrets, weight: 1.0, sums: true, split: false, equivalent: 1 };
    transfer(solved, &mut g, &opts).unwrap();
    assert_eq!(g.iteration, solved.iteration);
    g
}

/// The lock: the solved strategy at `path` with half of every hand's checking moved to the first bet.
fn lock_rows(g: &Game, path: &str) -> Vec<f32> {
    let kids = g.children_at(path).unwrap();
    let check = kids.iter().position(|k| k == "c").expect("a check");
    let bet = kids.iter().position(|k| k.starts_with('b')).expect("a bet");
    let (_, mut st) = g.strategy_at(path).unwrap();
    let n = st.len() / kids.len();
    for h in 0..n {
        let moved = st[check * n + h] * 0.5;
        st[check * n + h] -= moved;
        st[bet * n + h] += moved;
    }
    st
}

/// The answer a player reads, compared between re-solves: action frequencies (weighted by the acting player's
/// starting range) of IP after OOP's check (`r:0:c`), or, when that decision is locked, of OOP facing IP's first bet.
fn root_strategy(g: &Game) -> Vec<f32> {
    let locked = g.strategy_locks().iter().any(|(p, _)| p == "r:0:c");
    let path = if locked {
        let kids = g.children_at("r:0:c").unwrap();
        format!("r:0:c:{}", kids.iter().find(|k| k.starts_with('b')).unwrap())
    } else {
        "r:0:c".to_string()
    };
    let (player, st) = g.strategy_at(&path).unwrap();
    let w = &g.t.weights[player];
    let n = w.len();
    let tw: f64 = w.iter().map(|&x| x as f64).sum();
    (0..st.len() / n).map(|k| ((0..n).map(|h| st[k * n + h] as f64 * w[h] as f64).sum::<f64>() / tw) as f32).collect()
}

fn evs(g: &Game, unit: f64) -> [f64; 2] {
    let e = g.ev_fast();
    [e[0] / unit * 100.0, e[1] / unit * 100.0]
}

fn json_checks(c: &[(u32, f64)]) -> String {
    format!("[{}]", c.iter().map(|(i, e)| format!("[{i},{e:.4}]")).collect::<Vec<_>>().join(","))
}

#[allow(clippy::too_many_arguments)]
fn emit(spot: &str, case: &str, how: &str, r: &Run, prep: f64, ev: [f64; 2], start_clock: u32, extra: &str) {
    println!(
        "{{\"spot\":\"{spot}\",\"case\":\"{case}\",\"how\":\"{how}\",\"iters\":{},\"gap_pct\":{:.5},\"first_gap_pct\":{},\"secs_iter\":{:.3},\"secs_check\":{:.3},\"secs_prep\":{:.3},\"start_clock\":{start_clock},\"ev_pct\":[{:.5},{:.5}]{extra},\"checks\":{}}}",
        r.iters,
        r.gap,
        if r.first_gap.is_finite() { format!("{:.4}", r.first_gap) } else { "null".into() },
        r.secs_iter,
        r.secs_check,
        prep,
        ev[0],
        ev[1],
        json_checks(&r.checks)
    );
}

fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args.first().expect("SPOT").clone();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let pct: f64 = get("--target").map_or(0.05, |x| x.parse().unwrap());
    let every: u32 = get("--every").map_or(10, |x| x.parse().unwrap());
    let max: u32 = get("--max").map_or(20000, |x| x.parse().unwrap());
    let cases: Vec<String> = get("--cases").unwrap_or_else(|| "lock,stack+,stack-,size".into()).split(',').map(String::from).collect();
    let lock_how: Vec<String> = get("--lock").unwrap_or_else(|| "cold,theta10,gtopen20,keepall".into()).split(',').map(String::from).collect();
    let edit_how: Vec<String> = get("--edit").unwrap_or_else(|| "cold,carry20".into()).split(',').map(String::from).collect();
    if let Some(t) = get("--threads") {
        rayon::ThreadPoolBuilder::new().num_threads(t.parse().unwrap()).build_global().unwrap();
    }
    let mut s = spot(&name);
    if args.iter().any(|a| a == "--bunching") {
        let (folded, _) = default_folded("8max", &["BTN", "BB"], 40.0).unwrap();
        let ranges: Vec<Range> = folded.into_iter().map(|f| f.1).collect();
        s.bunching = Some(std::sync::Arc::new(Bunching::new(&ranges, &s.cfg.board, BunchingMethod::Marginal).unwrap()));
    }

    // The solved spot.
    let t = Instant::now();
    let (mut base, unit) = build(&s);
    let build_secs = t.elapsed().as_secs_f64();
    if args.iter().any(|a| a == "--estimate") {
        println!("{{\"spot\":\"{}\",\"mb\":{:.0},\"build_secs\":{build_secs:.2}}}", s.name, base.memory_bytes() as f64 / 1e6);
        let t = Instant::now();
        for _ in 0..20 {
            base.iterate();
        }
        println!("{{\"secs_per_iter\":{:.3}}}", t.elapsed().as_secs_f64() / 20.0);
        return;
    }
    let r = solve(&mut base, unit, pct, every, max);
    emit(&s.name, "base", "cold", &r, build_secs, evs(&base, unit), 0, &format!(",\"mb\":{:.0}", base.memory_bytes() as f64 / 1e6));
    let base_iters = base.iteration;
    if args.iter().any(|a| a == "--base-only") {
        return;
    }

    // Each re-solve's answer against the cold re-solve's: EV gap and the root's largest frequency difference.
    let compare = |cold: &Option<([f64; 2], Vec<f32>)>, g: &Game| -> String {
        match cold {
            Some((ev, st)) => {
                let e = evs(g, unit);
                format!(
                    ",\"dev_vs_cold_pct\":[{:.5},{:.5}],\"root_freq_diff\":{:.4}",
                    (e[0] - ev[0]).abs(),
                    (e[1] - ev[1]).abs(),
                    max_diff(&root_strategy(g), st)
                )
            }
            None => String::new(),
        }
    };

    for case in &cases {
        match case.as_str() {
            "lock" => {
                let path = "r:0:c";
                let rows = lock_rows(&base, path);
                let mut cold_ans: Option<([f64; 2], Vec<f32>)> = None;
                for how in &lock_how {
                    let t = Instant::now();
                    let mut g = if how == "cold" { build(&s).0 } else { copy_of(&s, &mut base) };
                    g.lock_strategy(path, &rows, None).unwrap();
                    match how.as_str() {
                        "cold" => {}
                        // Theta today: `settle` at the next iterate (sums cleared, clock min(it, 10)).
                        "theta10" => {}
                        // GTOpen 1.62: the old answer counts as 20 iterations, clock 20.
                        "gtopen20" => g.restart_keeping(20, (20.0 / base_iters as f32).min(1.0)),
                        // GTOpen before 1.62: go on with every old iteration.
                        "keepall" => g.restart_keeping(u32::MAX, 1.0),
                        h if h.starts_with("keep") => {
                            // keepC: the old answer counts as C iterations, clock C.
                            let c: u32 = h[4..].parse().unwrap();
                            g.restart_keeping(c, (c as f32 / base_iters as f32).min(1.0));
                        }
                        h => panic!("lock head start {h}"),
                    }
                    let prep = t.elapsed().as_secs_f64();
                    let clock = g.iteration;
                    let r = solve(&mut g, unit, pct, every, max);
                    let extra = compare(&cold_ans, &g);
                    emit(&s.name, "lock", how, &r, prep, evs(&g, unit), clock, &extra);
                    if how == "cold" {
                        cold_ans = Some((evs(&g, unit), root_strategy(&g)));
                    }
                }
            }
            "stack+" | "stack-" | "size" => {
                let mut e = s.clone();
                match case.as_str() {
                    "stack+" | "stack-" => {
                        let k = if case == "stack+" { 1.1 } else { 0.9 };
                        e.cfg.eff_stack = (s.cfg.eff_stack * k).round();
                        e.icm = s.icm.map(|st| st.map(|x| (x * k).round()));
                    }
                    _ => {
                        let first = s.cfg.board.len() - 3;
                        e.cfg.sizes[1][first].bet = vec![33.0, 100.0];
                    }
                }
                let mut cold_ans: Option<([f64; 2], Vec<f32>)> = None;
                for how in &edit_how {
                    let t = Instant::now();
                    let (mut g, eunit) = build(&e);
                    let mut extra = String::new();
                    if let Some(c) = how.strip_prefix("carry") {
                        let clock: u32 = if c.is_empty() { EDIT_CLOCK } else { c.parse().unwrap() };
                        let rep = carry(&mut base, &mut g, clock).unwrap();
                        extra = format!(
                            ",\"carried\":{{\"decisions\":{},\"mapped\":{},\"same\":{},\"near\":{},\"cold\":{}}}",
                            rep.decisions, rep.mapped, rep.actions_same, rep.actions_near, rep.actions_cold
                        );
                    } else if how != "cold" {
                        panic!("edit head start {how}");
                    }
                    let prep = t.elapsed().as_secs_f64();
                    let clock = g.iteration;
                    let r = solve(&mut g, eunit, pct, every, max);
                    extra.push_str(&{
                        let c = &cold_ans;
                        match c {
                            Some((ev, st)) => {
                                let x = evs(&g, eunit);
                                format!(
                                    ",\"dev_vs_cold_pct\":[{:.5},{:.5}],\"root_freq_diff\":{:.4}",
                                    (x[0] - ev[0]).abs(),
                                    (x[1] - ev[1]).abs(),
                                    max_diff(&root_strategy(&g), st)
                                )
                            }
                            None => String::new(),
                        }
                    });
                    emit(&s.name, case, how, &r, prep, evs(&g, eunit), clock, &extra);
                    if how == "cold" {
                        cold_ans = Some((evs(&g, eunit), root_strategy(&g)));
                    }
                }
            }
            c => panic!("case {c}"),
        }
    }
}
