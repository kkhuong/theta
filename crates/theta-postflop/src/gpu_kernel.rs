//! Which Metal kernel runs a `device: "gpu"` solve (feature `gpu`, macOS; merged 2026-12-19,
//! results/gpu_subtree_2026-12-18/merge).
//!
//! Two kernels with the same interface (start from the game's regrets and sums, `iterate`, `sync_strategy_sums`,
//! `finish`):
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
//! Without Metal (Linux, Windows; feature `gpu-wgpu`, 2026-12-19, results/gpu_xplat_2026-12-19) the run is the same
//! subtree kernel through wgpu (`gpu_wgpu::WgpuSolver`, `Kernel::Wgpu`, Vulkan / DX12), with no GPU fallback: what it
//! refuses solves on the CPU with its reason. A build with both features on macOS uses Metal. The run's steps return
//! the device's error (a lost device, a driver's watchdog), which the Metal kernels never give.

#[cfg(all(feature = "gpu", target_os = "macos"))]
use crate::gpu::GpuSolver;
#[cfg(all(feature = "gpu", target_os = "macos"))]
use crate::gpu_subtree::SubtreeSolver;
#[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
use crate::gpu_wgpu::WgpuSolver;
use crate::Game;

/// Below this many hands (the larger range) the breadth-first kernel is faster: a 32-thread threadgroup of the
/// subtree kernel scans the 52 card segments one by one (river_polar, ~10 hands: 0.126 vs 0.055 ms per iteration).
/// River_srp (416 hands) is 2.07x the other way; nothing was measured in between, so the bound is the first
/// threadgroup size above one simdgroup's worth of hands (64), as the gate's README proposed.
pub const MIN_SUBTREE_HANDS: usize = 64;

/// The kernel a `GpuRun` uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    /// `gpu_subtree::SubtreeSolver`.
    Subtree,
    /// `gpu::GpuSolver`.
    BreadthFirst,
    /// `gpu_wgpu::WgpuSolver` (Linux, Windows).
    Wgpu,
}

impl Kernel {
    /// The name in answers (`run.gpu_kernel`): "subtree" or "breadth_first".
    pub fn name(self) -> &'static str {
        match self {
            Kernel::Subtree => "subtree",
            Kernel::BreadthFirst => "breadth_first",
            Kernel::Wgpu => "wgpu",
        }
    }
}

enum Inner {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    Subtree(Box<SubtreeSolver>),
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    BreadthFirst(Box<GpuSolver>),
    #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
    Wgpu(Box<WgpuSolver>),
}

/// One call on whichever kernel runs: `each!(inner, s => expr)`.
macro_rules! each {
    ($inner:expr, $s:ident => $e:expr) => {
        match $inner {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::Subtree($s) => $e,
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::BreadthFirst($s) => $e,
            #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
            Inner::Wgpu($s) => $e,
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

impl GpuRun {
    /// Whether this machine has a GPU for the run (a Metal device; with `gpu-wgpu` only, a wgpu adapter).
    pub fn available() -> bool {
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        return SubtreeSolver::available();
        #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
        return WgpuSolver::available();
    }

    /// Puts `game` on the GPU: the subtree kernel when it accepts the game, else (Metal) the breadth-first one. An
    /// error (none accepts it) gives the reasons; the game is then as the last kernel's `new` leaves it on a refusal.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    pub fn start(game: &mut Game) -> Result<GpuRun, String> {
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

    /// Puts `game` on the GPU through wgpu (no breadth-first fallback off macOS).
    #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
    pub fn start(game: &mut Game) -> Result<GpuRun, String> {
        let s = WgpuSolver::new(game)?;
        let note = format!("wgpu kernel on {} ({:?})", s.adapter().name, s.adapter().backend);
        Ok(GpuRun { inner: Inner::Wgpu(Box::new(s)), note: Some(note) })
    }

    /// The kernel that runs.
    pub fn kernel(&self) -> Kernel {
        match self.inner {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::Subtree(_) => Kernel::Subtree,
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::BreadthFirst(_) => Kernel::BreadthFirst,
            #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
            Inner::Wgpu(_) => Kernel::Wgpu,
        }
    }

    /// Why the breadth-first kernel runs, or which adapter the wgpu kernel uses (None on the Metal subtree kernel).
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
