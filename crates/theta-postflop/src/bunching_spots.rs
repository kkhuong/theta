//! Tests only: the marginal-bunching spots every GPU kernel is compared with the CPU on (2026-12-24), so Metal's two
//! kernels, the CPU+GPU split and CubeCL answer for the same list: every storage, reduced (suit-isomorphic) trees, a
//! wide range, ICM and a nodelock; two, three and six folded players.
// The comparison is the GPU builds'; the reduced-tree test runs everywhere.
#![cfg_attr(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")), allow(dead_code))]

use crate::bunching::{Bunching, BunchingMethod, Counting};
use crate::cards::parse_board;
use crate::kernel::{CfrVariant, KernelOptions};
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::{Node, TreeConfig};
use crate::Game;

const OOP: &str = "AA,KK,QQ,77,55,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s";
const IP: &str = "AA,KK,JJ,TT,77,55,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s";
const ALL: &str = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32";
/// Tight openers' folds: everything but the hand list (weights 1 on what folds).
const OPENS: [&str; 3] = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo", "22+,A2s+,K5s+,Q8s+,J9s+,T9s,A7o+,KTo+,QTo+,JTo"];

/// `k` folded players' folding ranges (everything they do not open).
pub(crate) fn folds(k: usize) -> Vec<Range> {
    (0..k)
        .map(|i| {
            let mut r = Range::parse(OPENS[i % 3]).unwrap();
            r.0.iter_mut().for_each(|w| *w = 1.0 - *w);
            r
        })
        .collect()
}

/// The weights of `k` folds on `board` (six: sampled, as the solver counts more than three).
pub(crate) fn weights(board: &str, k: usize) -> Bunching {
    let counting = if k > 3 { Counting::Sampled(400_000) } else { Counting::Auto };
    Bunching::build(&folds(k), &parse_board(board).unwrap(), BunchingMethod::Marginal, counting).unwrap()
}

/// One spot: `make(true)` with marginal bunching, `make(false)` the same game without.
pub(crate) struct Spot {
    pub name: String,
    pub storage: &'static str,
    pub board: &'static str,
    folded: usize,
    wide: bool,
    icm: bool,
    lock: bool,
}

impl Spot {
    pub fn make(&self, bunched: bool) -> Game {
        self.make_moved(bunched, 0)
    }

