//! Fingerprints of random postflop solves, to compare two builds, or the phases on and off (`kernel::phases`), bit for
//! bit (results/cpu_speed_2026-12-23/REVIEW.md; `tests/river_phases.rs` runs the same spots in one process):
//!
//!   phase_bits FIRST LAST > a.txt        THETA_RIVER_PHASES=0 phase_bits FIRST LAST > b.txt        diff a.txt b.txt
//!
//! Seed `s` picks the players (2, 3, now and then 4), the board (river, turn, a small flop; paired, monotone and playing
//! boards), ranges (one hand, narrow, wide, uneven weights), menus, storage (f32, 16-bit, compact, low memory),
//! variant, pruning, rake, ICM, bunching weights, suit isomorphism, nodelocks set before and in the middle of the solve
//! (some leave a line without any reach), 1 to 4 threads, a warm start and a save read back. The hash takes every
//! decision's sums and regrets, every hand's EV, the best-response gains and the check's numbers, several times during the solve.
//! The pot is dead money at the root (no ante or blind is modelled).

use theta_runtime::error::Error;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use theta_cards::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::combo_index;
use theta_postflop::kernel::{CfrVariant, KernelOptions, Pruning};
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::{save as msave, tree as mt, Game as Game3};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_compact, build_without_sums, Node, StreetSizes, TreeConfig};
use theta_postflop::warm::{transfer, WarmOptions};
use theta_postflop::Game;

type H = std::collections::hash_map::DefaultHasher;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<'a, T: ?Sized>(&mut self, v: &[&'a T]) -> &'a T {
        v[self.below(v.len())]
    }
}

fn f32s(v: &[f32], h: &mut H) {
    v.iter().for_each(|x| x.to_bits().hash(h));
}

fn f64s(v: &[f64], h: &mut H) {
    v.iter().for_each(|x| x.to_bits().hash(h));
}

/// `cards` different cards: random, or (one time in three) few ranks, or few suits, so that pairs, flushes and
/// playing boards come up.
fn board(r: &mut Rng, cards: usize) -> Vec<u8> {
    const PLAYS: [[u8; 5]; 4] = [
        [32, 36, 40, 44, 48],
        [48, 49, 50, 51, 44],
        [16, 21, 26, 31, 32],
        [0, 1, 44, 45, 50],
    ];
    let how = r.below(8);
    if how == 0 {
        return PLAYS[r.below(4)][..cards].to_vec();
    }
    let mut b: Vec<u8> = vec![];
    while b.len() < cards {
        let c = match how {
            1 | 2 => 4 * (3 + 2 * r.below(3)) + r.below(4),
            3 | 4 => 4 * r.below(13) + r.below(2),
            _ => r.below(52),
        } as u8;
        if !b.contains(&c) {
            b.push(c);
        }
    }
    b
}

/// Weights of the 1326 combos: one hand, a few combos, a class-wise range of `share` of the hands (suit-symmetric), or single
/// combos with uneven weights.
fn range(r: &mut Rng, board: &[u8], small: bool) -> Range {
    let mut w = Range::parse("AA").unwrap();
    w.0.iter_mut().for_each(|x| *x = 0.0);
    let free: Vec<u8> = (0..52).filter(|c| !board.contains(c)).collect();
    let how = r.below(10);
    let share = if small { 0.06 } else { 0.05 + 0.6 * r.unit() };
    if how < 3 {
        for _ in 0..[1, 2, 9][how] {
            let a = r.below(free.len());
            let b = (a + 1 + r.below(free.len() - 1)) % free.len();
            w.0[combo_index(free[a], free[b])] = 0.1 + 0.9 * r.unit() as f32;
        }
        return w;
    }
    let mut class = std::collections::HashMap::new();
    for a in 0..52u8 {
        for b in 0..a {
            let x = if how < 7 {
                *class
                    .entry((a / 4, b / 4, a % 4 == b % 4))
                    .or_insert_with(|| {
                        if r.chance(share) {
                            [1.0, 1.0, 0.35][r.below(3)]
                        } else {
                            0.0
                        }
                    })
            } else if r.chance(share) {
                r.unit() as f32
            } else {
                0.0
            };
            w.0[combo_index(a, b)] = x;
        }
    }
    if !w.0.iter().any(|&x| x > 0.0) {
        w.0[combo_index(free[0], free[5])] = 1.0;
    }
    w
}

