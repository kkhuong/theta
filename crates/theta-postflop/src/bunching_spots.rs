//! Tests only: the marginal-bunching spots every GPU kernel is compared with the CPU on (2026-12-24), so Metal's two
//! kernels, the CPU+GPU split and CubeCL answer for the same list: every storage, reduced (suit-isomorphic) trees, a
//! wide range, ICM and a nodelock; two, three and six folded players.
// The comparison is the GPU builds'; the reduced-tree test runs everywhere.
#![cfg_attr(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")), allow(dead_code))]

use crate::bunching::{Bunching, BunchingMethod, Counting};
use theta_runtime::error::Error;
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
pub(crate) fn agrees_with_the_cpu(list: &[Spot], solve: &mut dyn FnMut(&mut Game, u32) -> Result<(), Error>) {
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
pub(crate) fn sixteen_bit_twins_stay_alike(flops: bool, solve: &mut dyn FnMut(&mut Game, u32) -> Result<(), Error>) {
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
                let now = g.gains(crate::solver::Rule::Average, true);
                let (gain, walks) = (now.gain, now.apart);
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

/// How a 16-bit row's new strategy sum, `old * decay + reach * play`, is computed: each product rounded before the addition (the CPU, software Vulkan), or one of them
/// fused into it, as a compiler that contracts multiply-adds does (Metal and CUDA: the decay).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sum {
    Rounded,
    FusedDecay,
    FusedPlay,
}

/// How a device does a 16-bit row's arithmetic: what a compiler may choose for each step without being wrong. The CPU: `CPU`.
///
/// It matters for more than the last bit. A row's rounding to 16 bits is seeded by the bits of its largest, first and last sum (`tree::dither_seed`), so where one of those three moves by a
/// unit in the last place, the whole row is rounded again and many of its codes move by one: up to 23 % of a tree's on an M3 Pro, which fuses the decay, on the reduced tree as on the full one. CUDA fuses the decay
/// and also the encoder's product into the dither it adds: 60 of 40,432 codes on KsKd5h, no seed moved (results/sixteen_bit_reduced_2026-12-25, "The codes and the compiler").
#[derive(Clone, Copy, PartialEq, Debug)]
struct Way {
    sum: Sum,
    /// The regret match's denominator: the regret's decoding fused into the addition.
    fused_denominator: bool,
    /// The encoder: `x * factor + dither` in one rounding.
    fused_code: bool,
    /// The regret match's and the encoder's division: the device's quotient, or its reciprocal times the dividend.
    reciprocal: bool,
    /// The rows' decode factors (a scale over 32767 or 65535): rounded once, the device's quotient, or times the constant's reciprocal.
    factor: Factor,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Factor {
    Exact,
    Device,
    Reciprocal,
}

const CPU: Way = Way { sum: Sum::Rounded, fused_denominator: false, fused_code: false, reciprocal: false, factor: Factor::Exact };

/// Every way, the plainest first.
fn ways() -> Vec<Way> {
    let mut v = vec![];
    for factor in [Factor::Exact, Factor::Device, Factor::Reciprocal] {
        for (reciprocal, fused_denominator, fused_code) in (0..8).map(|b| (b & 4 > 0, b & 2 > 0, b & 1 > 0)) {
            v.extend([Sum::Rounded, Sum::FusedDecay, Sum::FusedPlay].map(|sum| Way { sum, fused_denominator, fused_code, reciprocal, factor }));
        }
    }
    v
}

/// Quotients as the device under test gives them (`ask`: dividends, divisors), each asked once. Vulkan allows 2.5 units in the last place, and NVIDIA's driver uses them.
pub(crate) struct Division<'a> {
    ask: &'a mut dyn FnMut(&[f32], &[f32]) -> Vec<f32>,
    known: std::collections::HashMap<(u32, u32), f32>,
    /// Quotients of the device that are not the correctly rounded ones.
    inexact: usize,
    missing: Vec<(f32, f32)>,
}

impl<'a> Division<'a> {
    pub(crate) fn new(ask: &'a mut dyn FnMut(&[f32], &[f32]) -> Vec<f32>) -> Self {
        Division { ask, known: Default::default(), inexact: 0, missing: vec![] }
    }

    fn of(&mut self, a: f32, b: f32) -> f32 {
        *self.known.entry((a.to_bits(), b.to_bits())).or_insert_with(|| {
            self.missing.push((a, b));
            a / b
        })
    }

    /// `f` with every quotient it takes the device's. (A quotient can change which are taken next.)
    fn settled<T>(&mut self, mut f: impl FnMut(&mut Self) -> T) -> T {
        loop {
            let out = f(self);
            if self.missing.is_empty() {
                return out;
            }
            let (a, b): (Vec<f32>, Vec<f32>) = std::mem::take(&mut self.missing).into_iter().unzip();
            let q = (self.ask)(&a, &b);
            assert_eq!(q.len(), a.len());
            for ((a, b), q) in a.into_iter().zip(b).zip(q) {
                self.inexact += usize::from(q.to_bits() != (a / b).to_bits());
                self.known.insert((a.to_bits(), b.to_bits()), q);
            }
        }
    }
}

/// Correctly rounded division, as the CPU's and Metal's with its fast maths off.
pub(crate) fn exact_division(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| a / b).collect()
}