    /// `make` with the in-position player's weights lowered by `ulps` x 2^-23, all alike: the same game to the last bit
    /// or two, so a last iterate that spikes by chance goes another way, and a kernel's fault stays.
    fn make_moved(&self, bunched: bool, ulps: u32) -> Game {
        let board = parse_board(self.board).unwrap();
        let flop = board.len() == 3;
        let mut cfg = TreeConfig { board, pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                // A flop tree: no flop or turn bets but the all-in (small enough for a software GPU).
                cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let mut r = if self.wide { [ALL, ALL] } else { [OOP, IP] }.map(|s| Range::parse(s).unwrap());
        if ulps > 0 {
            r[1].0.iter_mut().for_each(|w| *w *= 1.0 - ulps as f32 * f32::EPSILON);
        }
        let opts = BuildOptions { compressed: false, isomorphic: true };
        let build = || Game::with_options(cfg.clone(), [&r[0], &r[1]], opts).unwrap();
        let li = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        let mut g = match self.storage {
            "f32" => build(),
            "16bit" => crate::tree::build_16bit(build),
            "low_memory" => crate::tree::build_without_sums(build),
            "compact" => crate::tree::build_compact_with(crate::tree::CompactLevers::ON, build),
            s => panic!("storage {s}"),
        };
        if matches!(self.storage, "low_memory" | "compact") {
            g.set_kernel_options(li);
        }
        if self.icm {
            g.set_icm([150.0, 220.0], &[300.0, 80.0], &[50.0, 30.0, 20.0]).unwrap();
        }
        if self.lock {
            let (p, mut st) = g.strategy_at("r:0").unwrap();
            let n = g.t.hands[p].len();
            st.iter_mut().enumerate().for_each(|(i, x)| *x = 1.0 + ((i / n + i % n) % 3) as f32);
            let mask: Vec<bool> = (0..n).map(|h| h % 4 != 0).collect();
            g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
        }
        if bunched {
            g.set_bunching(&weights(self.board, self.folded)).unwrap();
        }
        g
    }
}

const RIVER: &str = "Ks 7d 2c 5h 9s";
const TURN: &str = "Ks 7d 2c 5h";
/// Reduced trees: a two-tone turn, a paired and a monotone flop.
const TURN2: &str = "Kh 9h 5d 2d";
const FLOP: &str = "Ks Kd 5h";
const MONO: &str = "Qh 7h 5h";

/// Every spot; `flops` false: rivers and turns only.
pub(crate) fn spots(flops: bool) -> Vec<Spot> {
    let s = |name: &str, storage, board, folded| Spot { name: format!("{name} {storage}"), storage, board, folded, wide: false, icm: false, lock: false };
    let mut v = vec![];
    for storage in ["f32", "low_memory", "compact", "16bit"] {
        v.push(s("river", storage, RIVER, 2));
        v.push(s("turn", storage, TURN, 6));
        v.push(s("two-tone turn", storage, TURN2, 3));
    }
    v.push(Spot { wide: true, ..s("wide river", "f32", RIVER, 3) });
    v.push(Spot { icm: true, ..s("icm turn", "f32", TURN, 3) });
    v.push(Spot { lock: true, ..s("nodelocked river", "f32", RIVER, 3) });
    if flops {
        v.push(s("paired flop", "f32", FLOP, 6));
        v.push(s("monotone flop", "low_memory", MONO, 6));
    }
    v
}

/// Every decision's regrets in tree order, 16-bit and 8-bit ones decoded.
fn rows(g: &Game, n: &Node, out: &mut Vec<Vec<f32>>) {
    match n {
        Node::Action(a) => {
            out.push(match a.packed.as_deref() {
                Some(p) => {
                    let mut v = vec![0.0; a.actions.len() * g.t.hands[a.player].len()];
                    p.load_regrets(&mut v);
                    v
                }
                None if a.regrets.is_empty() => a.strat_sum.to_vec(),
                None => a.regrets.to_vec(),
            });
            a.children.iter().for_each(|c| rows(g, c, out));
        }
        Node::Chance(c) => c.children().iter().for_each(|c| rows(g, c, out)),
        _ => {}
    }
}

/// How far two games' regrets are apart, relative to each row's largest entry, or to `floor` in a row smaller
/// than that (a line hardly reached: a paired flop's rows of 0.005 chips differ by 0.0003, a real 6 % of nothing): the
/// largest difference, and the share of the entries more than one 8-bit code apart (a step is at most a 16th of the value).
fn row_gap(a: &Game, b: &Game, floor: f64) -> (f64, f64) {
    let (mut x, mut y) = (vec![], vec![]);
    rows(a, &a.root, &mut x);
    rows(b, &b.root, &mut y);
    assert_eq!(x.len(), y.len(), "two shapes of tree");
    let (mut worst, mut apart, mut all) = (0f64, 0u64, 0u64);
    for (p, q) in x.iter().zip(&y) {
        assert_eq!(p.len(), q.len());
        let top = p.iter().fold(0f32, |m, v| m.max(v.abs()));
        let scale = floor.max(top as f64);
        for (u, v) in p.iter().zip(q) {
            let d = (u - v).abs() as f64 / scale;
            let step = u.abs().max(v.abs()) as f64 / 15.0 + 1e-3 * scale;
            (worst, apart, all) = (worst.max(d), apart + ((u - v).abs() as f64 > step) as u64, all + 1);
        }
    }
    (worst, apart as f64 / all as f64)
}

/// The games a last iterate off the river is compared on: IP's weights moved by so many 2^-23 ([`Spot::make_moved`]).
const TIE_MOVES: [u32; 5] = [0, 1, 2, 4, 8];

/// Runs `solve` (a GPU kernel: the game and the iterations) on every spot and holds it to the CPU's answer:
/// - after one and after two iterations every regret within 1e-3 of its row's largest (or of 1 % of the pot), and the same rows
///   without bunching at least ten times as far away (so a kernel that ignored the weights would fail). In
///   compact, where a last bit can round a regret to the next of its 8-bit codes (13 % of them on CubeCL, with or without
///   bunching), after one iteration at most one in a thousand more than a code apart. From iteration
///   3 an exact tie in one kernel's sums is broken by an ulp in the other's, with or without bunching (the turn: one
///   entry 0.26 apart in both cases, 2026-12-24);
/// - every storage: after 100 iterations the exploitability and both EVs within 0.2 % of the pot plus a tenth of the
///   exploitability (the exact-bunching test's bars), each hand's EV at the root within 0.5 % plus both exploitabilities.
///   A last iterate off the river, which those ties send down another path, is held to what two answers of these
///   exploitabilities can differ by: EVs within their sum, the GPU's exploitability under twice the CPU's plus 0.5 %,
///   the exploitabilities as medians over [`TIE_MOVES`]. One game is a coin toss: with bunching the last iterate now
///   and then spikes for some 30 iterations (M3 Pro, 2026-12-23, the two-tone turn, % of the pot: breadth-first 11.8 at
///   120, the split 12.9 at 110; with IP's weights moved by 2^-23 both stay under 1.4 there, as the CPU does; the
///   CPU's own on the rainbow turn: 34 at 195). The median is over moved weights and not over several stops: rows lost
///   once, at iteration 90 or at one stop only, pass a median of five stops and fail here (planted, 2026-12-24).
pub(crate) fn agrees_with_the_cpu(list: &[Spot], solve: &mut dyn FnMut(&mut Game, u32) -> Result<(), String>) {
    for s in list {
        for iters in if s.storage == "compact" { 1..2 } else { 1..3 } {
            let (mut cpu, mut gpu, mut plain) = (s.make(true), s.make(true), s.make(false));
            for _ in 0..iters {
                cpu.iterate();
                plain.iterate();
            }
            solve(&mut gpu, iters).unwrap_or_else(|e| panic!("{}: {e}", s.name));
            // One tree shape for all three (a nodelocked or a copied game may be expanded).
            [&mut cpu, &mut gpu, &mut plain].into_iter().for_each(|g| {
                g.unshare_rivers();
                g.expand_isomorphic();
            });
            // 1 % of the pot (ICM: of a payout unit's scale, the prizes sum to 100 as the pot does).
            let ((gap, share), (far, far_share)) = (row_gap(&cpu, &gpu, 1.0), row_gap(&cpu, &plain, 1.0));
            eprintln!("{}: {iters} iterations, regrets {gap:.1e} apart, {share:.1e} of them (no bunching: {far:.1e}, {far_share:.1e})", s.name);
            if s.storage == "compact" {
                assert!(share < 1e-3 && far_share > 0.02, "{}: {share} of the regrets more than a code apart, {far_share} without bunching", s.name);
            } else {
                assert!(gap < 1e-3 && far > 10.0 * gap && far > 5e-3, "{}: regrets {gap} apart, {far} without bunching", s.name);
            }
        }
        let ties = matches!(s.storage, "low_memory" | "compact") && s.board != RIVER;
        let moves: &[u32] = if ties { &TIE_MOVES } else { &[0] };
        let sum = |g: &Game| g.exploitability_per_player().iter().sum::<f64>();
        let (mut unit, mut exploits) = (0.0, [vec![], vec![]]);
        for &ulps in moves {
            let (mut cpu, mut gpu) = (s.make_moved(true, ulps), s.make_moved(true, ulps));
            for _ in 0..100 {
                cpu.iterate();
            }
            solve(&mut gpu, 100).unwrap_or_else(|e| panic!("{}: {e}", s.name));
            assert_eq!(gpu.iteration, 100);
            let (ec, eg, vc, vg) = (sum(&cpu), sum(&gpu), cpu.ev_fast(), gpu.ev_fast());
            // The rows a kernel writes back play suit twins alike: else every check would walk the left-out cards on their own.
            assert_eq!((cpu.left_out_walks(), gpu.left_out_walks()), (0, 0), "{}, weights moved by {ulps}: suit twins parted", s.name);
            // ICM's utilities are in payout units, not chips: relative to what the game is worth.
            unit = if s.icm { vc[0].abs().max(vc[1].abs()) } else { cpu.cfg.pot };
            let (tv, th) = if ties { (ec + eg, 0.02 * unit + 2.0 * (ec + eg)) } else { (2e-3 * unit + 0.1 * ec, 5e-3 * unit + ec + eg) };
            eprintln!("{}, weights moved by {ulps}: exploitability {ec:.4} vs {eg:.4}, EV {:.4} {:.4} vs {:.4} {:.4}", s.name, vc[0], vc[1], vg[0], vg[1]);
            exploits[0].push(ec);
            exploits[1].push(eg);
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() < tv, "{}, weights moved by {ulps}: EV {vc:?} vs {vg:?}", s.name);
                let (hc, wc) = cpu.node_hand_evs("r:0", p).unwrap();
                let (hg, _) = gpu.node_hand_evs("r:0", p).unwrap();
                for h in (0..hc.len()).filter(|&h| wc[h] > 0.0 && hc[h].is_finite()) {
                    assert!((hc[h] - hg[h]).abs() < th, "{}, weights moved by {ulps}, player {p} hand {h}: {} vs {}", s.name, hc[h], hg[h]);
                }
            }
        }
        let [ec, eg] = exploits.map(|mut v| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        });
        let te = if ties { ec + 5e-3 * unit } else { 2e-3 * unit + 0.1 * ec };
        assert!(eg - ec < te && (ties || ec - eg < te), "{}: exploitability {ec} vs {eg} (the median of {})", s.name, moves.len());
    }
}