fn hash2(n: &Node, h: &mut H) {
    match n {
        Node::Action(a) => {
            f32s(&a.regrets, h);
            f32s(&a.sums(), h);
            a.children.iter().for_each(|c| hash2(c, h));
        }
        Node::Chance(c) => c.children_iter().for_each(|(_, c)| c.with(|n| hash2(n, h))),
        _ => {}
    }
}

fn state2(g: &Game, h: &mut H) {
    hash2(&g.root, h);
    let e = g.exploitability_fast();
    f64s(&[e.0, e.1[0], e.1[1]], h);
    f64s(&g.exploitability_per_player(), h);
    f64s(&g.ev_fast(), h);
    (0..2).for_each(|p| f64s(&g.hand_evs_fast(p), h));
}

/// A nodelock at the root or one action below it: random rows, or a pure action (the others' lines go unreached), for
/// some hands or for all of them.
fn lock2(g: &mut Game, r: &mut Rng, h: &mut H) -> String {
    let mut path = "r:0".to_string();
    if r.chance(0.5) {
        let kids = g.children_at("r:0").unwrap_or_default();
        if !kids.is_empty() {
            let next = format!("r:0:{}", kids[r.below(kids.len())]);
            if g.strategy_at(&next).is_ok() {
                path = next;
            }
        }
    }
    let Ok((p, st)) = g.strategy_at(&path) else {
        return "no decision".into();
    };
    let n = g.t.hands[p].len();
    let acts = st.len() / n;
    let pure = r.chance(0.6).then(|| r.below(acts));
    let row: Vec<f32> = (0..st.len())
        .map(|i| {
            pure.map_or_else(
                || 0.05 + r.unit() as f32,
                |a| if i / n == a { 1.0 } else { 0.0 },
            )
        })
        .collect();
    let mask: Option<Vec<bool>> = r
        .chance(0.5)
        .then(|| (0..n).map(|_| r.chance(0.6)).collect());
    let done = g.lock_strategy(&path, &row, mask.as_deref());
    format!("{done:?}").hash(h);
    if done.is_ok() {
        format!("lock {path} pure {pure:?} part {}", mask.is_some())
    } else {
        "lock refused".into()
    }
}

