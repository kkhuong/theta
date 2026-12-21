//! Which kernel runs a `device: "gpu"` solve (merged 2026-12-19, results/gpu_subtree_2026-12-18/merge; the CubeCL
//! route 2026-12-20).
//!
//! **Kernel families** (Kevin 2026-12-20: native Metal stays on the Mac; CubeCL is the GPU kernel everywhere else,
//! replacing the hand-written WGSL kernel). [`family`] picks one: `THETA_GPU_KERNEL` (`metal`, `cubecl`, `wgsl`) when
//! set, else the platform's default: `metal` on macOS with feature `gpu`, else `cubecl` (feature `gpu-cubecl`), else
//! `wgsl` (feature `gpu-wgpu`). A family the variable names but this build lacks is an error with the reason (never a
//! silent CPU solve). The WGSL kernel stays selectable until CubeCL reaches parity with it, then is removed.
//!
//! On the Mac, two Metal kernels with the same interface (start from the game's regrets and sums, `iterate`,
//! `sync_strategy_sums`, `finish`):
//! - the **subtree-major** kernel (`gpu_subtree::SubtreeSolver`): a depth-first walk per threadgroup, the default. It
//!   beats the breadth-first one 1.3-3.2x and needs about 16x less GPU working memory on a turn
//!   (results/gpu_subtree_2026-12-18).
//! - the **breadth-first** kernel (`gpu::GpuSolver`): the fallback for what the subtree kernel does not support yet
//!   (exact bunching), and where it measured faster (`subtree_slower`): ranges under `MIN_SUBTREE_HANDS` hands
//!   (river_polar: subtree 0.43x) and flop trees, whose top tree (1036 top nodes on gpu_bench's small flop) one
//!   threadgroup walks serially (subtree 0.63-0.67x in f32, low_memory, ICM and compact;
//!   results/gpu_subtree_compact_2026-12-19). The compact storage's 8-bit rows run on the subtree kernel since
//!   2026-12-19 (river 2.2x, turn 1.24x the breadth-first kernel).
//!
//! Neither runs locks, 16-bit storage, separable or marginal bunching or the trust-the-read game; those solve on the
//! CPU (the caller's choice, with the reason both kernels gave). `GpuRun::kernel` and `GpuRun::note` say which kernel
//! ran and why. The routing is host-side only.
//!
//! Elsewhere (Linux, Windows) the run is the same subtree walk written once in CubeCL (`gpu_cubecl::CubeclSolver`,
//! `Kernel::Cubecl`: CUDA when built with `gpu-cubecl-cuda` and the driver starts, else CubeCL's wgpu runtime on
//! Vulkan / DX12), or the hand-written WGSL kernel (`gpu_wgpu::WgpuSolver`, `Kernel::Wgpu`), with no GPU fallback:
//! what they refuse (bunching, compact and 16-bit storage, locks) solves on the CPU with the reason. Their steps return
//! the device's error (a lost device, a driver's watchdog), which the Metal kernels never give.

#[cfg(all(feature = "gpu", target_os = "macos"))]
use crate::gpu::GpuSolver;
#[cfg(feature = "gpu-cubecl")]
use crate::gpu_cubecl::CubeclSolver;
#[cfg(all(feature = "gpu", target_os = "macos"))]
use crate::gpu_subtree::SubtreeSolver;
#[cfg(feature = "gpu-wgpu")]
use crate::gpu_wgpu::WgpuSolver;
use crate::Game;

/// Below this many hands (the larger range) the breadth-first kernel is faster: a 32-thread threadgroup of the
/// subtree kernel scans the 52 card segments one by one (river_polar, ~10 hands: 0.126 vs 0.055 ms per iteration).
/// River_srp (416 hands) is 2.07x the other way; nothing was measured in between, so the bound is the first
/// threadgroup size above one simdgroup's worth of hands (64), as the gate's README proposed.
pub const MIN_SUBTREE_HANDS: usize = 64;

