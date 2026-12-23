//! Strategy sums below pruned subtrees on the GPU kernels (results/nodelock_unreached_2026-12-23). The locked spot of
//! tests/nodelock_unreached.rs: a narrow 4-bet pot on Ks7d2c4h (pot 4,400, 3,000 behind, no ante: the pot is dead money
//! at the root), OOP's whole turn range nodelocked to a mixed row at `r:0`; facing the locked 2,904 bet no IP hand
//! calls, so the river after bet-call is pruned for OOP. The CPU (`fast::sums_only`), the Metal subtree kernel and the
//! CubeCL kernel (`sums`) add OOP's own reach x current strategy to its sums there; before, all three left the uniform
//! start and read 128.7 chips of exploitability (2.9 % of the pot). Metal breadth-first (whose f32 call frequency stayed
//! a hair above 0) keeps them too below the nodes it skips (`alive`).

use crate::cards::parse_board;
use crate::gpu_check::{self, Bar};
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::TreeConfig;
use crate::Game;

fn locked() -> Game {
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
    let mut g = Game::with_options(
        cfg,
        [&r[0], &r[1]],
        BuildOptions {
            compressed: false,
            isomorphic: true,
        },
    )
    .unwrap();
    let (p, st) = g.strategy_at("r:0").unwrap();
    let n = g.t.hands[p].len();
    let row: Vec<f32> = (0..st.len())
        .map(|k| 1.0 + ((k % n) * 3 + k / n) as f32 % 4.0)
        .collect();
    g.lock_strategy("r:0", &row, None).unwrap();
    g
}

/// The largest distance of any hand's average at `path` from uniform.
fn off_uniform(g: &Game, path: &str) -> f32 {
    let (p, st) = g.strategy_at(path).unwrap();
    let k = st.len() / g.t.hands[p].len();
    st.iter()
        .map(|&x| (x - 1.0 / k as f32).abs())
        .fold(0.0, f32::max)
}

/// Every kernel within the f32 bar of the CPU (exploitability and EVs within 0.2 % of the pot, root frequencies within
/// 1 point), each under 0.1 % of the pot (before: 2.9 %), and OOP's first river decision behind the call trained.
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn pruned_lines_keep_their_strategy_sums_on_every_kernel() {
    let iters = 400;
    let gaps = gpu_check::all_kernels("nodelock unreached", &locked, iters, Bar::F32, &[]);
    let mut cpu = locked();
    for _ in 0..iters {
        cpu.iterate();
    }
    let pot = cpu.cfg.pot;
    let card = cpu.children_at("r:0:b2904:c").unwrap()[0].clone();
    let river = format!("r:0:b2904:c:{card}");
    assert!(
        off_uniform(&cpu, &river) > 0.01,
        "CPU: {river} still uniform"
    );
    for (name, gap) in gaps {
        assert!(
            gap.exploit_gpu < 1e-3 * pot,
            "{name}: exploitability {} chips",
            gap.exploit_gpu
        );
    }
    for (name, run) in gpu_check::kernels() {
        let mut g = locked();
        g.unpark_last_iterate();
        g.settle();
        run(&mut g, iters).unwrap_or_else(|e| panic!("{name}: {e}"));
        let d = off_uniform(&g, &river);
        eprintln!(
            "{name}: {river} max distance from uniform {d} (CPU {})",
            off_uniform(&cpu, &river)
        );
        assert!(d > 0.01, "{name}: {river} still uniform");
    }
}