fn two(r: &mut Rng) -> (String, u64) {
    let cards = [5, 5, 5, 5, 4, 4, 4, 3][r.below(8)];
    let bd = board(r, cards);
    let small = cards == 3;
    let ranges = [range(r, &bd, small), range(r, &bd, small)];
    let (pot, stack) = [
        (100.0, 250.0),
        (60.0, 90.0),
        (37.0, 500.0),
        (200.0, 110.0),
        (1000.0, 2000.0),
    ][r.below(5)];
    let mut cfg = TreeConfig {
        board: bd.clone(),
        pot,
        eff_stack: stack,
        cap: 1 + r.below(if cards == 5 { 4 } else { 2 }) as u32,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            let bets: &[f64] = if small {
                &[75.0]
            } else {
                r.pick(&[
                    &[50.0][..],
                    &[33.0, 100.0],
                    &[75.0],
                    &[25.0, 60.0, 150.0],
                    &[],
                ])
            };
            cfg.sizes[p][st] = StreetSizes {
                bet: bets.to_vec(),
                raise: if small {
                    vec![]
                } else {
                    r.pick(&[&[][..], &[60.0], &[100.0]]).to_vec()
                },
                reraise: vec![],
                donk: r.chance(0.2).then(|| vec![25.0]),
                allin: r.chance(0.6),
            };
        }
    }
    let storage = ["f32", "f32", "16bit", "16bit", "compact", "li"][r.below(6)];
    let iso = r.chance(0.6);
    let make = || {
        Game::with_options(
            cfg.clone(),
            [&ranges[0], &ranges[1]],
            BuildOptions {
                compressed: storage == "16bit",
                isomorphic: iso,
            },
        )
    };
    let mut text = format!(
        "2 players {bd:?} {pot}/{stack} {storage} iso {iso} cap {}",
        cfg.cap
    );
    let mut h = H::new();
    let build = || match storage {
        "li" => build_without_sums(make),
        "compact" => build_compact(make),
        _ => make(),
    };
    let mut g = match build() {
        Ok(g) => g,
        Err(e) => {
            e.to_string().hash(&mut h);
            return (format!("{text}: {e}"), h.finish());
        }
    };
    let variant = if r.chance(0.35) {
        CfrVariant::Dcfr
    } else {
        let all: Vec<CfrVariant> = theta_postflop::support::variants(theta_postflop::support::Solver::Cpu).collect();
        all[r.below(all.len())]
    };
    let prune = r.chance(0.2).then(|| Pruning {
        warmup: 2,
        revisit: 3,
        ..Default::default()
    });
    let last = matches!(storage, "li" | "compact");
    let variant = if last && variant.predictive() {
        CfrVariant::DcfrPlus
    } else {
        variant
    };
    let variant = if storage == "16bit" && variant.last_iterate_only() {
        CfrVariant::Dcfr
    } else {
        variant
    };
    let opts = KernelOptions {
        variant,
        prune,
        last_iterate: last,
    };
    text += &format!(" {} prune {}", variant.name(), prune.is_some());
    g.set_kernel_options(opts);
    if r.chance(0.4) {
        g.rake_fraction = 0.05;
        g.rake_cap = if r.chance(0.5) { 1e9 } else { pot * 0.06 };
        g.rake_folds = r.chance(0.5);
        text += " rake";
    }
    if r.chance(0.35) {
        format!(
            "{:?}",
            g.set_icm(
                [stack * 1.4, stack],
                &[stack * 0.7, stack * 2.0],
                &[50.0, 30.0, 20.0]
            )
        )
        .hash(&mut h);
        text += " icm";
    }
    if r.chance(0.15) {
        let folded = [Range::parse("22-77,A2o-A8o,K9o,QTo,J9s").unwrap()];
        let method = if r.chance(0.5) {
            BunchingMethod::Separable
        } else {
            BunchingMethod::Marginal
        };
        let done = Bunching::new(&folded, &bd[..3], method).map_err(theta_runtime::error::Error::from).and_then(|b| g.set_bunching(&b));
        format!("{done:?}").hash(&mut h);
        text += if done.is_ok() {
            " bunching"
        } else {
            " bunching refused"
        };
    }
    let lockable = storage == "f32";
    if lockable && r.chance(0.4) {
        text += &format!(" [{}]", lock2(&mut g, r, &mut h));
    }
    let its = if small { 3 } else { 6 };
    (0..its).for_each(|_| g.iterate());
    state2(&g, &mut h);
    if lockable && r.chance(0.4) {
        text += &format!(" [then {}]", lock2(&mut g, r, &mut h));
        (0..its).for_each(|_| g.iterate());
        if r.chance(0.5) {
            format!("{:?}", g.unlock_strategy("r:0")).hash(&mut h);
        }
    }
    (0..its).for_each(|_| g.iterate());
    state2(&g, &mut h);
    if r.chance(0.2) {
        let mut buf = std::io::Cursor::new(vec![]);
        let saved = theta_postflop::save::save(&g, "{}", &mut buf, Default::default());
        format!("{saved:?}").hash(&mut h);
        if saved.is_ok() {
            if let Ok(mut b) = build() {
                b.set_kernel_options(opts);
                buf.set_position(0);
                let back = theta_postflop::save::install(&mut b, &mut buf).is_ok();
                back.hash(&mut h);
                b.iterate();
                state2(&b, &mut h);
                text += &format!(" saved {back}");
            }
        }
    }
    if r.chance(0.2) {
        if let Ok(mut b) = build() {
            b.set_kernel_options(opts);
            let warm = transfer(&mut g, &mut b, &WarmOptions::default()).is_ok();
            warm.hash(&mut h);
            (0..3).for_each(|_| b.iterate());
            state2(&b, &mut h);
            text += &format!(" warm {warm}");
        }
    }
    if storage == "f32" && r.chance(0.3) {
        // Incentives at the root (the least-exploitable frequency fit's).
        let len = g
            .strategy_at("r:0")
            .map_or(0, |(p, st)| st.len() / g.t.hands[p].len());
        let bonus: Vec<f32> = (0..len).map(|_| (r.unit() * pot * 0.1) as f32).collect();
        let done = g.set_incentives("r:0", Some(bonus));
        format!("{done:?}").hash(&mut h);
        (0..3).for_each(|_| g.iterate());
        state2(&g, &mut h);
        text += &format!(" incentives {}", done.is_ok());
    }
    (text, h.finish())
}

