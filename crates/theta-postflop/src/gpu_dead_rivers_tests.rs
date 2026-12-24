//! Dead-card rivers on the GPU kernels (2026-12-23, branch theta-dead-rivers-gpu). `tree::Builder::dead_rivers` builds
//! one river subtree for rivers of one rank that no hand of either range holds, in suits that cannot make a flush; the
//! others are mirrors with the identity permutation (`tree::IDENTITY_PAIR`, `subtree_plan::hand_perms`' 7th row). The
//! Metal breadth-first and subtree kernels and the CubeCL kernel solve such a tree as it is (left-out rivers read
//! through their twin) and must give the CPU's answer: the CPU's solve of the same merged tree and the CPU's solve of the
//! full (unmerged) build, within the GPU tests' bars (`gpu_check::Bar`).

use crate::cards::parse_board;
use crate::gpu_check::{self, Bar};
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::{Node, TreeConfig, IDENTITY_PAIR};
use crate::Game;

const LI: crate::kernel::KernelOptions = crate::kernel::KernelOptions {
    variant: crate::kernel::CfrVariant::DcfrPlus,
    prune: None,
    last_iterate: true,
};

/// A narrow 4-bet pot (QQ+, AK, A5s vs QQ+, AK: no hand holds a 3, 6, 8, 9, T or J) on `board` (a turn or a flop with
/// no flop or turn bets, so the tree stays small), suit-isomorphic, the dead-card river merge on or off; `li`: the last
/// iterate (DCFR+, no sums).
pub(crate) fn dead_game(board: &str, li: bool, dead: bool) -> Game {
    let flop = parse_board(board).unwrap().len() == 3;
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 4400.0,
        eff_stack: 3000.0,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![66.0] };
            cfg.sizes[p][st].allin = true;
        }
    }
    let r = [
        Range::parse("QQ+,AKs,AKo,A5s").unwrap(),
        Range::parse("QQ+,AKs,AKo").unwrap(),
    ];
    let build = || {
        Game::with_dead_rivers(
            cfg.clone(),
            [&r[0], &r[1]],
            BuildOptions {
                compressed: false,
                isomorphic: true,
            },
            dead,
        )
        .unwrap()
    };
    let g = if li {
        let mut g = crate::tree::build_without_sums(build);
        g.set_kernel_options(LI);
        g
    } else {
        build()
    };
    assert_eq!(
        identity_mirrors(&g.root) > 0,
        dead,
        "{board} dead {dead}: identity mirrors"
    );
    g
}

/// The dead-card rivers' mirrors (`IDENTITY_PAIR`) in the tree.
pub(crate) fn identity_mirrors(n: &Node) -> usize {
    match n {
        Node::Action(a) => a.children.iter().map(identity_mirrors).sum(),
        Node::Chance(c) => {
            c.mirrors.iter().filter(|m| m.pair == IDENTITY_PAIR).count()
                + c.built_children()
                    .iter()
                    .map(identity_mirrors)
                    .sum::<usize>()
        }
        _ => 0,
    }
}

/// The largest gap between two trees' regrets at the decisions above the river (the same decisions, merged or not), as a
/// share of the pot times the hand weight the acting player faces. Not diluted by how rarely a line is reached, so one
/// wrong mirror under one turn card shows, which the root's EVs average away.
fn regret_gap_above_rivers(a: &Game, b: &Game) -> f64 {
    fn walk(g: &Game, x: &Node, y: &Node, worst: &mut f64) {
        match (x, y) {
            (Node::Action(x), Node::Action(y)) => {
                let faced: f64 = g.t.weights[1 - x.player].iter().map(|&w| w as f64).sum();
                assert_eq!(x.regrets.len(), y.regrets.len());
                for (p, q) in x.regrets.iter().zip(y.regrets.iter()) {
                    *worst = worst.max((p - q).abs() as f64 / (g.cfg.pot * faced));
                }
                for (x, y) in x.children.iter().zip(&y.children) {
                    walk(g, x, y, worst);
                }
            }
            (Node::Chance(x), Node::Chance(y)) if x.board.len() == 3 => {
                assert_eq!(x.cards[..], y.cards[..]);
                for (x, y) in x.children().iter().zip(y.children()) {
                    walk(g, x, y, worst);
                }
            }
            _ => {}
        }
    }
    let mut worst = 0.0;
    walk(a, &a.root, &b.root, &mut worst);
    worst
}