/// The strategy sums' codes at every flop and turn decision, one player after the other, and each row's length and scale.
#[derive(Clone, PartialEq, Default)]
struct Codes {
    codes: Vec<u16>,
    rows: Vec<(usize, f32)>,
}

impl Codes {
    fn off(&self, other: &Codes) -> usize {
        self.codes.iter().zip(&other.codes).filter(|(a, b)| a != b).count()
    }

    fn far(&self, other: &Codes) -> u16 {
        self.codes.iter().zip(&other.codes).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0)
    }

    /// How `self` differs from `other`, in words.
    fn against(&self, other: &Codes) -> String {
        let (mut at, mut rows, mut scales) = (0, 0, 0);
        for (x, y) in self.rows.iter().zip(&other.rows) {
            rows += usize::from(self.codes[at..at + x.0] != other.codes[at..at + x.0]);
            scales += usize::from(x.1.to_bits() != y.1.to_bits());
            at += x.0;
        }
        format!("{} of {} codes, at most {} apart, in {rows} of {} rows; {scales} rows of another scale", self.off(other), self.codes.len(), self.far(other), self.rows.len())
    }
}

/// The codes after `g`'s next iteration, made by hand from its 16-bit rows as they are: the update and `Packed::store_strat` as `way` does them, then each suit twin the first twin's code on a reduced tree.
fn sums_again(g: &Game, way: Way, div: &mut Division) -> Codes {
    struct Walk<'a, 'b, 'c> {
        g: &'a Game,
        twins: Vec<u32>,
        maxh: usize,
        decay: f32,
        way: Way,
        div: &'b mut Division<'c>,
        out: Codes,
    }
    fn quotient(w: &mut Walk, a: f32, b: f32) -> f32 {
        if w.way.reciprocal { a * w.div.of(1.0, b) } else { w.div.of(a, b) }
    }
    fn go(w: &mut Walk, n: &Node, p: usize, reach: &[f32]) {
        match n {
            Node::Action(a) if a.board.len() == 5 => {}
            Node::Action(a) if a.player != p => a.children.iter().for_each(|c| go(w, c, p, reach)),
            Node::Action(a) => {
                let (n, na) = (reach.len(), a.actions.len());
                let pk = a.packed.as_deref().unwrap();
                let mut factor = |scale: f32, top: f32| match w.way.factor {
                    Factor::Exact => scale / top,
                    Factor::Device => w.div.of(scale, top),
                    Factor::Reciprocal => scale * (1.0 / top),
                };
                let (of_regret, of_sum) = (factor(pk.regret_scale, 32767.0), factor(pk.strat_scale, 65535.0));
                let mut sums = vec![0f32; na * n];
                let mut play = vec![0f32; na * n];
                for h in 0..n {
                    let code = |k: usize| f32::from(pk.regrets[k * n + h]);
                    let den = (0..na).fold(0f32, |den, k| match code(k) {
                        c if w.way.fused_denominator && c > 0.0 => c.mul_add(of_regret, den),
                        c => den + (c * of_regret).max(0.0),
                    });
                    for k in 0..na {
                        let s = if den > 0.0 { quotient(w, (code(k) * of_regret).max(0.0), den) } else { 1.0 / na as f32 };
                        let (old, r) = (f32::from(pk.strat[k * n + h]) * of_sum, reach[h]);
                        play[k * n + h] = s;
                        sums[k * n + h] = match w.way.sum {
                            Sum::Rounded => old * w.decay + s * r,
                            Sum::FusedDecay => old.mul_add(w.decay, s * r),
                            Sum::FusedPlay => s.mul_add(r, old * w.decay),
                        };
                    }
                }
                let scale = sums.iter().fold(0f32, |m, &x| m.max(x));
                let enc = if scale > 0.0 { quotient(w, 65535.0, scale) } else { 0.0 };
                let seed = crate::tree::dither_seed(scale, &sums);
                let new: Vec<u16> = (0..na * n)
                    .map(|i| {
                        let (x, u) = (sums[i], crate::tree::dither(seed, i));
                        (if w.way.fused_code { x.mul_add(enc, u) } else { x * enc + u }).floor() as u16
                    })
                    .collect();
                let mask = if w.g.is_isomorphic() { crate::solver::symmetry::board_sym_mask(&a.board, &w.g.t) as usize } else { 0 };
                let first = &w.twins[(p * 64 + mask) * w.maxh..];
                w.out.codes.extend((0..na * n).map(|i| new[i / n * n + first[i % n] as usize]));
                w.out.rows.push((na * n, scale));
                for (c, s) in a.children.iter().zip(play.chunks_exact(n)) {
                    let below: Vec<f32> = reach.iter().zip(s).map(|(r, s)| r * s).collect();
                    go(w, c, p, &below);
                }
            }
            Node::Chance(c) => {
                for (child, &card) in c.built_children().iter().zip(c.cards.iter()) {
                    let mut dealt = reach.to_vec();
                    w.g.t.card_hands[p][card as usize].iter().for_each(|&h| dealt[h as usize] = 0.0);
                    go(w, child, p, &dealt);
                }
            }
            _ => {}
        }
    }
    let maxh = g.t.hands[0].len().max(g.t.hands[1].len());
    let decay = crate::solver::averaging::factor(g.iteration + 1, g.kernel_options().variant.averaging().unwrap());
    div.settled(|div| {
        let mut w = Walk { g, twins: crate::solver::symmetry::orbit_table(g, maxh), maxh, decay, way, div, out: Codes::default() };
        (0..2).for_each(|p| go(&mut w, &g.root, p, &g.t.weights[p]));
        w.out
    })
}

