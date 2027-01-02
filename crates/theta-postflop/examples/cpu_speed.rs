//! CPU postflop benchmark of results/cpu_speed_2026-12-23: one spot, a fixed number of iterations, then exploitability
//! checks, timed apart (`iterate_s`: every iteration; `first_s`: the first, which also
//! touches the tree's memory for the first time), and a fingerprint of the stored regrets and strategy sums (2-way: the f32 ones), every hand's EV and the check's numbers.
//!
//!   cargo run --release -p theta-postflop --example cpu_speed -- hu    BOARD f32|16bit|li|compact ITERATIONS CHECKS
//!   cargo run --release -p theta-postflop --example cpu_speed -- 3way  BOARD f32|16bit ITERATIONS CHECKS
//!   cargo run --release -p theta-postflop --example cpu_speed -- 3icm  BOARD f32|16bit ITERATIONS CHECKS
//!
//! 2-way: BB (OOP) against a BTN open, suit-isomorphic, no ante (the pot is dead money): pot 1000, 2000 behind on
//! the turn and river (bets 33 / 75 % and all-in), 3500 on the flop (bet 75 % and all-in); raises all-in only, cap 2.
//! 3-way: BB, CO, BTN; pot 9 (2.5 bb each, SB 0.5 dead, 1 bb ante by the BB on top), 97.5 behind on the turn and river
//! (bet 50 % and all-in, cap 2), on the flop bet 50 %, cap 1, narrow ranges. 3icm: 21 / 16 / 31 behind at a final
//! table of six (others 20 / 15 / 50), payouts 40 / 25 / 15 / 10 / 6 / 4 (Malmuth-Harville).
//! `ISO=1`: 3-way with suits reduced, as solves are (2-way always is).
//! `BOARD@X` puts X pots behind instead (2-way: X x 1000; 3way and 3icm: 9 X bb for every player), as in `Kh7d2c5s@0.5`.
//! Threads: `RAYON_NUM_THREADS`. Prints one JSON line.

use theta_runtime::error::Error;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::tree as mt;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};

const BB: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const WIDE3: [&str; 3] = [
    "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,98s-96s,87s-85s,76s-74s,65s-64s,54s,53s,43s,ATo-A2o,KTo-K8o,QTo-Q9o,JTo-J9o,T9o,98o,87o",
    "99-22,ATs-A2s,KTs+,K9s,QTs+,Q9s,J9s+,T8s+,97s+,86s+,75s+,64s+,54s,AJo-ATo,KJo+,QJo",
    "TT-22,AQs-A6s,KTs+,QTs+,J9s+,T8s+,98s,87s,76s,65s,AQo-AJo,KQo",
];
const NARROW3: [&str; 3] = [
    "88,44,K8s,K4s,87s,65s,A8s,98s,K9o,Q8s",
    "KK,AK,KQs,KJs,QQ,JJ,AQs,A5s,T9s",
    "99,88,KTs,KQo,AJs,76s,T9s,QJs",
];

/// The board of `BOARD` or `BOARD@X`.
fn board_of(text: &str) -> Result<Vec<u8>, Error> {
    Ok(theta_postflop::cards::parse_board(
        text.split('@').next().unwrap_or(text),
    )?)
}

/// The X of `BOARD@X` on the command line: pots behind.
fn pots_behind() -> Option<f64> {
    let board = std::env::args().nth(2)?;
    let (_, x) = board.split_once('@')?;
    Some(x.parse().expect("BOARD@X: X pots behind"))
}

fn chips(end: &HandEnd) -> Vec<f64> {
    end.stacks
        .iter()
        .map(|&s| s as f64 / mt::UNIT as f64)
        .collect()
}