/// Plants the defect the regret bar is there for: the `nth` dead-card river's mirror (in tree order) reads the next
/// built river instead of its own. Returns the card.
fn misplace_one_mirror(n: &mut Node, nth: &mut usize) -> Option<crate::cards::Card> {
    match n {
        Node::Action(a) => a
            .children
            .iter_mut()
            .find_map(|c| misplace_one_mirror(c, nth)),
        Node::Chance(c) if c.board.len() == 4 => {
            let built = c.cards.len();
            for m in c.mirrors.iter_mut().filter(|m| m.pair == IDENTITY_PAIR) {
                if *nth == 0 {
                    m.rep = (m.rep + 1) % built;
                    return Some(m.card);
                }
                *nth -= 1;
            }
            None
        }
        Node::Chance(c) => c
            .children_mut()
            .iter_mut()
            .find_map(|c| misplace_one_mirror(c, nth)),
        _ => None,
    }
}

/// Whether a test is left out: a dead-card river is a river deal, so every test here needs a turn or a flop, and
/// `THETA_GPU_TEST_SPOTS=small` runs rivers only.
fn skip_chance_nodes() -> bool {
    let skip = gpu_check::small_spots();
    if skip {
        eprintln!("skipped: THETA_GPU_TEST_SPOTS=small (dead-card rivers need a river deal)");
    }
    skip
}

/// The last iterate against the CPU's, on average over five stops (280 to 320 iterations). One stop is a coin toss: the
/// last iterate's exploitability swings with one bit of rounding (on the turn, 290 iterations, the CPU gives 4.8 and
/// the CPU with IP's weights moved by 2^-22 gives 11.5), so `Bar::LastIterate`'s limits (1.5x the CPU's + 0.02 % of the
/// pot; EVs within 0.5 % of the pot, frequencies within 5 points) hold the mean exploitability, and every stop's EVs
/// and frequencies. The tree must still be merged at each stop.
fn last_iterate_on_average(class: &str, make: &dyn Fn() -> Game, (name, run): gpu_check::Kernel) {
    let (mut cpu, mut g) = (make(), make());
    g.unpark_last_iterate();
    g.settle();
    let pot = cpu.cfg.pot;
    let stops = [280u32, 290, 300, 310, 320];
    let (mut done, mut sum) = (0, (0.0, 0.0));
    for stop in stops {
        for _ in done..stop {
            cpu.iterate();
        }
        run(&mut g, stop - done).unwrap_or_else(|e| panic!("{class} on {name}: refused: {e}"));
        done = stop;
        assert!(
            identity_mirrors(&g.root) > 0,
            "{class} on {name}: the GPU expanded the merged tree"
        );
        g.unpark_last_iterate();
        assert_eq!(g.iteration, cpu.iteration, "{class} on {name}: iterations");
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        let ev = (0..2).map(|p| (vc[p] - vg[p]).abs()).fold(0.0, f64::max);
        let freq = gpu_check::freq_gap(&cpu, &g);
        eprintln!("{class} on {name}, {stop} iterations: exploitability CPU {ec:.5} GPU {eg:.5}, EV gap {ev:.5}, frequencies {freq:.3} points");
        assert!(
            ev < 5e-3 * pot && freq <= 5.0,
            "{class} on {name}, {stop} iterations: EV gap {ev}, frequencies {freq} points"
        );
        sum = (
            sum.0 + ec / stops.len() as f64,
            sum.1 + eg / stops.len() as f64,
        );
    }
    eprintln!(
        "{class} on {name}: mean exploitability CPU {:.5} GPU {:.5}",
        sum.0, sum.1
    );
    assert!(
        sum.1 <= 1.5 * sum.0 + 2e-4 * pot,
        "{class} on {name}: mean exploitability CPU {} GPU {}",
        sum.0,
        sum.1
    );
}

/// For a kernel with f32 terminal sums, where the frequency bar does not hold: its solve is as good as the CPU's, not
/// stuck beside it. After 400 iterations its exploitability (the CPU's f64 best response of the kernel's strategy) is
/// at most 1.5x the CPU's + 0.005 % of the pot, and the EVs are within 0.005 % of the pot.
fn equally_good_later(class: &str, make: &dyn Fn() -> Game, (name, run): gpu_check::Kernel) {
    const ITERS: u32 = 400;
    let mut cpu = make();
    for _ in 0..ITERS {
        cpu.iterate();
    }
    let mut g = make();
    g.unpark_last_iterate();
    g.settle();
    run(&mut g, ITERS).unwrap_or_else(|e| panic!("{class} on {name}: {e}"));
    let pot = cpu.cfg.pot;
    let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
    let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
    let ev = (0..2).map(|p| (vc[p] - vg[p]).abs()).fold(0.0, f64::max);
    eprintln!("{class} on {name}, {ITERS} iterations: exploitability CPU {ec:.5} GPU {eg:.5}, EV gap {ev:.5}, frequencies {:.3} points", gpu_check::freq_gap(&cpu, &g));
    assert!(
        eg <= 1.5 * ec + 5e-5 * pot && ev < 5e-5 * pot,
        "{class} on {name}, {ITERS} iterations: exploitability CPU {ec} GPU {eg}, EV gap {ev}"
    );
}

