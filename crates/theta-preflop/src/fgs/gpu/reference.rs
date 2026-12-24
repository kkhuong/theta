//! The independent review's checks of FGS's kernels (2026-12-24): a small reference written from the definition of a push/fold
//! hand with one pusher, one caller and one overcaller, not from [`ThresholdSolver`]'s code; hands with arbitrary end
//! equities and forced thresholds; whole trees over random setups.

use super::tests::{CppShim, Stand};
use super::*;

/// A small generator of repeatable numbers.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 11) % n
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// How the end equities of a hand are drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    /// Anything from 0 to 100: no two candidates of a search are equal.
    Spread,
    /// 0, 1 or 2: flat prizes; many candidates tie, exactly or but for rounding.
    Flat,
    /// Most numbers 0 (players who have nothing left to win).
    Sparse,
    /// [`Style::Spread`] in another unit of money.
    Times(f64),
}

/// The end equities of a made-up hand and its forced thresholds, the same for the same seed.
fn made_up(n: usize, style: Style, seed: u64, forced: bool) -> ThresholdSolver<'static> {
    let mut d = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut number = |_: usize| match style {
        Style::Spread => 100.0 * d.unit(),
        Style::Flat => d.below(3) as f64,
        Style::Sparse => {
            if d.below(4) == 0 {
                50.0 * d.unit()
            } else {
                0.0
            }
        }
        Style::Times(unit) => unit * (100.0 * d.unit()),
    };
    let mut end = EndEquities::new(n);
    for set in all_in_sets(n) {
        let outcomes = [1, 3, 13][set.len() - 1];
        for x in end.add(&set, outcomes) {
            *x = number(0);
        }
    }
    let bb = 200_000i64;
    let setup = HandSetup::new(vec![20 * bb; n], bb, bb / 2, 0);
    let mut s = ThresholdSolver::new(&setup, end, tables(Compat::Fixed).unwrap());
    if forced {
        for i in 0..n {
            // A seat with nothing left pushes everything.
            if i < n - 1 && d.below(5) == 0 {
                s.push[i] = ALL;
                s.push_avg[i] = ALL as f32;
                s.push_fixed[i] = true;
            }
            for j in i + 1..n {
                if d.below(5) == 0 {
                    s.fix_call(i, j, [0, 168, d.below(169) as i32][d.below(3) as usize]);
                }
                for k in j + 1..n {
                    if d.below(5) == 0 {
                        s.fix_over(i, j, k, [0, 168][d.below(2) as usize]);
                    }
                }
            }
        }
    }
    s
}

/// The definition: thresholds, and what every player has when seat `i` pushes the top `push[i] + 1` classes if everyone before it
/// folded, seat `j` calls that push with the top `call[(i, j)] + 1`, and seat `k` after `j` overcalls with the top
/// `over[(i, j, k)] + 1`; no further calls.
struct Hand<'a> {
    n: usize,
    t: &'a Tables,
    end: &'a EndEquities,
    push: Vec<i32>,
    call: HashMap<(usize, usize), i32>,
    over: HashMap<(usize, usize, usize), i32>,
}

