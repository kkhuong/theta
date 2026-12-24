//! Where dead-card rivers are merged by default (`tree::Builder::dead_rivers`: river cards that no hand and no flush can
//! tell apart, solved once): on every device since 2026-12-24 (results/dead_rivers_test_bars_2026-12-23).
//! `THETA_DEAD_RIVERS` decides by hand, and [`METAL_SOLVES_DEAD_RIVERS`] takes native Metal out again if it ever has to be.
//!
//! A caller that knows the solve may run on the GPU before it builds the tree asks [`on_gpu`] (theta-study's
//! `postflop_solve`, the flop solves of `realize`). Everything else builds with [`on_cpu`], and `GpuRun::start`, the one
//! way onto a Metal kernel outside tests, holds the game to the same rule ([`Game::unmerge_dead_rivers_for_gpu`]); the
//! CPU+GPU split solves the full tree anyway. 3-way trees have no such merge.

use crate::Game;

/// Whether native Metal solves merged dead-card rivers by default. Checked on an M3 Pro on 2026-12-24 (commit 4157a6712:
/// both kernels, planted wrong mirrors, a solve through the program, the memory estimate). `false` builds and counts the
/// unmerged tree wherever a solve may run on native Metal, and nowhere else.
pub const METAL_SOLVES_DEAD_RIVERS: bool = true;

/// `THETA_DEAD_RIVERS`: `0` never merges, `1` always does (native Metal included); anything else, or unset: by device.
fn by_hand() -> Option<bool> {
    match std::env::var("THETA_DEAD_RIVERS").ok()?.as_str() {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

/// Whether an isomorphic build merges for a solve on the CPU.
pub fn on_cpu() -> bool {
    by_hand().unwrap_or(true)
}

/// Whether an isomorphic build merges for a solve that may run on the GPU, with the kernel family in use.
pub fn on_gpu() -> bool {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    let metal = crate::gpu_kernel::family() == Ok(crate::gpu_kernel::Family::Metal);
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    let metal = false;
    on_kernel(metal)
}

/// [`on_gpu`] on native Metal (`metal`) or on CubeCL.
fn on_kernel(metal: bool) -> bool {
    by_hand().unwrap_or(!metal || METAL_SOLVES_DEAD_RIVERS)
}

impl Game {
    /// Before a GPU kernel takes the game (`metal`: a native Metal one): a merged tree built without knowing the device
    /// (a save from another machine, a spot moved to the GPU later) gets its dead-card rivers built one by one where that
    /// kernel does not solve them merged. What is solved so far stays.
    #[cfg_attr(
        not(any(test, all(feature = "gpu", target_os = "macos"))),
        allow(dead_code)
    )]
    pub(crate) fn unmerge_dead_rivers_for_gpu(&mut self, metal: bool) {
        if !on_kernel(metal) {
            self.unmerge_dead_rivers();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::range::Range;
    use crate::solver::BuildOptions;
    use crate::tree::{Node, StreetSizes, TreeConfig};

    fn game(dead: bool) -> Game {
        let s = StreetSizes {
            bet: vec![66.0],
            allin: true,
            ..Default::default()
        };
        let sizes = [
            [StreetSizes::default(), s.clone(), s.clone()],
            [StreetSizes::default(), s.clone(), s],
        ];
        let cfg = TreeConfig {
            board: crate::cards::parse_board("Ks7d2c4h").unwrap(),
            pot: 4400.0,
            eff_stack: 3000.0,
            cap: 2,
            sizes,
            ..Default::default()
        };
        let r = [
            Range::parse("QQ+,AKs,AKo,A5s").unwrap(),
            Range::parse("QQ+,AKs,AKo").unwrap(),
        ];
        Game::with_dead_rivers(cfg, [&r[0], &r[1]], BuildOptions::default(), dead).unwrap()
    }

    fn bits(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(&a.strat_sum).map(|x| x.to_bits()));
                a.children.iter().for_each(|c| bits(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| bits(c, out)),
            _ => {}
        }
    }

    /// A merged game half solved and then unmerged (what `unmerge_dead_rivers_for_gpu` does for a kernel that does not
    /// take it) is the unmerged game with the same numbers, and solves on as that one.
    #[test]
    fn unmerging_midway_keeps_the_numbers() {
        let (mut merged, mut plain) = (game(true), game(false));
        assert!(merged.has_dead_rivers() && !plain.has_dead_rivers());
        (0..40).for_each(|_| merged.iterate());
        (0..80).for_each(|_| plain.iterate());
        merged.unmerge_dead_rivers();
        assert!(!merged.has_dead_rivers());
        (0..40).for_each(|_| merged.iterate());
        let (mut a, mut b) = (vec![], vec![]);
        bits(&merged.root, &mut a);
        bits(&plain.root, &mut b);
        assert_eq!(a, b);
    }

    /// Each kernel gets the tree it is meant to solve.
    #[test]
    fn a_kernel_gets_the_tree_it_solves() {
        for metal in [false, true] {
            let mut g = game(true);
            g.unmerge_dead_rivers_for_gpu(metal);
            let want = by_hand().unwrap_or(!metal || METAL_SOLVES_DEAD_RIVERS);
            assert_eq!(g.has_dead_rivers(), want, "native Metal: {metal}");
        }
    }

    /// The same through the door the product uses.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    #[test]
    fn a_metal_run_starts_on_the_tree_metal_solves() {
        use crate::gpu_kernel::{Family, GpuRun};
        if !GpuRun::available() {
            return;
        }
        let mut g = game(true);
        GpuRun::start_with(&mut g, Family::Metal).unwrap();
        assert_eq!(g.has_dead_rivers(), on_kernel(true));
    }
}