/// Every kernel on the merged tree, a turn and a flop, f32 with sums and the last iterate: within the bar of the CPU's
/// solve of the same merged tree (`gpu_check::gpu_vs_cpu`) and of the CPU's solve of the full build, and the tree is
/// still merged after the GPU solve (solved as it is, not expanded). `medium` (lavapipe in CI): the turn only, the flop
/// takes about nine minutes there.
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn dead_river_trees_match_the_cpu_on_every_kernel() {
    if skip_chance_nodes() {
        return;
    }
    let boards: &[&str] = if gpu_check::spots() == "medium" {
        &["Ks 7d 2c 4h"]
    } else {
        &["Ks 7d 2c 4h", "Ks 7d 2c"]
    };
    for &board in boards {
        for li in [false, true] {
            let (iters, bar) = if li {
                (300, Bar::LastIterate)
            } else {
                (60, Bar::F32)
            };
            let class = format!("dead-rivers {board}{}", if li { " li" } else { "" });
            let make_on = || dead_game(board, li, true);
            let (mut cpu_on, mut cpu_off) = (make_on(), dead_game(board, li, false));
            for _ in 0..iters {
                cpu_on.iterate();
                cpu_off.iterate();
            }
            // The CPU's two builds agree (the merge is exact; tests/dead_rivers.rs checks it closer).
            let pot = cpu_on.cfg.pot;
            let (e_on, e_off) = (
                cpu_on.exploitability_fast().0,
                cpu_off.exploitability_fast().0,
            );
            assert!(
                (e_on - e_off).abs() < 1e-5 * pot,
                "{class}: CPU merged {e_on} vs full {e_off}"
            );
            for k in gpu_check::kernels() {
                if li {
                    last_iterate_on_average(&class, &make_on, k);
                    continue;
                }
                // Split terminal sums (Metal, CUDA) keep the strict bar. With f32 sums (Vulkan: the device's compiler
                // breaks double-float arithmetic) this spot settles on another equilibrium, 5 points away and equally
                // good, and so does the CPU with f32 terminal sums: there the solve's quality is checked instead.
                let note = gpu_check::f32_sums(k.0, &mut make_on());
                let bar = match (&note, bar) {
                    (Some(why), Bar::F32) => {
                        eprintln!(
                            "{class} on {}: exploitability and EVs only, no frequency bar: {why}",
                            k.0
                        );
                        equally_good_later(&class, &make_on, k);
                        Bar::F32Sums
                    }
                    _ => bar,
                };
                let gap = gpu_check::gpu_vs_cpu(&class, &make_on, &mut cpu_on, None, iters, k, bar)
                    .unwrap_or_else(|e| panic!("{class} on {}: refused: {e}", k.0));
                // Against the full build, and still merged afterwards.
                let mut g = make_on();
                g.unpark_last_iterate();
                g.settle();
                (k.1)(&mut g, iters).unwrap();
                assert!(
                    identity_mirrors(&g.root) > 0,
                    "{class} on {}: the GPU expanded the merged tree",
                    k.0
                );
                g.unpark_last_iterate();
                let (eg, vg, vf) = (g.exploitability_fast().0, g.ev_fast(), cpu_off.ev_fast());
                let ev = (0..2).map(|p| (vg[p] - vf[p]).abs()).fold(0.0, f64::max);
                let ok = match bar {
                    Bar::LastIterate => eg <= 1.5 * e_off + 2e-4 * pot && ev < 5e-3 * pot,
                    _ => (eg - e_off).abs() < 2e-3 * pot && ev < 2e-3 * pot,
                };
                eprintln!("{class} on {}: GPU merged {eg:.5} vs CPU full {e_off:.5}, EV gap {ev:.5} (vs CPU merged {:.5})", k.0, gap.exploit_cpu);
                assert!(
                    ok,
                    "{class} on {}: GPU merged {eg} vs CPU full {e_off}, EV gap {ev}",
                    k.0
                );
            }
        }
    }
}