struct ChipEv;
struct Icm([f64; 2], [f64; 4]);

fn chips(end: &HandEnd) -> Vec<f64> {
    end.stacks
        .iter()
        .map(|&s| s as f64 / mt::UNIT as f64)
        .collect()
}

impl EndValue for ChipEv {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(chips(end))
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

impl Icm {
    /// Malmuth-Harville.
    fn equity(&self, stacks: &[f64], who: usize, place: usize) -> f64 {
        if place >= self.1.len() || stacks[who] <= 0.0 {
            return 0.0;
        }
        let total: f64 = stacks.iter().sum();
        let mut v = stacks[who] / total * self.1[place];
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
        stacks.extend(self.0);
        Ok((0..end.stacks.len())
            .map(|p| self.equity(&stacks, p, 0))
            .collect())
    }
    fn chip_ev(&self) -> bool {
        false
    }
}

fn hash3(n: &mt::Node, h: &mut H) {
    match n {
        mt::Node::Action(a) => {
            f32s(&a.regrets, h);
            f32s(&a.strat_sum, h);
            if let Some(p) = a.packed.as_ref() {
                p.regrets.hash(h);
                p.strat.hash(h);
                f32s(&[p.rscale / 32767.0, p.sscale / 65535.0], h);
            }
            a.children.iter().for_each(|c| hash3(c, h));
        }
        mt::Node::Chance(c) => c.children.iter().for_each(|c| hash3(c, h)),
        mt::Node::Terminal(_) => {}
    }
}

fn state3(g: &Game3, h: &mut H) {
    hash3(&g.root, h);
    let now = g.gains();
    f64s(&now.ev, h);
    f64s(&now.gain, h);
    now.root.iter().for_each(|v| f32s(v, h));
    f64s(&g.best_response(), h);
}

/// A lock of the root decision: a pure action (the other lines go unreached) or random rows. On a reduced tree, which takes no lock that
/// tells suit twins apart, every hand of the same two ranks gets the row drawn for the first of them.
fn lock3(g: &mut Game3, r: &mut Rng) -> String {
    let (player, acts) = match &g.root {
        mt::Node::Action(a) => (a.player, a.actions.len()),
        _ => return "no decision".into(),
    };
    let pure = r.chance(0.6).then(|| r.below(acts));
    let mut st: Vec<Vec<f32>> = (0..acts)
        .map(|a| {
            (0..1326)
                .map(|_| {
                    pure.map_or_else(
                        || 0.05 + r.unit() as f32,
                        |p| if a == p { 1.0 } else { 0.0 },
                    )
                })
                .collect()
        })
        .collect();
    let all = r.chance(0.5);
    let mut mask: Vec<bool> = (0..1326).map(|_| all || r.chance(0.6)).collect();
    if g.is_reduced() {
        let mut first = std::collections::HashMap::new();
        for (a, b) in (0..52).flat_map(|b| (0..b).map(move |a| (a, b))) {
            let c = combo_index(a, b);
            let from = *first.entry((a >> 2, b >> 2)).or_insert(c);
            mask[c] = mask[from];
            st.iter_mut().for_each(|row| row[c] = row[from]);
        }
    }
    g.lock("", player, &st, &mask).unwrap();
    format!("lock pure {pure:?} all {all}")
}

fn three(r: &mut Rng, n: usize) -> (String, u64) {
    let u = |x: f64| (x * mt::UNIT as f64).round() as i64;
    let cards = if n == 4 {
        5
    } else {
        [5, 5, 5, 4, 4, 4, 3][r.below(7)]
    };
    let bd = board(r, cards);
    let small = cards < 5 || n == 4;
    let iso = r.chance(0.4);
    let mut ranges: Vec<Range> = (0..n).map(|_| range(r, &bd, small)).collect();
    if iso {
        // The builder takes the caller's word that the ranges allow the swaps: suit-symmetric ones.
        for (p, x) in ranges.iter_mut().enumerate() {
            *x = Range::parse(
                [
                    "99-66,AJs,KTs,QJo,A5s,87s",
                    "AA,AK,TT,KQs,98s,65s",
                    "KK,88,AQ,JTs,T9s,44",
                    "QQ,55",
                ][p],
            )
            .unwrap();
        }
    }
    let icm = n >= 3 && r.chance(0.45);
    let behind: Vec<i64> = (0..n)
        .map(|_| {
            if r.chance(0.5) {
                u(20.0)
            } else {
                u(8.0 + (40.0 * r.unit()).round())
            }
        })
        .collect();
    let menu = |r: &mut Rng| StreetSizes {
        bet: if cards == 3 {
            vec![50.0]
        } else {
            r.pick(&[&[50.0][..], &[33.0, 100.0], &[75.0]]).to_vec()
        },
        raise: vec![],
        allin: cards != 3 && r.chance(0.7),
        ..Default::default()
    };
    let menus = (0..n).map(|_| [menu(r), menu(r), menu(r)]).collect();
    let cfg = mt::TreeConfig {
        board: bd.clone(),
        pot: u(9.0),
        stacks: behind.clone(),
        menus,
        cap: if cards == 5 && n == 3 {
            1 + r.below(2) as u32
        } else {
            1
        },
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: mt::Caps::default(),
        round_to: u(0.1),
        chip: mt::UNIT,
        sit_out: vec![false; n],
        iso_swaps: [iso; 6],
    };
    let value: Arc<dyn EndValue> = if icm {
        Arc::new(Icm([20.0, 45.0], [40.0, 30.0, 20.0, 10.0]))
    } else {
        Arc::new(ChipEv)
    };
    let rake = r.chance(0.3).then(|| RakeRule {
        fraction: 0.05,
        cap: if r.chance(0.5) { u(1.0) } else { i64::MAX / 4 },
    });
    let raked = rake.is_some();
    let pay = PayoffModel {
        value,
        seat: (0..n).collect(),
        behind,
        pot: u(9.0),
        before: Default::default(),
        rake,
        baseline: vec![0.0; n],
    };
    let packed = r.chance(0.5);
    let kind = if r.chance(0.12) && cards == 5 {
        Kind::General
    } else {
        Kind::Fast
    };
    let weights: Vec<Vec<f32>> = ranges.iter().map(|x| x.0.to_vec()).collect();
    let make = || {
        Game3::new_with(cfg.clone(), &weights, &pay, kind, 1 << 32, Some(packed)).map(|mut g| {
            // (Which ends are counted by pairs hangs on the way the tree is walked, and the last digits on that.)
            g.ctx.pairs = false;
            g
        })
    };
    let mut text =
        format!("{n} players {bd:?} icm {icm} rake {raked} 16-bit {packed} iso {iso} {kind:?}");
    let mut h = H::new();
    let mut g = match make() {
        Ok(g) => g,
        Err(e) => {
            e.to_string().hash(&mut h);
            return (format!("{text}: {e}"), h.finish());
        }
    };
    const ALGS: [CfrVariant; 10] = [
        CfrVariant::Dcfr,
        CfrVariant::DcfrPf,
        CfrVariant::CfrPlus,
        CfrVariant::Linear,
        CfrVariant::Vanilla,
        CfrVariant::PcfrPlus,
        CfrVariant::DcfrPlus,
        CfrVariant::SapcfrPlus,
        CfrVariant::ApcfrPlus,
        CfrVariant::ApdcfrPlus,
    ];
    g.algorithm = if r.chance(0.4) {
        CfrVariant::Dcfr
    } else {
        ALGS[r.below(10)]
    };
    text += &format!(" {:?}", g.algorithm);
    if r.chance(0.15) {
        g.set_last_iterate();
        text += " last iterate";
    }
    if r.chance(0.15) {
        // (Weights that tell suits apart: refused, and the game as it was, where suits are reduced.)
        let rho = |dead: u64| 1.0 + 0.01 * (dead % 97) as f64 / 97.0 + 0.02 * dead.count_ones() as f64;
        if g.set_bunching(2, &rho).is_ok() {
            text += " bunching";
        }
    }
    if r.chance(0.35) {
        text += &format!(" [{}]", lock3(&mut g, r));
    }
    let its = if cards == 5 { 3 } else { 2 };
    (0..its).for_each(|_| g.iterate());
    state3(&g, &mut h);
    if r.chance(0.35) {
        text += &format!(" [then {}]", lock3(&mut g, r));
        (0..its).for_each(|_| g.iterate());
        g.unlock("").unwrap();
    }
    (0..its).for_each(|_| g.iterate());
    state3(&g, &mut h);
    if r.chance(0.2) {
        let mut buf = std::io::Cursor::new(vec![]);
        let saved = msave::save(&g, &serde_json::json!({}), &mut buf, Default::default());
        format!("{saved:?}").hash(&mut h);
        if let (Ok(()), Ok(mut b)) = (saved, make()) {
            buf.set_position(0);
            let back = msave::install(&mut b, &mut buf).is_ok();
            back.hash(&mut h);
            b.iterate();
            state3(&b, &mut h);
            text += &format!(" saved {back}");
        }
    }
    (text, h.finish())
}

/// The spot of `seed` in words, and the hash of its solve.
pub fn fingerprint(seed: u64) -> (String, u64) {
    let mut r = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
    let threads = 1 + r.below(4);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .unwrap();
    let (text, bits) = pool.install(|| match r.below(20) {
        0..=10 => two(&mut r),
        11..=18 => three(&mut r, 3),
        _ => three(&mut r, 4),
    });
    (format!("{text}, {threads} threads"), bits)
}

#[allow(dead_code)] // the test takes this file as a module
fn main() {
    let a: Vec<u64> = std::env::args()
        .skip(1)
        .map(|x| x.parse().expect("phase_bits FIRST LAST"))
        .collect();
    let [first, last] = a[..] else {
        panic!("phase_bits FIRST LAST")
    };
    for seed in first..=last {
        let line = std::panic::catch_unwind(|| fingerprint(seed)).map_or_else(
            |e| format!("panic {}", e.downcast_ref::<String>().map_or("?", |s| s)),
            |(t, b)| format!("{b:016x} {t}"),
        );
        println!("{seed} {line}");
    }
}