impl Hand<'_> {
    /// P(tie), P(i wins), P(j wins) and P(both are in), for the ranges `a` and `b`.
    fn pair(&self, a: i32, b: i32) -> [f64; 4] {
        let (x, y) = (a.max(b) as usize, a.min(b) as usize);
        let r = &self.t.pair.data[PairTable::index(x, y)..][..4];
        if a >= b {
            [r[0], r[1], r[2], r[3]]
        } else {
            [r[0], r[2], r[1], r[3]]
        }
    }

    /// Nobody has pushed yet; it is seat `s`'s turn.
    fn first_in(&self, player: usize, s: usize) -> f64 {
        if s == self.n - 1 {
            return self.end.one(s).player(player)[0];
        }
        let p = self.t.pair.cumulative[self.push[s] as usize];
        p * self.pushed(player, s, s + 1) + (1.0 - p) * self.first_in(player, s + 1)
    }

    /// Seat `i` pushed; it is seat `j`'s turn.
    fn pushed(&self, player: usize, i: usize, j: usize) -> f64 {
        if j == self.n {
            return self.end.one(i).player(player)[0];
        }
        let q = self.pair(self.push[i], self.call[&(i, j)])[3]
            / self.t.pair.cumulative[self.push[i] as usize];
        q * self.called(player, i, j, j + 1) + (1.0 - q) * self.pushed(player, i, j + 1)
    }

    /// Seat `j` called seat `i`; it is seat `k`'s turn.
    fn called(&self, player: usize, i: usize, j: usize, k: usize) -> f64 {
        let (a, b) = (self.push[i], self.call[&(i, j)]);
        let p = self.pair(a, b);
        if k == self.n {
            let e = self.end.two(i, j - i - 1).player(player);
            return (0..3).map(|o| p[o] / p[3] * e[o]).sum();
        }
        let ([x, y, z], map) =
            preflop3::sorted(a as usize, b as usize, self.over[&(i, j, k)] as usize);
        let r = &self.t.triple.data[TripleTable::index(x, y, z)..][..14];
        let e = self.end.three(i, j - i - 1, k - j - 1).player(player);
        let q = r[13] / p[3];
        let shown: f64 = if r[13] > 0.0 {
            (0..13).map(|o| r[map[o]] / r[13] * e[o]).sum()
        } else {
            0.0
        };
        q * shown + (1.0 - q) * self.called(player, i, j, k + 1)
    }
}

/// The best threshold near `now`: down from it, then up, as long as within `window` of the best so far (or of `now`).
fn best(now: i32, window: i32, follow: bool, value: &mut dyn FnMut(i32) -> f64) -> i32 {
    let (mut best, mut top) = (now, 0.0);
    let reach = |best: i32| if follow { best } else { now };
    let mut t = now;
    while t >= 0 && t >= reach(best) - window {
        let v = value(t);
        if v > top {
            (best, top) = (t, v);
        }
        t -= 1;
    }
    t = now + 1;
    while t <= 168 && t < reach(best) + window {
        let v = value(t);
        if v > top {
            (best, top) = (t, v);
        }
        t += 1;
    }
    best
}

