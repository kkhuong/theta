//! The list of what each solver can do (`support`), held against the solvers themselves.

use std::sync::{Arc, Mutex};

use crate::bunching::{Bunching, BunchingMethod};
use crate::cards::parse_board;
use crate::kernel::{CfrVariant, KernelOptions, Pruning};
use crate::multiway::{self, showdown::Kind, solver::Algorithm};
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::support::{refusal, About, Ask, Method, Payoff, Rows, Solver};
use crate::tree::{build_compact, build_compact_with, build_without_sums, CompactLevers, StreetSizes, TreeConfig};
use crate::Game;

const ROWS: [(Rows, bool); 6] = [(Rows::F32, true), (Rows::F32, false), (Rows::Sixteen, true), (Rows::Sixteen, false), (Rows::Compact, false), (Rows::CompactSums, true)];
const PAYOFFS: [Payoff; 3] = [Payoff::Chips, Payoff::Rake, Payoff::Tournament];
const BUNCHING: [Option<BunchingMethod>; 4] = [None, Some(BunchingMethod::Marginal), Some(BunchingMethod::Exact), Some(BunchingMethod::Separable)];

/// `ireg-prm+`, the last one, is offered nowhere (theta-study refuses it: it does not converge on turns).
const VARIANTS: usize = CfrVariant::ALL.len() - 1;

/// How many values each part of a two-player ask has, in the order of [`ask_at`].
const SIZES: [usize; 9] = [ROWS.len(), VARIANTS, PAYOFFS.len(), BUNCHING.len(), 2, 2, 2, 2, 2];

fn ask_at(i: [usize; 9]) -> Ask {
    let (rows, sums) = ROWS[i[0]];
    Ask {
        rows,
        sums,
        method: Method::Two(CfrVariant::ALL[i[1]]),
        payoff: PAYOFFS[i[2]],
        bunching: BUNCHING[i[3]],
        locks: i[4] == 1,
        trust: i[5] == 1,
        bonus: i[6] == 1,
        prune: i[7] == 1,
        hold: i[8] == 1,
        reduced: true,
        ..Ask::PLAIN
    }
}

/// Whether the tests here go through every combination (`THETA_EVERY_COMBINATION=1`: a nightly run, the Mac), or through some.
fn all_of_them() -> bool {
    std::env::var("THETA_EVERY_COMBINATION").is_ok_and(|v| v == "1")
}

/// Every combination, two players.
fn every() -> impl Iterator<Item = [usize; 9]> {
    (0..SIZES.iter().product()).map(|mut k: usize| {
        SIZES.map(|n| {
            let i = k % n;
            k /= n;
            i
        })
    })
}

/// The folded players' cards on `board`, counted once per process.
fn folded(board: &str, method: BunchingMethod) -> Arc<Bunching> {
    static KNOWN: Mutex<Vec<(String, BunchingMethod, Arc<Bunching>)>> = Mutex::new(vec![]);
    let mut known = KNOWN.lock().unwrap();
    if let Some(k) = known.iter().find(|k| k.0 == board && k.1 == method) {
        return k.2.clone();
    }
    let folds = ["22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+", "22+,A8s+,KTs+,AJo+"].map(|r| Range::parse(r).unwrap());
    let b = Arc::new(Bunching::new(&folds, &parse_board(board).unwrap(), method).unwrap());
    known.push((board.into(), method, b.clone()));
    b
}