/// The codes and scales of `g` as they are, in the order of [`sums_again`].
fn sums_now(g: &Game) -> Codes {
    fn go(n: &Node, p: usize, out: &mut Codes) {
        match n {
            Node::Action(a) if a.board.len() < 5 => {
                if a.player == p {
                    let pk = a.packed.as_deref().unwrap();
                    out.codes.extend(pk.strat.iter());
                    out.rows.push((pk.strat.len(), pk.strat_scale));
                }
                a.children.iter().for_each(|c| go(c, p, out));
            }
            Node::Chance(c) => c.built_children().iter().for_each(|c| go(c, p, out)),
            _ => {}
        }
    }
    let mut out = Codes::default();
    (0..2).for_each(|p| go(&g.root, p, &mut out));
    out
}

/// A board's game after this many iterations.
type AfterIterations<'a> = &'a dyn Fn(u32) -> Game;

/// The boards whose suit twins are tied, in 16 bits without bunching, on the reduced tree or written out.
fn twin_boards(flops: bool, full: bool, each: &mut dyn FnMut(&str, AfterIterations)) {
    let boards: &[&str] = if flops { &[TURN2, FLOP, MONO] } else { &[TURN2] };
    for board in boards {
        let mut s = spots(flops).into_iter().find(|s| s.board == *board).unwrap();
        s.storage = "16bit";
        each(board, &|at| {
            let mut g = s.make(false);
            assert!(g.is_isomorphic() && g.t.sym.contains(&true));
            if full {
                g.expand_isomorphic();
            }
            (0..at).for_each(|_| g.iterate());
            g
        });
    }
}