/// Every player's value after `count` rounds of simultaneous best responses averaged into the thresholds.
fn defined(s: &ThresholdSolver, count: usize) -> Vec<f64> {
    let n = s.n;
    let mut h = Hand {
        n,
        t: s.tables,
        end: &s.end,
        push: s.push.clone(),
        call: HashMap::new(),
        over: HashMap::new(),
    };
    for i in 0..n {
        for j in i + 1..n {
            h.call.insert((i, j), s.call[i][j - i - 1]);
            for k in j + 1..n {
                h.over.insert((i, j, k), s.over[i][j - i - 1][k - j - 1]);
            }
        }
    }
    let float = |x: &i32| *x as f32;
    let mut push_avg: Vec<f32> = h.push.iter().map(float).collect();
    let mut call_avg: HashMap<_, f32> = h.call.iter().map(|(k, v)| (*k, float(v))).collect();
    let mut over_avg: HashMap<_, f32> = h.over.iter().map(|(k, v)| (*k, float(v))).collect();
    let mut damping = 1.0f32;
    for round in 0..count as i32 {
        damping = (damping as f64 + 0.11f32 as f64 * jmath::ln((round + 10) as f64)) as f32;
        let step = 1.0 / damping;
        let width = |least: i32| (169 / (1 + round)).max(least);
        let mut push_new = h.push.clone();
        for (i, new) in push_new.iter_mut().enumerate().take(n - 1) {
            if s.push_fixed[i] {
                continue;
            }
            let now = h.push[i];
            *new = best(now, width(14), true, &mut |t| {
                h.push[i] = t;
                h.first_in(i, i)
            })
            .max(1);
            h.push[i] = now;
        }
        let mut call_new = h.call.clone();
        let mut over_new = h.over.clone();
        for i in 0..n {
            for j in i + 1..n {
                if !s.call_fixed[i][j - i - 1] {
                    let now = h.call[&(i, j)];
                    let b = best(now, width(8), true, &mut |t| {
                        h.call.insert((i, j), t);
                        h.pushed(j, i, j)
                    });
                    h.call.insert((i, j), now);
                    call_new.insert((i, j), b);
                }
                for k in j + 1..n {
                    if !s.over_fixed[i][j - i - 1][k - j - 1] {
                        let now = h.over[&(i, j, k)];
                        let b = best(now, width(3), false, &mut |t| {
                            h.over.insert((i, j, k), t);
                            h.called(k, i, j, k)
                        });
                        h.over.insert((i, j, k), now);
                        over_new.insert((i, j, k), b);
                    }
                }
            }
        }
        let settle = |avg: &mut f32, new: i32| -> i32 {
            *avg = new as f32 * step + *avg * (1.0 - step);
            (*avg + 0.5).floor() as i32
        };
        for i in 0..n - 1 {
            h.push[i] = settle(&mut push_avg[i], push_new[i]);
        }
        for (k, v) in &call_new {
            h.call.insert(*k, settle(call_avg.get_mut(k).unwrap(), *v));
        }
        for (k, v) in &over_new {
            h.over.insert(*k, settle(over_avg.get_mut(k).unwrap(), *v));
        }
    }
    (0..n).map(|p| h.first_in(p, 0)).collect()
}

/// The devices of this machine: the Metal source as C++, and CubeCL in both formats; whether each must give the CPU's bits.
fn devices() -> Vec<(Box<dyn Backend>, bool)> {
    let mut v: Vec<(Box<dyn Backend>, bool)> = Vec::new();
    if let Some(s) = CppShim::new() {
        v.push((Box::new(s), false));
    }
    #[cfg(feature = "gpu-cubecl")]
    for p in [Precision::F64, Precision::DoubleFloat] {
        if let Ok(b) = cubecl_backend::CubeclBackend::new(p) {
            let exact = p == Precision::F64 && b.ieee();
            v.push((Box::new(b), exact));
        }
    }
    v
}

/// `count` made-up hands packed, and the CPU's values.
fn packed(
    n: usize,
    style: Style,
    count: usize,
    iterations: usize,
) -> (Vec<f64>, Vec<Group>, Shape) {
    let shape = Shape::new(n);
    let (mut values, mut groups) = (Vec::new(), Vec::<Group>::new());
    for h in 0..count {
        let seed = (n * 1000 + h) as u64;
        let make = || made_up(n, style, seed, h % 2 == 1);
        if h % LANES as usize == 0 {
            groups.push(Group::new(&shape));
        }
        groups.last_mut().unwrap().push(&shape, &make());
        let mut s = make().with_memo();
        for _ in 0..iterations {
            s.iterate();
        }
        values.extend((0..n).map(|p| s.value(p, 0)));
    }
    (values, groups, shape)
}

/// The CPU's threshold solver against the definition.
#[test]
fn the_cpu_is_the_definition() {
    for n in 2..=6 {
        for seed in 0..4 {
            let s = made_up(n, Style::Spread, seed, seed % 2 == 1);
            let want = defined(&s, 12);
            let mut s = s.with_memo();
            for _ in 0..12 {
                s.iterate();
            }
            for (p, w) in want.iter().enumerate() {
                let gap = (s.value(p, 0) - w).abs();
                assert!(gap < 1e-10, "{n} players, seed {seed}, player {p}: {gap}");
            }
        }
    }
}