/// Every spot of [`spots`] in 16-bit storage, with and without bunching: the rows `solve` (a GPU kernel) gives back play suit
/// twins alike wherever the tree is still a reduced one, from the first iteration, after more on the rows it gave back, and
/// after iterations of the CPU. Reports every spot that fails, not the first only. (Metal, 2026-12-25: the sums' codes were
/// rounded by each hand's own place, so a check walked 546 left-out cards of the two-tone turn on their own.)
pub(crate) fn sixteen_bit_twins_stay_alike(flops: bool, solve: &mut dyn FnMut(&mut Game, u32) -> Result<(), String>) {
    let (mut failed, mut seen, mut reduced) = (vec![], std::collections::HashSet::new(), 0);
    for mut s in spots(flops) {
        // 16-bit storage takes no nodelock.
        (s.storage, s.lock) = ("16bit", false);
        if !seen.insert((s.board, s.wide, s.icm)) {
            continue;
        }
        for bunched in [true, false] {
            let what = format!("{}, wide {}, ICM {}, bunching {bunched}", s.board, s.wide, s.icm);
            let mut g = s.make(bunched);
            let built = g.is_isomorphic();
            reduced += built as u32;
            for (cpu, gpu) in [(0, 1), (0, 9), (2, 5)] {
                (0..cpu).for_each(|_| g.iterate());
                if let Err(e) = solve(&mut g, gpu) {
                    failed.push(format!("{what}: {e}"));
                    break;
                }
                if g.is_isomorphic() != built {
                    failed.push(format!("{what}: written out in full"));
                    break;
                }
                let before = g.left_out_walks();
                let gain = g.exploitability_per_player();
                let walks = g.left_out_walks() - before;
                eprintln!("{what}: iteration {}, exploitability {:.4}, {walks} left-out cards walked on their own", g.iteration, gain[0] + gain[1]);
                if walks != 0 || !gain[0].is_finite() || !gain[1].is_finite() {
                    failed.push(format!("{what}: iteration {}: {walks} left-out cards walked on their own, exploitability {gain:?}", g.iteration));
                }
            }
        }
    }
    assert!(reduced >= 6, "only {reduced} spots were built reduced");
    assert!(failed.is_empty(), "suit twins parted in 16-bit storage:\n{}", failed.join("\n"));
}

