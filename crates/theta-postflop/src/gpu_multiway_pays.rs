//! Tests of the 3-player GPU kernels under payoffs that are not chip EV (`gpu_multiway_plan::split_payoff`, the kernel
//! `pairs`; results/3way_icm_gpu_2026-12-24), backend-agnostic as `gpu_multiway_check`: the payoffs, the spots and the
//! checks here; the CubeCL tests are `gpu_multiway_cubecl::pairs::tests`, the Metal ones at the end.
//!
//! No spot has an ante: the dead money is in the pot. Payouts are in the constants below.

use crate::gpu_multiway_check::*;
use crate::gpu_multiway_plan::{self as plan, Plan3};
use crate::multiway::payoff::{EndValue, HandEnd};
use crate::multiway::showdown::{Kind, Terminal};
use crate::multiway::solver::Game;
use crate::multiway::tree::UNIT;
use std::sync::Arc;
use theta_payout::bounty::Bounty;

/// Stacks of the seats not in the hand, chips (ICM and bounties: a six-handed table).
const SEATED_OUT: [f64; 3] = [20.0, 45.0, 110.0];
/// ICM and bounties: six places left, $.
const PAYOUTS: [f64; 6] = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0];
/// Progressive knockout: the bounty on each of the six heads, $; half is paid out, half goes on the winner's own.
const BOUNTIES: [f64; 6] = [12.0, 4.0, 7.0, 5.0, 5.0, 9.0];
/// Tournament ICM: the 21 stacks at other tables, chips, and the 15 places paid, $.
const FIELD: [f64; 21] =
    [15.0, 22.0, 31.0, 34.0, 40.0, 41.0, 47.0, 52.0, 55.0, 60.0, 66.0, 71.0, 75.0, 80.0, 88.0, 95.0, 104.0, 120.0, 131.0, 150.0, 210.0];
const FIELD_PAYOUTS: [f64; 15] = [250.0, 170.0, 120.0, 90.0, 70.0, 55.0, 45.0, 36.0, 30.0, 26.0, 23.0, 20.0, 18.0, 16.0, 15.0];

/// How a spot's hand ends are valued.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pays {
    Chips,
    /// ICM of the table (`PAYOUTS`, `SEATED_OUT`).
    Icm,
    /// The same less each player's equity before the pot is paid. Without it a value is a player's whole equity (about
    /// $15 here, the pot being worth about $1), whose f32 rounding splits hands that tie exactly: suit twins on a reduced
    /// tree end up to 0.7 apart in strategy on the CPU alone (turn_iso_icm, 40 iterations), 2e-6 apart with it.
    IcmNet,
    /// ICM with progressive bounties (`BOUNTIES`): who busts whom is paid.
    Pko,
    /// ICM of a field (`FIELD`, `FIELD_PAYOUTS`).
    Mtt,
    /// The same less each player's equity before the pot is paid.
    MttNet,
    /// Any number for any hand end, by seat (a hash of the stacks, who busted whom, splits and players in): harsher than
    /// every real payoff, FGS among them (theta-api's tests solve real FGS).
    Any(u64),
}

struct Paid(Pays, Vec<i64>);

impl Pays {
    /// The valuation, every seat's stack behind at the start (units) and the players' baselines.
    pub fn model(self, stacks: &[i64]) -> (Arc<dyn EndValue>, Vec<i64>, Vec<f64>) {
        let mut behind = stacks.to_vec();
        if matches!(self, Pays::Icm | Pays::IcmNet | Pays::Pko) {
            behind.extend(SEATED_OUT.iter().map(|&s| (s * UNIT as f64) as i64));
        }
        let start = || {
            let end = HandEnd { stacks: behind.clone(), split: false, busted_by: vec![None; behind.len()], contestants: 3 };
            Paid(self, behind.clone()).value(&end).unwrap()[..3].to_vec()
        };
        // The operation takes nothing off tournament values (theta-api `postflop::multiway`): so do the spots here.
        let baseline = match self {
            Pays::Chips => stacks.iter().map(|&s| s as f64 / UNIT as f64).collect(),
            Pays::IcmNet | Pays::MttNet => start(),
            _ => vec![0.0; 3],
        };
        (Arc::new(Paid(self, behind.clone())), behind, baseline)
    }
}