/// Every kernel on made-up hands of 2 to 10 players against the CPU, relative to the largest equity.
#[test]
fn made_up_hands_match_the_cpu() {
    for (mut device, exact) in devices() {
        for (n, count, iterations) in [
            (2, 40, 200),
            (3, 40, 50),
            (5, 33, 50),
            (7, 12, 50),
            (10, 4, 50),
        ] {
            for style in [
                Style::Spread,
                Style::Flat,
                Style::Sparse,
                Style::Times(1e-6),
                Style::Times(1e9),
            ] {
                let (want, groups, shape) = packed(n, style, count, iterations);
                let got = device
                    .run(
                        tables(Compat::Fixed).unwrap(),
                        &Batch {
                            shape: &shape,
                            groups: &groups,
                        },
                        &rounds(iterations),
                    )
                    .unwrap();
                let top = want.iter().fold(0.0f64, |a, b| a.max(*b));
                let gaps: Vec<f64> = want
                    .iter()
                    .zip(&got)
                    .map(|(a, b)| (a - b).abs() / top)
                    .collect();
                let worst = gaps.iter().fold(0.0f64, |a, b| a.max(*b));
                let off = gaps.iter().filter(|g| **g > 1e-10).count();
                eprintln!(
                    "{} {n} players {style:?}: largest gap {worst:.1e}, {off} of {} over 1e-10",
                    device.name(),
                    gaps.len()
                );
                assert!(got.iter().all(|x| !x.is_nan()) && got.len() == want.len());
                // Flat and sparse equities have candidates that tie but for rounding: another format may take another one.
                assert!(worst < 1e-12 || matches!(style, Style::Flat | Style::Sparse));
                if exact {
                    assert!(want
                        .iter()
                        .zip(&got)
                        .all(|(a, b)| a.to_bits() == b.to_bits()));
                }
            }
        }
    }
}