/// An iteration on the device under test.
type Step<'a> = &'a mut dyn FnMut(&mut Game) -> Result<(), Error>;
/// Its division: dividends, divisors.
type Divide<'a> = &'a mut dyn FnMut(&[f32], &[f32]) -> Vec<f32>;

/// One iteration of `step` (a GPU kernel) from the CPU's 16-bit rows of each board, reduced and written out in full: every strategy-sum code of the flop and turn decisions, and every row's scale, is
/// what the CPU gives (twins of a reduced tree the first twin's code) when it does the arithmetic as this device does: divides as it does (`divide`: dividends, divisors) and fuses what its compiler fuses, one of
/// [`ways`], the same in every row of every board, to the last code. No share is allowed: rounding at the second twin's place moves as few as 0.25 % of the codes.
///
/// **A device that divides inexactly** may fit no way: NVIDIA's Vulkan (RTX 4090, 2026-12-26), whose quotients in the solver's kernel are then not those of the kernel that is asked. There, and only there (Metal and
/// CUDA divide exactly), this is asked instead: iteration 2 exact on every board and tree (the sums are still exact there, and a wrong place of rounding shows: 224 codes); no code more than one off; and over the flops together the
/// reduced tree's share of other codes at most [`MARGIN`] above the written-out one's. That the answers are true is `suit_twins_2way`'s to say (eight turns, on the device).
///
/// `THETA_CODES_DUMP=FOLDER`: the codes, scales and quotients of a case that fits no way, to find the way elsewhere.
pub(crate) fn sixteen_bit_codes_are_the_cpus(flops: bool, divide: Divide, step: Step) {
    let mut div = Division::new(divide);
    let (mut fit, mut wrong) = (ways(), vec![]);
    // On the reduced trees and the full ones: the flops' other codes and all codes, for a device that divides inexactly.
    let (mut shares, mut second, mut far) = ([(0usize, 0usize); 2], 0, 0);
    for full in [false, true] {
        twin_boards(flops, full, &mut |board, game| {
            for at in [1, 3, 6, 14] {
                let what = format!("{board}, {}, iteration {}", if full { "written out" } else { "reduced" }, at + 1);
                let mut g = game(at);
                let before = game(at);
                step(&mut g).unwrap();
                let now = sums_now(&g);
                let flop = board != TURN2 && at > 1;
                shares[usize::from(full)].1 += if flop { now.codes.len() } else { 0 };
                let still: Vec<Way> = fit.iter().copied().filter(|&w| sums_again(&before, w, &mut div) == now).collect();
                if !still.is_empty() {
                    fit = still;
                    continue;
                }
                let (way, best) = ways().into_iter().map(|w| (w, sums_again(&before, w, &mut div))).min_by_key(|(_, c)| c.off(&now)).unwrap();
                shares[usize::from(full)].0 += if flop { now.off(&best) } else { 0 };
                second += if at == 1 { now.off(&best) } else { 0 };
                far = far.max(now.far(&best));
                wrong.push(format!("{what}: {}; the nearest way {way:?}", now.against(&best)));
                eprintln!("{}", wrong.last().unwrap());
                if let Some(dir) = theta_runtime::environment::CODES_DUMP.get() {
                    let mut out: Vec<u8> = now.codes.iter().flat_map(|c| c.to_le_bytes()).collect();
                    out.extend(now.rows.iter().flat_map(|r| r.1.to_le_bytes()));
                    out.extend(div.known.iter().flat_map(|(k, q)| [k.0, k.1, q.to_bits()]).flat_map(u32::to_le_bytes));
                    std::fs::write(dir.join(format!("{}.bin", what.replace([' ', ','], "_"))), out).unwrap();
                }
            }
        });
    }
    let [reduced, full] = shares.map(|(off, all)| if all > 0 { off as f64 / all as f64 } else { 0.0 });
    if !wrong.is_empty() && div.inexact > 0 && second == 0 && far <= 1 && reduced <= full + MARGIN {
        println!(
            "16-bit strategy sums on this device: it divides inexactly ({} of {} quotients) and fits no way; exact at iteration 2, codes at most one off, {:.1} % of the reduced flops' and {:.1} % of the written-out ones'",
            div.inexact,
            div.known.len(),
            100.0 * reduced,
            100.0 * full
        );
        return;
    }
    assert!(wrong.is_empty(), "codes that are not the CPU's, however the sum is added up:\n{}", wrong.join("\n"));
    println!("16-bit strategy sums on this device: every code is the CPU's, reduced and written out, done as {:?} ({} ways fit)", fit[0], fit.len());
}