impl EndValue for Paid {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String> {
        let icm = || theta_payout::equity::icm_end(&PAYOUTS, &self.1, &end.stacks, true, false);
        Ok(match self.0 {
            Pays::Chips => end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect(),
            Pays::Icm | Pays::IcmNet => icm(),
            Pays::Pko => {
                let b = Bounty::Progressive { bounties: BOUNTIES.to_vec(), factor: 0.5 };
                let (paid, kept) = b.awards(&end.busted_by);
                icm().iter().zip(paid.iter().zip(&kept)).map(|(v, (p, k))| v + p + 0.5 * k).collect()
            }
            Pays::Mtt | Pays::MttNet => {
                let chips = |s: i64| s as f64 / UNIT as f64;
                let left: Vec<f64> = end.stacks.iter().filter(|&&s| s > 0).map(|&s| chips(s)).collect();
                let mut eq = theta_payout::mtt_de::equities(&FIELD_PAYOUTS, &left, &FIELD)?.into_iter();
                // (Nobody busting here is paid: 21 players are left elsewhere, 15 places are.)
                end.stacks.iter().map(|&s| if s > 0 { eq.next().unwrap() } else { 0.0 }).collect()
            }
            Pays::Any(seed) => {
                let mut h = seed ^ end.contestants as u64 ^ (end.split as u64) << 8;
                let mut mix = |x: u64| {
                    h = (h ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15);
                    h ^= h >> 29;
                    h
                };
                end.stacks.iter().for_each(|&s| _ = mix(s as u64));
                for (p, w) in end.busted_by.iter().enumerate() {
                    w.iter().flatten().for_each(|&w| _ = mix((p * 8 + w + 1) as u64));
                }
                (0..end.stacks.len()).map(|p| (mix(p as u64) >> 40) as f64 / (1u64 << 24) as f64 * 40.0 - 20.0).collect()
            }
        })
    }
    fn chip_ev(&self) -> bool {
        self.0 == Pays::Chips
    }
}

pub(crate) fn river_icm() -> Spot {
    Spot { pays: Pays::Icm, rake: false, ..river_wide() }
}
/// (The second opponent's range is the larger for every traverser.)
pub(crate) fn river_pko() -> Spot {
    Spot { pays: Pays::Pko, rake: false, ..river_growing() }
}
pub(crate) fn river_any() -> Spot {
    Spot { pays: Pays::Any(7), ..river_wide() }
}
/// A few heavy combos over near-zero weights (`range_stress`).
pub(crate) fn river_stress_any() -> Spot {
    Spot { pays: Pays::Any(11), ..river_stress() }
}
/// Two pair on the board: most hands chop or play a kicker (large strength groups).
pub(crate) fn river_ties() -> Spot {
    Spot { board: "Ah Ad Kc Kd 7s", pays: Pays::Any(3), rake: false, ..river_growing() }
}
/// Every hand plays the board: one strength group.
pub(crate) fn river_all_tie() -> Spot {
    Spot { board: "As Ks Qs Js Ts", pays: Pays::Pko, rake: false, ..river_growing() }
}
/// The same board under progressive bounties.
pub(crate) fn river_ties_pko() -> Spot {
    Spot { pays: Pays::Pko, ..river_ties() }
}
/// Ranges small enough to compare with the sum over every pair of hands as written.
pub(crate) fn river_tiny() -> Spot {
    Spot { ranges: [range(31, 0.05, false), range(32, 0.06, false), range(33, 0.07, false)], pays: Pays::Any(5), ..river_wide() }
}
pub(crate) fn turn_mtt() -> Spot {
    Spot { pays: Pays::Mtt, ..turn_small() }
}
pub(crate) fn turn_mtt_net() -> Spot {
    Spot { pays: Pays::MttNet, ..turn_small() }
}
pub(crate) fn turn_iso_icm() -> Spot {
    Spot { pays: Pays::Icm, stacks: [50.0, 35.0, 60.0], ..turn_iso() }
}
pub(crate) fn turn_iso_icm_net() -> Spot {
    Spot { pays: Pays::IcmNet, ..turn_iso_icm() }
}
pub(crate) fn flop_pko() -> Spot {
    Spot { pays: Pays::Pko, ..flop_label_small() }
}

