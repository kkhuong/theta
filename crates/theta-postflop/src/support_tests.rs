//! The list of what each solver can do (`support`), held against the solvers themselves.

use theta_runtime::error::Error;
use std::sync::{Arc, Mutex};

use crate::bunching::{Bunching, BunchingMethod};
use crate::cards::parse_board;
use crate::kernel::{KernelOptions, Pruning};
use crate::method::CfrVariant;
use crate::multiway::{self, showdown::Kind};
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::support::{note, refusal, refusal_about, untested_for_two, About, Ask, Payoff, Rows, Solver};
use crate::tree::{build_compact, build_compact_with, build_without_sums, CompactLevers, StreetSizes, TreeConfig};
use crate::Game;

const ROWS: [(Rows, bool); 6] = [(Rows::F32, true), (Rows::F32, false), (Rows::Sixteen, true), (Rows::Sixteen, false), (Rows::Compact, false), (Rows::CompactSums, true)];
const PAYOFFS: [Payoff; 3] = [Payoff::Chips, Payoff::Rake, Payoff::Tournament];
const BUNCHING: [Option<BunchingMethod>; 4] = [None, Some(BunchingMethod::Marginal), Some(BunchingMethod::Exact), Some(BunchingMethod::Separable)];

/// By name, those `untested_for_two` passes: a new one is tested once it is here (`every_variant_is_solved_here_or_said_to_be_untested`).
const VARIANTS: [CfrVariant; 13] = {
    use CfrVariant::*;
    [Dcfr, DcfrG3, DcfrG4, DcfrPf, Linear, DcfrPlus, PcfrPlus, PdcfrPlus, SapcfrPlus, ApcfrPlus, ApdcfrPlus, SapdcfrPlus, IroPrmPlus]
};

/// How many values each part of a two-player ask has, in the order of [`ask_at`].
const SIZES: [usize; 9] = [ROWS.len(), VARIANTS.len(), PAYOFFS.len(), BUNCHING.len(), 2, 2, 2, 2, 2];

fn ask_at(i: [usize; 9]) -> Ask {
    let (rows, sums) = ROWS[i[0]];
    Ask {
        rows,
        sums,
        method: VARIANTS[i[1]],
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
    theta_runtime::environment::EVERY_COMBINATION.on()
}

/// Every combination, two players. (Some variants never prune: `KernelOptions::as_run`.)
fn every() -> impl Iterator<Item = [usize; 9]> {
    (0..SIZES.iter().product()).map(|mut k: usize| {
        SIZES.map(|n| {
            let i = k % n;
            k /= n;
            i
        })
    })
    .filter(|i| i[7] == 0 || KernelOptions { variant: VARIANTS[i[1]], prune: Some(Pruning::default()), last_iterate: false }.as_run().prune.is_some())
}

/// The number of a combination among all of them.
fn number(i: &[usize; 9]) -> u64 {
    i.iter().zip(SIZES).rev().fold(0, |k, (&i, n)| k * n as u64 + i as u64)
}

/// The folded players' cards on `board`, kept for the process. Counted with the lock let go: the count runs on rayon's threads and `game` is
/// called from them, so a thread that held the lock while it waited for the count could be given another game to build, and wait for
/// itself for ever. Two threads may count the same board at once; the first one's is kept.
fn folded(board: &str, method: BunchingMethod) -> Arc<Bunching> {
    static KNOWN: Mutex<Vec<(String, BunchingMethod, Arc<Bunching>)>> = Mutex::new(vec![]);
    let kept = |known: &[(String, BunchingMethod, Arc<Bunching>)]| known.iter().find(|k| k.0 == board && k.1 == method).map(|k| k.2.clone());
    let there = kept(&KNOWN.lock().unwrap());
    if let Some(b) = there {
        return b;
    }
    let folds = ["22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+", "22+,A8s+,KTs+,AJo+"].map(|r| Range::parse(r).unwrap());
    let b = Arc::new(Bunching::new(&folds, &parse_board(board).unwrap(), method).unwrap());
    let mut known = KNOWN.lock().unwrap();
    if let Some(first) = kept(&known) {
        return first;
    }
    known.push((board.into(), method, b.clone()));
    b
}

/// The game of `ask` on `board`, before its first iteration; an error where the engine does not take a part of it. `k` picks among what the
/// ask does not tell apart: a whole decision locked or some of its hands, which tournament model, whom the read is of.
fn game(ask: &Ask, board: &str, k: usize) -> Result<Game, Error> {
    let variant = ask.method;
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 1000.0, eff_stack: 2500.0, cap: 1, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = StreetSizes { bet: if cfg.board.len() == 3 && st == 1 { vec![] } else { vec![75.0] }, allin: st == 2, ..Default::default() };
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
        // What the list lets onto a subtree kernel can be laid out for it.
        #[cfg(any(feature = "gpu", feature = "gpu-cubecl"))]
        for on in [Solver::MetalSubtree, Solver::Cubecl] {
            use crate::subtree_plan as sp;
            let plan = sp::prepare(&mut g, on, true).and_then(|li| {
                let o = sp::PlanOptions { units: None, cap: usize::MAX, arena_offsets: false, li, rows8: true, fp8_arena_offsets: false, rows16: true, parallel: Some(8), tier: None, row: 0 };
                sp::Plan::build(&g, &sp::preorder(&g), o).map(|_| ())
            });
            assert_eq!(plan.is_err(), refusal(&ask, on).is_some(), "{ask:?} on {on:?}: {plan:?}");
        }
        let _ = &mut g;
    });
}