/// On that card 14.7 % of the reduced flops' codes and 14.6 % of the written-out ones differ over iterations 4, 7 and 15. Whole rows are rounded again or not, some 250 and 400 rows a time, so either share moves by about half a point by chance; three
/// points are several times that. One turn has 8 rows: 17.7 against 25.1 %, 22.9 against 15.7 %: no share is asked of it.
const MARGIN: f64 = 0.03;
/// The sums made again by hand are the CPU's own on the reduced tree and the full one; with a product fused they are not, and no code moves by more than one: the test above can tell the ways apart.
#[test]
fn sums_made_again_are_the_cpus() {
    let mut exact = exact_division;
    let mut div = Division::new(&mut exact);
    let mut fused = [0usize; 4];
    let others = [Way { sum: Sum::FusedDecay, ..CPU }, Way { sum: Sum::FusedPlay, ..CPU }, Way { fused_denominator: true, ..CPU }, Way { fused_code: true, ..CPU }];
    for full in [false, true] {
        twin_boards(true, full, &mut |board, game| {
            for at in [1, 3, 6, 14] {
                let mut g = game(at);
                let made = sums_again(&g, CPU, &mut div);
                let ways = others.map(|w| sums_again(&g, w, &mut div));
                g.iterate();
                let now = sums_now(&g);
                assert!(made == now, "{board}, full {full}, iteration {}: {}", at + 1, made.against(&now));
                for (n, v) in fused.iter_mut().zip(&ways) {
                    assert!(now.codes.len() == v.codes.len() && now.codes.iter().zip(&v.codes).all(|(a, b)| a.abs_diff(*b) <= 1));
                    *n += v.off(&now);
                }
                assert!(at > 1 || ways[..3].iter().all(|v| v.off(&now) == 0), "{board}: the sums of iteration 2 are exact");
            }
        });
    }
    eprintln!("codes that differ, by way: {fused:?}");
    assert!(fused[..3].iter().all(|&n| n > 1000) && fused[3] > 50, "{fused:?}");
}

