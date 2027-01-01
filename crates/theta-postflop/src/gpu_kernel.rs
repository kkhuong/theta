//! Which kernel runs a `device: "gpu"` solve (merged 2026-12-19, results/gpu_subtree_2026-12-18/merge; the CubeCL
//! route 2026-12-20).
//!
//! **Kernel families** (the owner 2026-12-20: native Metal stays on the Mac; CubeCL is the GPU kernel everywhere else,
//! replacing the hand-written WGSL kernel). [`family`] picks one: `THETA_GPU_KERNEL` (`metal`, `cubecl`) when set, else
//! the platform's default: `metal` on macOS with feature `gpu`, else `cubecl` (feature `gpu-cubecl`). A family the
//! variable names but this build lacks is an error with the reason (never a silent CPU solve). The hand-written WGSL
//! kernel (feature `gpu-wgpu`) was retired 2026-12-22 (the owner's decision: Metal and CubeCL only);
//! `THETA_GPU_KERNEL=wgsl` (or `wgpu`) is an error that says so and names the replacement. On macOS CubeCL runs on its
//! own Metal runtime only (the owner 2026-12-24): wgpu is not in a Mac build, and naming it is an error there.
//!
//! On the Mac, two Metal kernels with the same interface (start from the game's regrets and sums, `iterate`,
//! `sync_strategy_sums`, `finish`):
//! - the **breadth-first** kernel (`gpu::GpuSolver`): one dispatch per tree level, prefix-sum showdowns (`term_ps`)
//!   since 2026-12-20 (results/gtopen_port_2026-12-20). The default wherever it measured faster (`subtree_slower`):
//!   ranges under `MIN_SUBTREE_HANDS` hands, flop trees, and since 2026-12-20 turns and river trees of
//!   `MIN_BREADTH_FIRST_RIVER_NODES` nodes or more in every storage (results/gpu_speed_2026-12-20), and what the
//!   subtree kernel does not support yet (exact bunching). Marginal bunching runs on both (2026-12-24).
//! - the **subtree-major** kernel (`gpu_subtree::SubtreeSolver`): a depth-first walk per threadgroup, about 16x less
//!   GPU working memory (results/gpu_subtree_2026-12-18). It runs small river trees (faster there), and where the
//!   breadth-first kernel's working rows (`breadth_first_bytes`) would not fit half the available memory, saying so
//!   in `GpuRun::note`.
//!
//! 16-bit storage runs on the subtree kernel only (2026-12-21; without exact bunching or locks); node locks run on both
//! (2026-12-21, `subtree_plan::lock_entry`). Neither runs separable bunching, compact storage with sums or
//! the trust-the-read game; those solve on the CPU (the caller's choice, with the reason both kernels gave). `GpuRun::kernel` and `GpuRun::note` say which kernel
//! ran and why. The routing is host-side only.
//!
//! Elsewhere (Linux, Windows) the run is the same subtree walk written once in CubeCL (`gpu_cubecl::CubeclSolver`,
//! `Kernel::Cubecl`: CUDA when built with `gpu-cubecl-cuda` and the driver starts, else CubeCL's wgpu runtime on
//! Vulkan), with no GPU fallback: what it refuses solves on the CPU with the reason. CubeCL runs locks, compact
//! and 16-bit storage, marginal bunching in every storage and exact bunching (not 16-bit with exact bunching or locks). Its steps return
//! the device's error (a lost device, a driver's watchdog), as the Metal kernels' do since 2026-12-21 (`gpu_fault`): the
//! first error ends the run, the rows are not to be used, and the caller solves again from scratch on the CPU.

#[cfg(all(feature = "gpu", target_os = "macos"))]
use crate::gpu::GpuSolver;
#[cfg(feature = "gpu-cubecl")]
use crate::gpu_cubecl::CubeclSolver;
#[cfg(all(feature = "gpu", target_os = "macos"))]
use crate::gpu_subtree::SubtreeSolver;
use crate::gpu_commands::CommandSize;
use theta_runtime::error::Error;
use theta_runtime::err;
use crate::Game;
use theta_runtime::choice::Choice;
use theta_runtime::environment::GpuKernel;

pub use crate::gpu_need::{MIN_BREADTH_FIRST_RIVER_NODES, MIN_SUBTREE_HANDS};

/// A family of GPU kernels ([`family`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// The native Metal kernels (macOS, feature `gpu`): subtree-major, breadth-first fallback.
    Metal,
    /// The CubeCL kernel (feature `gpu-cubecl`): CUDA, or wgpu (Vulkan); on a Mac CubeCL's own Metal runtime.
    Cubecl,
}

impl Family {
    /// The name `THETA_GPU_KERNEL` takes.
    pub fn name(self) -> &'static str {
        match self {
            Family::Metal => "metal",
            Family::Cubecl => "cubecl",
        }
    }

    /// Whether this build has the family.
    pub fn built(self) -> bool {
        match self {
            Family::Metal => cfg!(all(feature = "gpu", target_os = "macos")),
            Family::Cubecl => cfg!(feature = "gpu-cubecl"),
        }
    }

    /// The cargo feature that builds it.
    fn feature(self) -> &'static str {
        match self {
            Family::Metal => "gpu (macOS)",
            Family::Cubecl => "gpu-cubecl",
        }
    }
}

/// The platform's default family: native Metal on macOS (feature `gpu`), else CubeCL (also when neither is built:
/// [`GpuRun::unavailable_reason`] then says this theta has no GPU kernel).
pub fn default_family() -> Family {
    default_family_with(Family::Metal.built())
}

/// [`default_family`] for a build that has (or lacks) the native Metal kernels: native Metal whenever it is built,
/// whether or not CubeCL is too (the owner's rule: a Mac never defaults to CubeCL). A function of the build alone so
/// a test can simulate the Apple case on any machine.
pub(crate) fn default_family_with(metal_built: bool) -> Family {
    if metal_built {
        Family::Metal
    } else {
        Family::Cubecl
    }
}

