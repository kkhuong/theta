//! Exploitability traces of whole solves, to find the late jumps (results/late_jumps_2026-12-24).
//!
//!   late_jumps 2way BOARD BEHIND_BB MODE EXTRA ITERATIONS EVERY
//!   late_jumps 3way BOARD BEHIND_BB MODE EXTRA ITERATIONS EVERY
//!
//! MODE: `avg` (DCFR, f32), `g4` (the average with t^4 weights, 2-way), `16bit`, `low` (DCFR+, the last iterate), `compact` (2-way).
//! A MODE with `+hN` keeps positive regrets whole from iteration N on (`Game::set_regret_hold`; 3-way `hold_from`).
//! `compact` solves the full tree, not the suit-reduced one: a separate bug of the compact storage with interchangeable suits
//! (fixed on another branch) would mix with the jumps.
//! `+pX`: from the first check at or below X % of the pot (2-way).
//! EXTRA: `none`, `marginal`, `exact` (bunching), `lock`, `icm`. One JSON line: the settings, the tree, the checks as
//! `[iteration, % of the pot]` of the strategy the mode returns and, for `avg` and `g4`, `current` (the current strategy)
//! (with LJ_CURRENT set). Stops at 0.02 % of the pot. No ante: the pot is dead money.

use theta_runtime::error::Error;
use std::sync::Arc;
use std::time::Instant;

use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::tree as mt;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_compact, build_without_sums, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const THREE: [&str; 3] = [
    "TT-66,AJs-ATs,KTs+,QTs+,JTs,T9s,98s,87s,AQo,KQo",
    "99-22,A9s-A2s,K9s,Q9s,J9s,T8s+,97s+,86s+,75s+,65s,54s,AJo,ATo,KJo,QJo",
    "77+,ATs+,A5s,A4s,KTs+,QTs+,J9s+,T9s,98s,87s,76s,AJo+,KQo",
];
const FLOOR: f64 = 0.02;
/// Flops: the trace ends this many iterations after its first check under FLOP_FLOOR (their default target is 0.05 %).
const FLOP_FLOOR: f64 = 0.045;
const FLOP_TAIL: u32 = 60;

/// Swaps every decision's strategy sums for its regrets floored at 0 (`put`: back from `keep`).
fn swap(n: &mut Node, keep: &mut Vec<f32>, at: &mut usize, put: bool) {
    match n {
        Node::Action(a) => {
            // A locked decision's rows are its lock.
            let k = a.strat_sum.len();
            if put {
                a.strat_sum.copy_from_slice(&keep[*at..*at + k]);
            } else {
                keep.extend_from_slice(&a.strat_sum);
                let a = &mut **a;
                a.strat_sum.iter_mut().zip(a.regrets.iter()).for_each(|(s, &r)| *s = r.max(0.0));
            }
            *at += k;
            a.children.iter_mut().for_each(|c| swap(c, keep, at, put));
        }
        Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| swap(c, keep, at, put)),
        _ => {}
    }
}

/// `avg+h200`: the mode and the iteration regrets are kept whole from.
fn hold_of(label: &str) -> (&str, Option<u32>) {
    match label.split_once("+h") {
        Some((m, n)) => (m, Some(n.parse().unwrap())),
        None => (label.split('+').next().unwrap(), None),
    }
}

fn icm(stacks: &[f64], who: usize, payouts: &[f64]) -> f64 {
    theta_postflop::payoff::icm_equity(stacks, payouts)[who]
}