/// A family of GPU kernels ([`family`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// The native Metal kernels (macOS, feature `gpu`): subtree-major, breadth-first fallback.
    Metal,
    /// The CubeCL kernel (feature `gpu-cubecl`): CUDA, or wgpu (Vulkan, DX12; Metal on a Mac, for comparison).
    Cubecl,
    /// The hand-written WGSL kernel through wgpu (feature `gpu-wgpu`), until CubeCL reaches parity.
    Wgsl,
}

impl Family {
    /// The name `THETA_GPU_KERNEL` takes.
    pub fn name(self) -> &'static str {
        match self {
            Family::Metal => "metal",
            Family::Cubecl => "cubecl",
            Family::Wgsl => "wgsl",
        }
    }

    /// Whether this build has the family.
    pub fn built(self) -> bool {
        match self {
            Family::Metal => cfg!(all(feature = "gpu", target_os = "macos")),
            Family::Cubecl => cfg!(feature = "gpu-cubecl"),
            Family::Wgsl => cfg!(feature = "gpu-wgpu"),
        }
    }

    /// The cargo feature that builds it.
    fn feature(self) -> &'static str {
        match self {
            Family::Metal => "gpu (macOS)",
            Family::Cubecl => "gpu-cubecl",
            Family::Wgsl => "gpu-wgpu",
        }
    }
}

/// The platform's default family: native Metal on macOS (feature `gpu`), else CubeCL, else the WGSL kernel.
pub fn default_family() -> Family {
    [Family::Metal, Family::Cubecl, Family::Wgsl].into_iter().find(|f| f.built()).unwrap_or(Family::Wgsl)
}

/// The family `device: "gpu"` uses: `THETA_GPU_KERNEL` (`metal`, `cubecl`, `wgsl`; empty or `auto`: the default) when
/// set, else [`default_family`]. An error names what the variable asked for and what this build has.
pub fn family() -> Result<Family, String> {
    family_named(&std::env::var("THETA_GPU_KERNEL").unwrap_or_default())
}

/// [`family`] for a given value of `THETA_GPU_KERNEL`.
pub fn family_named(asked: &str) -> Result<Family, String> {
    let asked = asked.trim().to_ascii_lowercase();
    let f = match asked.as_str() {
        "" | "auto" => return Ok(default_family()),
        "metal" => Family::Metal,
        "cubecl" => Family::Cubecl,
        "wgsl" | "wgpu" => Family::Wgsl,
        other => return Err(format!("THETA_GPU_KERNEL={other}: not a GPU kernel (metal, cubecl or wgsl)")),
    };
    if f.built() {
        Ok(f)
    } else {
        Err(format!("THETA_GPU_KERNEL={asked}: this theta was built without that kernel (cargo feature {})", f.feature()))
    }
}

/// The kernel a `GpuRun` uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    /// `gpu_subtree::SubtreeSolver`.
    Subtree,
    /// `gpu::GpuSolver`.
    BreadthFirst,
    /// `gpu_wgpu::WgpuSolver` (the hand-written WGSL kernel).
    Wgpu,
    /// `gpu_cubecl::CubeclSolver`.
    Cubecl,
}

impl Kernel {
    /// The name in answers (`run.gpu_kernel`): "subtree", "breadth_first", "wgpu" or "cubecl".
    pub fn name(self) -> &'static str {
        match self {
            Kernel::Subtree => "subtree",
            Kernel::BreadthFirst => "breadth_first",
            Kernel::Wgpu => "wgpu",
            Kernel::Cubecl => "cubecl",
        }
    }
}

enum Inner {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    Subtree(Box<SubtreeSolver>),
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    BreadthFirst(Box<GpuSolver>),
    #[cfg(feature = "gpu-wgpu")]
    Wgpu(Box<WgpuSolver>),
    #[cfg(feature = "gpu-cubecl")]
    Cubecl(Box<CubeclSolver>),
}