/// The game of `ask` on `board`, before its first iteration; an error where the engine does not take a part of it. `k` picks among what the
/// ask does not tell apart: a whole decision locked or some of its hands, which tournament model, whom the read is of.
fn game(ask: &Ask, board: &str, k: usize) -> Result<Game, String> {
    let Method::Two(variant) = ask.method else { panic!("two players") };
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 1000.0, eff_stack: 2500.0, cap: 1, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = StreetSizes { bet: vec![75.0], allin: st == 2, ..Default::default() };
        }
    }
    let r = ["AA,AKs,QJs,99", "KK,AQs,JTs,88"].map(|x| Range::parse(x).unwrap());
    let mk = || Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed: ask.rows == Rows::Sixteen, isomorphic: ask.reduced }).unwrap();
    let mut g = match (ask.rows, ask.sums) {
        (Rows::Compact, _) => build_compact(mk),
        (Rows::CompactSums, _) => build_compact_with(CompactLevers::OFF, mk),
        (Rows::F32, false) => build_without_sums(mk),
        _ => mk(),
    };
    if ask.rows == Rows::CompactSums {
        g.enable_compact_sums()?;
    }
    match (ask.payoff, k % 2) {
        (Payoff::Chips, _) => {}
        (Payoff::Rake, _) => (g.rake_fraction, g.rake_cap) = (0.05, 100.0),
        (Payoff::Tournament, 0) => g.set_icm([3000.0, 2500.0], &[4000.0, 900.0], &[50.0, 30.0, 20.0])?,
        (Payoff::Tournament, _) => g.set_icm([2500.0, 5000.0], &[], &[70.0, 30.0])?,
    }
    if let Some(m) = ask.bunching {
        g.set_bunching(&folded(board, m))?;
    }
    if ask.locks {
        // By rank, so that suit twins get the same row and the tree stays reduced.
        let path = ["r:0", "r:0:c"][k / 2 % 2];
        let (p, st) = g.strategy_at(path)?;
        let hands = g.t.hands[p].clone();
        let n = hands.len();
        let row: Vec<f32> = (0..st.len()).map(|i| (1 + ((hands[i % n].0 >> 2) as usize + i / n) % 4) as f32).collect();
        let some: Vec<bool> = hands.iter().map(|h| (h.0 >> 2) % 2 == 0).collect();
        g.lock_strategy(path, &row, (k / 4 % 2 == 1).then_some(&some[..]))?;
    }
    if ask.bonus {
        g.set_incentives("r:0:c", Some(vec![0.0, 40.0]))?;
    }
    g.set_kernel_options(KernelOptions { variant, prune: ask.prune.then(Pruning::default), last_iterate: !ask.sums });
    g.set_regret_hold(ask.hold.then_some(20));
    if ask.trust {
        g.set_trust(k / 8 % 2, 0.5)?;
    }
    Ok(g)
}

/// The list says of every game of two players what the engine and the kernels' own functions say, and reads the game as it was asked for.
#[test]
#[cfg_attr(miri, ignore = "thousands of trees")]
fn the_list_says_what_the_two_player_solvers_say() {
    use rayon::prelude::*;
    // (11 shares no factor with a part's number of values: each two values still meet.)
    let all: Vec<_> = every().step_by(if all_of_them() { 1 } else { 11 }).collect();
    all.par_iter().enumerate().for_each(|(k, &i)| {
        let ask = ask_at(i);
        let says = refusal(&ask, Solver::Cpu);
        if says.as_ref().is_some_and(|r| r.about == About::Method) {
            // (The engine runs it, and the last iterate of such a variant goes nowhere: theta-study's `kernel_options` refuses it.)
            return assert!(!ask.sums || ask.rows == Rows::CompactSums, "{ask:?}: {says:?}");
        }
        // (The compact storage takes no lock on the river, whose rows have 8 bits: `Game::can_lock`.)
        let built = game(&ask, "Ks7s2c4c", k);
        assert_eq!(built.is_err(), says.is_some(), "{ask:?}: the list {says:?}, the engine {:?}", built.err());
        let Ok(mut g) = built else { return };
        assert_eq!(Ask::of(&g), ask);
        #[cfg(any(feature = "gpu", feature = "gpu-cubecl"))]
        {
            use crate::subtree_plan as sp;
            let bonus = sp::preorder(&g).iter().any(|n| matches!(n.0, crate::tree::Node::Action(a) if sp::decision_refusal(a).is_some()));
            for (on, exact) in [(Solver::MetalSubtree, false), (Solver::Cubecl, true)] {
                let kernel = sp::prepare_full(&mut g, true, true, true, exact).err().or(bonus.then(|| "a bonus".into()));
                assert_eq!(kernel.is_some(), refusal(&ask, on).is_some(), "{ask:?} on {on:?}: the kernel {kernel:?}");
            }
            let breadth = ask.rows == Rows::Sixteen || sp::bunching_refusal(&g, true).is_some() || ask.trust || sp::last_iterate_mode(&g).is_err() || bonus;
            assert_eq!(breadth, refusal(&ask, Solver::MetalBreadth).is_some(), "{ask:?} on the breadth-first kernel");
            let split = ask.locks || ask.rows == Rows::Sixteen || sp::bunching_refusal(&g, false).is_some() || ask.trust || sp::last_iterate_mode(&g).is_err() || bonus;
            assert_eq!(split, refusal(&ask, Solver::Split).is_some(), "{ask:?} on both");
        }
        let _ = &mut g;
    });
}