/// One iteration of `step` (a GPU kernel) from the CPU's 16-bit rows of each reduced spot, against the CPU's own next one: the strategy
/// sums' codes at the flop and turn decisions, whose twins the CPU rounds alike at the first twin's place. The CPU without that (`untied`)
/// shows what a kernel would give that rounds each hand at its own.
pub(crate) fn sixteen_bit_codes_are_the_cpus(flops: bool, step: &mut dyn FnMut(&mut Game) -> Result<(), String>) {
    fn codes(n: &Node, out: &mut Vec<u16>) {
        match n {
            Node::Action(a) if a.board.len() < 5 => {
                out.extend(a.packed.as_deref().unwrap().strat.iter());
                a.children.iter().for_each(|c| codes(c, out));
            }
            Node::Chance(c) => c.built_children().iter().for_each(|c| codes(c, out)),
            _ => {}
        }
    }
    let mut seen = std::collections::HashSet::new();
    for mut s in spots(flops) {
        (s.storage, s.lock) = ("16bit", false);
        if s.wide || s.icm || !s.make(false).t.sym.contains(&true) || !seen.insert(s.board) {
            continue;
        }
        for at in [1, 6] {
            let after = |last: &mut dyn FnMut(&mut Game)| {
                let mut g = s.make(false);
                (0..at).for_each(|_| g.iterate());
                last(&mut g);
                let mut v = vec![];
                codes(&g.root, &mut v);
                v
            };
            let cpu = after(&mut |g| g.iterate());
            let own = after(&mut |g| {
                g.untied = true;
                g.iterate();
            });
            let gpu = after(&mut |g| step(g).unwrap());
            let other = |v: &[u16]| 100.0 * v.iter().zip(&cpu).filter(|(a, b)| a != b).count() as f64 / cpu.len() as f64;
            eprintln!("{}: iteration {}: {:.3} % of {} codes are not the CPU's; {:.3} % rounded each at its own place", s.board, at + 1, other(&gpu), cpu.len(), other(&own));
            assert!(gpu.len() == cpu.len() && 4.0 * other(&gpu) < other(&own), "{}: {} % against {} %", s.board, other(&gpu), other(&own));
        }
    }
    assert!(seen.len() >= 1 + 2 * flops as usize, "{seen:?}");
}