type SpotFn = fn() -> Spot;
/// Called with an entry, its three reach rows and the reference's values.
type Each<'a> = &'a mut dyn FnMut(&Entry, &[Vec<f32>], &[f32]);
type Solve<'a> = &'a dyn Fn(&mut Game, u32) -> Result<(), String>;
/// A whole solve to compare: name, spot, iterations, the low-memory last iterate.
type Case = (&'static str, SpotFn, u32, bool);
/// (list entry, traverser, payoff, river context) of up to `limit` pair terminals.
type Entry = (u32, u32, u32, u32);

/// The backend's largest error, relative to the terminal's largest |value|, over up to `limit` of `game`'s terminals of
/// `Plan3::pair` (spread over the tree), every traverser that has it there, random reaches with zeros. The CPU's
/// evaluator is the reference (`semi`, `folded_showdown`; f64), with small ranges the sum over every pair of hands
/// (`brute`). Requires both kinds, three hands live and the traverser folded, and that the CPU and brute force agree.
pub(crate) fn pair_error(game: &Game, be: &mut dyn TermEval, seed: u64, limit: usize) -> f64 {
    let mut worst = 0f64;
    let entries = pair_entries(game, be.plan(), limit);
    pair_cases(game, &entries, seed, &mut |&(at, trav, ..), reach, cpu| {
        let scale = cpu.iter().fold(1e-30f64, |a, x| a.max(x.abs() as f64));
        let got = be.eval(at, trav, [&reach[0], &reach[1], &reach[2]]);
        worst = got.iter().zip(cpu).fold(worst, |w, (x, y)| w.max((*x as f64 - *y as f64).abs() / scale));
        assert!(got.iter().all(|x| x.is_finite()));
    });
    worst
}

fn pair_entries(game: &Game, p: &Plan3, limit: usize) -> Vec<Entry> {
    let ctx = &game.ctx;
    (0..3u32)
        .flat_map(|trav| {
            let all: Vec<u32> = p.pair[trav as usize].iter().flat_map(|&(a, b)| a..b).collect();
            // One part from each kind, evenly spread.
            let (live, gone): (Vec<u32>, Vec<u32>) = all.iter().partition(|&&i| !ctx.folded[p.tpay[i as usize] as usize][trav as usize]);
            assert!(!live.is_empty() && !gone.is_empty(), "trav {trav}: {} three-way showdowns, {} with it folded", live.len(), gone.len());
            let some = |v: Vec<u32>| {
                let step = v.len().div_ceil(limit / 6 + 1);
                v.into_iter().step_by(step)
            };
            [live, gone].into_iter().flat_map(some).map(|i| (i, trav)).collect::<Vec<_>>()
        })
        .map(|(i, trav)| {
            // The terminal kernels take the terminal by its entry in the `term` lists.
            let v = p.list[i as usize];
            let at = p.term.iter().flat_map(|&(a, b)| a..b).find(|&x| p.list[x as usize] == v).unwrap();
            (at, trav, p.tpay[i as usize], p.tctx[i as usize])
        })
        .collect()
}

/// Each entry with random reaches and the reference's values.
fn pair_cases(game: &Game, entries: &[Entry], seed: u64, each: Each) {
    let ctx = &game.ctx;
    let mut rng = Rng(seed);
    let small = ctx.hands.iter().all(|h| h.len() < 100);
    for (n, entry) in entries.iter().enumerate() {
        let &(_, trav, pay, cx) = entry;
        // Every fourth terminal with every reach positive, the others with three hands in ten at zero.
        let zeros = if n % 4 == 0 { 0.0 } else { 0.3 };
        let reach: Vec<Vec<f32>> = ctx.hands.iter().map(|h| h.iter().map(|_| if rng.next() < zeros { 0.0 } else { rng.next() }).collect()).collect();
        let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
        let river = &ctx.rivers[cx as usize];
        let t = Terminal {
            trav: trav as usize,
            hands: &ctx.hands,
            strength: &river.strength,
            n_strength: river.n_strength,
            reach: &refs,
            table: &ctx.payoffs[pay as usize],
            folded: &ctx.folded[pay as usize],
            board: river.board,
            order: Some(&river.order),
        };
        let mut cpu = vec![0f32; ctx.hands[trav as usize].len()];
        t.eval(Kind::Fast, &mut cpu);
        if small {
            let scale = cpu.iter().fold(1e-30f64, |a, x| a.max(x.abs() as f64));
            let gap = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).abs()).fold(0.0, f64::max) / scale;
            let mut plain = vec![0f32; cpu.len()];
            t.eval(Kind::Brute, &mut plain);
            assert!(gap(&cpu, &plain) < 1e-6, "the CPU's evaluator is off the plain sum by {:.2e}", gap(&cpu, &plain));
            cpu = plain;
        }
        each(entry, &reach, &cpu);
    }
}