/// "The GPU", where nobody knows yet which kernel runs, is what CubeCL's takes: exactly what one of the two Metal kernels takes.
#[test]
fn the_two_metal_kernels_take_together_what_cubecl_takes() {
    for ask in every().map(ask_at) {
        let no = |on| refusal(&ask, on).is_some();
        assert_eq!(no(Solver::MetalSubtree) && no(Solver::MetalBreadth), no(Solver::Cubecl), "{ask:?}");
    }
}

struct Chips;
impl multiway::payoff::EndValue for Chips {
    fn value(&self, end: &multiway::payoff::HandEnd) -> Result<Vec<f64>, String> {
        Ok(end.stacks.iter().map(|&s| s as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

/// The same for three and four players (and two, by that engine): its GPU plan, and Monte Carlo on the CPU.
#[test]
#[cfg_attr(miri, ignore = "hundreds of trees")]
fn the_list_says_what_the_solvers_for_more_players_say() {
    use multiway::{inputs, payoff::PayoffModel, solver::build_without_sums, tree::StreetMenu, tree::UNIT};
    let ranges: Vec<Vec<f32>> = ["AA", "QJs", "99", "T9s"].iter().map(|r| Range::parse(r).unwrap().0.to_vec()).collect();
    let mut taken = [0; 2];
    for (n, name, k) in (2..=4).flat_map(|n| Algorithm::NAMES.into_iter().flat_map(move |a| (0..96).map(move |k| (n, a, k)))) {
        let algorithm = Algorithm::parse(name).unwrap();
        let (packed, low, hold, folded, locked, kind) = (k & 1 > 0, k & 2 > 0, k & 4 > 0, k & 8 > 0, k & 16 > 0, [Kind::Fast, Kind::General, Kind::Brute][k / 32]);
        let stacks = vec![20 * UNIT; n];
        let menu = StreetMenu { allin: true, ..Default::default() };
        let tree = inputs::plain(parse_board("Ks7s2c4c9d").unwrap(), 10 * UNIT, stacks.clone(), std::array::from_fn(|_| menu.clone()), 1, UNIT, [false; 6]);
        let payoff = PayoffModel::new(Arc::new(Chips), (0..n).collect(), stacks, 10 * UNIT, None, UNIT).unwrap();
        let mk = || inputs::Spot { tree: &tree, ranges: &ranges[..n], payoff: &payoff }.game(kind, 1 << 30, Some(packed)).unwrap();
        let mut g = if low { build_without_sums(mk) } else { mk() };
        g.algorithm = algorithm;
        g.hold_from = hold.then_some(9);
        if low {
            g.set_last_iterate();
        }
        if folded {
            g.set_bunching(1, &|_| 1.0).unwrap();
        }
        if locked {
            g.lock("", 0, &[vec![1.0; 1326], vec![1.0; 1326]], &[true; 1326]).unwrap();
        }
        let ask = Ask {
            players: n,
            rows: if packed { Rows::Sixteen } else { Rows::F32 },
            sums: !low,
            method: Method::Many(algorithm),
            hold,
            bunching: folded.then_some(BunchingMethod::Marginal),
            locks: locked,
            evaluator: kind,
            ..Ask::PLAIN
        };
        assert_eq!(Ask::of_many(&g), ask);
        let gpu = multiway_plan_says(&g);
        assert_eq!(gpu.is_some(), refusal(&ask, Solver::ManyGpu).is_some(), "{ask:?}: the plan {gpu:?}");
        let cpu = refusal(&ask, Solver::ManyCpu);
        match algorithm {
            Algorithm::Mccfr => assert_eq!(g.mccfr(1, &mut 7).is_err(), cpu.is_some(), "{ask:?}: {cpu:?}"),
            _ => assert_eq!(cpu, None, "{ask:?}"),
        }
        taken = [taken[0] + usize::from(gpu.is_none()), taken[1] + usize::from(cpu.is_none())];
    }
    println!("of {} games of 2 to 4 players the GPU takes {}, the CPU {}", 3 * 13 * 96, taken[0], taken[1]);
    // (Eight schedules in any storage, folded cards or a lock with them. Everything but Monte Carlo, and that in f32 with sums and nobody folded.)
    assert_eq!(taken, [8 * 16, 3 * (12 * 96 + 12)]);
}

fn multiway_plan_says(g: &multiway::solver::Game) -> Option<String> {
    crate::gpu_multiway_plan::unsupported(g)
}