/// A fault for the test above: the table of first twins names the second one of each group. Twins still get one code, so the check of
/// what comes back passes; it is not the CPU's.
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub(crate) fn round_at_the_second_twin(p: &mut crate::subtree_plan::Plan) {
    for row in p.orb.chunks_exact_mut(p.maxh) {
        let first = row.to_vec();
        let second = |r: u32| (0..first.len()).find(|&h| h as u32 != r && first[h] == r).map_or(r, |h| h as u32);
        row.iter_mut().for_each(|x| *x = second(*x));
    }
}

/// `sixteen_bit_twins_stay_alike` on the CPU: it passes as it is, and lists every reduced spot where the codes are not tied (what a kernel
/// that rounds each hand by its own place gives back).
#[test]
fn sixteen_bit_codes_that_are_not_tied_are_caught() {
    let run = |untied: bool| {
        std::panic::catch_unwind(|| {
            sixteen_bit_twins_stay_alike(true, &mut |g, n| {
                g.untied = untied;
                (0..n).for_each(|_| g.iterate());
                g.untied = false;
                Ok(())
            })
        })
    };
    assert!(run(false).is_ok());
    let said = *run(true).unwrap_err().downcast::<String>().unwrap();
    for board in [TURN2, FLOP, MONO] {
        assert!(said.contains(&format!("{board}, ")), "{board} is missing: {said}");
    }
}