/// `Pays::Any`'s numbers of both signs cancel in a value, and with them grows the share of the payoff cells' own f32
/// rounding (the class part and the weights are rounded apart): three times the bar of a real payoff.
fn bar_of(g: &Game, bar: f64) -> f64 {
    let ((worth, top), odd) = (plan::stakes(g), g.ctx.payoffs.iter().flatten().any(|&x| x < 0.0));
    if odd && worth > top / 2.0 { 3.0 * bar } else { bar }
}

/// `pair_error` under `bar` (`bar_of`) on every payoff and shape of river, turn and flop.
pub(crate) fn check_pair_terminals(name: &str, bar: f64, make: &dyn Fn(&Game) -> Box<dyn TermEval>) {
    for (i, (spot, f)) in SPOTS.iter().enumerate() {
        let g = f().game(false);
        let bar = bar_of(&g, bar);
        let e = pair_error(&g, make(&g).as_mut(), 0x9e37_79b9_7f4a_7c15 ^ i as u64, 90);
        eprintln!("{name} {spot}: worst {e:.2e} of the terminal's largest value");
        assert!(e <= bar, "{name} {spot}: {e:.2e}, bar {bar:.0e}");
    }
}

/// Every payoff and shape: ties, side pots and unequal stacks, one opponent or the traverser folded, suits reduced or not,
/// river, turn and flop.
const SPOTS: [(&str, SpotFn); 10] = [
    ("river_icm", river_icm),
    ("river_pko", river_pko),
    ("river_any", river_any),
    ("river_stress_any", river_stress_any),
    ("river_ties", river_ties),
    ("river_all_tie", river_all_tie),
    ("river_tiny", river_tiny),
    ("turn_mtt", turn_mtt),
    ("turn_iso_icm", turn_iso_icm),
    ("flop_pko", flop_pko),
];

/// Faults planted in the host plan: each must take `pair_error` past `bar`, on the spot named, or the check above
/// would not see such a fault.
pub(crate) fn check_planted_faults(name: &str, bar: f64, make: &dyn Fn(&Game, Plan3) -> Box<dyn TermEval>) {
    type Fault = fn(&mut Plan3);
    fn weights(p: &mut Plan3, f: fn(&mut [f32])) {
        p.ptab.chunks_mut(plan::PAIR_WORDS).for_each(f)
    }
    let faults: [(&str, SpotFn, Fault); 7] = [
        ("the opponents' order ignored", river_icm, |p| weights(p, |w| w[..4].fill(0.0))),
        ("beating and tying swapped", river_ties, |p| weights(p, |w| { w.swap(0, 1); w.swap(2, 3) })),
        ("ties between the opponents ignored", river_ties, |p| weights(p, |w| { w[1] = 0.0; w[3] = 0.0 })),
        ("both weaker than the traverser ignored", river_pko, |p| weights(p, |w| { w[0] = 0.0; w[1] = 0.0 })),
        ("the class part of b stronger, c weaker as it was", river_any, |p| {
            // (Only where the traverser is in: with it folded, one number for every class.)
            for (u, w) in p.utab.chunks_mut(10).zip(p.ptab.chunks(plan::PAIR_WORDS)).filter(|(u, _)| u[..9].iter().any(|x| *x != u[0])) {
                u[6] += w[2];
            }
        }),
        ("the opponents' classes transposed", river_any, |p| {
            for u in p.utab.chunks_mut(10) {
                for (a, b) in [(1, 3), (2, 6), (5, 7)] {
                    u.swap(a, b);
                }
            }
        }),
        ("one traverser's payoffs for another's", river_pko, |p| {
            for w in p.ptab.chunks_mut(3 * plan::PAIR_WORDS) {
                w.rotate_left(plan::PAIR_WORDS);
            }
        }),
    ];
    for (what, spot, fault) in faults {
        let g = spot().game(false);
        let build = || {
            let mut p = plan::build(&g).unwrap();
            p.df = std::env::var("THETA_GPU3_DF").as_deref() != Ok("0");
            p
        };
        let sound = pair_error(&g, make(&g, build()).as_mut(), 0x51_7cc1, 60);
        let mut p = build();
        fault(&mut p);
        let e = pair_error(&g, make(&g, p).as_mut(), 0x51_7cc1, 60);
        eprintln!("{name} planted: {what}: {e:.2e} (sound {sound:.2e})");
        let bar = bar_of(&g, bar);
        assert!(sound <= bar && e > 100.0 * bar, "{name}: {what} was not caught: {e:.2e}, sound {sound:.2e}");
    }
}

