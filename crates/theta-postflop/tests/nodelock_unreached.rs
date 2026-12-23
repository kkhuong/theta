//! Strategy sums behind a pruned line (results/zero_reach_fix_2026-12-23). A narrow 4-bet pot on Ks7d2c4h (pot
//! 4,400, 3,000 behind, no ante: the pot is dead money at the root) with OOP's whole turn range nodelocked to a mixed row
//! at `r:0`: facing the locked 2,904 bet no IP hand calls (each folds or moves in), so no IP hand reaches the river
//! after bet-call. Until 2026-12-23 the CPU walk (and the Metal subtree and CubeCL kernels) pruned that river for OOP
//! entirely, strategy sums included: OOP's average there stayed at the uniform 50/50 start while its current strategy
//! (which IP's regrets answer) had moved, IP's best response called and exploited the stale average, and the
//! exploitability read 128.7 chips (2.9 % of the pot) after 400 iterations. Metal breadth-first, whose f32 call
//! frequency stayed a hair above 0, read 0.07. The walks now keep updating the traverser's decisions below a node no
//! opponent hand reaches (results/b200_stall_2026-12-23, `fast::zero_opponent`), as an unpruned walk does: 0.065.

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::TreeConfig;
use theta_postflop::Game;

fn locked(variant: Option<CfrVariant>) -> Game {
    let mut cfg = TreeConfig {
        board: parse_board("Ks 7d 2c 4h").unwrap(),
        pot: 4400.0,
        eff_stack: 3000.0,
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
    let build = || {
        Game::with_options(
            cfg.clone(),
            [&r[0], &r[1]],
            BuildOptions {
                compressed: false,
                isomorphic: true,
            },
        )
        .unwrap()
    };
    let mut g = build();
    if let Some(variant) = variant {
        g.set_kernel_options(KernelOptions {
            variant,
            prune: None,
            last_iterate: false,
        });
    }
    let (p, st) = g.strategy_at("r:0").unwrap();
    let n = g.t.hands[p].len();
    let row: Vec<f32> = (0..st.len())
        .map(|k| 1.0 + ((k % n) * 3 + k / n) as f32 % 4.0)
        .collect();
    g.lock_strategy("r:0", &row, None).unwrap();
    g
}

/// The largest distance of any hand's row at `path` from uniform (0 = every hand still at its starting 1/n).
fn off_uniform(g: &Game, path: &str) -> f32 {
    let (p, st) = g.strategy_at(path).unwrap();
    let n = g.t.hands[p].len();
    let k = st.len() / n;
    st.iter()
        .map(|&x| (x - 1.0 / k as f32).abs())
        .fold(0.0, f32::max)
}

#[test]
fn a_pruned_line_keeps_its_strategy_sums() {
    let mut g = locked(None);
    for _ in 0..400 {
        g.iterate();
    }
    let pot = g.cfg.pot;
    // The setup: facing the locked 2,904 bet no IP hand calls (each folds or moves in).
    assert_eq!(g.children_at("r:0:b2904").unwrap(), ["f", "c", "b3000"]);
    let (_, facing) = g.strategy_at("r:0:b2904").unwrap();
    let n = facing.len() / 3;
    let call = facing[n..2 * n].iter().fold(0.0f32, |m, &x| m.max(x));
    assert!(call < 1e-6, "an IP hand calls the locked bet: {call}");
    let (e, br) = g.exploitability_fast();
    eprintln!(
        "exploitability {e} ({:.4} % of the pot), best responses {br:?}",
        e / pot * 100.0
    );
    // Before: 128.716 chips (2.93 % of the pot). After: 0.064. Breadth-first Metal: 0.07.
    assert!(
        e < 0.001 * pot,
        "exploitability {e} chips ({} % of the pot)",
        e / pot * 100.0
    );
    // OOP's first river decision behind the call (the first river card the tree builds): before the fix its average was
    // exactly the uniform start. (Deeper, behind IP's own river jam, IP's reach is 0 as well: OOP's regrets never move
    // there, so its current strategy and its average are both still uniform, and agree.)
    let card = g.children_at("r:0:b2904:c").unwrap()[0].clone();
    let path = format!("r:0:b2904:c:{card}");
    let d = off_uniform(&g, &path);
    assert!(
        d > 0.01,
        "{path}: still the uniform start (max distance {d})"
    );
}

/// The variants' walk (`Game::iterate_with`, a non-default kernel) keeps the sums below pruned subtrees too: DCFR+ with
/// strategy sums. Before: 128.36 chips; after: 0.064.
#[test]
fn a_pruned_line_keeps_its_strategy_sums_with_dcfr_plus() {
    let mut g = locked(Some(CfrVariant::DcfrPlus));
    for _ in 0..400 {
        g.iterate();
    }
    let pot = g.cfg.pot;
    let (e, _) = g.exploitability_fast();
    eprintln!(
        "DCFR+: exploitability {e} ({:.4} % of the pot)",
        e / pot * 100.0
    );
    assert!(
        e < 0.001 * pot,
        "DCFR+: exploitability {e} chips ({} % of the pot)",
        e / pot * 100.0
    );
}
