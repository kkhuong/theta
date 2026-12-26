//! Suit twins, judged from outside: a 2-way solve on a suit-reduced tree, its answer written out decision by decision on
//! the full tree, where nothing is read through a swap. The exploitability the solve reports must be the one its answer
//! has there. Random menus, ranges, stacks (0.5 to 9 pots behind) and boards, in every storage and through both entry
//! points (`iterate`, and `iterate_with`, which `solve_with` calls) and on the CubeCL kernel (feature `gpu-cubecl`); chip EV, rake, ICM, bunching, a nodelock. No ante
//! (the pot is the dead money). results/dead_rivers_test_bars_2026-12-23, "Fourth review".

use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::{card_str, parse_board};
use theta_postflop::kernel::{CfrVariant, Kernel, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{
    build_compact_with, build_without_sums, child_id, CompactLevers, Node, StreetSizes, TreeConfig,
};
use theta_postflop::Game;

/// "16bit": regrets rounded at random too (`THETA_STOCHASTIC_ROUNDING=1`), the setting that could set twins apart;
/// tests/dead_rivers_true_gain.rs has the default rounding.
const STORAGES: [&str; 10] = [
    "f32",
    "16bit",
    "low_memory",
    "compact pcfr+",
    "compact",
    "compact share",
    "compact trim",
    "compact share+trim",
    "compact_avg pcfr+",
    "compact iro-prm+",
];
const KINDS: [&str; 5] = ["chips", "rake", "icm", "bunching", "nodelock"];
/// Pots behind.
const STACKS: [f64; 5] = [0.5, 1.0, 2.0, 4.0, 9.0];
const RANGES: [&str; 8] = [
    "QQ+,AKs,AKo,A5s",
    "TT+,AQs+,AQo+,KQs",
    "99+,AJs+,AJo+,KQs,KQo",
    "77+,ATs+,A5s,KTs+,QJs,JTs,T9s,AJo+,KQo",
    "22+,A2s+,K9s+,QTs+,JTs,98s,87s,ATo+,KJo+",
    "JTs,T9s,AA",
    "88-22,A5s-A2s,87s,76s,65s",
    "AA:0.5,KK,QQ:0.25,AKs,76s",
];

struct Rng(u64);
impl Rng {
    fn of(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}

struct Spot {
    cfg: TreeConfig,
    ranges: [Range; 2],
    storage: usize,
    kind: usize,
}

fn spot(r: &mut Rng, board: &str, storage: usize, kind: usize) -> Spot {
    let b = parse_board(board).unwrap();
    let flop = b.len() == 3;
    let mut cfg = TreeConfig {
        board: b,
        pot: 1000.0,
        eff_stack: 1000.0 * STACKS[r.of(5)],
        cap: if flop { 1 } else { 2 },
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            let bet = if flop && st == 0 {
                vec![]
            } else {
                vec![[33.0, 66.0, 125.0][r.of(3)]]
            };
            let raise = if !flop && r.of(2) == 0 {
                vec![60.0]
            } else {
                vec![]
            };
            cfg.sizes[p][st] = StreetSizes {
                bet,
                raise,
                allin: st == 2 || !flop,
                ..Default::default()
            };
        }
    }
    let n = if flop { 2 } else { 8 };
    let ranges = [
        Range::parse(RANGES[r.of(n)]).unwrap(),
        Range::parse(RANGES[r.of(n)]).unwrap(),
    ];
    Spot {
        cfg,
        ranges,
        storage,
        kind,
    }
}

impl Spot {
    fn game(&self, iso: bool) -> Game {
        let s = self.storage;
        let opts = BuildOptions {
            compressed: s == 1,
            isomorphic: iso,
        };
        let mk = || {
            Game::with_options(self.cfg.clone(), [&self.ranges[0], &self.ranges[1]], opts).unwrap()
        };
        let lever = |trim, share| CompactLevers { trim, share };
        let mut g = match s {
            2 => build_without_sums(mk),
            3 | 4 | 8 | 9 => build_compact_with(lever(false, false), mk),
            5 => build_compact_with(lever(false, true), mk),
            6 => build_compact_with(lever(true, false), mk),
            7 => build_compact_with(lever(true, true), mk),
            _ => mk(),
        };
        if s == 8 {
            g.enable_compact_sums().unwrap();
        }
        if s >= 2 {
            let variant = [
                CfrVariant::PcfrPlus,
                CfrVariant::IroPrmPlus,
                CfrVariant::DcfrPlus,
            ][match s {
                3 | 8 => 0,
                9 => 1,
                _ => 2,
            }];
            g.set_kernel_options(KernelOptions {
                variant,
                prune: None,
                last_iterate: s != 8,
            });
        }
        self.extras(&mut g);
        g
    }

    fn extras(&self, g: &mut Game) {
        let behind = self.cfg.eff_stack;
        match self.kind {
            1 => (g.rake_fraction, g.rake_cap) = (0.05, 100.0),
            2 => g
                .set_icm(
                    [behind + 500.0, behind],
                    &[4000.0, 900.0],
                    &[50.0, 30.0, 20.0],
                )
                .unwrap(),
            3 => {
                let folds: Vec<Range> = ["22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+", "22+,A8s+,KTs+,AJo+"]
                    .iter()
                    .map(|r| Range::parse(r).unwrap())
                    .collect();
                g.set_bunching(
                    &Bunching::new(&folds, &self.cfg.board, BunchingMethod::Marginal).unwrap(),
                )
                .unwrap();
            }
            4 => {
                // By rank, so that suit twins get the same row and the tree stays reduced.
                let (p, st) = g.strategy_at("r:0").unwrap();
                let hands = g.t.hands[p].clone();
                let row: Vec<f32> = (0..st.len())
                    .map(|k| {
                        (1 + ((hands[k % hands.len()].0 >> 2) as usize + k / hands.len()) % 4)
                            as f32
                    })
                    .collect();
                g.lock_strategy("r:0", &row, None).unwrap();
            }
            _ => {}
        }
    }

    /// `g`'s answer on the full tree in f32.
    fn written_out(&self, g: &Game) -> Game {
        fn go(n: &mut Node, path: String, from: &Game) {
            match n {
                Node::Action(a) => {
                    a.strat_sum
                        .copy_from_slice(&from.strategy_at(&path).unwrap().1);
                    let invested = a.invested;
                    a.children.iter_mut().for_each(|c| {
                        let q = format!("{path}:{}", child_id(invested, c));
                        go(c, q, from)
                    });
                }
                Node::Chance(c) => {
                    let cards = c.cards.clone();
                    c.children_mut()
                        .iter_mut()
                        .zip(cards.iter())
                        .for_each(|(c, &x)| go(c, format!("{path}:{}", card_str(x)), from));
                }
                _ => {}
            }
        }
        let plain = Spot {
            cfg: self.cfg.clone(),
            ranges: self.ranges.clone(),
            storage: 0,
            kind: self.kind,
        };
        let mut full = plain.game(false);
        go(&mut full.root, "r:0".into(), g);
        full
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum By {
    Iterate,
    IterateWith,
    /// The CubeCL kernel (feature `gpu-cubecl`).
    #[cfg_attr(not(feature = "gpu-cubecl"), allow(dead_code))]
    Gpu,
}

fn solve(g: &mut Game, iters: u32, by: By) {
    match by {
        By::Iterate => (0..iters).for_each(|_| g.iterate()),
        By::IterateWith => {
            let mut k = Kernel::new(g.kernel_options());
            (0..iters).for_each(|_| g.iterate_with(&mut k));
        }
        By::Gpu => {
            #[cfg(feature = "gpu-cubecl")]
            {
                let (client, _) = theta_postflop::gpu_cubecl::device().unwrap();
                let mut s = theta_postflop::gpu_cubecl::CubeclSolver::new(client, g).unwrap();
                s.iterate(iters).unwrap();
                s.finish(g).unwrap();
            }
        }
    }
}

/// `TWINS_SEEDS` (default 1), `TWINS_SHARD=i/n`, `TWINS_ITERS` (turns), `TWINS_FULL=1`: the same solve on the full tree too (flops always).
fn run(boards: &[&str], iters: u32, storages: &[usize], gpu: bool) {
    let env = |k: &str| std::env::var(k).ok();
    let seeds: usize = env("TWINS_SEEDS").map_or(1, |x| x.parse().unwrap());
    let (at, of) = env("TWINS_SHARD").map_or((0, 1), |x| {
        x.split_once('/')
            .map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))
            .unwrap()
    });
    let iters = env("TWINS_ITERS").map_or(iters, |x| x.parse().unwrap());
    theta_postflop::tree::set_stochastic_rounding(true);
    let (mut k, mut worst) = (0usize, (0.0f64, String::new()));
    for seed in 0..seeds {
        for (bi, board) in boards.iter().enumerate() {
            for &storage in storages {
                k += 1;
                if k % of != at {
                    continue;
                }
                let mut r =
                    Rng(0x9e37_79b9_7f4a_7c15 ^ ((k as u64) << 23) ^ ((seed as u64 + 1) * 7919));
                (0..8).for_each(|_| _ = r.of(2));
                // The 16-bit storage takes no nodelock.
                let mut kind = (seed + bi + storage) % if storage == 1 { 4 } else { 5 };
                let by = if gpu {
                    By::Gpu
                } else {
                    [By::Iterate, By::IterateWith][(seed + bi) % 2]
                };
                if gpu && kind == 3 {
                    // The GPU does not take the marginal bunching model.
                    kind = 0;
                }
                let s = spot(&mut r, board, storage, kind);
                let mut g = s.game(true);
                assert!(g.is_isomorphic(), "{board}");
                solve(&mut g, iters, by);
                assert!(g.is_isomorphic(), "{board}: the solve ran on the full tree");
                let unit = if kind == 2 { 100.0 } else { s.cfg.pot } / 100.0;
                let said = g.exploitability_fast().0 / unit;
                // Paths into the shared river subtrees need them built (the same rows).
                g.unshare_rivers();
                let truly = s.written_out(&g).exploitability_fast().0 / unit;
                let mut case = format!(
                    "{board}\t{}\t{}\t{by:?}\t{}\t{iters}\t{said:.6}\t{truly:.6}",
                    STORAGES[storage],
                    KINDS[kind],
                    s.cfg.eff_stack / s.cfg.pot
                );
                let flop = s.cfg.board.len() == 3;
                if flop || env("TWINS_FULL").is_some() {
                    let mut f = s.game(false);
                    solve(&mut f, iters, by);
                    let full = f.exploitability_fast().0 / unit;
                    case += &format!("\t{full:.6}");
                    // Twins tied wrongly (hands the dealt card tells apart, or not at all) is a worse answer honestly
                    // reported: 4 to 10 times the full tree's here, at most 1.0 times when right. (Turns are too noisy.)
                    assert!(
                        !flop || truly <= 2.0 * full + 0.05,
                        "worse than the same solve on the full tree: {case}"
                    );
                }
                println!("CASE\t{case}");
                if (said - truly).abs() >= worst.0 {
                    worst = ((said - truly).abs(), case);
                }
            }
        }
    }
    println!("worst gap {:.2e} % of the pot: {}", worst.0, worst.1);
    // Measured: at most 4e-6 when twins are tied; 0.05 to 0.9 when they are not.
    assert!(
        worst.0 < 5e-5,
        "reported and true exploitability {:.5} % of the pot apart: {}",
        worst.0,
        worst.1
    );
}

const TURNS: [&str; 8] = [
    "Ks7s2c4c", "Ks7s2s4d", "Ks7s2s4s", "KsKd2c4h", "7s7d2c2h", "Ts9s8d4d", "Ah9h4c4s", "6s5s2d2c",
];
const FLOPS: [&str; 4] = ["Ks7s2c", "Ts8s5s", "QsQd4c", "7s7d7c"];

#[test]
fn turns_report_what_their_answer_gives_up() {
    run(&TURNS, 120, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9], false);
}

#[test]
fn flops_report_what_their_answer_gives_up() {
    run(&FLOPS, 50, &[1, 3, 7, 8], false);
}

/// The GPU kernels tie twins through their values (`subtree_plan::orbit_table`), in every storage.
#[cfg(feature = "gpu-cubecl")]
#[test]
fn gpu_turns_report_what_their_answer_gives_up() {
    if std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small") {
        eprintln!("THETA_GPU_TEST_SPOTS=small: rivers only, skipped");
        return;
    }
    if let Err(e) = theta_postflop::gpu_cubecl::device() {
        assert!(
            std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"),
            "THETA_GPU_TEST=1 and no CubeCL device: {e}"
        );
        eprintln!("no CubeCL device ({e}): skipped");
        return;
    }
    run(&TURNS, 60, &[0, 1, 2, 4, 6], true);
}