/// Whole solves under each payoff against the CPU's (`check_solve`: EVs, gains, frequencies, the same bits twice).
pub(crate) fn check_pair_solves(name: &str, spots: &[Case], solve: Solve) {
    for &(what, spot, iters, low) in spots {
        check_solve(&format!("{what} {name}"), &|| spot().game(false), iters, low, solve, 0.2);
    }
}

/// (Not the random payoffs: a general-sum game may have many equilibria, and river_ties, solved in compensated f32, ended
/// in another than the CPU, 12 % of the pot away in EV with the same largest gain, 0.045 %. They have the step check.)
/// (Tournament payoffs need the iterations: at 60 the CPU alone, its starting weights moved by a relative 1e-6, moves by up
/// to 0.9 % of the pot in EV and 11 points in frequency on these rivers, at 300 by up to 0.07 % and 2.3 points.)
pub(crate) const RIVERS: [Case; 3] =
    [("river_icm", river_icm, 300, false), ("river_pko", river_pko, 300, false), ("river_ties_pko", river_ties_pko, 300, false)];
pub(crate) const STREETS: [Case; 3] =
    [("turn_mtt", turn_mtt, 40, false), ("turn_iso_icm_net", turn_iso_icm_net, 40, false), ("flop_pko", flop_pko, 12, false)];

/// One iteration from the same state, at points along the CPU's solve: every decision's regrets and strategy sums
/// against the CPU's, in f32, 16-bit and low-memory games. The strict check of a solve: no convergence hides or grows an
/// error. The gaps are relative to the
/// largest entry of the decision, or a thousandth of the tree's largest where that is more: a decision whose regrets nearly
/// cancel shows only the last f32 bit of its values (turn_mtt_net at iteration 1: 1e-3 of regrets that small).
pub(crate) fn check_pair_steps(name: &str, bar: f64, solve: Solve) {
    // (name, spot, 16 bits, low memory, the iterations to step from)
    type Steps = (&'static str, SpotFn, bool, bool, &'static [u32]);
    let spots: [Steps; 6] = [
        ("river_icm", river_icm, false, false, &[0, 1, 5, 20, 100]),
        ("river_pko", river_pko, false, true, &[1, 20, 100]),
        ("river_any", river_any, false, false, &[1, 20, 100]),
        ("river_ties", river_ties, true, false, &[1, 20]),
        ("turn_mtt_net", turn_mtt_net, false, false, &[1, 10]),
        ("turn_iso_icm_net", turn_iso_icm_net, false, false, &[1, 10]),
    ];
    for (what, spot, compress, low, points) in spots {
        for &at in points {
            let state = |gpu: bool| {
                let mut g = spot().game(compress);
                if low {
                    g.set_last_iterate();
                }
                (0..at).for_each(|_| g.iterate());
                if gpu { solve(&mut g, at + 1).unwrap() } else { g.iterate() }
                let p = plan::build(&g).unwrap();
                let mut r = vec![0f32; p.state_len as usize];
                let mut s = if p.sums { r.clone() } else { vec![] };
                plan::gather_state(&g, &p, &mut r, &mut s);
                (r, s, p)
            };
            let ((cr, cs, p), (mr, ms, _)) = (state(false), state(true));
            let worst = |c: &[f32], m: &[f32]| {
                let floor = c.iter().fold(1e-30f64, |a, &x| a.max(x.abs() as f64)) / 1000.0;
                p.decisions.iter().fold(0f64, |w, &v| {
                    let (o, len) = (p.soff[v as usize] as usize, p.nch[v as usize] as usize * p.n[p.player[v as usize] as usize] as usize);
                    let scale = c[o..o + len].iter().fold(floor, |a, &x| a.max(x.abs() as f64));
                    c[o..o + len].iter().zip(&m[o..o + len]).fold(w, |w, (&a, &b)| w.max((a as f64 - b as f64).abs() / scale))
                })
            };
            let (r, s) = (worst(&cr, &mr), if cs.is_empty() { 0.0 } else { worst(&cs, &ms) });
            // (16 bits: the rows are rounded when written, 1 / 32767 of the largest.)
            let bar = if compress { bar.max(3e-4) } else { bar };
            eprintln!("{name} {what} step {at}: regrets within {r:.2e} of the decision's largest, strategy sums {s:.2e}");
            assert!(r < bar && s < bar, "{name} {what} step {at}: regrets {r:.2e}, sums {s:.2e}, bar {bar:.0e}");
        }
    }
}

