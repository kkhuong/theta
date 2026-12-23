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

/// Every kernel on the merged tree, a turn and a flop, f32 with sums and the last iterate: within the bar of the CPU's
/// solve of the same merged tree (`gpu_check::gpu_vs_cpu`) and of the CPU's solve of the full build, and the tree is
/// still merged after the GPU solve (solved as it is, not expanded).
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn dead_river_trees_match_the_cpu_on_every_kernel() {
    let boards: &[&str] = if gpu_check::small_spots() {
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
/// unmerged solve (exploitability and EVs within 0.2 % of the pot, the locked rows untouched). Each kernel against its
/// own unmerged solve, not against the CPU: on this locked spot the Metal breadth-first kernel ends far less exploitable
/// than the CPU, the Metal subtree and CubeCL kernels, merged or not (a pre-existing gap, reported in
/// results/dead_rivers_gpu_2026-12-23/README.md).
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn dead_river_trees_with_a_nodelock_match_the_unmerged_tree() {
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
        let solve = |dead: bool| {
            let mut g = locked(dead);
            g.unpark_last_iterate();
            g.settle();
            let before = gpu_check::frozen_rows(&g);
            run(&mut g, 60).unwrap_or_else(|e| panic!("{name}: {e}"));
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
        let (gm, gu) = (solve(true), solve(false));
        match crate::gpu_answer_agrees(&gm, &gu) {
            Ok(w) => eprintln!("dead-rivers locked on {name}: merged vs unmerged: {w}"),
            Err(w) => panic!("dead-rivers locked on {name}: merged vs unmerged: {w}"),
        }
    }
}

/// A tighter check than the bars, where f32 rounding has not compounded yet: a tight 3-bet pot on Ah9d4c (TT+, AQ+, KQs
/// vs 99+, AJ+, KQ), flop bets, merged and unmerged, after 1 and 2 iterations on each kernel: exploitability and EVs
/// within 1e-6 of the pot of each other (measured: equal after 1, about 1e-8 of the pot after 2). Later the f32 runs
/// drift apart chaotically, merged or not, as each drifts from the CPU (results/dead_rivers_gpu_2026-12-23).
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn dead_river_trees_match_the_unmerged_tree_in_the_first_iterations() {
    let mk = |dead: bool| {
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
        let g = Game::with_dead_rivers(cfg, [&r[0], &r[1]], opts, dead).unwrap();
        assert_eq!(identity_mirrors(&g.root) > 0, dead);
        g
    };
    for (name, run) in gpu_check::kernels() {
        for n in [1u32, 2] {
            let (mut x, mut y) = (mk(true), mk(false));
            run(&mut x, n).unwrap_or_else(|e| panic!("{name}: {e}"));
            run(&mut y, n).unwrap_or_else(|e| panic!("{name}: {e}"));
            let tol = 1e-6 * x.cfg.pot;
            let (ex, ey) = (x.exploitability_fast().0, y.exploitability_fast().0);
            let (vx, vy) = (x.ev_fast(), y.ev_fast());
            eprintln!(
                "{name}, {n} iterations: merged {ex:.6} unmerged {ey:.6}, EV {vx:?} vs {vy:?}"
            );
            assert!(
                (ex - ey).abs() < tol,
                "{name}, {n} iterations: exploitability merged {ex} vs unmerged {ey}"
            );
            assert!(
                (0..2).all(|p| (vx[p] - vy[p]).abs() < tol),
                "{name}, {n} iterations: EV {vx:?} vs {vy:?}"
            );
        }
    }
}