/// A nodelock above the rivers keeps the merge (`Game::attach_at`): the turn's first decision locked to a mixed row per
/// hand. The CPU's merged and unmerged locked solves agree, and each kernel's merged solve agrees with the same kernel's
/// unmerged solve, the locked rows untouched: after 5 iterations exploitability and EVs within 1e-5 of the pot, after 60
/// within 0.2 %. The early bar is the one that sees a wrong mirror (lavapipe, shares of the pot: every mirror reading the
/// wrong river 2.6e-3 and 2.0e-3, weights nudged by 2^-23 to 2^-19 on the unmerged tree at most 3.0e-8 and 2.5e-8; after
/// 60 iterations that defect is down to 1.2e-3 and 2.0e-4, inside 0.2 %). Each kernel against its own unmerged solve, not against the CPU: on this locked spot the Metal breadth-first kernel ends far less exploitable
/// than the CPU, the Metal subtree and CubeCL kernels, merged or not (a pre-existing gap, reported in
/// results/dead_rivers_gpu_2026-12-23/README.md).
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn dead_river_trees_with_a_nodelock_match_the_unmerged_tree() {
    if skip_chance_nodes() {
        return;
    }
    let locked = |dead: bool| {
        let mut g = dead_game("Ks 7d 2c 4h", false, dead);
        let (p, st) = g.strategy_at("r:0").unwrap();
        let n = g.t.hands[p].len();
        let row: Vec<f32> = (0..st.len())
            .map(|k| 1.0 + ((k % n) * 3 + k / n) as f32 % 4.0)
            .collect();
        g.lock_strategy("r:0", &row, None).unwrap();
        assert_eq!(
            identity_mirrors(&g.root) > 0,
            dead,
            "a lock above the rivers keeps the merge"
        );
        g
    };
    let (mut on, mut off) = (locked(true), locked(false));
    for _ in 0..60 {
        on.iterate();
        off.iterate();
    }
    let pot = on.cfg.pot;
    let (a, b) = (on.exploitability_fast().0, off.exploitability_fast().0);
    assert!(
        (a - b).abs() < 1e-5 * pot,
        "locked: CPU merged {a} vs unmerged {b}"
    );
    for (name, run) in gpu_check::kernels() {
        let solve = |dead: bool, iters: u32| {
            let mut g = locked(dead);
            g.unpark_last_iterate();
            g.settle();
            let before = gpu_check::frozen_rows(&g);
            run(&mut g, iters).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(
                before,
                gpu_check::frozen_rows(&g),
                "{name}: a locked row changed"
            );
            assert_eq!(
                identity_mirrors(&g.root) > 0,
                dead,
                "{name}: the merge after the solve"
            );
            g
        };
        let (gm, gu) = (solve(true, 5), solve(false, 5));
        let exploit = (gm.exploitability_fast().0 - gu.exploitability_fast().0).abs() / pot;
        let (vm, vu) = (gm.ev_fast(), gu.ev_fast());
        let ev = (0..2).map(|p| (vm[p] - vu[p]).abs()).fold(0.0, f64::max) / pot;
        eprintln!("dead-rivers locked on {name}, 5 iterations: merged vs unmerged: exploitability {exploit:.1e}, EV {ev:.1e} of the pot");
        assert!(
            exploit < 1e-5 && ev < 1e-5,
            "dead-rivers locked on {name}, 5 iterations: merged vs unmerged: exploitability {exploit:.1e}, EV {ev:.1e} of the pot"
        );
        let (gm, gu) = (solve(true, 60), solve(false, 60));
        match crate::gpu_answer_agrees(&gm, &gu) {
            Ok(w) => eprintln!("dead-rivers locked on {name}: merged vs unmerged: {w}"),
            Err(w) => panic!("dead-rivers locked on {name}: merged vs unmerged: {w}"),
        }
    }
}