/// The solver's own EVs and gains against the CPU's of the same strategies, on a 16-bit game too, in the shared loop.
pub(crate) fn check_pair_values(name: &str, start: &dyn Fn(&Game) -> Box<dyn plan::Solver3>) {
    for compress in [false, true] {
        let mut g = turn_mtt().game(compress);
        let norm: Vec<Vec<f64>> = (0..3).map(|p| g.norm(p)).collect();
        let mut s = start(&g);
        s.iterate(30).unwrap();
        let (ev_g, gain_g) = s.exploitability(&g, &norm).unwrap();
        s.write_back(&mut g).unwrap();
        let (ev_c, gain_c) = g.exploitability();
        // (16-bit rows round the strategies the CPU measures.)
        let bar = if compress { 0.2 } else { 0.02 } * pot_worth(&g) / 100.0;
        for p in 0..3 {
            assert!((ev_g[p] - ev_c[p]).abs() <= bar, "{name} EV {p}: {} vs {} (bar {bar})", ev_g[p], ev_c[p]);
            assert!((gain_g[p] - gain_c[p]).abs() <= bar, "{name} gain {p}: {} vs {} (bar {bar})", gain_g[p], gain_c[p]);
        }
    }
}

/// Writes the host plans, reaches and the CPU's values of `SPOTS`' pair terminals to `THETA_TWIN_DUMP`, for the Metal
/// shader compiled as C++ (results/3way_icm_gpu_2026-12-24/metal_as_cpp; no Metal needed).
#[test]
#[ignore = "a tool: writes THETA_TWIN_DUMP"]
fn gpu3_dump_for_the_metal_twin() {
    fn put(out: &mut Vec<u8>, n: usize, bytes: impl Iterator<Item = u8>) {
        out.extend((n as u32).to_le_bytes());
        out.extend(bytes);
    }
    let u32s = |o: &mut Vec<u8>, x: &[u32]| put(o, x.len(), x.iter().flat_map(|v| v.to_le_bytes()));
    let u16s = |o: &mut Vec<u8>, x: &[u16]| put(o, x.len(), x.iter().flat_map(|v| v.to_le_bytes()));
    let f32s = |o: &mut Vec<u8>, x: &[f32]| put(o, x.len(), x.iter().flat_map(|v| v.to_le_bytes()));
    let mut o = vec![];
    u32s(&mut o, &[SPOTS.len() as u32]);
    for (i, (name, f)) in SPOTS.iter().enumerate() {
        let g = f().game(false);
        let p = plan::build(&g).unwrap();
        u32s(&mut o, &name.bytes().map(u32::from).collect::<Vec<_>>());
        u32s(&mut o, &[p.n[0], p.n[1], p.n[2], p.maxn, p.tabg, p.value_len as u32, p.reach_len as u32, p.nodes, plan::SNAP.to_bits(), bar_of(&g, 1.0) as u32]);
        [&p.list, &p.tpay, &p.tctx, &p.rr, &p.nzi, &p.vs].into_iter().for_each(|x| u32s(&mut o, x));
        [&p.utab, &p.ptab].into_iter().for_each(|x| f32s(&mut o, x));
        u32s(&mut o, &p.ctxs.iter().flat_map(|c| [c.goff, c.ng, c.hgoff, c.segoff]).collect::<Vec<_>>());
        [&p.gstr, &p.hg].into_iter().for_each(|x| u16s(&mut o, x));
        [&p.seg, &p.sego, &p.rofs].into_iter().for_each(|x| u32s(&mut o, x));
        [&p.cstr, &p.hcombo, &p.cidx, &p.cc, &p.rank].into_iter().for_each(|x| u16s(&mut o, x));
        let entries = pair_entries(&g, &p, 90);
        u32s(&mut o, &[entries.len() as u32]);
        pair_cases(&g, &entries, 0x9e37_79b9_7f4a_7c15 ^ i as u64, &mut |&(at, trav, ..), reach, cpu| {
            let full = p.term.iter().zip(&p.term3).any(|(r, &m)| m <= at && at < r.1);
            u32s(&mut o, &[at, trav, full as u32, p.pair_entry(p.list[at as usize], trav).unwrap()]);
            reach.iter().for_each(|r| f32s(&mut o, r));
            f32s(&mut o, cpu);
        });
    }
    std::fs::write(std::env::var("THETA_TWIN_DUMP").expect("THETA_TWIN_DUMP: the file to write"), o).unwrap();
}

