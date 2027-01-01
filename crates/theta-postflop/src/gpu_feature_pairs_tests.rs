//! Features of the 2-way GPU kernels that came from different branches, turned on together (2026-12-24): tournament payoffs
//! (ICM over a whole field; a satellite, whose table counts from losing the pot, `TerminalTable::zero`), dead-card rivers
//! merged, the suit reduction, nodelocks, and every storage. Each has its own test against the CPU with the others off; two of
//! them can each be right alone and wrong together without a git conflict (3-way ICM with bunching was, 2026-12-24).
//!
//! Per cell, against the CPU's solve of the same game: after [`EARLY`] iterations, before rounding has compounded, both
//! players' EVs and best-response gains (a wrong payoff, mirror or lock shows here); after [`LATE`] the answer is as good as the
//! CPU's, held to what the CPU's own answers do when its weights move by a bit or two (in a satellite the last iterate's EVs move by
//! 1 to 4 % of the pot's worth that way), and what it reports is true: the reduced tree written out (`Game::expand_isomorphic`)
//! is as exploitable as it said. All in shares of what the pot is worth to the player. Locked rows stay as they were, bit for bit.

use theta_runtime::error::Error;
use crate::cards::parse_board;
use crate::gpu_check::{self, frozen_rows};
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::{CompactLevers, TreeConfig};
use crate::Game;