/// The family `device: "gpu"` uses: `THETA_GPU_KERNEL` (`metal`, `cubecl`; empty or `auto`: the default) when set,
/// else [`default_family`]. An error names what the variable asked for and what this build has; the retired `wgsl`
/// (`wgpu`) is an error that says so. On macOS `THETA_CUBECL_RUNTIME=wgpu` is an error whichever family would run
/// (`theta_runtime::device::wgpu_refusal`): the route asked for does not exist there, and no other one answers for it.
pub fn family() -> Result<Family, Error> {
    if let Some(why) = theta_runtime::device::wgpu_refused_here() {
        return Err(Error::new(why));
    }
    family_named(theta_runtime::environment::GPU_KERNEL.get())
}

/// [`family`] for a given value of `THETA_GPU_KERNEL`.
fn family_named(asked: Option<GpuKernel>) -> Result<Family, Error> {
    family_in(asked, Family::Metal.built(), Family::Cubecl.built())
}

/// [`family_named`] for a build with the given kernels (what a test simulates: an Apple build, a Linux one).
pub(crate) fn family_in(asked: Option<GpuKernel>, metal_built: bool, cubecl_built: bool) -> Result<Family, Error> {
    let Some(asked) = asked else { return Ok(default_family_with(metal_built)) };
    let built = |f: Family| match f {
        Family::Metal => metal_built,
        Family::Cubecl => cubecl_built,
    };
    let f = match asked {
        // MetalBf / MetalSubtree: the Metal family with one of its kernels forced ([`forced_kernel`]).
        GpuKernel::Metal | GpuKernel::MetalBf | GpuKernel::MetalSubtree => Family::Metal,
        GpuKernel::Cubecl => Family::Cubecl,
        GpuKernel::Wgsl => return Err(err!("THETA_GPU_KERNEL=wgsl: {WGSL_RETIRED}")),
    };
    if built(f) {
        Ok(f)
    } else {
        Err(err!("THETA_GPU_KERNEL={}: this theta was built without that kernel (cargo feature {})", asked.name(), f.feature()))
    }
}

/// Why `THETA_GPU_KERNEL=wgsl` is refused (2026-12-22).
pub const WGSL_RETIRED: &str = "the hand-written WGSL kernel was retired on 2026-12-22 (Theta's GPU kernels are native \
    Metal on macOS and CubeCL elsewhere); use THETA_GPU_KERNEL=cubecl (on Linux and Windows \
    THETA_CUBECL_RUNTIME=wgpu runs it on Vulkan as SPIR-V) or leave THETA_GPU_KERNEL unset";

/// The kernel `THETA_GPU_KERNEL` forces (`metal-bf`, `metal-subtree`, `cubecl`: tests and `theta tune`, plan 2.4);
/// None: the family's own routing.
pub fn forced_kernel() -> Option<theta_runtime::device::Kernel> {
    use theta_runtime::device::Kernel;
    match theta_runtime::environment::GPU_KERNEL.get()? {
        GpuKernel::MetalBf => Some(Kernel::MetalBf),
        GpuKernel::MetalSubtree => Some(Kernel::MetalSubtree),
        GpuKernel::Cubecl => Some(Kernel::Cubecl),
        GpuKernel::Metal | GpuKernel::Wgsl => None,
    }
}

/// The kernel a `GpuRun` uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    /// `gpu_subtree::SubtreeSolver`.
    Subtree,
    /// `gpu::GpuSolver`.
    BreadthFirst,
    /// `gpu_cubecl::CubeclSolver`.
    Cubecl,
}

impl Kernel {
    /// The name in answers (`run.gpu_kernel`): "subtree", "breadth_first" or "cubecl" ("wgpu", the retired WGSL
    /// kernel, until 2026-12-22).
    pub fn name(self) -> &'static str {
        match self {
            Kernel::Subtree => "subtree",
            Kernel::BreadthFirst => "breadth_first",
            Kernel::Cubecl => "cubecl",
        }
    }
}

enum Inner {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    Subtree(Box<SubtreeSolver>),
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    BreadthFirst(Box<GpuSolver>),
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
            #[cfg(feature = "gpu-cubecl")]
            Inner::Cubecl($s) => $e,
        }
    };
}

/// A solve on the GPU with the kernel `start` chose.
pub struct GpuRun {
    inner: Inner,
    note: Option<String>,
    /// How many iterations the next command gets: it follows the card's speed from step to step.
    commands: CommandSize,
    /// Iterations of this run so far.
    iterations: u32,
    /// Why a step failed (`crate::gpu_fault`): the rows are half updated, every later call returns this.
    failed: Option<Error>,
}

/// Why the subtree kernel cannot run `game` (`support`), checked without building anything (its `new` may still refuse later, for a tree
/// whose threadgroup would not fit).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_unsupported(game: &Game) -> Option<String> {
    use crate::support::{refusal, Ask, Solver};
    refusal(&Ask::of(game), Solver::MetalSubtree).map(|r| r.text)
}

/// Where the breadth-first kernel measured faster than the subtree kernel alone: ranges under `MIN_SUBTREE_HANDS`
/// hands, flop trees (the serial top walk; the CPU+GPU split walks the top tree on the CPU, so this does not apply
/// to it), and since its prefix-sum showdowns (`term_ps`, results/gtopen_port_2026-12-20) turns and river trees of
/// `MIN_BREADTH_FIRST_RIVER_NODES` nodes or more (results/gpu_speed_2026-12-20); None: the subtree kernel is faster. The memory check comes on top (`GpuRun::start`): where the breadth-first kernel's
/// working rows would not fit, the subtree kernel runs anyway.
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_slower(game: &Game) -> Option<String> {
    let maxh = game.t.hands[0].len().max(game.t.hands[1].len());
    crate::gpu_need::breadth_first_faster(maxh, game.cfg.board.len(), game.is_compressed(), || river_nodes(&game.root))
}

/// The nodes of a river tree (decisions and terminals).
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn river_nodes(n: &crate::tree::Node) -> u64 {
    match n {
        crate::tree::Node::Action(a) => 1 + a.children.iter().map(river_nodes).sum::<u64>(),
        crate::tree::Node::Chance(c) => 1 + c.built_children().iter().map(river_nodes).sum::<u64>(),
        _ => 1,
    }
}