/// `split_payoff` is the payoff: for every weak order of the hands, every fold pattern and random tables.
#[test]
fn split_payoffs_add_up() {
    use crate::multiway::payoff::{code_of, codes};
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let mut orders = 0;
    for case in 0..64 {
        let table: Vec<f32> = (0..codes(3) * 3).map(|_| rng.next() * 40.0 - 20.0).collect();
        for folded in [[false; 3], [true, false, false], [false, true, false], [false, false, true]] {
            // One opponent folded: by class already (`by_class`), never split.
            for trav in (0..3).filter(|&t| folded[t] || folded == [false; 3]) {
                let (u, w) = plan::split_payoff(&table, &folded, trav);
                let opp: Vec<usize> = (0..3).filter(|&p| p != trav).collect();
                for o in 0..125u32 {
                    let (h, b, c) = (o % 5, o / 5 % 5, o / 25);
                    let mut s = [None; 3];
                    (s[trav], s[opp[0]], s[opp[1]]) = ((!folded[trav]).then_some(h), Some(b), Some(c));
                    let want = table[code_of(&s) * 3 + trav];
                    let cl = |x: u32| if x < h { 0 } else if x == h { 1 } else { 2 };
                    let on = |yes: bool, x: f32| if yes { x } else { 0.0 };
                    let got = u[cl(b) * 3 + cl(c)] + on(c < b && b < h, w[0]) + on(c == b && b < h, w[1]) + on(c < b, w[2]) + on(c == b, w[3]);
                    assert!((got - want).abs() < 1e-4, "case {case} folded {folded:?} trav {trav} order {h} {b} {c}: {got} vs {want}");
                    orders += 1;
                }
            }
        }
    }
    assert_eq!(orders, 64 * 6 * 125);
}