/// A device that divides a last bit off, as Vulkan allows, gives other codes, and the same as the CPU with its quotients: such a device passes, and rounding at the second twin's place does not.
#[test]
fn a_device_that_divides_otherwise_is_judged_by_its_own_quotients() {
    let mut near = |a: &[f32], b: &[f32]| -> Vec<f32> { a.iter().zip(b).map(|(a, b)| a * (1.0 / b)).collect() };
    let way = Way { sum: Sum::FusedDecay, fused_code: true, ..CPU };
    let mut off = 0;
    for tampered in [false, true] {
        let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut its = near;
            sixteen_bit_codes_are_the_cpus(false, &mut near, &mut |g| {
                let again = sums_again(g, way, &mut Division::new(&mut its));
                g.iterate();
                off += again.off(&sums_now(g));
                put(g, &again, tampered);
                Ok(())
            })
        }));
        match said {
            Ok(()) => assert!(!tampered, "a moved code went unnoticed"),
            Err(e) => assert!(tampered && e.downcast::<String>().unwrap().contains("however the sum is added up")),
        }
    }
    assert!(off > 0, "this division moves no code: the test shows nothing");
}

/// A device whose solver divides otherwise than it says when asked (NVIDIA's Vulkan) passes by the looser rule, and only while iteration 2 is exact, no code is two off and the reduced tree has no more
/// other codes than the full one; a device that says it divides exactly never does.
#[test]
fn a_device_that_fits_no_way_is_held_to_the_looser_rule() {
    let reciprocal = |a: &[f32], b: &[f32]| -> Vec<f32> { a.iter().zip(b).map(|(a, b)| a * (1.0 / b)).collect() };
    // (Another last bit in the solver's kernel, from iteration 4 on.)
    let otherwise = |a: &[f32], b: &[f32]| -> Vec<f32> { a.iter().zip(b).map(|(a, b)| if a.to_bits() & 1 == 0 { a / b } else { a * (1.0 / b) }).collect() };
    #[derive(PartialEq, Debug)]
    enum Fault {
        None,
        SaysExact,
        Second,
        TwoOff,
        MoreOnTheReduced,
    }
    for fault in [Fault::None, Fault::SaysExact, Fault::Second, Fault::TwoOff, Fault::MoreOnTheReduced] {
        let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut asked = |a: &[f32], b: &[f32]| if fault == Fault::SaysExact { exact_division(a, b) } else { reciprocal(a, b) };
            sixteen_bit_codes_are_the_cpus(true, &mut asked, &mut |g| {
                let second = g.iteration == 1;
                let mut its = |a: &[f32], b: &[f32]| if second { reciprocal(a, b) } else { otherwise(a, b) };
                let mut c = sums_again(g, CPU, &mut Division::new(&mut its));
                let by = |c: &mut Codes, every: usize, n: u16| c.codes.iter_mut().step_by(every).for_each(|x| *x = if *x > 9 { *x - n } else { *x + n });
                match fault {
                    Fault::Second if second => by(&mut c, 5000, 1),
                    Fault::TwoOff if !second => by(&mut c, 5000, 2),
                    Fault::MoreOnTheReduced if !second && g.is_isomorphic() => by(&mut c, 7, 1),
                    _ => {}
                }
                g.iterate();
                put(g, &c, false);
                Ok(())
            })
        }));
        assert_eq!(said.is_ok(), fault == Fault::None, "{fault:?}");
    }
}

/// `c` into `g`'s rows; `tampered`: one code of the first row moved by one.
fn put(g: &mut Game, c: &Codes, tampered: bool) {
    fn go(n: &mut Node, p: usize, at: &mut (usize, usize), c: &Codes) {
        match n {
            Node::Action(a) if a.board.len() < 5 => {
                if a.player == p {
                    let pk = a.packed.as_deref_mut().unwrap();
                    let n = pk.strat.len();
                    pk.strat.copy_from_slice(&c.codes[at.0..at.0 + n]);
                    pk.strat_scale = c.rows[at.1].1;
                    *at = (at.0 + n, at.1 + 1);
                }
                a.children.iter_mut().for_each(|x| go(x, p, at, c));
            }
            Node::Chance(x) => x.children_mut().iter_mut().for_each(|x| go(x, p, at, c)),
            _ => {}
        }
    }
    let mut c = c.clone();
    if tampered {
        c.codes[0] ^= 1;
    }
    let mut at = (0, 0);
    (0..2).for_each(|p| go(&mut g.root, p, &mut at, &c));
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