/// One call on whichever kernel runs: `each!(inner, s => expr)`.
macro_rules! each {
    ($inner:expr, $s:ident => $e:expr) => {
        match $inner {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::Subtree($s) => $e,
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::BreadthFirst($s) => $e,
            #[cfg(feature = "gpu-wgpu")]
            Inner::Wgpu($s) => $e,
            #[cfg(feature = "gpu-cubecl")]
            Inner::Cubecl($s) => $e,
        }
    };
}

/// A solve on the GPU with the kernel `start` chose.
pub struct GpuRun {
    inner: Inner,
    note: Option<String>,
}

/// Why the subtree kernel cannot run `game` (16-bit storage, bunching, locks), checked without building anything (its
/// `new` may still refuse later, for a tree whose threadgroup would not fit).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_unsupported(game: &Game) -> Option<String> {
    if game.is_compressed() {
        Some("16-bit storage is not on the subtree kernel".into())
    } else if game.bunching().is_some() {
        Some("bunching is not on the subtree kernel yet".into())
    } else if !game.strategy_locks().is_empty() || game.trust().is_some() {
        Some("locks are not on the subtree kernel".into())
    } else {
        None
    }
}

/// Where the breadth-first kernel measured faster than the subtree kernel alone: ranges under `MIN_SUBTREE_HANDS`
/// hands, and flop trees (the serial top walk; the CPU+GPU split walks the top tree on the CPU, so this does not apply
/// to it).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_slower(game: &Game) -> Option<String> {
    let maxh = game.t.hands[0].len().max(game.t.hands[1].len());
    if maxh < MIN_SUBTREE_HANDS {
        Some(format!("{maxh} hands: under {MIN_SUBTREE_HANDS} the breadth-first kernel is faster"))
    } else if game.cfg.board.len() < 4 {
        Some("a flop tree: the breadth-first kernel is faster (the subtree kernel walks its top tree in one threadgroup)".into())
    } else {
        None
    }
}

/// Why `device: "gpu"` does not take the subtree kernel for `game`: `subtree_unsupported`, else `subtree_slower`.
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_refusal(game: &Game) -> Option<String> {
    subtree_unsupported(game).or_else(|| subtree_slower(game))
}