fn two(board: &str, behind: f64, label: &str, extra: &str, its: u32, every: u32) {
    let cards = parse_board(board).unwrap();
    let (mode, hold) = hold_of(label);
    let street = |bet: &[f64]| StreetSizes { bet: bet.to_vec(), raise: vec![60.0], reraise: vec![], donk: None, allin: true };
    let first: &[f64] = if cards.len() == 4 { &[33.0, 75.0] } else { &[75.0] };
    let river: &[f64] = if cards.len() == 5 { &[33.0, 75.0] } else { &[75.0] };
    let menu = [street(&[33.0]), street(first), street(river)];
    let flop = cards.len() == 3;
    let cfg = TreeConfig {
        board: cards.clone(),
        pot: 55.0,
        eff_stack: behind * 10.0,
        sizes: [menu.clone(), menu],
        cap: if flop { 2 } else { 3 },
        allin_threshold: 0.2,
        chip_unit: 0.01,
        ..Default::default()
    };
    let (o, i) = (Range::parse(BB).unwrap(), Range::parse(BTN).unwrap());
    let make = || Game::with_options(cfg, [&o, &i], BuildOptions { compressed: mode == "16bit", isomorphic: mode != "compact" }).unwrap();
    let mut g = match mode {
        "low" => build_without_sums(make),
        "compact" => build_compact(make),
        _ => make(),
    };
    match mode {
        "low" | "compact" => g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true }),
        "g4" => g.set_cfr_variant(CfrVariant::parse("dcfr-g4").unwrap()),
        "avg" | "16bit" => {}
        m => panic!("mode {m}"),
    }
    g.set_regret_hold(hold);
    let mut scale = 55.0;
    match extra {
        "none" => {}
        "marginal" | "exact" => {
            let (folded, _) = default_folded("8max", &["BTN", "BB"], behind + 2.5).unwrap();
            let ranges: Vec<Range> = folded.iter().map(|x| x.1.clone()).collect();
            g.set_bunching(&Bunching::build(&ranges, &cards[..3], BunchingMethod::parse(extra).unwrap(), Counting::Auto).unwrap()).unwrap();
        }
        // IP after a check: checks back half of every hand, the rest split evenly over its bets.
        "lock" => {
            let k = g.children_at("r:0:c").unwrap().len();
            let n = g.t.hands[1].len();
            let s: Vec<f32> = (0..k * n).map(|x| if x < n { 0.5 } else { 0.5 / (k - 1) as f32 }).collect();
            g.lock_strategy("r:0:c", &s, None).unwrap();
        }
        // Six left: the two players and stacks of 0.5x, 1x, 1.5x and 3x theirs (before the pot).
        "icm" => {
            let s = behind * 10.0;
            let others = [0.5 * s, s, 1.5 * s, 3.0 * s];
            let pay = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0];
            g.set_icm([s, s], &others, &pay).unwrap();
            let at = |a: f64| { let mut v = vec![a, 2.0 * s + 55.0 - a]; v.extend(others); icm(&v, 0, &pay) };
            scale = at(s + 55.0) - at(s);
        }
        x => panic!("extra {x}"),
    }
    let t0 = Instant::now();
    let (mut checks, mut current) = (vec![], vec![]);
    let mut under = None;
    for it in 1..=its {
        g.iterate();
        if it % every == 0 {
            let e = 100.0 * g.exploitability_fast().0 / scale;
            checks.push((it, e));
            // `+pX`: from the first check at or below X % of the pot.
            if let Some((_, x)) = label.split_once("+p") {
                if g.regret_hold().is_none() && e <= x.parse::<f64>().unwrap() {
                    g.set_regret_hold(Some(it + 1));
                }
            }
            if flop && e < FLOP_FLOOR {
                under.get_or_insert(it);
            }
            if under.is_some_and(|u| it >= u + FLOP_TAIL) {
                break;
            }
            if matches!(mode, "avg" | "g4") && extra != "lock" && std::env::var_os("LJ_CURRENT").is_some() {
                let mut keep = vec![];
                swap(&mut g.root, &mut keep, &mut 0, false);
                current.push((it, 100.0 * g.exploitability_fast().0 / scale));
                swap(&mut g.root, &mut keep, &mut 0, true);
            }
            if e < FLOOR && it >= 100 {
                break;
            }
        }
    }
    print("2way", board, behind, label, extra, g.storage_bytes() >> 20, t0, &checks, &current);
}

#[allow(clippy::too_many_arguments)]
fn print(kind: &str, board: &str, behind: f64, mode: &str, extra: &str, mb: usize, t0: Instant, checks: &[(u32, f64)], current: &[(u32, f64)]) {
    let f = |v: &[(u32, f64)]| v.iter().map(|(i, e)| format!("[{i},{e:.4}]")).collect::<Vec<_>>().join(",");
    println!(
        r#"{{"kind":"{kind}","board":"{board}","behind":{behind},"mode":"{mode}","extra":"{extra}","mb":{mb},"seconds":{:.1},"checks":[{}],"current":[{}]}}"#,
        t0.elapsed().as_secs_f64(),
        f(checks),
        f(current)
    );
}

struct ChipEv;
impl EndValue for ChipEv {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64 / mt::UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn three(board: &str, behind: f64, label: &str, extra: &str, its: u32, every: u32) {
    assert_eq!(extra, "none", "3-way: chip EV without extras");
    let u = |x: f64| (x * mt::UNIT as f64).round() as i64;
    let cards = parse_board(board).unwrap();
    let (mode, hold) = hold_of(label);
    let m = |bet: f64| StreetSizes { bet: vec![bet], raise: vec![], allin: false, ..Default::default() };
    let cfg = mt::TreeConfig {
        board: cards,
        pot: u(6.0),
        stacks: vec![u(behind); 3],
        menus: vec![[m(33.0), m(75.0), m(75.0)]; 3],
        cap: 1,
        allin_threshold: 0.5,
        allin_commit: [0.0; 3],
        caps: mt::Caps::default(),
        round_to: mt::UNIT / 100,
        chip: mt::UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [true; 6],
    };
    let ranges: Vec<Vec<f32>> = THREE.iter().map(|t| theta_cards::combo_range::ComboRange::parse(t).unwrap().0).collect();
    let pay = PayoffModel { value: Arc::new(ChipEv), seat: vec![0, 1, 2], behind: vec![u(behind); 3], pot: u(6.0), before: Default::default(), rake: None, baseline: vec![behind; 3] };
    let mut g = theta_postflop::multiway::Game::new_with(cfg, &ranges, &pay, Kind::Fast, 6 << 30, Some(mode == "16bit")).unwrap();
    g.hold_from = hold;
    match mode {
        "low" => g.set_last_iterate(),
        "avg" | "16bit" => {}
        m => panic!("mode {m}"),
    }
    let t0 = Instant::now();
    let mut checks = vec![];
    for it in 1..=its {
        g.iterate();
        if it % every == 0 {
            let e = g.exploitability().1.iter().copied().fold(f64::MIN, f64::max) * 100.0 / 6.0;
            checks.push((it, e));
            if e < FLOOR && it >= 100 {
                break;
            }
        }
    }
    print("3way", board, behind, label, extra, g.memory_bytes >> 20, t0, &checks, &[]);
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [kind, board, behind, mode, extra, its, every] = &a[..] else { panic!("late_jumps 2way|3way BOARD BEHIND_BB MODE EXTRA ITERATIONS EVERY") };
    let (b, its, every) = (behind.parse().unwrap(), its.parse().unwrap(), every.parse().unwrap());
    match kind.as_str() {
        "2way" => two(board, b, mode, extra, its, every),
        "3way" => three(board, b, mode, extra, its, every),
        k => panic!("{k}"),
    }
}
