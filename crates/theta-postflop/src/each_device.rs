//! The shared test harness of the GPU routes (GPU everywhere plan 2.4, 2026-12-22): [`each_device`] runs a closure on
//! the CPU and on every GPU kernel this build has and this machine runs (native Metal breadth-first and subtree,
//! CubeCL on whichever runtime is built), so an agreement test is written once with the CPU as its reference instead
//! of once per kernel. [`TestDevice::start`] puts a game on its kernel exactly (no routing, no fallback:
//! `GpuRun::start_kernel`). The CPU+GPU split (`device: "both"`, `gpu_split::SplitRun`) runs at the GPU shares 0.3 and
//! 0.5 where Metal is (its race and bit-identity tests stay in gpu_split).

use theta_runtime::error::Error;
use crate::gpu_kernel::GpuRun;
use crate::Game;
use theta_runtime::device::Kernel;

/// A device a test runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestDevice {
    Cpu,
    Gpu(Kernel),
    /// The CPU+GPU split at this GPU share, in thousandths (300: 0.3).
    Split(u16),
}

impl TestDevice {
    pub fn name(self) -> &'static str {
        match self {
            TestDevice::Cpu => "cpu",
            TestDevice::Gpu(k) => k.name(),
            TestDevice::Split(300) => "both:0.3",
            TestDevice::Split(500) => "both:0.5",
            TestDevice::Split(_) => "both",
        }
    }

    /// The GPU run of `game` on this device's kernel: None on the CPU and the split (they iterate through
    /// [`iterate_on`]); Some(Err) when the kernel refuses the game.
    pub fn start(self, game: &mut Game) -> Option<Result<GpuRun, Error>> {
        match self {
            TestDevice::Cpu | TestDevice::Split(_) => None,
            TestDevice::Gpu(k) => Some(GpuRun::start_kernel(game, k)),
        }
    }
}

/// Whether kernel `k` is built and has a device here.
pub fn kernel_here(k: Kernel) -> bool {
    match k {
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        Kernel::MetalBf | Kernel::MetalSubtree => crate::gpu_subtree::SubtreeSolver::available(),
        #[cfg(feature = "gpu-cubecl")]
        Kernel::Cubecl => crate::gpu_cubecl::device().is_ok(),
        #[allow(unreachable_patterns)]
        _ => false,
    }
}

/// Whether the CPU+GPU split is built and has a device here.
pub fn split_here() -> bool {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    let here = crate::gpu_split::SplitRun::available();
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    let here = false;
    here
}

/// The CPU first, then every GPU kernel here, then the split at shares 0.3 and 0.5 where it is here.
pub fn devices() -> Vec<TestDevice> {
    let split = if split_here() { vec![TestDevice::Split(300), TestDevice::Split(500)] } else { vec![] };
    std::iter::once(TestDevice::Cpu).chain(Kernel::ALL.into_iter().filter(|&k| kernel_here(k)).map(TestDevice::Gpu)).chain(split).collect()
}

/// Runs `f` on each of [`devices`], the CPU first (the reference), and says on stderr which ran.
pub fn each_device(mut f: impl FnMut(TestDevice)) {
    let all = devices();
    eprintln!("each_device: {}", all.iter().map(|d| d.name()).collect::<Vec<_>>().join(", "));
    for d in all {
        f(d);
    }
}

/// `iterations` DCFR iterations of `game` on `d` (the GPU's strategy sums synced back), for agreement tests.
pub fn iterate_on(d: TestDevice, game: &mut Game, iterations: u32) -> Result<(), Error> {
    if let TestDevice::Split(share) = d {
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        let out = crate::gpu_split::SplitRun::new(game, Some(share as f32 / 1000.0), 0).and_then(|mut run| {
            run.iterate(game, iterations)?;
            run.finish(game)
        });
        #[cfg(not(all(feature = "gpu", target_os = "macos")))]
        let out = Err(theta_runtime::err!("the split (share {share}, {iterations} iterations) is not in this build"));
        return out;
    }
    match d.start(game) {
        None => {
            for _ in 0..iterations {
                game.iterate();
            }
            Ok(())
        }
        Some(run) => {
            let mut run = run?;
            run.iterate(iterations)?;
            run.finish(game)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    fn river() -> Game {
        let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h 9s").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s").unwrap();
        let ip = Range::parse("AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s").unwrap();
        Game::new(cfg, [&oop, &ip]).unwrap()
    }

    /// Every kernel here against the CPU on one river, 300 iterations: exploitability within 1.5x the CPU's + 0.02 % of
    /// the pot and the game values within 0.5 % of the pot (gpu_lock_tests' bars: the f32 kernels sum in another
    /// order, so they track the CPU as a second CPU solve with other rounding does, ARCHITECTURE principle 8). On a
    /// machine without a GPU only the CPU runs (and the test says so).
    #[test]
    fn every_kernel_here_agrees_with_the_cpu() {
        let mut reference: Option<(f64, [f64; 2])> = None;
        each_device(|d| {
            let mut g = river();
            if let Err(e) = iterate_on(d, &mut g, 300) {
                panic!("{}: {e}", d.name());
            }
            let pot = g.cfg.pot;
            let (e, _) = g.exploitability();
            let ev = g.ev_fast();
            match reference {
                None => reference = Some((e, ev)),
                Some((ce, cev)) => {
                    assert!(e <= 1.5 * ce + 0.0002 * pot, "{}: exploitability {e} vs the CPU's {ce}", d.name());
                    for p in 0..2 {
                        assert!((ev[p] - cev[p]).abs() <= 0.005 * pot, "{}: player {p} EV {} vs the CPU's {}", d.name(), ev[p], cev[p]);
                    }
                }
            }
        });
        assert!(reference.is_some());
    }

    #[test]
    fn the_cpu_comes_first_and_absent_kernels_are_left_out() {
        let d = devices();
        assert_eq!(d[0], TestDevice::Cpu);
        assert_eq!(d.contains(&TestDevice::Gpu(Kernel::MetalBf)), cfg!(all(feature = "gpu", target_os = "macos")) && kernel_here(Kernel::MetalBf));
        if !cfg!(feature = "gpu-cubecl") {
            assert!(!d.contains(&TestDevice::Gpu(Kernel::Cubecl)));
        }
        assert_eq!(d.contains(&TestDevice::Split(300)), split_here());
        assert_eq!(TestDevice::Split(500).name(), "both:0.5");
    }
}