/// The GPU [`family`] would run on, in one line ("CubeCL cuda: NVIDIA GeForce RTX 4090", "wgpu (WGSL) Vulkan: ...")
/// and whether it is a software GPU; None for the Metal family (its caller names the Metal device) or no device.
/// The kernel is part of the text, so `theta tune`'s fingerprint changes with it and a measurement of another kernel
/// is redone.
pub fn portable_identity() -> Option<(String, bool)> {
    match family().ok()? {
        Family::Metal => None,
        #[cfg(feature = "gpu-cubecl")]
        Family::Cubecl => crate::gpu_cubecl::device().ok().map(|(_, i)| (i.text(), i.software)),
        #[cfg(feature = "gpu-wgpu")]
        Family::Wgsl => {
            let i = crate::gpu_wgpu::adapter_info()?;
            let n = i.name.to_ascii_lowercase();
            let software = i.device_type == wgpu::DeviceType::Cpu
                || ["llvmpipe", "lavapipe", "warp", "swiftshader", "basic render"].iter().any(|s| n.contains(s));
            Some((format!("{} ({:?}, {:?}); driver {} {}", i.name, i.backend, i.device_type, i.driver, i.driver_info), software))
        }
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

impl GpuRun {
    /// Whether this machine has a GPU for the run: a device of [`family`]'s kernel (a Metal device; a CubeCL runtime's
    /// device; a wgpu adapter). False when `THETA_GPU_KERNEL` names a kernel this build lacks ([`unavailable_reason`]).
    ///
    /// [`unavailable_reason`]: GpuRun::unavailable_reason
    pub fn available() -> bool {
        Self::unavailable_reason().is_none()
    }

    /// Why there is no GPU for the run (None: [`available`](GpuRun::available)).
    pub fn unavailable_reason() -> Option<String> {
        match family() {
            Err(e) => Some(e),
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Ok(Family::Metal) => (!SubtreeSolver::available()).then(|| "no Metal device".to_string()),
            #[cfg(feature = "gpu-cubecl")]
            Ok(Family::Cubecl) => crate::gpu_cubecl::device().err(),
            #[cfg(feature = "gpu-wgpu")]
            Ok(Family::Wgsl) => (!WgpuSolver::available()).then(|| "no GPU adapter (wgpu found no Vulkan or DX12 GPU)".to_string()),
            #[allow(unreachable_patterns)]
            Ok(f) => Some(format!("this theta was built without the {} kernel", f.name())),
        }
    }

    /// Puts `game` on the GPU with [`family`]'s kernel. Metal: the subtree kernel when it accepts the game, else the
    /// breadth-first one. CubeCL and WGSL: their one kernel, no fallback. An error gives the reasons; the game is then as
    /// the last kernel's `new` leaves it on a refusal.
    pub fn start(game: &mut Game) -> Result<GpuRun, String> {
        Self::start_with(game, family()?)
    }

    /// [`start`](GpuRun::start) on the given family's kernel (tests, benchmarks).
    pub fn start_with(game: &mut Game, family: Family) -> Result<GpuRun, String> {
        match family {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Family::Metal => Self::start_metal(game),
            #[cfg(feature = "gpu-cubecl")]
            Family::Cubecl => {
                let (client, info) = crate::gpu_cubecl::device()?;
                let s = CubeclSolver::new(client, game)?;
                let checks = if s.is_unchecked() { "unchecked" } else { "bounds-checked" };
                Ok(GpuRun { inner: Inner::Cubecl(Box::new(s)), note: Some(format!("{} ({checks})", info.text())) })
            }
            #[cfg(feature = "gpu-wgpu")]
            Family::Wgsl => {
                let s = WgpuSolver::new(game)?;
                let note = format!("wgpu kernel on {} ({:?})", s.adapter().name, s.adapter().backend);
                Ok(GpuRun { inner: Inner::Wgpu(Box::new(s)), note: Some(note) })
            }
            #[allow(unreachable_patterns)]
            f => Err(format!("this theta was built without the {} kernel", f.name())),
        }
    }

    #[cfg(all(feature = "gpu", target_os = "macos"))]
    fn start_metal(game: &mut Game) -> Result<GpuRun, String> {
        let why = match subtree_refusal(game) {
            None => match SubtreeSolver::new(game) {
                Ok(s) => return Ok(GpuRun { inner: Inner::Subtree(Box::new(s)), note: None }),
                Err(e) => e,
            },
            Some(why) => why,
        };
        match GpuSolver::new(game) {
            Ok(s) => Ok(GpuRun { inner: Inner::BreadthFirst(Box::new(s)), note: Some(format!("breadth-first GPU kernel: {why}")) }),
            Err(e) => Err(if e == why { e } else { format!("{e} (subtree kernel: {why})") }),
        }
    }

    /// The kernel that runs.
    pub fn kernel(&self) -> Kernel {
        match self.inner {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::Subtree(_) => Kernel::Subtree,
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::BreadthFirst(_) => Kernel::BreadthFirst,
            #[cfg(feature = "gpu-wgpu")]
            Inner::Wgpu(_) => Kernel::Wgpu,
            #[cfg(feature = "gpu-cubecl")]
            Inner::Cubecl(_) => Kernel::Cubecl,
        }
    }

    /// Why the breadth-first kernel runs, or which device the CubeCL or wgpu kernel uses (None on the Metal subtree
    /// kernel).
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// `count` iterations.
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
        each!(&mut self.inner, s => wrap(s.iterate(count)))
    }

    /// The strategy sums (last-iterate mode: what stands in for them) into the game, for its readers.
    pub fn sync_strategy_sums(&self, game: &mut Game) -> Result<(), String> {
        each!(&self.inner, s => wrap(s.sync_strategy_sums(game)))
    }

    /// The regrets and sums into the game (it can then iterate on the CPU, be locked or saved).
    pub fn write_back(&self, game: &mut Game) -> Result<(), String> {
        each!(&self.inner, s => wrap(s.write_back(game)))
    }

    /// The end of the run: `write_back` and the iteration count into the game.
    pub fn finish(self, game: &mut Game) -> Result<(), String> {
        each!(self.inner, s => wrap(s.finish(game)))
    }

    /// Bytes held on the GPU beyond the game's own storage (wgpu: its copies of the rows included).
    pub fn bytes(&self) -> usize {
        each!(&self.inner, s => s.bytes())
    }

    /// Whether the GPU's buffers wrap the game's own arenas (no copies).
    pub fn is_shared(&self) -> bool {
        each!(&self.inner, s => s.is_shared())
    }

    /// Whether the run is DCFR+ last iterate without strategy sums.
    pub fn is_last_iterate(&self) -> bool {
        each!(&self.inner, s => s.is_last_iterate())
    }
}

/// A step's result as `Result`: the Metal kernels' steps return `()`, the wgpu kernel's the device's error.
trait Step {
    fn into_result(self) -> Result<(), String>;
}
impl Step for () {
    fn into_result(self) -> Result<(), String> {
        Ok(())
    }
}
impl Step for Result<(), String> {
    fn into_result(self) -> Result<(), String> {
        self
    }
}
fn wrap(x: impl Step) -> Result<(), String> {
    x.into_result()
}

#[cfg(all(test, feature = "gpu", target_os = "macos"))]
mod tests {
    use super::*;
    use crate::bunching::{Bunching, BunchingMethod};
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    const OOP: &str = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s";
    const IP: &str = "AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s";

    fn game(board: &str, oop: &str, ip: &str) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        Game::new(cfg, [&Range::parse(oop).unwrap(), &Range::parse(ip).unwrap()]).unwrap()
    }

    /// The routing rules: the subtree kernel where it accepts the game (and its answer agrees with the CPU), the
    /// breadth-first one for small ranges and exact bunching (with the reason), an error with both reasons when
    /// neither accepts the game.
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn routes_to_the_subtree_kernel_and_falls_back_with_the_reason() {
        if !GpuRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let board = "Ks 7d 2c 5h 9s";
        // Wide enough ranges, plain chip EV: the subtree kernel.
        let (mut cpu, mut g) = (game(board, OOP, IP), game(board, OOP, IP));
        assert!(g.t.hands[0].len().min(g.t.hands[1].len()) >= MIN_SUBTREE_HANDS);
        let mut run = GpuRun::start(&mut g).unwrap();
        assert_eq!((run.kernel(), run.kernel().name(), run.note()), (Kernel::Subtree, "subtree", None));
        run.iterate(60).unwrap();
        run.finish(&mut g).unwrap();
        for _ in 0..60 {
            cpu.iterate();
        }
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        assert!((ec - eg).abs() <= 1e-3 * ec.abs().max(1e-3), "exploitability CPU {ec} vs GPU {eg}");

        // A small range: breadth-first, saying why.
        let mut g = game("Kc Qd 7h 4s 2c", "KK,65s", "QQ");
        let run = GpuRun::start(&mut g).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("under 64")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // Exact bunching: breadth-first.
        let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
        let mut g = game(board, OOP, IP);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap()).unwrap();
        let run = GpuRun::start(&mut g).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("bunching")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // Neither: separable bunching, both reasons.
        let mut g = game(board, OOP, IP);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Separable).unwrap()).unwrap();
        let e = GpuRun::start(&mut g).err().unwrap();
        assert!(e.contains("exact bunching only") && e.contains("subtree kernel"), "{e}");

        // A flop tree: breadth-first (measured faster), saying why; the subtree kernel still takes it on request.
        let mut g = game("Ks 7d 2c", "AA,KK,QQ,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s", "AA,KK,JJ,AK,AJ,KQ,KT,QJ,JT,T9s,87s,A4s,K9s,54s");
        assert!(subtree_unsupported(&g).is_none());
        let run = GpuRun::start(&mut g).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("flop")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // The compact storage (8-bit river rows): the subtree kernel.
        let mut g = crate::tree::build_compact(|| game(board, OOP, IP));
        g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        let run = GpuRun::start(&mut g).unwrap();
        assert_eq!((run.kernel(), run.note()), (Kernel::Subtree, None));
        run.finish(&mut g).unwrap();
    }
}