/// A reduced (suit-isomorphic) tree and the full one are the same game with six folded players too: the sampled counts
/// are averaged over the suit swaps the flop keeps (`theta_cards::bunching`), so twin hands and twin cards weigh the
/// same to the bit. Before that (2026-12-24) the two answers drifted apart with the sampling noise.
#[test]
fn sampled_weights_keep_the_reduced_tree_exact() {
    for s in spots(true).iter().filter(|s| s.board == FLOP || s.board == MONO) {
        let (mut red, mut full) = (s.make(true), s.make(true));
        assert!(red.is_isomorphic(), "{}", s.name);
        full.expand_isomorphic();
        let gap = |red: &Game, full: &Game| {
            let (r, f) = (red.exploitability_per_player(), full.exploitability_per_player());
            ((r[0] + r[1]), (f[0] + f[1]), (red.ev_fast()[0] - full.ev_fast()[0]).abs())
        };
        for _ in 0..60 {
            red.iterate();
            full.iterate();
        }
        let (er, ef, ev) = gap(&red, &full);
        // The reduced answer read on the full tree: what it is worth in the game itself.
        red.expand_isomorphic();
        let (ex, _, _) = gap(&red, &full);
        eprintln!("{}: exploitability reduced {er:.5}, full {ef:.5}, reduced read on the full tree {ex:.5}, OOP EV {ev:.1e} apart", s.name);
        assert!((er - ex).abs() < 1e-3 && ev < 1e-3 + 0.05 * ef, "{}: reduced {er}, on the full tree {ex}; EV {ev} apart", s.name);
    }
}

/// The comparison itself, with the CPU as the "kernel": it passes as it is, and fails when half the rivers lose their
/// rows once, at iteration 90 or in the last one (a median over several stops let both through).
#[test]
fn rows_lost_once_are_caught() {
    fn lose(n: &mut Node) {
        match n {
            Node::Action(a) => {
                if a.board.len() == 5 && a.board[4] % 2 == 0 {
                    a.regrets.iter_mut().for_each(|x| *x = 0.0);
                }
                a.children.iter_mut().for_each(lose);
            }
            Node::Chance(c) => c.children_mut().iter_mut().for_each(lose),
            _ => {}
        }
    }
    let spot = || spots(false).into_iter().find(|s| s.name == "two-tone turn low_memory").unwrap();
    let passes = |at: u32| {
        std::panic::catch_unwind(|| {
            agrees_with_the_cpu(&[spot()], &mut |g, n| {
                for i in 1..=n {
                    g.iterate();
                    if i == at {
                        lose(&mut g.root);
                    }
                }
                Ok(())
            })
        })
        .is_ok()
    };
    assert!(passes(0), "the CPU against itself");
    assert!(!passes(90), "rows lost at iteration 90 went unnoticed");
    assert!(!passes(100), "rows lost at the end went unnoticed");
}

/// Wrong weights are caught in the compact storage too: off the river its bars after 100 iterations are wider than all that
/// bunching does, and until its regrets were compared after one and two a kernel without any weights passed (2026-12-24).
#[test]
fn compact_without_the_weights_is_caught() {
    let caught = |name: &str, weighted: bool| {
        let spot = || spots(false).into_iter().find(|s| s.name == name).unwrap();
        std::panic::catch_unwind(|| {
            agrees_with_the_cpu(&[spot()], &mut |g, n| {
                let weights = g.t.bunching.clone();
                if !weighted {
                    g.t.bunching = None;
                }
                (0..n).for_each(|_| g.iterate());
                g.t.bunching = weights;
                Ok(())
            })
        })
        .is_err()
    };
    for name in ["river compact", "turn compact", "two-tone turn compact"] {
        assert!(!caught(name, true), "{name}: the CPU against itself");
        assert!(caught(name, false), "{name}: a kernel without the weights went unnoticed");
    }
}