/// Whole trees over random tournament spots: every ante type, short and very unequal stacks, flat and satellite prizes, bounties, a
/// next level, 2 to 10 players, depths to 6. `FGS_REVIEW_TREES` / `_FIRST` / `_DEVICE`: how many, from which case, on which device.
#[test]
fn random_trees_match_the_cpu() {
    use crate::betting::AnteType;
    use crate::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};
    let bb = 200_000i64;
    let count: u64 = std::env::var("FGS_REVIEW_TREES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4);
    for k in 0..devices().len() {
        let first: u64 = std::env::var("FGS_REVIEW_FIRST")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if std::env::var("FGS_REVIEW_DEVICE").is_ok_and(|v| v != k.to_string()) {
            continue;
        }
        for case in first..first + count {
            let mut d = Dice((case + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            let (n, depth) =
                [(2, 6), (3, 3), (3, 4), (4, 2), (5, 1), (6, 1), (10, 1)][d.below(7) as usize];
            let stacks: Vec<i64> = (0..n)
                .map(|_| match d.below(6) {
                    0 => 1 + d.below(bb as u64) as i64,
                    1 => bb / 2,
                    2 => 10 * bb,
                    3 => 400 * bb,
                    _ => bb + d.below(25 * bb as u64) as i64,
                })
                .collect();
            let mut setup = HandSetup::new(stacks, bb, bb / 2, bb);
            setup.ante_type = [
                AnteType::Regular,
                AnteType::BigBlindAnteFirst,
                AnteType::BigBlindBlindFirst,
            ][d.below(3) as usize];
            if setup.ante_type == AnteType::Regular {
                setup.ante = bb / 8;
            }
            let prizes: Vec<f64> = match d.below(5) {
                0 => vec![1.0; (n - 1).max(1)],
                1 => vec![10.0, 10.0, 3.0][..n.min(3)].to_vec(),
                2 => vec![1.0],
                3 => vec![5e-7, 3e-7, 2e-7][..n.min(3)].to_vec(),
                _ => vec![5e8, 3e8, 2e8][..n.min(3)].to_vec(),
            };
            let bounty = match d.below(3) {
                0 => Some(Bounty::Knockout(0.1 * prizes[0])),
                1 => Some(Bounty::Progressive {
                    bounties: (0..n).map(|_| prizes[0] * d.unit()).collect(),
                    factor: 0.5,
                }),
                _ => None,
            };
            let next_level = (d.below(3) == 0).then_some(NextLevel {
                at_depth: 2,
                big_blind: 400_000,
                small_blind: 200_000,
                ante: 400_000,
            });
            let depth_3way = d.below(3) as usize;
            let model = EquityModel::Fgs {
                payouts: prizes.clone(),
                bounty,
                depth,
                depth_3way,
                next_level,
            };
            let ends = || -> Vec<f64> {
                Solver::new(
                    setup.clone(),
                    model.clone(),
                    3,
                    AlgorithmKind::FictitiousPlay,
                )
                .unwrap()
                .nodes
                .iter()
                .filter_map(|n| match &n.kind {
                    NodeKind::End(e) => Some(e.equity.concat()),
                    _ => None,
                })
                .flatten()
                .collect()
            };
            if Solver::new(
                setup.clone(),
                EquityModel::ChipEv { rake: None },
                3,
                AlgorithmKind::FictitiousPlay,
            )
            .is_err()
            {
                continue; // The blinds are all-in and nobody has a decision.
            }
            let (device, exact) = devices().swap_remove(k);
            let name = device.name();
            let want = ends();
            let run = std::sync::Arc::new(Run {
                test_device: Stand(Mutex::new(Some(device))),
                ..Run::new(1)
            });
            let got = with(&run, ends);
            let stats = run.stats();
            assert_eq!(stats.failed, None, "case {case}");
            let gap = want
                .iter()
                .zip(&got)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max)
                / prizes[0];
            eprintln!(
                "{name} case {case}: {n} players depth {depth} {:?} ante {}, prizes {prizes:?}: {} hands, gap {gap:.1e}",
                setup.ante_type, setup.ante, stats.hands
            );
            assert_eq!(want.len(), got.len());
            assert!(gap < 1e-11, "case {case}: {gap}");
            if exact {
                assert!(
                    want.iter()
                        .zip(&got)
                        .all(|(a, b)| a.to_bits() == b.to_bits()),
                    "case {case}"
                );
            }
        }
    }
}

/// Busts and blinds, every future hand compared by itself: the big blind, the small blind or the button busts (a dead small blind with
/// the dead button), three players become two, blinds shorter than the blind or than the ante; dead and moving button, the three ante
/// types. Which of these really came up among the hands the device solved is checked too.
#[test]
fn busts_and_short_blinds_match_the_cpu() {
    use crate::betting::AnteType;
    const BB: i64 = 200_000;
    let all: Vec<[i64; 4]> = vec![
        [1_800_000, 900_000, 2_200_000, 150_000], // the big blind short of its blind
        [1_800_000, 900_000, 60_000, 2_200_000],  // the small blind short of its blind
        [1_800_000, 20_000, 900_000, 2_200_000],  // the button short of an ante
        [90_000, 1_300_000, 70_000, 210_000],
    ];
    for (mut device, exact) in devices().into_iter().map(|(d, e)| (Some(d), e)) {
        let mut seen: std::collections::BTreeMap<(&str, bool), usize> = Default::default();
        for moving in [false, true] {
            for ante_type in [
                AnteType::Regular,
                AnteType::BigBlindAnteFirst,
                AnteType::BigBlindBlindFirst,
            ] {
                for stacks in all.iter().flat_map(|s| [&s[..], &s[1..]]) {
                    let ante = if ante_type == AnteType::Regular {
                        BB / 8
                    } else {
                        BB
                    };
                    let mut setup = HandSetup::new(stacks.to_vec(), BB, BB / 2, ante)
                        .with_compat(Compat::Fixed);
                    (setup.ante_type, setup.moving_button) = (ante_type, moving);
                    let solve = || {
                        let c =
                            Calculator::new(&setup, vec![50.0, 30.0, 20.0], 2, 2, None).unwrap();
                        c.value(stacks, false, 1, None).unwrap();
                        c
                    };
                    let run = std::sync::Arc::new(Run {
                        test_device: Stand(Mutex::new(device.take())),
                        ..Run::new(1)
                    });
                    let (want, got) = (solve(), with(&run, solve));
                    let stats = run.stats();
                    assert_eq!((stats.failed.clone(), stats.small), (None, 0));
                    let mut hands = 0;
                    for depth in 1..=2 {
                        let (want, got) = (
                            want.cache[depth].lock().unwrap(),
                            got.cache[depth].lock().unwrap(),
                        );
                        assert_eq!(want.len(), got.len());
                        for (key, a) in want.iter() {
                            let (b, n) = (&got[key], key.0.len());
                            hands += 1;
                            for (x, y) in a.iter().zip(b) {
                                assert!(
                                    (x - y).abs() < 1e-10 && (!exact || x.to_bits() == y.to_bits()),
                                    "{ante_type:?} moving {moving} {key:?}: {a:?} {b:?}"
                                );
                            }
                            for (what, is) in [
                                ("dead small blind", key.1),
                                ("three players become two", n == 2 && stacks.len() == 3),
                                ("four players become three", n == 3 && stacks.len() == 4),
                                ("big blind short of its blind", key.0[n - 1] < BB),
                                (
                                    "small blind short of its blind",
                                    !key.1 && key.0[n - 2] < BB / 2,
                                ),
                                ("big blind short of its ante", key.0[n - 1] <= ante),
                                (
                                    "a player short of an ante",
                                    key.0.iter().any(|&s| s <= ante),
                                ),
                            ] {
                                *seen.entry((what, moving)).or_default() += usize::from(is);
                            }
                        }
                    }
                    assert_eq!(stats.hands, hands, "every hand on the device");
                    device = run.test_device.0.lock().unwrap().take();
                }
            }
        }
        eprintln!("{}: {seen:?}", device.expect("taken back").name());
        for ((what, moving), count) in seen {
            // With a moving button nobody misses a blind.
            assert_eq!(
                count > 0,
                !(moving && what == "dead small blind"),
                "{what}, moving {moving}: {count}"
            );
        }
    }
}

/// The ends of [`PRIZES`] on a device that flushes f32's subnormal numbers to zero, as GPUs do: double-float still has the digits.
#[cfg(target_arch = "x86_64")]
#[test]
fn the_prize_range_holds_where_subnormal_numbers_are_zero() {
    let Some(mut d) = CppShim::with(&["-O2", "-ffp-contract=off", "-DFLUSH_SUBNORMALS"]) else {
        eprintln!("no C++ compiler; skipping");
        return;
    };
    let mut gap = |pool: f64| {
        let mut worst = 0.0f64;
        for n in [3, 5] {
            // `Times` counts in hundredths of the prizes.
            let (want, groups, shape) = packed(n, Style::Times(pool / 100.0), 33, 50);
            let batch = Batch {
                shape: &shape,
                groups: &groups,
            };
            let got = d
                .run(tables(Compat::Fixed).unwrap(), &batch, &rounds(50))
                .unwrap();
            for (a, b) in want.iter().zip(&got) {
                assert!(b.is_finite());
                worst = worst.max((a - b).abs() / pool);
            }
        }
        eprintln!("prizes of {pool:e}: gap {worst:.1e}");
        worst
    };
    assert!(gap(*PRIZES.start()) < CHECK_GAP);
    assert!(gap(*PRIZES.end()) < CHECK_GAP);
    assert!(
        gap(PRIZES.start() / 100.0) > CHECK_GAP,
        "the range is not too narrow by much"
    );
}