struct ChipEv;
impl EndValue for ChipEv {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(chips(end))
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

/// Malmuth-Harville over the three players' chips and the rest of the table.
struct Icm {
    others: Vec<f64>,
    payouts: Vec<f64>,
}
impl Icm {
    fn equity(&self, stacks: &[f64], who: usize, place: usize) -> f64 {
        if place >= self.payouts.len() || stacks[who] <= 0.0 {
            return 0.0;
        }
        let total: f64 = stacks.iter().sum();
        let mut v = stacks[who] / total * self.payouts[place];
        for (k, &s) in stacks.iter().enumerate() {
            if k != who && s > 0.0 {
                let mut rest = stacks.to_vec();
                rest[k] = 0.0;
                v += s / total * self.equity(&rest, who, place + 1);
            }
        }
        v
    }
}
impl EndValue for Icm {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        let mut stacks = chips(end);
        stacks.extend(&self.others);
        Ok((0..end.stacks.len())
            .map(|p| self.equity(&stacks, p, 0))
            .collect())
    }
    fn chip_ev(&self) -> bool {
        false
    }
}

type H = std::collections::hash_map::DefaultHasher;

fn f32s(v: &[f32], h: &mut H) {
    v.iter().for_each(|x| x.to_bits().hash(h));
}

fn hash_hu(n: &Node, h: &mut H) {
    match n {
        Node::Action(a) => {
            f32s(&a.regrets, h);
            f32s(&a.strat_sum, h);
            a.children.iter().for_each(|c| hash_hu(c, h));
        }
        Node::Chance(c) => {
            for (_, child) in c.children_iter() {
                child.with(|n| hash_hu(n, h));
            }
        }
        _ => {}
    }
}

fn hash_3way(n: &mt::Node, h: &mut H) {
    match n {
        mt::Node::Action(a) => {
            f32s(&a.regrets, h);
            f32s(&a.strat_sum, h);
            if let Some(p) = a.packed.as_ref() {
                p.regrets.hash(h);
                p.strat.hash(h);
                f32s(&[p.rscale / 32767.0, p.sscale / 65535.0], h);
            }
            a.children.iter().for_each(|c| hash_3way(c, h));
        }
        mt::Node::Chance(c) => c.children.iter().for_each(|c| hash_3way(c, h)),
        mt::Node::Terminal(_) => {}
    }
}

fn hu(board: &str, storage: &str, its: usize, checks: usize) -> ([f64; 2], f64, f64, u64) {
    let board = board_of(board).unwrap();
    let flop = board.len() == 3;
    let sizes = StreetSizes {
        bet: if flop { vec![75.0] } else { vec![33.0, 75.0] },
        raise: vec![],
        reraise: vec![],
        donk: None,
        allin: true,
    };
    let street = [sizes.clone(), sizes.clone(), sizes];
    let cfg = TreeConfig {
        board,
        pot: 1000.0,
        eff_stack: 1000.0 * pots_behind().unwrap_or(if flop { 3.5 } else { 2.0 }),
        sizes: [street.clone(), street],
        cap: 2,
        allin_threshold: 0.0,
        ..Default::default()
    };
    let (o, i) = (Range::parse(BB).unwrap(), Range::parse(BTN).unwrap());
    let make = || {
        theta_postflop::Game::with_options(
            cfg,
            [&o, &i],
            BuildOptions {
                compressed: storage == "16bit",
                isomorphic: true,
            },
        )
        .unwrap()
    };
    let last = KernelOptions {
        variant: CfrVariant::DcfrPlus,
        prune: None,
        last_iterate: true,
    };
    let mut g = match storage {
        "li" => theta_postflop::tree::build_without_sums(make),
        "compact" => theta_postflop::tree::build_compact(make),
        "f32" | "16bit" => make(),
        s => panic!("storage {s}"),
    };
    if matches!(storage, "li" | "compact") {
        g.set_kernel_options(last);
    }
    let t = Instant::now();
    g.iterate();
    let first_s = t.elapsed().as_secs_f64();
    (1..its).for_each(|_| g.iterate());
    let it_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let mut e = (0.0, [0.0; 2]);
    (0..checks).for_each(|_| e = g.exploitability_fast());
    let check_s = t.elapsed().as_secs_f64();
    let mut h = H::new();
    hash_hu(&g.root, &mut h);
    // Packed rows (16-bit, compact) are not public: every hand's EV and the average strategies' check stand for them.
    (0..2)
        .flat_map(|p| g.hand_evs_fast(p))
        .for_each(|x| x.to_bits().hash(&mut h));
    [e.0, e.1[0], e.1[1]]
        .iter()
        .for_each(|x| x.to_bits().hash(&mut h));
    ([it_s, first_s], check_s, e.0 / 10.0, h.finish())
}