/// Why `device: "gpu"` does not take the subtree kernel for `game`: `subtree_unsupported`, else `subtree_slower`
/// (before the memory check of `GpuRun::start`).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_refusal(game: &Game) -> Option<String> {
    subtree_unsupported(game).or_else(|| subtree_slower(game))
}

/// Bytes the breadth-first kernel would hold beyond the game's own rows (an upper bound of `GpuSolver::bytes`, from
/// the tree as built, without building anything): the current strategy and, where the arenas cannot be lent, copies
/// of the regrets and sums (at most 12 bytes per entry, the 8-bit rows' too), a value
/// row of the larger range and a reach row of both ranges per node (it keeps one per decision, chance node and
/// showdown), the node tables, and the prefix-sum showdowns' layouts. The subtree kernel needs about a sixteenth
/// (results/gpu_subtree_2026-12-18), so this decides where only the subtree kernel fits.
pub fn breadth_first_bytes(game: &Game) -> u64 {
    use crate::tree::Node;
    // (nodes, entries, showdowns) under `n`.
    fn walk(n: &Node, hands: [u64; 2], c: &mut [u64; 3]) {
        c[0] += 1;
        match n {
            Node::Action(a) => {
                c[1] += a.actions.len() as u64 * hands[a.player];
                a.children.iter().for_each(|x| walk(x, hands, c));
            }
            Node::Chance(ch) => match ch.shape() {
                // Shared river subtrees: every card's is the shape (the GPU builds them for good).
                Some(shape) => {
                    let mut one = [0; 3];
                    walk(shape, hands, &mut one);
                    let k = ch.cards.len() as u64;
                    (0..3).for_each(|i| c[i] += one[i] * k);
                }
                None => ch.built_children().iter().for_each(|x| walk(x, hands, c)),
            },
            Node::Showdown { .. } => c[2] += 1,
            Node::Fold { .. } => {}
        }
    }
    let hands = [game.t.hands[0].len() as u64, game.t.hands[1].len() as u64];
    let mut c = [0u64; 3];
    walk(&game.root, hands, &mut c);
    let [nodes, entries, showdowns] = c;
    crate::gpu_need::breadth_first_rows(nodes, entries, showdowns, [hands[0] as usize, hands[1] as usize], game.cfg.board.len(), game.bunching().is_some())
}

/// Whether the breadth-first kernel's working rows fit `budget` bytes (None: no limit known).
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn breadth_first_fits(game: &Game, budget: Option<u64>) -> Result<(), Error> {
    let Some(budget) = budget else { return Ok(()) };
    let need = breadth_first_bytes(game);
    if need <= budget {
        Ok(())
    } else {
        Err(err!("the breadth-first kernel would need about {} MB of working rows, over {} MB", need / 1_000_000, budget / 1_000_000))
    }
}

/// Whether `game`'s rows are what they were counted as: the Metal kernels can work on its own f32 rows, or it is `compact`, counted with copies.
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn rows_as_counted(game: &Game) -> bool {
    if game.is_compact() {
        return true;
    }
    let order: Vec<_> = crate::subtree_plan::preorder(game).iter().map(|x| (x.0, x.1, x.2, x.3)).collect();
    if game.is_last_iterate() { crate::gpu::shareable_li(&order).0.is_some() } else { crate::gpu::shareable(&order).is_some() }
}

/// The memory `GpuRun::start` lets the breadth-first kernel's working rows take: half of what is available now.
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn default_budget() -> Option<u64> {
    theta_runtime::sysinfo::available_memory().map(|a| a / 2)
}

/// The GPU [`family`] would run on, in one line ("CubeCL cuda: NVIDIA GeForce RTX 4090")
/// and whether it is a software GPU; None for the Metal family (its caller names the Metal device) or no device.
/// The kernel is part of the text, so `theta tune`'s fingerprint changes with it and a measurement of another kernel
/// is redone.
pub fn portable_identity() -> Option<(String, bool)> {
    portable_identity_of(family().ok()?)
}