/// The CubeCL route (any platform with feature `gpu-cubecl`; on a Mac its Metal device).
#[cfg(all(test, feature = "gpu-cubecl"))]
mod cubecl_tests {
    use super::*;
    use crate::bunching::{Bunching, BunchingMethod};
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    const OOP: &str = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s";
    const IP: &str = "AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s";

    fn game(board: &str) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        Game::new(cfg, [&Range::parse(OOP).unwrap(), &Range::parse(IP).unwrap()]).unwrap()
    }

    /// `THETA_GPU_KERNEL`'s values: the default per platform, the three names, an unknown one refused with the list.
    #[test]
    fn the_kernel_family_is_chosen_by_name() {
        let default = if cfg!(all(feature = "gpu", target_os = "macos")) { Family::Metal } else { Family::Cubecl };
        assert_eq!(family_named(""), Ok(default));
        assert_eq!(family_named("auto"), Ok(default));
        assert_eq!(family_named(" CubeCL "), Ok(Family::Cubecl));
        assert_eq!(family_named("wgsl").is_ok(), cfg!(feature = "gpu-wgpu"));
        assert_eq!(family_named("metal").is_ok(), cfg!(all(feature = "gpu", target_os = "macos")));
        let e = family_named("vulkan").unwrap_err();
        assert!(e.contains("metal, cubecl or wgsl"), "{e}");
        if !cfg!(feature = "gpu-wgpu") {
            assert!(family_named("wgsl").unwrap_err().contains("gpu-wgpu"));
        }
    }

    /// The CubeCL kernel through the router: `run.gpu_kernel` "cubecl" with the runtime and device in the note, the
    /// CPU kernel's answer after the same iterations, and what it refuses (bunching) an error with the reason (the
    /// caller then solves on the CPU, loudly).
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn routes_to_the_cubecl_kernel() {
        if let Err(e) = crate::gpu_cubecl::device() {
            assert!(std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and no CubeCL device: {e}");
            eprintln!("no CubeCL device ({e}): skipped");
            return;
        }
        let board = "Ks 7d 2c 5h 9s";
        let (mut cpu, mut g) = (game(board), game(board));
        let mut run = GpuRun::start_with(&mut g, Family::Cubecl).unwrap();
        assert_eq!((run.kernel(), run.kernel().name()), (Kernel::Cubecl, "cubecl"));
        assert!(run.note().is_some_and(|n| n.starts_with("CubeCL ")), "{:?}", run.note());
        assert!(!run.is_shared() && run.bytes() > 0);
        run.iterate(30).unwrap();
        run.iterate(30).unwrap();
        run.finish(&mut g).unwrap();
        assert_eq!(g.iteration, 60);
        for _ in 0..60 {
            cpu.iterate();
        }
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        assert!((ec - eg).abs() <= 1e-3 * ec.abs().max(1e-3), "exploitability CPU {ec} vs CubeCL {eg}");

        let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
        let mut g = game(board);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap()).unwrap();
        let e = GpuRun::start_with(&mut g, Family::Cubecl).err().unwrap();
        assert!(e.contains("bunching"), "{e}");
    }
}