/// Chip EV has no pair terminals (the same passes as before), the tournament payoffs do, for every traverser; and every
/// terminal the plan leaves to the class kernels alone is separable on the CPU.
#[test]
#[cfg_attr(miri, ignore = "builds trees: too slow under Miri")]
fn only_payoffs_that_need_pairs_get_them() {
    for spot in [river_wide, turn_iso, flop_label_small] {
        let g = spot().game(false);
        let p = plan::build(&g).unwrap();
        assert!(!plan::any_pairs(&g) && p.pair_terminals() == 0 && p.ptab.iter().all(|&x| x == 0.0));
    }
    for spot in [river_icm, river_pko, turn_mtt, flop_pko] {
        let g = spot().game(false);
        assert_eq!(plan::unsupported(&g), None);
        assert!(plan::any_pairs(&g));
        let p = plan::build(&g).unwrap();
        for trav in 0..3usize {
            let listed: std::collections::HashSet<u32> = p.pair[trav].iter().flat_map(|&(a, b)| a..b).map(|i| p.list[i as usize]).collect();
            for i in p.term.iter().flat_map(|&(a, b)| a..b) {
                let pay = p.tpay[i as usize] as usize;
                let folded = &g.ctx.folded[pay];
                let live = folded.iter().filter(|f| !**f).count();
                let has = listed.contains(&p.list[i as usize]);
                assert_eq!(has, plan::needs_pairs(&g, pay, trav));
                assert!(!has || live == 3 || (live == 2 && folded[trav]), "trav {trav} folded {folded:?}");
            }
        }
    }
}

/// `agree`'s tolerance is the pot's worth in the payoff's unit: a backend that reports a solved spot in $ is refused, on
/// payouts where 0.5 % of the pot's chips would let it pass.
#[test]
#[cfg_attr(miri, ignore = "solves a river: too slow under Miri")]
fn a_failed_backend_is_an_error_in_dollars() {
    struct Says(u32);
    impl plan::Solver3 for Says {
        fn iteration(&self) -> u32 {
            self.0
        }
        fn iterate(&mut self, count: u32) -> Result<(), String> {
            self.0 += count;
            Ok(())
        }
        fn exploitability(&mut self, _: &Game, _: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String> {
            Ok((vec![1.0; 3], vec![1e-5; 3]))
        }
        fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
            game.iterations = self.0;
            Ok(())
        }
    }
    let mut g = river_icm().game(false);
    let (worth, top) = plan::stakes(&g);
    assert!(worth > 0.1 && worth < 9.0 && top > worth, "the pot of 9 chips is worth ${worth}, the largest payoff ${top}");
    let chips = plan::stakes(&river_icm_chips()).0;
    assert!((chips - 9.0).abs() < 1e-3, "{chips}");
    let guard = crate::convergence::GuardConfig::for_last_iterate(false);
    // The pot in chips as the operation passes it, blown up: only the payoff's own scale can catch the fault.
    let p = crate::multiway::run::Plan { iterations: 10, every: 10, target_pct: 0.3, stop_at_target: false, pot: 1e6, mccfr_samples: 0, unlock_at: vec![], guard };
    let e = plan::run(&mut Says(0), &mut g, &p, true, &mut |_| {}).map(|o| o.gain).unwrap_err();
    assert!(e.contains("is wrong at iteration"), "{e}");
}

fn river_icm_chips() -> Game {
    Spot { pays: Pays::Chips, ..river_icm() }.game(false)
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
mod metal {
    use super::*;
    use crate::gpu_multiway::{solve_to, GpuMultiway};

    fn gpu() -> bool {
        let ok = GpuMultiway::available();
        if !ok {
            eprintln!("no Metal device: skipped");
        }
        ok
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_pairs_terminals_match_the_cpu() {
        if gpu() {
            check_pair_terminals("metal", 1e-6, &|g| Box::new(GpuMultiway::new(g).unwrap()));
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_pairs_planted_faults_are_caught() {
        if gpu() {
            check_planted_faults("metal", 1e-6, &|g, p| Box::new(GpuMultiway::from_plan(g, p).unwrap()));
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_pairs_rivers_match_the_cpu() {
        if gpu() {
            check_pair_solves("metal", &RIVERS, &solve_to);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_pairs_streets_match_the_cpu() {
        if gpu() {
            check_pair_solves("metal", &STREETS, &solve_to);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_pairs_steps_match_the_cpu() {
        if gpu() {
            check_pair_steps("metal", 1e-4, &solve_to);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_pairs_suit_twins_and_values() {
        if gpu() {
            check_twins("turn_iso_icm_net metal", turn_iso_icm_net, 40, false, &solve_to, 1e-4, 0.2);
            check_pair_values("metal", &|g| Box::new(GpuMultiway::new(g).unwrap()));
        }
    }
}