/// [`portable_identity`] once the family is known: only CubeCL has a portable device; the Metal family never reads
/// (nor probes) CubeCL's, so `theta tune`'s fingerprint on a Mac names the Metal GPU, never a CubeCL adapter.
pub(crate) fn portable_identity_of(f: Family) -> Option<(String, bool)> {
    match f {
        Family::Metal => None,
        #[cfg(feature = "gpu-cubecl")]
        Family::Cubecl => crate::gpu_cubecl::device().ok().map(|(_, i)| (i.text(), i.software)),
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

/// Whether a run's copies of the rows take the host's memory: CubeCL on a software or an integrated GPU. False on Metal
/// (the rows are shared, not copied), on a GPU with its own memory and without a GPU.
pub fn copies_in_host_memory() -> bool {
    match family() {
        #[cfg(feature = "gpu-cubecl")]
        Ok(Family::Cubecl) => crate::gpu_cubecl::device().is_ok_and(|(_, i)| i.host_memory),
        _ => false,
    }
}

/// What `run` needs here (`game`: the game's bytes in its storage and tree, `limit`: the memory limit), on the kernel [`GpuRun::start_within`] will
/// start on. None: no kernel, or CubeCL's, whose count is the caller's.
pub fn need(run: &crate::gpu_need::Run, game: u64, limit: Option<u64>) -> Option<crate::gpu_need::Need> {
    use crate::gpu_need as need;
    match family().ok()? {
        Family::Metal => {
            let forced = forced_kernel().and_then(|k| match k {
                theta_runtime::device::Kernel::MetalBf => Some(need::Kernel::BreadthFirst),
                theta_runtime::device::Kernel::MetalSubtree => Some(need::Kernel::Subtree),
                _ => None,
            });
            // Split sums asked for by name, and the range too wide for them on the subtree kernel.
            let maxh = run.hands[0].max(run.hands[1]);
            let wide = || {
                let r8 = matches!(run.rows, need::Rows::Compact { .. });
                run.rows != need::Rows::Sixteen && crate::subtree_plan::split_sums_required() && !need::threadgroup(maxh, r8, false, run.reduced, true).split
            };
            let forced = forced.or_else(|| wide().then_some(need::Kernel::BreadthFirst));
            Some(need::metal(run, game, limit, theta_runtime::sysinfo::available_memory(), forced))
        }
        Family::Cubecl => None,
    }
}

impl GpuRun {
    /// A run that has not iterated yet, on the kernel `inner`.
    fn on(inner: Inner, note: Option<String>) -> GpuRun {
        GpuRun { inner, note, commands: CommandSize::by_time(), iterations: 0, failed: None }
    }

    /// The run with its commands cut another way (tests: no cut changes a bit).
    #[cfg(test)]
    pub(crate) fn with_commands(self, commands: CommandSize) -> GpuRun {
        GpuRun { commands, ..self }
    }

    /// Whether this machine has a GPU for the run: a device of [`family`]'s kernel (a Metal device; a CubeCL runtime's
    /// device). False when `THETA_GPU_KERNEL` names a kernel this build lacks ([`unavailable_reason`]).
    ///
    /// [`unavailable_reason`]: GpuRun::unavailable_reason
    pub fn available() -> bool {
        Self::unavailable_reason().is_none()
    }

    /// Why there is no GPU for the run (None: [`available`](GpuRun::available)).
    pub fn unavailable_reason() -> Option<String> {
        match family() {
            Err(e) => Some(e.to_string()),
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Ok(Family::Metal) => (!SubtreeSolver::available()).then(|| "no Metal device".to_string()),
            #[cfg(feature = "gpu-cubecl")]
            Ok(Family::Cubecl) => crate::gpu_cubecl::device().err().map(|e| e.to_string()),
            #[allow(unreachable_patterns)]
            Ok(f) => Some(format!("this theta was built without the {} kernel", f.name())),
        }
    }

    /// Puts `game` on the GPU with [`family`]'s kernel. Metal: the faster kernel that takes it (`start_with_budget`).
    /// CubeCL: its one kernel, no fallback. An error gives the reasons; the game is then as the last
    /// kernel's `new` leaves it on a refusal.
    pub fn start(game: &mut Game) -> Result<GpuRun, Error> {
        Self::start_within(game, None, None)
    }

    /// [`start`](GpuRun::start) on native Metal as it was counted ([`need`]): with `room` bytes left beside the built game under the memory limit (None: no
    /// limit), more is refused before a buffer is made; and on the kernel `planned` (None: chosen here), or on the smaller one where that is refused, never
    /// on the larger. CubeCL's kernel looks at neither.
    pub fn start_within(game: &mut Game, room: Option<u64>, planned: Option<crate::gpu_need::Kernel>) -> Result<GpuRun, Error> {
        Self::sums_checked(Self::start_family(game, family()?, room, planned))
    }

    /// Which terminal sums the kernel uses: "split" (double-float) or "f32".
    pub fn sums(&self) -> &'static str {
        let split = match &self.inner {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::Subtree(s) => s.split_sums(),
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::BreadthFirst(s) => s.split_sums(),
            #[cfg(feature = "gpu-cubecl")]
            Inner::Cubecl(s) => s.split_sums(),
        };
        if split { "split" } else { "f32" }
    }

    /// Every start goes through here: the sums used go into the note and the log, and `THETA_GPU_SUMS=split` refuses
    /// a kernel on f32 sums.
    fn sums_checked(run: Result<GpuRun, Error>) -> Result<GpuRun, Error> {
        let mut run = run?;
        let sums = run.sums();
        let why = match &run.inner {
            #[cfg(feature = "gpu-cubecl")]
            Inner::Cubecl(s) => s.sums_note().map(str::to_string),
            #[allow(unreachable_patterns)]
            _ => None,
        };
        if sums == "f32" {
            let why = why.unwrap_or_else(|| "f32 terminal sums (asked for, or exact bunching)".to_string());
            if crate::subtree_plan::split_sums_required() {
                return Err(err!("{why}; split sums required (THETA_GPU_SUMS=split)"));
            }
            eprintln!("theta gpu: {:?} kernel, {why}", run.kernel());
            run.note = Some(match run.note.take() { Some(n) => format!("{n}; {why}"), None => why });
        }
        Ok(run)
    }

    /// [`start`](GpuRun::start) on the given family's kernel (tests, benchmarks).
    pub fn start_with(game: &mut Game, family: Family) -> Result<GpuRun, Error> {
        Self::sums_checked(Self::start_family(game, family, None, None))
    }

    #[allow(unused_variables)]
    fn start_family(game: &mut Game, family: Family, room: Option<u64>, planned: Option<crate::gpu_need::Kernel>) -> Result<GpuRun, Error> {
        match family {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Family::Metal => {
                game.unmerge_dead_rivers_for_gpu(true);
                Self::start_metal(game, room, planned)
            }
            #[cfg(feature = "gpu-cubecl")]
            Family::Cubecl => {
                let (client, info) = crate::gpu_cubecl::device()?;
                let s = CubeclSolver::new(client, game)?;
                let checks = s.checks();
                Ok(GpuRun::on(Inner::Cubecl(Box::new(s)), Some(format!("{} ({checks})", info.text()))))
            }
            #[allow(unreachable_patterns)]
            f => Err(err!("this theta was built without the {} kernel", f.name())),
        }
    }

    #[cfg(all(feature = "gpu", target_os = "macos"))]
    fn start_metal(game: &mut Game, room: Option<u64>, planned: Option<crate::gpu_need::Kernel>) -> Result<GpuRun, Error> {
        use crate::gpu_need::Kernel as Planned;
        match (forced_kernel(), planned) {
            // Named: that one or none, held to the limit as well.
            (Some(theta_runtime::device::Kernel::MetalBf), _) if !(crate::subtree_plan::exact_bunching(game) && rows_as_counted(game)) => {
                breadth_first_fits(game, room)?;
                Self::start_kernel(game, theta_runtime::device::Kernel::MetalBf)
            }
            (Some(theta_runtime::device::Kernel::MetalSubtree), _) if subtree_unsupported(game).is_none() => {
                SubtreeSolver::new_within(game, room).map(|s| GpuRun::on(Inner::Subtree(Box::new(s)), Some("subtree GPU kernel (forced: metal-subtree)".into())))
            }
            (Some(k), _) => Self::start_kernel(game, k),
            (None, None) => Self::start_with_budget(game, [default_budget(), room].into_iter().flatten().min(), room),
            (None, Some(Planned::BreadthFirst)) => Self::start_with_budget(game, room, room),
            (None, Some(Planned::Subtree)) => {
                if let Some(why) = subtree_unsupported(game) {
                    return Err(Error::new(why));
                }
                let s = SubtreeSolver::new_within(game, room)?;
                if crate::subtree_plan::split_sums_required() && !s.split_sums() {
                    return Err("the subtree kernel has f32 terminal sums only for this range (split sums required)".into());
                }
                let note = subtree_slower(game).map(|_| "subtree GPU kernel: the breadth-first kernel's working rows were counted over the memory for them".to_string());
                Ok(GpuRun::on(Inner::Subtree(Box::new(s)), note))
            }
        }
    }

    /// `game` on exactly kernel `k` (no routing, no fallback: tests and `theta tune`, `THETA_GPU_KERNEL=metal-bf |
    /// metal-subtree | cubecl`). An error: this build lacks the kernel, or it refuses the game.
    #[allow(unused_variables, unused_imports)]
    pub fn start_kernel(game: &mut Game, k: theta_runtime::device::Kernel) -> Result<GpuRun, Error> {
        use theta_runtime::device::Kernel as K;
        let forced = |what: &str| Some(format!("{what} GPU kernel (forced: {})", k.name()));
        match k {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            K::MetalBf => GpuSolver::new(game).map(|s| GpuRun::on(Inner::BreadthFirst(Box::new(s)), forced("breadth-first"))),
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            K::MetalSubtree => match subtree_unsupported(game) {
                Some(why) => Err(Error::new(why)),
                None => SubtreeSolver::new(game).map(|s| GpuRun::on(Inner::Subtree(Box::new(s)), forced("subtree"))),
            },
            #[cfg(feature = "gpu-cubecl")]
            K::Cubecl => Self::start_with(game, Family::Cubecl),
            #[allow(unreachable_patterns)]
            k => Err(err!("this theta was built without the {} kernel", k.name())),
        }
    }

    /// The Metal kernel for `game`: the faster one that accepts it. The breadth-first one where it measured faster
    /// (`subtree_slower`) and its working rows fit `budget` bytes (`start`: half the available memory), or where the
    /// subtree kernel does not take the game; else the subtree kernel. An error (none accepts it) gives the reasons.
    ///
    /// `start` with `budget` bytes for the breadth-first kernel's working rows (None: no limit) and `room` for whichever kernel runs.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    pub fn start_with_budget(game: &mut Game, budget: Option<u64>, room: Option<u64>) -> Result<GpuRun, Error> {
        let unfit = subtree_unsupported(game);
        let (refusal, mut note) = match &unfit {
            Some(why) => (Some(why.clone()), None),
            None => match subtree_slower(game) {
                Some(slower) => match breadth_first_fits(game, budget) {
                    Ok(()) => (Some(slower), None),
                    // Only the subtree kernel fits: it runs, saying why.
                    Err(e) => (None, Some(format!("subtree GPU kernel: {e}"))),
                },
                None => (None, None),
            },
        };
        let why = match refusal.clone() {
            None => match SubtreeSolver::new_within(game, room) {
                // Split sums required and the range too wide for them beside the subtree kernel's rows: the
                // breadth-first kernel has them at any width.
                Ok(s) if crate::subtree_plan::split_sums_required() && !s.split_sums() => {
                    "the subtree kernel has f32 terminal sums only for this range (split sums required)".to_string()
                }
                Ok(s) => return Ok(GpuRun::on(Inner::Subtree(Box::new(s)), note.take())),
                Err(e) => e.to_string(),
            },
            Some(why) => why,
        };
        // The other kernel's memory is another: held against the limit again, with its rows as copies. (Exact bunching has only this one, and it was counted before the
        // tree was built with the rows lent: only where they are not is it held again.)
        let fits = if crate::subtree_plan::exact_bunching(game) && rows_as_counted(game) { Ok(()) } else { breadth_first_fits(game, room) };
        match fits.and_then(|()| GpuSolver::new(game)) {
            Ok(s) => Ok(GpuRun::on(Inner::BreadthFirst(Box::new(s)), Some(format!("breadth-first GPU kernel: {why}")))),
            Err(e) => {
                // Preferred for speed but refused: the subtree kernel, when it takes the game and was not tried yet.
                if refusal.is_some() && unfit.is_none() {
                    if let Ok(s) = SubtreeSolver::new_within(game, room).map_err(drop).and_then(|s| if crate::subtree_plan::split_sums_required() && !s.split_sums() { Err(()) } else { Ok(s) }) {
                        return Ok(GpuRun::on(Inner::Subtree(Box::new(s)), Some(format!("subtree GPU kernel: the breadth-first kernel refused: {e}"))));
                    }
                }
                // (Both ask the game alike first: the same words once.)
                Err(if e.to_string() == why { e } else { e.reworded(|e| format!("{e} (subtree kernel: {why})")) })
            }
        }
    }

    /// The kernel that runs.
    pub fn kernel(&self) -> Kernel {
        match self.inner {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::Subtree(_) => Kernel::Subtree,
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::BreadthFirst(_) => Kernel::BreadthFirst,
            #[cfg(feature = "gpu-cubecl")]
            Inner::Cubecl(_) => Kernel::Cubecl,
        }
    }

    /// Why the breadth-first kernel runs, why the subtree kernel runs where the breadth-first one is faster (memory),
    /// or which device the CubeCL kernel uses (None on the Metal subtree kernel otherwise).
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// `count` iterations, in commands of about half a second each (`crate::gpu_commands`). An error (the device's, or no trace of the work:
    /// `crate::gpu_fault`) ends the run: the game's rows may be half updated (they can be the GPU's own buffers), so start it again
    /// (`Game::restart_solve`).
    pub fn iterate(&mut self, count: u32) -> Result<(), Error> {
        self.usable()?;
        let done = self.commands.run(count, |n| {
            self.iterations += n;
            crate::gpu_fault::step_ends_with(self.iterations);
            each!(&mut self.inner, s => s.iterate(n))
        });
        self.failed = done.as_ref().err().cloned();
        done
    }

    fn usable(&self) -> Result<(), Error> {
        self.failed.clone().map_or(Ok(()), Err)
    }

    /// The strategy sums (last-iterate mode: what stands in for them) into the game, for its readers.
    pub fn sync_strategy_sums(&self, game: &mut Game) -> Result<(), Error> {
        self.usable()?;
        crate::gpu_fault::copy_back()?;
        each!(&self.inner, s => wrap(s.sync_strategy_sums(game)))?;
        game.check_twin_codes()
    }

    /// The regrets and sums into the game (it can then iterate on the CPU, be locked or saved).
    pub fn write_back(&self, game: &mut Game) -> Result<(), Error> {
        self.usable()?;
        crate::gpu_fault::copy_back()?;
        each!(&self.inner, s => wrap(s.write_back(game)))?;
        game.check_twin_codes()
    }

    /// The end of the run: `write_back` and the iteration count into the game.
    pub fn finish(self, game: &mut Game) -> Result<(), Error> {
        self.usable()?;
        crate::gpu_fault::copy_back()?;
        each!(self.inner, s => wrap(s.finish(game)))?;
        game.check_twin_codes()
    }

    /// Bytes held on the GPU beyond the game's own storage (copies of the rows included).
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

/// A copy back into the game as `Result`: the Metal kernels read memory they share (`()`), the others ask the device.
trait Step {
    fn into_result(self) -> Result<(), Error>;
}
impl Step for () {
    fn into_result(self) -> Result<(), Error> {
        Ok(())
    }
}
impl Step for Result<(), Error> {
    fn into_result(self) -> Result<(), Error> {
        self
    }
}
fn wrap(x: impl Step) -> Result<(), Error> {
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
        game_menu(board, oop, ip, &[50.0], &[100.0], 2, 150.0)
    }

    /// A bigger menu: a river tree of `MIN_BREADTH_FIRST_RIVER_NODES` nodes or more.
    fn big(board: &str, oop: &str, ip: &str) -> Game {
        game_menu(board, oop, ip, &[25.0, 33.0, 75.0, 150.0], &[50.0, 100.0], 3, 1000.0)
    }

    fn game_menu(board: &str, oop: &str, ip: &str, bet: &[f64], raise: &[f64], cap: u32, stack: f64) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: stack, cap, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = bet.to_vec();
                cfg.sizes[p][st].raise = raise.to_vec();
                cfg.sizes[p][st].allin = true;
            }
        }
        Game::new(cfg, [&Range::parse(oop).unwrap(), &Range::parse(ip).unwrap()]).unwrap()
    }

    /// The GPU-CPU gap on the routing test's big river against the CPU's own rounding noise: exploitability (% of the
    /// pot, both read by the CPU, f32 and f64) at 60 to 1,000 iterations of the CPU, the CPU with its root weights
    /// moved by one f32 step (four ways) and both kernels. A measurement: run it by name with `--run-ignored all`.
    #[test]
    #[ignore = "a measurement, run by name"]
    fn big_river_gap_against_cpu_rounding_noise() {
        if !GpuRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let checks = [60u32, 120, 300, 1000];
        let nudged = |how: usize| {
            let mut g = big("Ks 7d 2c 5h 9s", OOP, IP);
            for p in 0..2 {
                for (i, w) in g.t.weights[p].iter_mut().enumerate() {
                    if how == p + 1 || how == 3 || (how == 4 && i % 2 == 0) {
                        *w = f32::from_bits(w.to_bits() + 1);
                    }
                }
            }
            g
        };
        let show = |name: &str, g: &Game| {
            let pct = 100.0 / g.cfg.pot;
            eprintln!("{name:24} {:5} its: f32 {:.5} f64 {:.5} EV {:?}", g.iteration, g.exploitability_fast().0 * pct, g.exploitability().0 * pct, g.ev_fast());
        };
        for (how, name) in ["CPU", "CPU, oop +1 step", "CPU, ip +1 step", "CPU, both +1 step", "CPU, every other hand"].iter().enumerate() {
            let mut g = nudged(how);
            for c in checks {
                while g.iteration < c {
                    g.iterate();
                }
                show(name, &g);
            }
        }
        for (budget, how) in [(None, 0), (Some(0), 0), (None, 3), (Some(0), 3)] {
            for c in checks {
                let mut g = nudged(how);
                let mut run = GpuRun::start_with_budget(&mut g, budget, None).unwrap();
                let name = format!("{}{}", run.kernel().name(), if how == 0 { "" } else { ", both +1" });
                run.iterate(c).unwrap();
                run.finish(&mut g).unwrap();
                show(&name, &g);
            }
        }
    }

    /// The routing rules: the breadth-first kernel where it measured faster (big rivers, turns, flops, small ranges) and
    /// its working rows fit, else the subtree kernel saying why; the breadth-first one for exact bunching (with the
    /// reason); an error with both reasons when neither accepts the game. Both kernels' answers agree with the CPU.
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn routes_to_the_faster_kernel_and_falls_back_with_the_reason() {
        if !GpuRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let board = "Ks 7d 2c 5h 9s";
        let mut cpu = big(board, OOP, IP);
        assert!(river_nodes(&cpu.root) >= MIN_BREADTH_FIRST_RIVER_NODES, "{}", river_nodes(&cpu.root));
        for _ in 0..1000 {
            cpu.iterate();
        }
        let ec = cpu.exploitability_fast().0;
        // Wide enough ranges, plain chip EV, a big river tree: the breadth-first kernel (faster on turns and big
        // rivers since its prefix-sum showdowns), saying why; with no memory for its working rows, the subtree kernel,
        // saying why.
        for (budget, kernel, says) in [(None, Kernel::BreadthFirst, "river tree"), (Some(0), Kernel::Subtree, "working rows")] {
            let mut g = big(board, OOP, IP);
            assert!(g.t.hands[0].len().min(g.t.hands[1].len()) >= MIN_SUBTREE_HANDS);
            let mut run = GpuRun::start_with_budget(&mut g, budget, None).unwrap();
            assert_eq!(run.kernel(), kernel);
            assert!(run.note().is_some_and(|n| n.contains(says)), "{:?}", run.note());
            run.iterate(1000).unwrap();
            run.finish(&mut g).unwrap();
            let eg = g.exploitability_fast().0;
            // Compared once converged: 0.005 % of the pot at 1,000 iterations (CPU 0.0151, breadth-first 0.0156, subtree
            // 0.0158). Early iterates of this river amplify rounding, so they say nothing about a kernel: at 60
            // iterations the CPU alone reads 1.99-2.29 % with its root weights moved by one f32 step, the kernels
            // 2.17-2.55 %; at 1,000 those CPU runs span 0.0144-0.0161 (`big_river_gap_against_cpu_rounding_noise`).
            assert!((ec - eg).abs() <= 5e-5 * cpu.cfg.pot, "{kernel:?}: exploitability CPU {ec} vs GPU {eg}");
        }
        // A budget the working rows fit: the breadth-first kernel.
        let mut g = big(board, OOP, IP);
        let need = breadth_first_bytes(&g);
        assert_eq!(GpuRun::start_with_budget(&mut g, Some(need), None).unwrap().kernel(), Kernel::BreadthFirst);
        let mut g = big(board, OOP, IP);
        assert_eq!(GpuRun::start_with_budget(&mut g, Some(need - 1), None).unwrap().kernel(), Kernel::Subtree);

        // A small river tree: the subtree kernel (faster there), no note.
        let mut g = game(board, OOP, IP);
        assert!(river_nodes(&g.root) < MIN_BREADTH_FIRST_RIVER_NODES, "{}", river_nodes(&g.root));
        let run = GpuRun::start_with_budget(&mut g, None, None).unwrap();
        assert_eq!(run.kernel(), Kernel::Subtree);
        assert!(run.note().is_none(), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // A turn: the breadth-first kernel.
        let mut g = game("Ks 7d 2c 5h", OOP, IP);
        let run = GpuRun::start_with_budget(&mut g, None, None).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("turn tree")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // A small range: breadth-first, saying why.
        let mut g = game("Kc Qd 7h 4s 2c", "KK,65s", "QQ");
        let run = GpuRun::start(&mut g).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("under 64")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // Exact bunching: breadth-first, whatever the budget (the subtree kernel does not take it).
        let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
        let mut g = game(board, OOP, IP);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap()).unwrap();
        let run = GpuRun::start_with_budget(&mut g, Some(0), None).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("bunching")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // Neither: separable bunching, both reasons.
        let mut g = game(board, OOP, IP);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Separable).unwrap()).unwrap();
        let e = GpuRun::start(&mut g).err().unwrap();
        assert!(e.to_string().contains("separable bunching is not on the GPU"), "{e}");
        // Marginal bunching: the routing of the same tree without it (a turn: breadth-first; no room: the subtree kernel).
        for (budget, kernel) in [(None, Kernel::BreadthFirst), (Some(0), Kernel::Subtree)] {
            let turn = "Ks 7d 2c 5h";
            let mut g = game(turn, OOP, IP);
            g.set_bunching(&Bunching::new(&folds, &parse_board(turn).unwrap(), BunchingMethod::Marginal).unwrap()).unwrap();
            let run = GpuRun::start_with_budget(&mut g, budget, None).unwrap();
            assert_eq!(run.kernel(), kernel);
            run.finish(&mut g).unwrap();
        }

        // A flop tree: breadth-first (measured faster), saying why.
        let mut g = game("Ks 7d 2c", "AA,KK,QQ,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s", "AA,KK,JJ,AK,AJ,KQ,KT,QJ,JT,T9s,87s,A4s,K9s,54s");
        assert!(subtree_unsupported(&g).is_none());
        let run = GpuRun::start_with_budget(&mut g, None, None).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("flop")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // The compact storage (8-bit river rows): breadth-first on a big river, or the subtree kernel when only it fits.
        for (budget, kernel) in [(None, Kernel::BreadthFirst), (Some(0), Kernel::Subtree)] {
            let mut g = crate::tree::build_compact(|| big(board, OOP, IP));
            g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            let run = GpuRun::start_with_budget(&mut g, budget, None).unwrap();
            assert_eq!(run.kernel(), kernel);
            run.finish(&mut g).unwrap();
        }
    }

    /// `breadth_first_bytes` (counted before the run, from the tree as built) bounds what the breadth-first kernel holds
    /// (`GpuSolver::bytes`), and not by much: f32, low_memory and compact, river and turn, the full and the
    /// suit-isomorphic tree.
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn breadth_first_bytes_bound_the_kernel() {
        if !GpuRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let li = crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        let iso = |board: &str| {
            let mut cfg = game(board, OOP, IP).cfg.clone();
            cfg.board = parse_board(board).unwrap();
            Game::with_options(cfg, [&Range::parse(OOP).unwrap(), &Range::parse(IP).unwrap()], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap()
        };
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h", "Kh 9h 5d 2d"] {
            let games: Vec<(&str, Game)> = vec![
                ("f32", game(board, OOP, IP)),
                ("iso", iso(board)),
                ("low_memory", {
                    let mut g = crate::tree::build_without_sums(|| game(board, OOP, IP));
                    g.set_kernel_options(li);
                    g
                }),
                ("compact", {
                    let mut g = crate::tree::build_compact(|| game(board, OOP, IP));
                    g.set_kernel_options(li);
                    g
                }),
            ];
            for (what, mut g) in games {
                let want = breadth_first_bytes(&g);
                let s = GpuSolver::new(&mut g).unwrap();
                let got = s.bytes() as u64;
                assert!(want >= got && want <= 3 * got, "{board} {what}: estimate {want} vs held {got}");
                s.finish(&mut g).unwrap();
            }
        }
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

    /// `THETA_GPU_KERNEL`'s values: the default per platform, the two names, the retired `wgsl` / `wgpu` refused with
    /// the reason and the replacement, an unknown one refused with the list.
    #[test]
    fn the_kernel_family_is_chosen_by_name() {
        let default = if cfg!(all(feature = "gpu", target_os = "macos")) { Family::Metal } else { Family::Cubecl };
        let family_named = |word: &str| family_named(theta_runtime::environment::GPU_KERNEL.read(word).unwrap());
        assert_eq!(family_named(""), Ok(default));
        assert_eq!(family_named("auto"), Ok(default));
        assert_eq!(family_named(" CubeCL "), Ok(Family::Cubecl));
        assert_eq!(family_named("metal").is_ok(), cfg!(all(feature = "gpu", target_os = "macos")));
        for forced in ["metal-bf", "Metal-Subtree"] {
            assert_eq!(family_named(forced).ok(), cfg!(all(feature = "gpu", target_os = "macos")).then_some(Family::Metal), "{forced}");
        }
        for old in ["wgsl", "WGPU"] {
            let e = family_named(old).unwrap_err();
            assert!(e.to_string().contains("retired") && e.to_string().contains("THETA_GPU_KERNEL=cubecl"), "{e}");
        }
    }

    /// The CubeCL kernel through the router: `run.gpu_kernel` "cubecl" with the runtime and device in the note, the
    /// CPU kernel's answer after the same iterations, and what it refuses (bunching) an error with the reason (the
    /// caller then solves on the CPU, loudly).
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn routes_to_the_cubecl_kernel() {
        if let Err(e) = crate::gpu_cubecl::device() {
            assert!(!theta_runtime::environment::GPU_TEST.on(), "THETA_GPU_TEST=1 and no CubeCL device: {e}");
            eprintln!("no CubeCL device ({e}): skipped");
            return;
        }
        let board = "Ks 7d 2c 5h 9s";
        let (mut cpu, mut g) = (game(board), game(board));
        let mut run = GpuRun::start_with(&mut g, Family::Cubecl).unwrap();
        assert_eq!((run.kernel(), run.kernel().name()), (Kernel::Cubecl, "cubecl"));
        assert!(run.note().is_some_and(|n| n.starts_with("CubeCL ")), "{:?}", run.note());
        let bunched = |g: &mut Game, what: &str| match GpuRun::start_with(g, Family::Cubecl) {
            Err(e) => panic!("{what} on CubeCL: {e}"),
            Ok(run) => {
                assert!(run.kernel() == Kernel::Cubecl, "{what}");
                run.finish(g).unwrap();
            }
        };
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
        // Exact bunching runs on CubeCL (2026-12-21, branch theta-gpu-cubecl-storage); the separable model does not.
        let mut g = game(board);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap()).unwrap();
        bunched(&mut g, "exact bunching");
        let mut g = game(board);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Separable).unwrap()).unwrap();
        let e = GpuRun::start_with(&mut g, Family::Cubecl).err().unwrap();
        assert!(e.to_string().contains("bunching"), "{e}");
        // 16-bit storage with exact bunching: each runs alone, the two together are untested, so refused.
        let mut g = crate::tree::build_16bit(|| game(board));
        assert!(g.is_compressed());
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap()).unwrap();
        let e = GpuRun::start_with(&mut g, Family::Cubecl).err().unwrap();
        assert!(e.to_string().contains("16bit with exact bunching"), "{e}");
        // Marginal bunching runs in both storages.
        for mut g in [game(board), crate::tree::build_16bit(|| game(board))] {
            g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Marginal).unwrap()).unwrap();
            bunched(&mut g, "marginal bunching");
        }
    }
}