#[test]
fn every_variant_is_solved_here_or_said_to_be_untested() {
    for v in crate::support::variants(Solver::Cpu) {
        assert_eq!(untested_for_two(&Ask { method: v, ..Ask::PLAIN }).is_none(), VARIANTS.contains(&v), "{}", v.name());
    }
}

/// The note is for a mix nobody has solved here on a tree with suits left out, and for no other: `ireg-prm+`, which nobody can ask for, stands for one.
#[test]
fn only_an_untested_mix_on_a_reduced_tree_is_noted() {
    let ireg = Ask { method: CfrVariant::IregPrmPlus, sums: false, reduced: true, ..Ask::PLAIN };
    assert!(note(&ireg).unwrap().contains("not been tested together with cfr_variant ireg-prm+"));
    assert_eq!(note(&Ask { reduced: false, ..ireg }), None);
    assert!(every().all(|i| note(&ask_at(i)).is_none()));
}

/// Linear averaging and `iro-prm+` run without pruning however the options come in, to the bit; by name the mix is still there to measure, and for
/// `iro-prm+` it is the same solve (it never skipped anything).
#[test]
fn some_variants_never_prune() {
    for variant in [CfrVariant::Linear, CfrVariant::IroPrmPlus] {
        let plain = [0, VARIANTS.iter().position(|v| *v == variant).unwrap(), 0, 0, 0, 0, 0, 0, 0];
        let with = KernelOptions { variant, prune: Some(Pruning::default()), last_iterate: false };
        let solve = |options: &dyn Fn(&mut Game), by: Option<KernelOptions>| {
            let mut g = game(&ask_at(plain), "Ks8s4d7d", 0).unwrap();
            g.set_kernel_options(KernelOptions::default());
            options(&mut g);
            let mut k = crate::kernel::Kernel::new(by.unwrap_or_default());
            (0..60).for_each(|_| if by.is_some() { g.iterate_with(&mut k) } else { g.iterate() });
            (g.kernel_options().prune.is_some(), g.strategy_at("r:0").unwrap().1.iter().map(|x| x.to_bits()).collect::<Vec<_>>())
        };
        let is = solve(&|g| g.set_cfr_variant(variant), None);
        assert!(!is.0);
        assert_eq!(solve(&|g| g.set_kernel_options(with), None), is);
        assert_eq!(solve(&|g| { g.set_pruning(with.prune); g.set_cfr_variant(variant) }, None), is);
        assert_eq!(solve(&|g| { g.set_cfr_variant(variant); g.set_pruning(with.prune) }, None), is);
        assert_eq!(solve(&|_| (), Some(with)).1, is.1);
        let by_name = solve(&|g| { g.set_cfr_variant(variant); g.prune_all_the_same(Pruning::default()) }, None);
        assert!(by_name.0 && (by_name.1 == is.1) == (variant == CfrVariant::IroPrmPlus), "{}", variant.name());
    }
}