const EARLY: u32 = 3;
const LATE: u32 = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pay {
    Chips,
    /// 120 left, 18 paid.
    Tournament,
    /// Two big stacks almost sure of one of 100 equal prizes.
    Satellite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Storage {
    F32,
    Sixteen,
    LowMemory,
    Compact,
}

/// A 4-bet pot (QQ+, AK, A5s against QQ+, AK) with dead-card rivers; the compact storage builds them one by one.
fn game(board: &str, pay: Pay, storage: Storage, locked: bool) -> Game {
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 44.0,
        eff_stack: 30.0,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![66.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let r = [
        Range::parse("QQ+,AKs,AKo,A5s").unwrap(),
        Range::parse("QQ+,AKs,AKo").unwrap(),
    ];
    let opts = BuildOptions {
        compressed: storage == Storage::Sixteen,
        isomorphic: true,
    };
    let build = || {
        Game::with_dead_rivers(
            cfg.clone(),
            [&r[0], &r[1]],
            opts,
            storage != Storage::Compact,
        )
        .unwrap()
    };
    let mut g = match storage {
        Storage::F32 | Storage::Sixteen => build(),
        Storage::LowMemory => crate::tree::build_without_sums(build),
        Storage::Compact => crate::tree::build_compact_with(CompactLevers::OFF, build),
    };
    if matches!(storage, Storage::LowMemory | Storage::Compact) {
        g.set_kernel_options(crate::kernel::KernelOptions {
            variant: crate::kernel::CfrVariant::DcfrPlus,
            prune: None,
            last_iterate: true,
        });
    }
    assert_eq!(
        g.has_dead_rivers(),
        storage != Storage::Compact,
        "{board} {storage:?}: dead-card rivers"
    );
    match pay {
        Pay::Chips => {}
        Pay::Tournament => {
            let field: Vec<f64> = (0..118).map(|k| 8.0 + (k * 53 % 60) as f64).collect();
            let prizes: Vec<f64> = (0..18).map(|k| 100.0 / (k + 2) as f64).collect();
            g.set_icm([30.0, 44.0], &field, &prizes).unwrap();
        }
        Pay::Satellite => {
            let field: Vec<f64> = (0..148).map(|k| 8.0 + (k * 53 % 60) as f64).collect();
            g.set_icm([560.0, 640.0], &field, &[1.0; 100]).unwrap();
            let t = g.payoff.as_ref().unwrap();
            assert!(
                (0..2).all(|p| t.zero(p) != 0.0),
                "the table counts from losing the pot"
            );
        }
    }
    if locked {
        // OOP's first decision, mixed, the same for suit twins (a lock that parts them builds the full tree).
        let (p, st) = g.strategy_at("r:0").unwrap();
        let n = g.t.hands[p].len();
        let row: Vec<f32> = (0..st.len())
            .map(|k| 1.0 + ((k / n) * 2 + (g.t.hands[p][k % n].0 / 4) as usize) as f32 % 3.0)
            .collect();
        g.lock_strategy("r:0", &row, None).unwrap();
    }
    g
}

/// Each player's EV and best-response gain, in shares of what the pot is worth to that player.
fn measure(g: &Game) -> [[f64; 2]; 2] {
    let worth = [0, 1].map(|p| g.payoff.as_deref().map_or(g.cfg.pot, |t| t.swing(p).abs()));
    let zero = [0, 1].map(|p| g.payoff_zero(p));
    let (ev, gain) = (g.ev_fast(), g.exploitability_per_player());
    [
        [0, 1].map(|p| (ev[p] - zero[p]) / worth[p]),
        [0, 1].map(|p| gain[p] / worth[p]),
    ]
}

fn worst(a: [f64; 2], b: [f64; 2]) -> f64 {
    // A NaN stays one and fails every bar.
    (0..2)
        .map(|p| (a[p] - b[p]).abs())
        .fold(0.0, |m: f64, x| if x.is_nan() || x > m { x } else { m })
}

fn solve(mut g: Game, iters: u32, run: Option<gpu_check::Kernel>) -> Result<Game, Error> {
    g.unpark_last_iterate();
    g.settle();
    match run {
        Some((_, run)) => run(&mut g, iters)?,
        None => (0..iters).for_each(|_| g.iterate()),
    }
    g.unpark_last_iterate();
    g.set_compression(false);
    Ok(g)
}

/// The bar after [`EARLY`] iterations, about 20 times what software Vulkan measured (f32 4e-7, 16-bit 9e-7, compact 6e-5: rows
/// rounded at random). `the_early_bar_sees_a_wrong_payoff_or_mirror` shows what it is there for.
/// `f32_sums`: the device solves with plain f32 terminal sums (`gpu_check::f32_sums`); a hand that faces no compatible reach
/// then keeps a residue where the exact sum is 0, and the last iterate plays it pure (EV 9e-5 on software Vulkan).
fn early_bar(storage: Storage, f32_sums: bool) -> f64 {
    match storage {
        Storage::LowMemory if f32_sums => 5e-4,
        Storage::F32 | Storage::LowMemory => 1e-5,
        Storage::Sixteen => 2e-5,
        Storage::Compact => 1e-3,
    }
}

fn cell(board: &str, pay: Pay, storage: Storage, locked: bool) {
    let what = format!(
        "{board} {pay:?} {storage:?}{}",
        if locked { " locked" } else { "" }
    );
    let make = || game(board, pay, storage, locked);
    let last = matches!(storage, Storage::LowMemory | Storage::Compact);
    let cpu_early = measure(&solve(make(), EARLY, None).unwrap());
    // The CPU's answer, and with IP's weights 1, 2 and 4 bits larger.
    let cpu_late = [0, 1, 2, 4].map(|bits| {
        let mut g = make();
        g.t.weights[1]
            .iter_mut()
            .for_each(|w| *w *= 1.0 + bits as f32 * f32::EPSILON);
        measure(&solve(g, LATE, None).unwrap())
    });
    let top = |x: [f64; 2]| x[0].max(x[1]);
    let cpu_gain = cpu_late.iter().map(|m| top(m[1])).fold(0.0, f64::max);
    let cpu_spread = cpu_late
        .iter()
        .map(|m| worst(m[0], cpu_late[0][0]))
        .fold(0.0, f64::max);
    for k in gpu_check::kernels() {
        let g = match solve(make(), EARLY, Some(k)) {
            Ok(g) => g,
            // The one kernel of these with f32 rows only (the fallback on a Mac).
            Err(e)
                if k.0 == "metal breadth-first"
                    && matches!(storage, Storage::Sixteen | Storage::Compact) =>
            {
                eprintln!("{what} on {}: refused as expected ({e})", k.0);
                continue;
            }
            Err(e) => panic!("{what} on {}: refused: {e}", k.0),
        };
        let early = measure(&g);
        let (ev, gain) = (worst(early[0], cpu_early[0]), worst(early[1], cpu_early[1]));
        eprintln!(
            "{what} on {}, {EARLY} iterations: EV {ev:.1e}, gain {gain:.1e} of the pot's worth",
            k.0
        );
        // The last iterate's best response jumps with one bit of rounding this early (`gpu_dead_rivers_tests`: weights nudged by
        // 2^-23 move it by 2.8e-4 of the pot on the CPU alone), so there the EVs decide.
        let bar = early_bar(storage, gpu_check::f32_sums(k.0, &mut make()).is_some());
        assert!(
            ev < bar && (last || gain < bar),
            "{what} on {}, {EARLY} iterations: EV {ev:.1e}, gain {gain:.1e}",
            k.0
        );

        let mut g = solve(make(), LATE, Some(k)).unwrap();
        assert_eq!(
            frozen_rows(&solve(make(), 0, None).unwrap()),
            frozen_rows(&g),
            "{what} on {}: a locked row changed",
            k.0
        );
        let said = measure(&g);
        g.expand_isomorphic();
        let truly = measure(&g);
        let ev = worst(said[0], cpu_late[0][0]);
        eprintln!(
            "{what} on {}, {LATE} iterations: EV gap {ev:.1e} (the CPU's own {cpu_spread:.1e}), gain CPU {cpu_gain:.1e}, GPU {:.1e}, on the full tree {:.1e}",
            k.0,
            top(said[1]),
            top(truly[1])
        );
        assert!(
            worst(said[1], truly[1]) < 1e-4 && worst(said[0], truly[0]) < 1e-4,
            "{what} on {}: reported {said:?}, on the full tree {truly:?}",
            k.0
        );
        assert!(
            top(said[1]) <= 1.5 * cpu_gain + 2e-3 && ev <= 2.0 * cpu_spread + 3e-3,
            "{what} on {}: {said:?} against the CPU's {cpu_late:?}",
            k.0
        );
    }
}

/// Every payoff in every storage on a turn that keeps a suit swap (hearts and clubs) and has dead-card rivers; with a
/// nodelock too where the storage takes one (not 16-bit).
fn payoffs(storage: Storage) {
    if gpu_check::small_spots() {
        eprintln!("skipped: THETA_GPU_TEST_SPOTS=small (dead-card rivers need a river deal)");
        return;
    }
    for pay in [Pay::Chips, Pay::Tournament, Pay::Satellite] {
        for locked in [false, true] {
            if !(locked && storage == Storage::Sixteen) {
                cell("Ks 7s 2s 4d", pay, storage, locked);
            }
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn payoffs_dead_rivers_suits_and_locks_together_f32() {
    payoffs(Storage::F32);
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn payoffs_dead_rivers_and_suits_together_16bit() {
    payoffs(Storage::Sixteen);
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn payoffs_dead_rivers_suits_and_locks_together_low_memory() {
    payoffs(Storage::LowMemory);
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn payoffs_suits_and_locks_together_compact() {
    payoffs(Storage::Compact);
}

/// What a kernel that got one feature wrong beside the other would answer: chips paid instead of the prizes, and every
/// dead-card river read through another river than its own.
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn the_early_bar_sees_a_wrong_payoff_or_mirror() {
    fn misplace(n: &mut crate::tree::Node) -> usize {
        match n {
            crate::tree::Node::Action(a) => a.children.iter_mut().map(misplace).sum(),
            crate::tree::Node::Chance(c) => {
                let built = c.cards.len();
                let mut moved = 0;
                for m in c
                    .mirrors
                    .iter_mut()
                    .filter(|m| m.pair == crate::tree::IDENTITY_PAIR)
                {
                    m.rep = (m.rep + 1) % built;
                    moved += 1;
                }
                moved
            }
            _ => 0,
        }
    }
    if gpu_check::small_spots() {
        eprintln!("skipped: THETA_GPU_TEST_SPOTS=small (dead-card rivers need a river deal)");
        return;
    }
    let make = || game("Ks 7s 2s 4d", Pay::Tournament, Storage::F32, false);
    let right = measure(&solve(make(), EARLY, None).unwrap());
    for k in gpu_check::kernels() {
        let payoff = game("Ks 7s 2s 4d", Pay::Chips, Storage::F32, false);
        let mut mirrors = make();
        assert!(misplace(&mut mirrors.root) > 0);
        for (what, wrong) in [("the payoffs", payoff), ("the mirrors", mirrors)] {
            // Judged by the right game: its payoffs, its tree.
            let solved = solve(wrong, EARLY, Some(k)).unwrap();
            let mut judge = solve(make(), 0, None).unwrap();
            copy_rows(&mut judge.root, &solved.root);
            judge.iteration = solved.iteration;
            let m = measure(&judge);
            let gap = worst(m[0], right[0]).max(worst(m[1], right[1]));
            eprintln!("{what} wrong on {}: {gap:.1e} of the pot's worth", k.0);
            assert!(
                gap > 3.0 * early_bar(Storage::F32, false),
                "{what} wrong on {} not seen: {gap:.1e}",
                k.0
            );
        }
    }
}

fn copy_rows(to: &mut crate::tree::Node, from: &crate::tree::Node) {
    use crate::tree::Node;
    match (to, from) {
        (Node::Action(t), Node::Action(f)) => {
            t.regrets.copy_from_slice(&f.regrets);
            t.strat_sum.copy_from_slice(&f.strat_sum);
            t.children
                .iter_mut()
                .zip(&f.children)
                .for_each(|(t, f)| copy_rows(t, f));
        }
        (Node::Chance(t), Node::Chance(f)) => t
            .children_mut()
            .iter_mut()
            .zip(f.children())
            .for_each(|(t, f)| copy_rows(t, f)),
        _ => {}
    }
}