/// Device selection on Apple hardware (any platform: the build is simulated).
#[cfg(test)]
mod selection_tests {
    use super::*;

    /// The owner's rule (2026-12-23): a Mac always uses native Metal over CubeCL. Simulated on any machine: an Apple
    /// build (Metal built, CubeCL built or not) defaults to Metal for an unset, empty or `auto` `THETA_GPU_KERNEL`
    /// (the choice `device: "gpu"`, `auto` and `theta tune`'s "gpu" candidate all go through: `family()`), CubeCL only
    /// by the explicit `THETA_GPU_KERNEL=cubecl`; and `theta tune`'s fingerprint (`portable_identity_of`) never reads
    /// CubeCL's adapter for the Metal family.
    #[test]
    fn apple_never_defaults_to_cubecl() {
        let read = |word: &str| theta_runtime::environment::GPU_KERNEL.read(word).unwrap();
        let family_in = |word: &str, metal: bool, cubecl: bool| family_in(read(word), metal, cubecl);
        let family_named = |word: &str| family_named(read(word));
        for cubecl_built in [false, true] {
            assert_eq!(default_family_with(true), Family::Metal);
            for asked in ["", "auto", " AUTO ", "metal", "metal-bf", "metal-subtree"] {
                assert_eq!(family_in(asked, true, cubecl_built), Ok(Family::Metal), "asked {asked:?}, cubecl built {cubecl_built}");
            }
        }
        // The one way onto CubeCL on a Mac is naming it (a comparison run).
        assert_eq!(family_in("cubecl", true, true), Ok(Family::Cubecl));
        assert!(family_in("cubecl", true, false).is_err());
        // Elsewhere (no Metal): CubeCL by default; `metal` is an error, never a silent CubeCL run.
        assert_eq!(default_family_with(false), Family::Cubecl);
        assert_eq!(family_in("auto", false, true), Ok(Family::Cubecl));
        let e = family_in("metal", false, true).unwrap_err();
        assert!(e.to_string().contains("without that kernel"), "{e}");
        // The tune fingerprint: the Metal family has no portable (CubeCL) device identity.
        assert_eq!(portable_identity_of(Family::Metal), None);
        // The live build agrees with the simulation.
        assert_eq!(family_named("auto"), family_in("auto", Family::Metal.built(), Family::Cubecl.built()));
        if cfg!(all(feature = "gpu", target_os = "macos")) {
            assert_eq!(family_named(""), Ok(Family::Metal));
        }
    }
}