/// Which combinations each solver takes, held to a record: their number and a sum over which they are. The kernels ask the list, so they cannot
/// be asked about it; these are the answers of the kernels' own functions, the last time they had some (761516f4f: every combination compared).
/// That what is taken is solved right: `features_solve_together_on_every_gpu_kernel`, and here that a plan can be laid out for it.
#[test]
fn the_gpus_take_what_they_took() {
    let taken = |on| every().filter(|i| refusal(&ask_at(*i), on).is_none()).fold((0, 0u64), |(n, sum), i| (n + 1, sum.wrapping_mul(0x100000001b3) ^ number(&i)));
    let is = [Solver::MetalSubtree, Solver::MetalBreadth, Solver::Cubecl, Solver::Split].map(|on| (on, taken(on)));
    assert_eq!(is, RECORD, "a solver takes more or less than it did: if that is meant, solve it on each kernel, then change the record");
}
const RECORD: [(Solver, (usize, u64)); 4] = [
    (Solver::MetalSubtree, (78, 4654616275216195220)),
    (Solver::MetalBreadth, (90, 11831274211444646858)),
    (Solver::Cubecl, (108, 2039765990444708382)),
    (Solver::Split, (30, 14408443215246785624)),
];

/// Pruned DCFR in f32 with exact bunching, on trips: always among the solves below. Until 2026-12-23 a hand that did not reach a skipped action
/// learned from a made-up value (`variants.rs`); with that put back, 16 of the 1,344 pruned combinations without lock, read or bonus come out
/// wrong, this one among them.
const PRUNED: [usize; 9] = [0, 0, 0, 2, 0, 0, 0, 1, 0];