fn three(
    board: &str,
    storage: &str,
    icm: bool,
    its: usize,
    checks: usize,
) -> ([f64; 2], f64, f64, u64) {
    let u = |x: f64| (x * mt::UNIT as f64).round() as i64;
    let board = board_of(board).unwrap();
    let flop = board.len() == 3;
    let behind = match pots_behind() {
        Some(x) => [9.0 * x; 3],
        None if icm => [21.0, 16.0, 31.0],
        None => [97.5; 3],
    };
    let m = StreetSizes {
        bet: vec![50.0],
        raise: vec![],
        allin: !flop,
        ..Default::default()
    };
    let cfg = mt::TreeConfig {
        board,
        pot: u(9.0),
        stacks: behind.map(u).to_vec(),
        menus: vec![[m.clone(), m.clone(), m]; 3],
        cap: if flop { 1 } else { 2 },
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: mt::Caps::default(),
        round_to: u(0.1),
        chip: mt::UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [std::env::var("ISO").is_ok_and(|v| v == "1"); 6],
    };
    let ranges: Vec<Vec<f32>> = if flop { NARROW3 } else { WIDE3 }
        .iter()
        .map(|t| theta_cards::combo_range::ComboRange::parse(t).unwrap().0)
        .collect();
    let value: Arc<dyn EndValue> = if icm {
        Arc::new(Icm {
            others: vec![20.0, 15.0, 50.0],
            payouts: vec![40.0, 25.0, 15.0, 10.0, 6.0, 4.0],
        })
    } else {
        Arc::new(ChipEv)
    };
    let pay = PayoffModel {
        value,
        seat: vec![0, 1, 2],
        behind: behind.map(u).to_vec(),
        pot: u(9.0),
        before: Default::default(),
        rake: None,
        baseline: vec![0.0; 3],
    };
    let mut g = theta_postflop::multiway::Game::new_with(
        cfg,
        &ranges,
        &pay,
        Kind::Fast,
        1 << 33,
        Some(storage == "16bit"),
    )
    .unwrap();
    let t = Instant::now();
    g.iterate();
    let first_s = t.elapsed().as_secs_f64();
    (1..its).for_each(|_| g.iterate());
    let it_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    let mut e = (vec![], vec![]);
    (0..checks).for_each(|_| e = g.exploitability());
    let check_s = t.elapsed().as_secs_f64();
    let mut h = H::new();
    hash_3way(&g.root, &mut h);
    e.0.iter()
        .chain(&e.1)
        .for_each(|x| x.to_bits().hash(&mut h));
    (
        [it_s, first_s],
        check_s,
        e.1.iter().sum::<f64>(),
        h.finish(),
    )
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [kind, board, storage, its, checks] = &a[..] else {
        panic!("cpu_speed hu|3way|3icm BOARD STORAGE ITERATIONS CHECKS")
    };
    let (its, checks) = (its.parse().unwrap(), checks.parse().unwrap());
    let ([it_s, first_s], check_s, gap, bits) = match kind.as_str() {
        "hu" => hu(board, storage, its, checks),
        "3way" | "3icm" => three(board, storage, kind == "3icm", its, checks),
        k => panic!("kind {k}"),
    };
    println!("{{\"kind\":\"{kind}\",\"board\":\"{board}\",\"storage\":\"{storage}\",\"iterations\":{its},\"iterate_s\":{it_s:.6},\"first_s\":{first_s:.6},\"checks\":{checks},\"check_s\":{check_s:.6},\"gap\":{gap:.6},\"bits\":\"{bits:016x}\"}}");
}