/// A tighter check than the bars, where f32 rounding has not compounded yet: a tight 3-bet pot on Ah9d4c (TT+, AQ+, KQs
/// vs 99+, AJ+, KQ), flop bets, merged and unmerged, after 1 and 2 iterations on each kernel: exploitability and EVs
/// within 1e-6 of the pot of each other (measured: equal after 1, about 1e-8 of the pot after 2). Later the f32 runs
/// drift apart chaotically, merged or not, as each drifts from the CPU (results/dead_rivers_gpu_2026-12-23). The last
/// iterate too (its own shader on Metal), where the bar on a finished solve is wide; after 2 iterations by its EVs alone.
/// Exactly one wrong mirror in the whole flop tree moves the EVs by 8e-8 of the pot, inside rounding: the regrets above
/// the rivers after 1 iteration see it (`REGRET_BAR`), which three planted ones prove on every kernel.
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn dead_river_trees_match_the_unmerged_tree_in_the_first_iterations() {
    if skip_chance_nodes() {
        return;
    }
    let mk = |dead: bool, li: bool| {
        let mut cfg = TreeConfig {
            board: parse_board("Ah9d4c").unwrap(),
            pot: 1990.0,
            eff_stack: 3080.0,
            cap: 2,
            ..Default::default()
        };
        for p in 0..2 {
            for (st, b) in [Some(25.0), Some(50.0), None].into_iter().enumerate() {
                cfg.sizes[p][st].bet = b.into_iter().collect();
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = [
            Range::parse("TT+,AQs+,AQo+,KQs").unwrap(),
            Range::parse("99+,AJs+,AJo+,KQs,KQo").unwrap(),
        ];
        let opts = BuildOptions {
            compressed: false,
            isomorphic: true,
        };
        let build = || Game::with_dead_rivers(cfg.clone(), [&r[0], &r[1]], opts, dead).unwrap();
        let g = if li {
            let mut g = crate::tree::build_without_sums(build);
            g.set_kernel_options(LI);
            g
        } else {
            build()
        };
        assert_eq!(identity_mirrors(&g.root) > 0, dead);
        g
    };
    /// Of `regret_gap_above_rivers` after 1 iteration.
    const REGRET_BAR: f64 = 1e-6;
    for (name, run) in gpu_check::kernels() {
        for li in [false, true] {
            let solve = |mut g: Game| {
                g.unpark_last_iterate();
                g.settle();
                run(&mut g, 1).unwrap_or_else(|e| panic!("{name}: {e}"));
                g.unpark_last_iterate();
                g
            };
            let unmerged = solve(mk(false, li));
            let right = regret_gap_above_rivers(&solve(mk(true, li)), &unmerged);
            eprintln!("{name}, last iterate {li}: regrets above the rivers, merged vs unmerged: {right:.1e}");
            assert!(
                right < REGRET_BAR,
                "{name}, last iterate {li}: regrets above the rivers {right:.1e} apart"
            );
            let mirrors = identity_mirrors(&mk(true, li).root);
            for nth in [0, mirrors / 2, mirrors - 1] {
                let mut g = mk(true, li);
                let card =
                    misplace_one_mirror(&mut g.root, &mut { nth }).expect("a dead-card river");
                let wrong = regret_gap_above_rivers(&solve(g), &unmerged);
                eprintln!("{name}, last iterate {li}: mirror {nth} of {mirrors} ({}) misplaced: {wrong:.1e}", crate::cards::card_str(card));
                assert!(
                    wrong > 3.0 * REGRET_BAR,
                    "{name}, last iterate {li}: one wrong mirror not seen ({wrong:.1e})"
                );
            }
        }
        for (n, li) in [(1u32, false), (2, false), (1, true), (2, true)] {
            let name = if li {
                format!("{name} last iterate")
            } else {
                name.to_string()
            };
            let (mut x, mut y) = (mk(true, li), mk(false, li));
            for g in [&mut x, &mut y] {
                g.unpark_last_iterate();
                g.settle();
                run(g, n).unwrap_or_else(|e| panic!("{name}: {e}"));
                g.unpark_last_iterate();
            }
            let tol = 1e-6 * x.cfg.pot;
            let (ex, ey) = (x.exploitability_fast().0, y.exploitability_fast().0);
            let (vx, vy) = (x.ev_fast(), y.ev_fast());
            eprintln!(
                "{name}, {n} iterations: merged {ex:.6} unmerged {ey:.6}, EV {vx:?} vs {vy:?}"
            );
            // The last iterate's best response jumps with one bit of rounding: after 2 iterations, weights nudged by 2^-23
            // to 2^-19 on the unmerged tree move its exploitability by up to 2.8e-4 of the pot, as much as a planted defect
            // (3.3e-4), so no bar there. The EVs tell them apart: 1.5e-7 against 4.5e-5.
            if !(li && n == 2) {
                assert!(
                    (ex - ey).abs() < tol,
                    "{name}, {n} iterations: exploitability merged {ex} vs unmerged {ey}"
                );
            }
            assert!(
                (0..2).all(|p| (vx[p] - vy[p]).abs() < tol),
                "{name}, {n} iterations: EV {vx:?} vs {vy:?}"
            );
        }
    }
}