/// A reason is found whatever else is in the way: the variant's is the same on the split as on the GPU, beside any storage and bunching.
#[test]
fn no_reason_hides_another() {
    for ask in every().map(ask_at) {
        let gpus = [Solver::Split, Solver::MetalSubtree, Solver::MetalBreadth, Solver::Cubecl];
        let of = gpus.map(|on| refusal_about(&ask, on, About::Method));
        let alone = Ask { rows: if ask.sums { Rows::F32 } else { Rows::Compact }, bunching: None, locks: false, trust: false, bonus: false, ..ask };
        assert!(of.iter().all(|r| *r == of[0]) && of[0] == refusal(&alone, Solver::Cubecl).map(|r| r.text), "{ask:?}: {of:?}");
    }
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
    fn value(&self, end: &multiway::payoff::HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

/// The same for three and four players (and two, by that engine): Monte Carlo on the CPU asks for itself. The GPU plan asks the list, so for it the
/// number taken is the record (its own rules said the same of each of these games at 761516f4f).
#[test]
#[cfg_attr(miri, ignore = "hundreds of trees")]
fn the_list_says_what_the_solvers_for_more_players_say() {
    use multiway::{inputs, payoff::PayoffModel, solver::build_without_sums, tree::UNIT};
    let ranges: Vec<Vec<f32>> = ["AA", "QJs", "99", "T9s"].iter().map(|r| Range::parse(r).unwrap().0.to_vec()).collect();
    let mut taken = [0; 2];
    for (n, algorithm, k) in (2..=4).flat_map(|n| crate::support::variants(Solver::ManyCpu).flat_map(move |a| (0..96).map(move |k| (n, a, k)))) {
        let (packed, low, hold, folded, locked, kind) = (k & 1 > 0, k & 2 > 0, k & 4 > 0, k & 8 > 0, k & 16 > 0, [Kind::Fast, Kind::General, Kind::Brute][k / 32]);
        let stacks = vec![20 * UNIT; n];
        let menu = StreetSizes { allin: true, ..Default::default() };
        let tree = inputs::plain(parse_board("Ks7s2c4c9d").unwrap(), 10 * UNIT, stacks.clone(), std::array::from_fn(|_| menu.clone()), 1, UNIT, [false; 6]);
        let payoff = PayoffModel::new(Arc::new(Chips), (0..n).collect(), stacks, 10 * UNIT, Default::default(), None, UNIT).unwrap();
        let mk = || inputs::Spot { tree: &tree, ranges: &ranges[..n], payoff: &payoff }.game(&multiway::solver::Build::without_bunching(kind, 1 << 30, Some(packed))).unwrap();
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
            method: algorithm,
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
            CfrVariant::Mccfr => assert_eq!(g.mccfr(1, &mut 7).is_err(), cpu.is_some(), "{ask:?}: {cpu:?}"),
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

// ---------------------------------------------------------------- the generated test

/// Two suits twice each, three of a suit (two ways), four, two pairs of suits alike, trips.
const TURNS: [&str; 6] = ["Ks8s4d7d", "Ks7s2s4d", "8s6s5s2c", "8s6s5s2s", "KsKh4d7c", "7s7h7d2c"];
const FLOPS: [&str; 2] = ["Ks8s4d", "9s7s5s"];

/// Combinations of `asks` (by value of each part) in which every two values that go together somewhere meet twice.
fn pairs(asks: &[[usize; 9]]) -> Vec<[usize; 9]> {
    let two = |i: &[usize; 9]| -> Vec<[usize; 4]> { (0..9).flat_map(|a| (a + 1..9).map(move |b| (a, b))).map(|(a, b)| [a, i[a], b, i[b]]).collect() };
    let mut left: std::collections::HashMap<[usize; 4], usize> = asks.iter().flat_map(two).map(|p| (p, 2)).collect();
    let (mut out, mut x) = (vec![], 88172645463325252u64);
    while !left.is_empty() {
        // The best of some drawn at random, one of which has a pair that is missing.
        let missing = *left.keys().min().unwrap();
        let mut draw = |only: bool| loop {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let i = asks[x as usize % asks.len()];
            if !only || i[missing[0]] == missing[1] && i[missing[2]] == missing[3] {
                return i;
            }
        };
        let some: Vec<_> = (0..40).map(|n| draw(n == 0)).collect();
        let best = some.into_iter().max_by_key(|i| two(i).iter().filter(|p| left.contains_key(*p)).count()).unwrap();
        for p in two(&best) {
            if let Some(n) = left.get_mut(&p) {
                *n -= 1;
                if *n == 0 {
                    left.remove(&p);
                }
            }
        }
        out.push(best);
    }
    out
}

/// What a game says of its answer, in shares of what the pot is worth: EVs and gains.
type Said = ([f64; 2], [f64; 2]);

fn said(g: &Game) -> Said {
    let unit = if g.payoff.is_some() { 8.0 } else { g.cfg.pot };
    let (ev, gain) = match g.trust_readout() {
        Some(r) => ([r.ev_vs_read, r.ev_vs_free], [r.exploitability; 2]),
        None => (g.ev_fast(), g.exploitability_per_player()),
    };
    (ev.map(|x| x / unit), gain.map(|x| x / unit))
}

fn apart(a: Said, b: Said) -> f64 {
    (0..2).map(|p| (a.0[p] - b.0[p]).abs().max((a.1[p] - b.1[p]).abs())).fold(0.0, f64::max)
}

/// Solves the combinations `list` on `boards` with `run` and returns what is wrong. A solve on the suit-reduced tree is right when no left-out card had to be
/// walked on its own, what it reports is what its answer has with every suit written out, it converges, and its EVs are those of the same game
/// (payoff, folded cards, locks, read, bonus) solved plainly: f32, DCFR, the full tree. One answer for every storage and method.
fn wrong(list: &[[usize; 9]], boards: &[&str], run: &(dyn Fn(&mut Game, u32) -> Result<(), Error> + Sync), parallel: bool) -> Vec<String> {
    use rayon::prelude::*;
    use std::collections::HashMap;
    let started = std::time::Instant::now();
    // Three settings of each game: the board and what an ask does not tell apart.
    let setting = |i: &[usize; 9]| {
        let part = i[2] + 3 * (i[3] + 4 * (i[4] + 2 * (i[5] + 2 * i[6])));
        let v = (i[0] + i[1] + i[7] + i[8]) % 3;
        (part, v, boards[(part + 5 * v) % boards.len()], part * 5 + v * 7)
    };
    let short = if boards == FLOPS { 3 } else { 1 };
    let mut games: Vec<_> = list.iter().map(|i| (setting(i), *i)).collect();
    games.sort();
    games.dedup_by_key(|g| (g.0 .0, g.0 .1));
    let truth: HashMap<(usize, usize), Said> = games.par_iter().map(|((part, v, board, k), i)| {
        let ask = Ask { reduced: false, ..ask_at([0, 0, i[2], i[3], i[4], i[5], i[6], 0, 0]) };
        let mut g = game(&ask, board, *k).unwrap();
        (0..1200 / short).for_each(|_| g.iterate());
        ((*part, *v), said(&g))
    }).collect();
    eprintln!("{} games solved plainly, {:.0} s", truth.len(), started.elapsed().as_secs_f64());
    let one = |i: &[usize; 9]| -> Result<[f64; 2], String> {
        let (ask, (part, v, board, k)) = (ask_at(*i), setting(i));
        let what = |why: &dyn std::fmt::Display| format!("{ask:?} on {board}, setting {k}: {why}");
        let mut g = game(&ask, board, k).map_err(|e| what(&e))?;
        if !g.is_isomorphic() {
            return Err(what(&"the tree is not reduced"));
        }
        let is = truth[&(part, v)];
        let (mut says, mut done) = (said(&g), 0);
        for more in [300, 1200, 4500].map(|n| n / short) {
            run(&mut g, more).map_err(|e| what(&e))?;
            (says, done) = (said(&g), done + more);
            if off(&ask, says, is) <= 1.0 {
                break;
            }
        }
        if g.left_out_walks() > 0 {
            return Err(what(&format!("{} left-out cards walked on their own", g.left_out_walks())));
        }
        // (Written out, a free player starts again from the read: rnr.rs measures that one.)
        let mut two_trees = 0.0;
        if !ask.trust {
            g.unshare_rivers();
            g.expand_isomorphic();
            assert!(!g.is_isomorphic());
            two_trees = apart(says, said(&g));
            if two_trees > 2e-5 {
                return Err(what(&format!("says {says:?}, written out {:?}", said(&g))));
            }
        }
        let far = off(&ask, says, is);
        if far > 1.0 {
            return Err(what(&format!("after {done} iterations EVs and gains {says:?}, solved plainly {is:?}")));
        }
        Ok([two_trees, far])
    };
    let results: Vec<_> = if parallel { list.par_iter().map(one).collect() } else { list.iter().map(one).collect() };
    let most = results.iter().flatten().fold([0.0f64; 2], |m, r| std::array::from_fn(|i| m[i].max(r[i])));
    eprintln!("{} combinations, {:.0} s, {} of them wrong; the others at most {:.1e} of the pot between what is reported and written out, {:.2} of the bar from the plain solve",
        list.len(), started.elapsed().as_secs_f64(), results.iter().filter(|r| r.is_err()).count(), most[0], most[1]);
    results.into_iter().filter_map(Result::err).collect()
}

/// How far `says` is from the plain solve's `is`, 1 the most there may be. Gains: 0.4 % of the pot (forgetting the folded cards costs 0.8 % on these
/// turns), 1 % for the last iterate, which goes on moving (in the compact storage it stays about 0.5 % from the answer). A bonus is not in the
/// gains the readers give, so with one they say nothing. EVs: the same, and 1 % where two right answers can have different ones (tournament
/// payoffs, a bonus: not a game of what one wins the other loses).
fn off(ask: &Ask, says: Said, is: Said) -> f64 {
    let most = |s: Said| s.1[0].max(s.1[1]);
    let bar = if ask.sums { 0.004 } else { 0.01 };
    let ev = (0..2).map(|p| (says.0[p] - is.0[p]).abs()).fold(0.0, f64::max);
    let gain = if ask.bonus { 0.0 } else { (most(says) - most(is)) / bar };
    gain.max(ev / if ask.bonus || ask.payoff == Payoff::Tournament { 0.01 } else { bar })
}

/// Features together on the CPU, on turns with matching suits: every two; or, `some` (n, k), each n-th combination from the k-th on, and with all of
/// them every two on flops.
fn on_the_cpu(some: Option<(usize, usize)>) {
    let can: Vec<_> = every().filter(|&i| refusal(&ask_at(i), Solver::Cpu).is_none()).collect();
    let of = |v: &[[usize; 9]]| some.map(|(n, k)| v.iter().copied().skip(k).step_by(n).collect::<Vec<_>>());
    let mut list = of(&can).unwrap_or_else(|| pairs(&can));
    if !list.contains(&PRUNED) {
        list.push(PRUNED);
    }
    eprintln!("{} of {} combinations are on the list, {} solved here", can.len(), every().count(), list.len());
    let run = |g: &mut Game, n| {
        (0..n).for_each(|_| g.iterate());
        Ok(())
    };
    let mut bad = wrong(&list, &TURNS, &run, true);
    if some == Some((1, 0)) {
        bad.extend(wrong(&pairs(&can), &FLOPS, &run, true));
    }
    bad.iter().for_each(|b| eprintln!("WRONG {b}"));
    assert!(bad.is_empty(), "{} of {} wrong, the first: {}", bad.len(), list.len(), bad[0]);
}

#[test]
#[cfg_attr(miri, ignore = "hundreds of solves")]
fn features_solve_together_on_reduced_trees() {
    on_the_cpu(all_of_them().then_some((1, 0)));
}

#[test]
#[ignore = "nightly: thousands of solves (ci.yml runs the nightly_ tests on its schedule)"]
fn nightly_every_combination_solves_on_reduced_trees() {
    // A fifth a night, all of them in five; at once (about an hour): the test above with THETA_EVERY_COMBINATION=1.
    let day = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs() as usize / 86_400;
    on_the_cpu(Some((5, day % 5)));
}

/// The test above sees a solver that lets suit twins part, and one that forgets the rake or the folded cards.
#[test]
#[cfg_attr(miri, ignore = "dozens of solves")]
fn a_solver_that_forgets_a_feature_is_seen() {
    let on = |bunching, payoff| [0usize, 0, payoff, bunching, 0, 0, 0, 0, 0];
    let wrongs = |i, run: &(dyn Fn(&mut Game, u32) -> Result<(), Error> + Sync)| wrong(&[i], &TURNS, run, true).pop().unwrap_or_default();
    let solve = |g: &mut Game, n| (0..n).for_each(|_| g.iterate());
    let plant = wrongs(on(0, 2), &|g, n| { solve(g, n); crate::twins_tests::part(g); Ok(()) });
    assert!(plant.contains("walked on their own"), "{plant}");
    let plant = wrongs(on(0, 1), &|g, n| {
        let rake = std::mem::take(&mut g.rake_fraction);
        solve(g, n);
        g.rake_fraction = rake;
        Ok(())
    });
    assert!(plant.contains("solved plainly"), "{plant}");
    let plant = wrongs(on(1, 0), &|g, n| {
        let folded = g.t.bunching.take();
        solve(g, n);
        g.t.bunching = folded;
        Ok(())
    });
    assert!(plant.contains("solved plainly"), "{plant}");
}

/// The same on every GPU kernel here. (The split solves the tree written out.)
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
#[test]
#[cfg_attr(miri, ignore = "GPU drivers cannot run under Miri")]
fn features_solve_together_on_every_gpu_kernel() {
    use crate::each_device::{devices, iterate_on, TestDevice};
    use theta_runtime::device::Kernel;
    for d in devices() {
        let on = match d {
            TestDevice::Gpu(Kernel::MetalSubtree) => Solver::MetalSubtree,
            TestDevice::Gpu(Kernel::MetalBf) => Solver::MetalBreadth,
            TestDevice::Gpu(Kernel::Cubecl) => Solver::Cubecl,
            _ => continue,
        };
        // (Exact bunching has the tree written out for a GPU: `keeps_reduced`.)
        let can: Vec<_> = every().filter(|&i| i[3] != 2 && [on, Solver::Cpu].iter().all(|&s| refusal(&ask_at(i), s).is_none())).collect();
        let list = if all_of_them() { can.clone() } else { pairs(&can) };
        eprintln!("{on:?}: {} combinations are on the list, {} solved here", can.len(), list.len());
        let bad = wrong(&list, &TURNS, &|g, n| iterate_on(d, g, n), false);
        assert!(bad.is_empty(), "{on:?}: {} of {} wrong: {bad:#?}", bad.len(), list.len());
    }
}

/// The GPU kernels for more players get four numbers of a rule (`gpu_multiway_plan.rs: iterate`): in every rule they take, the others say nothing.
#[test]
fn the_numbers_a_gpu_of_more_players_does_not_get_are_neutral() {
    for v in crate::support::variants(Solver::ManyGpu) {
        for t in (1..300).chain([5_000]) {
            let crate::kernel::Step { pos: _, neg: _, strat: _, clip: _, predictive, hat, pred, inst, adaptive } = v.step(t);
            assert_eq!((predictive, hat, pred, inst, adaptive), (false, 1.0, 1.0, 1.0, None), "{} in round {t}", v.name());
        }
    }
}
