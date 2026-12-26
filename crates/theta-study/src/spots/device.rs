//! The device of a postflop_solve (`device`: cpu, gpu, both, auto): which one runs, and why not the one asked for.
//! (Moved out of spots.rs, 2026-12-19.)

use super::{bunching, engine};
use theta_postflop::bunching::BunchingMethod;
use serde_json::Value;

/// The device of a fast-kernel spot: the GPU (feature `gpu`, macOS), the CPU, or both on one solve, and why not the
/// one asked for.
#[derive(Clone, Debug, Default)]
pub(super) struct Device {
    /// The GPU takes part (device gpu or both): the tree is built in full for it.
    pub(super) gpu: bool,
    /// Device both: Some(the GPU's share, or None to let the engine measure it in the solve).
    pub(super) both: Option<Option<f32>>,
    pub(super) note: Option<String>,
    /// The tree's device class and full-tree bytes: a real solve's cost is recorded under them
    /// (theta_runtime::tuning::observe), so auto can learn from solves.
    pub(super) class: Option<String>,
    pub(super) tree_bytes: u64,
    /// A GPU is there but this solve runs on the CPU for a reason other than auto having measured the CPU faster: the
    /// answer's `warnings`, `run.device_warning`, stderr once per process, the app's device badge (the owner 2026-12-19:
    /// never silently use the CPU when a GPU is available).
    pub(super) warning: Option<String>,
    /// `device: "gpu_only"`: refuse rather than fall back to the CPU (benchmarks, scripts).
    pub(super) strict: bool,
    /// `auto` chose the device (nothing asked for the GPU by name): a nodelocked solve is another class, so [`start`] chooses
    /// again for it.
    pub(super) auto: bool,
    /// What that choice needs to know of the spot as it was built.
    pub(super) again: Again,
    /// The device of the solve that runs (or ran last), where it is not the spot's own: a nodelocked one's.
    pub(super) now: Option<Box<Device>>,
    /// What the memory limit leaves a GPU run beside the built tree, bytes (None: no limit): the kernel is held to it when it starts.
    pub(super) room: Option<u64>,
    /// The kernel it was counted for ([`GpuNeed::metal`]).
    pub(super) metal: Option<theta_postflop::gpu_need::Kernel>,
    /// Why this solve ran on the CPU although the spot is for the GPU (set by [`start`] for each solve: a lock, a
    /// kernel's refusal). The device asked for stays in the other fields, so an unlocked re-solve has it back.
    pub(super) solve_note: Option<String>,
}

/// What the device choice of a later nodelocked solve needs of the spot's build ([`choose_again`]).
#[derive(Clone, Debug, Default)]
pub(super) struct Again {
    /// Why the GPU cannot run this spot, locks or not (None: it can).
    pub(super) gpu_why: Option<String>,
    /// The tree written out in full, in bytes of the class's measure: a lock that breaks a suit symmetry builds it.
    pub(super) full_bytes: u64,
    /// What a GPU run takes of the reduced tree (if the spot was built so) and of the full one, and the bunching's tables beside it.
    pub(super) needs: [GpuNeed; 2],
    pub(super) held: u64,
    pub(super) limit_mb: f64,
    /// The reduced tree of a file, which the kernel writes out in full with both held for a moment, in bytes (0: none).
    pub(super) beside: u64,
}

impl Device {
    /// The device of the solve that runs, else the spot's.
    pub(super) fn current(&self) -> &Device {
        self.now.as_deref().unwrap_or(self)
    }
    pub(super) fn cpu(note: Option<String>) -> Device {
        Device { gpu: false, both: None, note, ..Device::default() }
    }
    /// The CPU instead, because of `why`, for the class and the later choices this one was made for.
    pub(super) fn left_for_the_cpu(self, why: &str) -> Device {
        Device { class: self.class, tree_bytes: self.tree_bytes, auto: self.auto, again: self.again, warning: loud(why), ..Device::cpu(Some(format!("solved on the CPU: {why}"))) }
    }
    pub(super) fn name(&self) -> &'static str {
        match (self.gpu, self.both) {
            (_, Some(_)) => "both",
            (true, None) => "gpu",
            _ => "cpu",
        }
    }
}

/// What a GPU run of a spot needs: the one number of the choice, its refusal and the estimate.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct GpuNeed {
    /// At the peak, the tree in its storage included, bytes.
    pub(super) bytes: u64,
    /// The tree alone.
    pub(super) game: u64,
    /// The kernel counted for ("": no GPU here), and which of native Metal's the run is to start on.
    pub(super) kernel: &'static str,
    pub(super) metal: Option<theta_postflop::gpu_need::Kernel>,
    /// Of `bytes`, what counting the folded hands left behind (native Metal).
    pub(super) freed: u64,
}

impl GpuNeed {
    /// With what counting the folded hands left in the process (CubeCL's kernel and the split keep their count).
    fn after_bunching(self, freed: u64) -> GpuNeed {
        if self.metal.is_some() { GpuNeed { bytes: self.bytes + freed, freed, ..self } } else { self }
    }

    /// What the limit leaves a kernel beside the game and the `held` tables, bytes (None: no limit).
    fn room(&self, limit_mb: f64, held: u64) -> Option<u64> {
        limit_mb.is_finite().then(|| ((limit_mb * 1e6) as u64).saturating_sub(self.game + held + self.freed))
    }

    /// `estimate.gpu` (None: no GPU here, or none asked for).
    pub(super) fn estimate(&self, held: u64, limit_mb: f64) -> Option<Value> {
        let bytes = self.bytes + held;
        (!self.kernel.is_empty()).then(|| serde_json::json!({"memory_bytes": bytes, "kernel": self.kernel, "fits_in_memory": bytes as f64 / 1e6 <= limit_mb}))
    }
}

/// A spot's GPU runs before the tree is built: its counts, storage and bunching.
pub(super) struct Counted<'a> {
    pub(super) est: &'a theta_postflop::estimate::Estimate,
    pub(super) board_cards: usize,
    pub(super) sixteen: bool,
    pub(super) compact: bool,
    pub(super) low_memory: bool,
    pub(super) trim: bool,
    pub(super) bunching: Option<&'a Value>,
    /// [`bunching::Cost::freed`].
    pub(super) freed: u64,
    /// Something but the CPU is asked for.
    pub(super) asks: bool,
    pub(super) limit_mb: f64,
}

impl Counted<'_> {
    /// The storage as the device classes name it.
    pub(super) fn storage(&self) -> &'static str {
        match (self.sixteen, self.compact, self.low_memory) {
            (true, ..) => "16bit",
            (_, true, _) => "compact",
            (.., true) => "lowmem",
            _ => "f32",
        }
    }

    /// What a run takes on the tree `reduced` or in full, or shared with the CPU (`split`).
    pub(super) fn need(&self, reduced: bool, split: bool) -> GpuNeed {
        use theta_postflop::{gpu_need::{Rows, Run, Weights}, tree::CompactLevers};
        let weights = if bunching::is(self.bunching, BunchingMethod::Exact) { Weights::Exact } else if self.bunching.is_some() { Weights::Marginal } else { Weights::None };
        let est = self.est;
        // The tree in its storage. (The GPU builds the river subtrees for good: the trim lever only.)
        let at = CompactLevers::ALL.iter().position(|&l| l == CompactLevers { trim: self.trim, share: false }).unwrap_or(0);
        let count = match reduced {
            true if self.compact => &est.count_isomorphic_unmerged,
            true => &est.count_isomorphic,
            false => &est.count,
        };
        let (rows, game) = match self.storage() {
            "16bit" => (Rows::Sixteen, if reduced { est.bytes_isomorphic_compressed } else { est.bytes_compressed }),
            "compact" => (Rows::Compact { trim: self.trim }, if reduced { est.bytes_isomorphic_compact_levers[at] } else { est.bytes_compact_levers[at] }),
            "lowmem" => (Rows::NoSums, if reduced { est.bytes_isomorphic_low_memory } else { est.bytes_low_memory }),
            _ => (Rows::F32, gpu_tree_bytes(est, reduced) as u64),
        };
        let before = if rows == Rows::F32 { game + game / 2 } else { game + theta_postflop::estimate::gpu_working_bytes(count, est.hands, self.board_cards) };
        let need = gpu_need(self.asks, &Run { count, hands: est.hands, board_cards: self.board_cards, rows, reduced, weights }, game, before, split, self.limit_mb);
        need.after_bunching(self.freed)
    }
}

impl Counted<'_> {
    /// What the full tree takes once a nodelock has built it. (CubeCL's kernel: as until 2026-12-25, in 16 bits too the f32 tree and a half.)
    pub(super) fn need_expanded(&self) -> GpuNeed {
        let need = self.need(false, false);
        if need.metal.is_none() && self.sixteen { GpuNeed { bytes: self.est.bytes_uncompressed as u64 * 3 / 2, ..need } } else { need }
    }

    /// Why the CPU and the GPU together cannot share the full tree.
    pub(super) fn split_refusal(&self, held: u64) -> Option<String> {
        let need = (self.need(false, true).bytes + held) as f64 / 1e6;
        (need > self.limit_mb).then(|| format!("the CPU+GPU split needs the full tree and its working rows, about {need:.0} MB, over the memory limit {:.0} MB", self.limit_mb))
    }
}

/// [`GpuNeed`] of `run` on a tree of `game` bytes. The CPU+GPU split and CubeCL's kernel (NVIDIA, Vulkan) keep the count they had (`before`: a tree and a half, or the
/// breadth-first kernel's rows for the whole tree), and so does a machine without a GPU, where nothing runs by it. A solve that asks for the CPU
/// (`asks` false) looks for no GPU.
fn gpu_need(asks: bool, run: &theta_postflop::gpu_need::Run, game: u64, before: u64, split: bool, limit_mb: f64) -> GpuNeed {
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    if asks && gpu_ready() {
        let limit = limit_mb.is_finite().then_some((limit_mb * 1e6) as u64);
        return match theta_postflop::gpu_kernel::need(run, game, limit).filter(|_| !split) {
            Some(n) => GpuNeed { bytes: n.machine, game, kernel: n.kernel.name(), metal: Some(n.kernel), freed: 0 },
            None => GpuNeed { bytes: before, game, kernel: if split { "both" } else { "cubecl" }, metal: None, freed: 0 },
        };
    }
    let _ = (asks, run, split, limit_mb);
    GpuNeed { bytes: before, game, kernel: "", metal: None, freed: 0 }
}

thread_local! {
    /// Set by [`with_required_device`]: a solve that cannot run on the device it asked for fails instead of
    /// falling back (the batch's GPU worker hands such a flop back to the CPU worker).
    pub(super) static REQUIRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with the device of its solves required: a `device` "gpu" or "both" that this spot cannot use is an
/// error starting with [`DEVICE_REFUSED`] rather than a CPU solve with a note.
pub fn with_required_device<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            REQUIRED.with(|r| r.set(self.0));
        }
    }
    let _restore = Restore(REQUIRED.with(|r| r.replace(true)));
    f()
}

/// The start of the error of a required device that cannot be used ([`with_required_device`]).
pub const DEVICE_REFUSED: &str = "device refused: ";

/// Whether this machine has a GPU worth telling the user about: one this build can use, or GPU hardware found
/// without a GPU API (theta_runtime::sysinfo::gpu_hardware; cached).
pub(super) fn gpu_present() -> bool {
    static P: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *P.get_or_init(|| (gpu_ready() && !gpu_identity().is_some_and(|g| g.software)) || !theta_runtime::sysinfo::gpu_hardware().is_empty())
}

thread_local! {
    static FORCE_WARNINGS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with the device warnings on whatever `THETA_DEVICE_WARNINGS` says (tests of the warnings).
pub fn with_device_warnings<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            FORCE_WARNINGS.with(|r| r.set(self.0));
        }
    }
    let _r = Restore(FORCE_WARNINGS.with(|r| r.replace(true)));
    f()
}

/// The loud form of a reason the GPU was not used: Some only when a GPU is there (and `THETA_DEVICE_WARNINGS` is not
/// `off`: the test suite's setting, `.cargo/config.toml`, so the goldens do not depend on the machine's GPU).
pub(super) fn loud(why: &str) -> Option<String> {
    gpu_worth_telling().then(|| format!("GPU not used, solved on the CPU: {why}"))
}

/// A GPU is there and the device warnings are on (`THETA_DEVICE_WARNINGS` not `off`, or [`with_device_warnings`]).
pub(super) fn gpu_worth_telling() -> bool {
    let on = FORCE_WARNINGS.with(|r| r.get()) || !std::env::var("THETA_DEVICE_WARNINGS").is_ok_and(|v| v.eq_ignore_ascii_case("off"));
    on && gpu_present()
}

/// Prints a device warning on stderr, once per process.
pub(super) fn warn_once(w: &str) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| eprintln!("theta: {w}"));
}

/// Why device both (the CPU and the GPU on one solve, the units of the subtree kernel divided between them each
/// iteration: theta-postflop `gpu_split`) cannot run here before the tree is built; None when it may. The engine's own
/// refusals (one unit, a tree the subtree kernel refuses, copied rows) come from `Engine::both_start` once it is built,
/// and the solve then runs on the CPU with the reason.
fn both_refusal() -> Option<String> {
    if cfg!(all(feature = "gpu", target_os = "macos")) {
        None
    } else {
        Some("the CPU+GPU split runs on the Metal kernel only (macOS, --features gpu)".into())
    }
}

/// `device`: "cpu", "gpu", "both" or "auto" (the argument, else `THETA_DEVICE`, else auto). auto uses
/// this machine's measurement for the tree's class (street x size x chip EV / payoffs / exact
/// bunching, and the storage for the last-iterate modes; `theta tune`, theta_preflop::tuning::tuned_device) when
/// there is one; otherwise the built-in rule from results/finish_2026-12-14.md (M3 Pro, 11 CPU threads): the GPU only
/// for exact bunching (river 8x, turn 4.7x); plain chip EV and payoff tables run as fast or faster
/// on the CPU (river 0.08 vs 0.12-0.17 ms, turn 3.1 vs 3.9 ms, flop 83 vs 94 ms per iteration). The same rule for
/// low_memory and compact (results/gpu_compact_2026-12-18: exact bunching 4-7x on the GPU, chip EV 0.6-0.9x).
/// auto picks both only where theta tune measured it fastest for the class (never by a built-in rule).
/// both that cannot run falls back to what auto would pick between the CPU and the GPU, with the reason.
/// `storage`: the class's, "f32", "lowmem", "compact" or "16bit" (DCFR with sums on the subtree kernels, 2026-12-21); `need`: what a GPU run
/// takes in all.
#[allow(clippy::too_many_arguments)]
pub(super) fn choose_device(
    requested: Option<&str>,
    fast: bool,
    bunching: Option<&Value>,
    full_tree_bytes: u64,
    limit_mb: f64,
    board_cards: usize,
    payoffs: bool,
    storage: &str,
    need: GpuNeed,
    held: u64,
    gpu_share: Option<f32>,
) -> Result<Device, String> {
    if let Some(x) = gpu_share.filter(|x| !(*x > 0.0 && *x < 1.0)) {
        return Err(format!("gpu_share {x}: between 0 and 1"));
    }
    let requested = requested_device(requested);
    let exact = bunching::is(bunching, BunchingMethod::Exact);
    // The class (theta_runtime::device::Class): heads-up postflop_solve, the tree's street and size, chip EV or a
    // tournament payoff, the bunching (marginal weights are one multiplication per hand and terminal, but not the same one on
    // either device: 1.6x an iteration on an M3 Pro's CPU, 1.15x on its GPU, results/device_choice_2026-12-25), the storage.
    let method = [BunchingMethod::Marginal, BunchingMethod::Exact, BunchingMethod::Separable].into_iter().find(|m| bunching::is(bunching, *m));
    let class = solve_class(board_cards, full_tree_bytes, payoffs, method, storage, false);
    // Explicit CPU solves need no GPU probe (recorded under their class too: real data for auto).
    let why_not = if requested == "cpu" { None } else { gpu_why_not(fast, bunching, limit_mb, need, held) };
    // Both: the GPU's reasons first, then the split engine's own (the 16-bit storage's here too: auto may pick both from
    // the tuning file, after the caller's check of the device asked for).
    let sixteen = storage == "16bit";
    let gpu_why = why_not.clone();
    let split = sixteen.then(|| sixteen_refusal(false, true)).flatten().or_else(|| if exact { Some("exact bunching is not on the split engine (device gpu runs it)".into()) } else { both_refusal() });
    let cx = theta_runtime::device::Context {
        gpu_worth_telling: requested != "cpu" && gpu_worth_telling(),
        gpu_built: engine::gpu_built(),
        // Pio's algorithms are the user's choice of algorithm, not a GPU left unused: no warning under auto.
        warn_on_refusal: fast,
        required: REQUIRED.with(|r| r.get()),
        // THETA_TUNE=off (tests, benchmarks): Metal's built-in rule (exact bunching); no other kernel without a measurement.
        builtin: (exact && cfg!(all(feature = "gpu", target_os = "macos"))).then_some(theta_runtime::device::Choice::Gpu),
        share: gpu_share,
        unmeasured: None,
    };
    let d = theta_runtime::device::decide(&requested, &class, &theta_runtime::device::Refusals { gpu: why_not, split }, &cx)?;
    Ok(Device {
        gpu: d.choice.uses_gpu(),
        both: d.both_share(),
        note: d.note,
        class: Some(d.class),
        tree_bytes: full_tree_bytes,
        warning: d.warning,
        strict: d.strict,
        auto: d.auto,
        room: need.room(limit_mb, held),
        metal: need.metal,
        solve_note: None,
        again: Again { gpu_why, full_bytes: full_tree_bytes, needs: [need; 2], held, limit_mb, beside: 0 },
        now: None,
    })
}

/// The device class of a 2-way solve: `payoffs` a tournament's; `storage` f32, 16bit, lowmem or compact; `locked` with nodelocks on it.
pub fn solve_class(board_cards: usize, tree_bytes: u64, payoffs: bool, bunching: Option<BunchingMethod>, storage: &str, locked: bool) -> theta_runtime::device::Class {
    let bunching = match bunching {
        None => "none",
        Some(BunchingMethod::Marginal) => "marginal",
        Some(BunchingMethod::Exact) => "exact",
        Some(BunchingMethod::Separable) => "separable",
    };
    let class = theta_runtime::device::Class::postflop("solve", 2, board_cards, tree_bytes, if payoffs { "icm" } else { "chipev" }, bunching, storage);
    if locked { class.with_extra("locked") } else { class }
}

/// The device of the solve that is about to run on a spot with nodelocks (`postflop_lock`, a player model's, UPI's): the choice the
/// spot was built with is the open spot's, and nodelocks make it another class (`...+locked`), with another measurement. The
/// tree is taken as it is now: a lock that broke a suit symmetry has built it in full. `requested`: auto, or both where the
/// split refuses the locks.
fn choose_again(spot: &super::Spot, requested: &str) -> Result<Device, String> {
    use theta_runtime::device::{self, Class, Context, Refusals};
    let own = &spot.device;
    let a = &own.again;
    let class = own.class.as_deref().and_then(Class::parse).ok_or("the spot has no device class")?;
    let expanded = a.full_bytes > own.tree_bytes && !spot.engine.is_isomorphic()?;
    let bytes = if expanded { a.full_bytes } else { own.tree_bytes };
    let class = class.at_size(device::size_bucket(bytes)).with_extra("locked");
    let locks = crate::postflop::GPU_LOCK_LISTS * spot.engine.lock_list_bytes().unwrap_or(0);
    let run = a.needs[expanded as usize];
    let gpu = a.gpu_why.clone().or_else(|| {
        let beside = if a.beside > 0 && spot.engine.is_isomorphic().unwrap_or(true) { a.beside } else { 0 };
        let need = (beside + run.bytes + a.held + locks) as f64 / 1e6;
        (need > a.limit_mb).then(|| format!("the GPU needs the tree, its working rows and the nodelocks, about {need:.0} MB, over the memory limit {:.0} MB", a.limit_mb))
    });
    let refusals = Refusals { gpu, split: Some(NO_LOCKS_ON_SPLIT.into()) };
    let cx = Context {
        gpu_worth_telling: gpu_worth_telling(),
        gpu_built: engine::gpu_built(),
        warn_on_refusal: spot.fast,
        required: REQUIRED.with(|r| r.get()),
        ..Context::default()
    };
    let d = device::decide(requested, &class, &refusals, &cx)?;
    Ok(Device { gpu: d.choice.uses_gpu(), both: None, note: d.note, warning: d.warning, class: Some(d.class), tree_bytes: bytes, room: run.room(a.limit_mb, a.held + locks), metal: run.metal, now: None, solve_note: None, ..own.clone() })
}

const NO_LOCKS_ON_SPLIT: &str = "node locks are not on the CPU+GPU split (device gpu runs them)";

/// Why the GPU cannot run this heads-up spot (None: it can): the hardware's own line first (which GPU is there and what
/// it lacks, probed only when the GPU is unusable), the build, Pio's algorithms, separable bunching, memory.
fn gpu_why_not(fast: bool, bunching: Option<&Value>, limit_mb: f64, need: GpuNeed, held: u64) -> Option<String> {
    let gpu_mb = (need.bytes + held) as f64 / 1e6;
    let unusable = !engine::gpu_built() || !gpu_available_cached();
    if let Some(why) = unusable.then(gpu_unused_reason).flatten() {
        Some(why)
    } else if !engine::gpu_built() {
        Some(format!("this theta was built without the GPU ({})", gpu_build_hint()))
    } else if !gpu_available_cached() {
        Some(engine::gpu_unavailable_reason())
    } else if !fast {
        Some("Pio's algorithms run on the CPU".into())
    } else if bunching::is(bunching, BunchingMethod::Separable) {
        Some("separable bunching is not on the GPU (methods \"marginal\" and \"exact\" are)".into())
    } else if gpu_mb > limit_mb {
        Some(format!("a GPU run needs about {gpu_mb:.0} MB with the tree, over the memory limit {limit_mb:.0} MB"))
    } else {
        None
    }
}

/// Why a solve a player model is nodelocked onto afterwards (`storage::After`) cannot run on the GPU for the nodelocks'
/// memory: a run of `run` bytes on the tree `count`. None: it can, or nothing asks for the GPU.
pub(super) fn gpu_locks_why(run: f64, count: &theta_postflop::tree::TreeCount, hands: [usize; 2], requested: &str, limit_mb: f64) -> Option<String> {
    let player = super::storage::after().player().filter(|_| requested != "cpu" && gpu_unready_reason().is_none())?;
    gpu_locks_refusal(run, &theta_postflop::estimate::model_lock_bytes(count, hands, player), limit_mb)
}

/// Why a GPU run of `run` bytes does not fit once a player model's nodelocks (`locks`) are on it: its reason; None where
/// it fits, or does not fit without them either (the device choice says that).
pub(super) fn gpu_locks_refusal(run: f64, locks: &theta_postflop::estimate::ModelLockBytes, limit_mb: f64) -> Option<String> {
    let need = (run + (locks.game + crate::postflop::GPU_LOCK_LISTS * locks.gpu_list) as f64) / 1e6;
    (run / 1e6 <= limit_mb && need > limit_mb)
        .then(|| format!("the GPU needs the tree, its working rows and the model's nodelocks, about {need:.0} MB, over the memory limit {limit_mb:.0} MB"))
}

/// Why this theta has no GPU path on this machine (None: [`gpu_ready`]): the GPU found in the hardware and what it lacks
/// ([`gpu_unused_reason`]), else built without a GPU feature, or built with one but no device found (a Linux container
/// without the NVIDIA Vulkan driver: results/gpu_cloud_2026-12-19_nvidia_l4_phase0).
pub fn gpu_unready_reason() -> Option<String> {
    if gpu_ready() {
        return None;
    }
    gpu_unused_reason().or_else(|| {
        Some(if !engine::gpu_built() {
            format!("this theta was built without the GPU ({})", gpu_build_hint())
        } else {
            engine::gpu_unavailable_reason()
        })
    })
}

/// Whether the GPU is there, probed once per process: a wgpu probe (CubeCL's wgpu runtime, off macOS) makes a new instance and enumerates the adapters
/// each time, and on an NVIDIA container (RTX 4090, driver 580; results/gpu_cloud_2026-12-20_nvidia_geforce_rtx_4090)
/// the hundreds of probes of a `theta tune` started failing ("no GPU adapter") while one solve's probe found the GPU.
fn gpu_available_cached() -> bool {
    static A: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *A.get_or_init(engine::gpu_available)
}

/// Whether postflop_solve can use the GPU here: built with the `gpu` feature and a Metal device.
pub fn gpu_ready() -> bool {
    engine::gpu_built() && gpu_available_cached()
}

/// The GPU this build would use: its name, API and driver as one text, and whether it is a software GPU (Mesa
/// lavapipe / llvmpipe, Apple's paravirtual device in a virtual machine). theta tune never measures
/// a software GPU (it can never beat the CPU it runs on). None: no GPU path or no GPU.
#[derive(Clone, Debug)]
pub struct GpuIdentity {
    pub text: String,
    pub software: bool,
}

/// How to build theta with this platform's GPU path.
pub fn gpu_build_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "cargo build --release --features gpu"
    } else {
        "cargo build --release --features gpu-cubecl (NVIDIA with CUDA: gpu-cubecl-cuda)"
    }
}

/// Why the GPU in this machine is not used, in one line ("NVIDIA L4 (driver 595.112.13) found, but no Vulkan driver
/// (install the NVIDIA Vulkan ICD: libnvidia-gl-595); solving on the CPU"), from the hardware found without a GPU API
/// (theta_runtime::sysinfo::gpu_hardware). None: no GPU hardware found, or the GPU is usable. Spawns programs once per
/// process (cached).
pub fn gpu_unused_reason() -> Option<String> {
    static WHY: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    WHY.get_or_init(|| {
        let hw = theta_runtime::sysinfo::gpu_hardware();
        let usable = gpu_ready() && !gpu_identity().is_some_and(|g| g.software);
        if usable || hw.is_empty() {
            return None;
        }
        let why = if engine::gpu_built() { engine::gpu_unavailable_reason() } else { String::new() };
        // The card the reason is about, where it names one.
        let g = hw.iter().find(|h| why.contains(h.vendor)).unwrap_or(&hw[0]);
        let found = match &g.driver {
            Some(d) => format!("{} (driver {d}) found", g.name),
            None => format!("{} found", g.name),
        };
        let fix = if !engine::gpu_built() {
            format!("this theta was built without the GPU ({})", gpu_build_hint())
        } else if let Some(e) = engine::gpu_family_error() {
            e
        } else if cfg!(target_os = "macos") {
            why
        } else {
            vulkan_fix(cfg!(windows), g, gpu_ready(), &why)
        };
        Some(format!("{found}, but {fix}; solving on the CPU"))
    }).clone()
}

/// What the card `g` lacks where CubeCL found no device (`why`), or only a software one (`software`), and what to do.
fn vulkan_fix(windows: bool, g: &theta_runtime::sysinfo::GpuHardware, software: bool, why: &str) -> String {
    // The reason as it is (too old a driver, a device that failed, a setting), except where a driver is missing off Windows: there the
    // package to install is more use.
    if !software && (windows || !why.contains("no Vulkan driver")) {
        return why.trim_start_matches("CubeCL wgpu: ").to_string();
    }
    let major = g.driver.as_deref().and_then(|d| d.split('.').next()).unwrap_or("NNN");
    let what = match g.vendor {
        _ if windows => "update the graphics driver: Theta needs Vulkan 1.2 or later".to_string(),
        "NVIDIA" => format!("install the NVIDIA Vulkan ICD: libnvidia-gl-{major}, or the driver's full package"),
        "AMD" => "install Mesa's Vulkan driver RADV: mesa-vulkan-drivers".to_string(),
        "Intel" => "install Mesa's Vulkan driver ANV: mesa-vulkan-drivers".to_string(),
        _ => "install the GPU's Vulkan driver".to_string(),
    };
    if software { format!("only a software Vulkan adapter is visible ({what})") } else { format!("no Vulkan driver ({what})") }
}

pub fn gpu_identity() -> Option<GpuIdentity> {
    static ID: std::sync::OnceLock<Option<GpuIdentity>> = std::sync::OnceLock::new();
    ID.get_or_init(gpu_identity_probe).clone()
}

/// Whether a GPU run's copies of the tree take the host's memory (theta-postflop `gpu_kernel::copies_in_host_memory`).
pub fn gpu_copies_in_host_memory() -> bool {
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    return gpu_ready() && theta_postflop::gpu_kernel::copies_in_host_memory();
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    false
}

fn gpu_identity_probe() -> Option<GpuIdentity> {
    if !gpu_ready() {
        return None;
    }
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    if theta_postflop::gpu_kernel::family() == Ok(theta_postflop::gpu_kernel::Family::Metal) {
        let name = theta_postflop::gpu::GpuSolver::device_name().unwrap_or_else(|| "Metal device".into());
        let model = match theta_runtime::sysinfo::gpu() {
            Some(g) => format!("{name} ({g})"),
            None => name,
        };
        let os = std::process::Command::new("/usr/bin/sw_vers").arg("-productVersion").output().ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        let software = model.to_ascii_lowercase().contains("paravirtual");
        return Some(GpuIdentity { text: format!("Metal: {model}; macOS {os}"), software });
    }
    #[cfg(feature = "gpu-cubecl")]
    if let Some((text, software)) = theta_postflop::gpu_kernel::portable_identity() {
        return Some(GpuIdentity { text, software });
    }
    #[allow(unreachable_code)]
    None
}

/// The device a solve asks for: the `device` argument, else `THETA_DEVICE`, else "auto" (whose choice then comes from
/// the tuning file's measurements, [`choose_device`]). The one place that resolves it: every check of the device before
/// or after the choice reads this, not the bare argument.
pub(super) fn requested_device(argument: Option<&str>) -> String {
    theta_runtime::device::requested(argument)
}

/// Whether a solve that asks for `requested` ([`requested_device`]) may use merged dead-card rivers: always on the CPU,
/// and wherever it may end up on the GPU only if the kernel there does (theta_postflop::dead_rivers names the one
/// constant). "auto" counts as the GPU where there is one: its choice needs the tree's size first.
pub(super) fn merges_dead_rivers(requested: &str) -> bool {
    if requested != "cpu" && gpu_ready() {
        theta_postflop::dead_rivers::on_gpu()
    } else {
        theta_postflop::dead_rivers::on_cpu()
    }
}

/// Whether a GPU run solves a suit-isomorphic tree reduced, as built: not with exact bunching (`exact`), on device both or on a kernel
/// that expands it (`kernel_keeps`: [`keeps_reduced_trees`]). The 16-bit storage does since 2026-12-25.
pub(super) fn gpu_solves_reduced(exact: bool, requested: &str, kernel_keeps: bool) -> bool {
    kernel_keeps && !exact && requested != "both"
}

/// The f32 tree a GPU run holds, in bytes: what the memory check and the device class go by.
pub(super) fn gpu_tree_bytes(est: &theta_postflop::estimate::Estimate, reduced: bool) -> usize {
    (if reduced { est.bytes_isomorphic } else { est.bytes_uncompressed }) as usize
}

/// Why storage 16bit cannot run on the GPU here (None: it can, on the subtree kernels: native Metal and CubeCL since
/// 2026-12-21, results/gpu_cubecl_storage_2026-12-21): with exact bunching (`exact`: neither subtree kernel takes it
/// with 16-bit rows; the marginal weights run) or on device both (the split engine walks the top tree on the CPU in f32).
pub(super) fn sixteen_refusal(exact: bool, both: bool) -> Option<String> {
    if exact {
        Some("storage 16bit with exact bunching runs on the CPU kernel only".into())
    } else if both {
        Some("storage 16bit is not on the CPU+GPU split (device gpu runs it)".into())
    } else {
        None
    }
}

/// Whether the GPU kernel solves a suit-isomorphic tree as it is: every kernel since 2026-12-22 (CubeCL expanded it
/// before), within [`gpu_solves_reduced`]'s exceptions.
pub(super) fn keeps_reduced_trees() -> bool {
    true
}

/// A run on both: (the GPU's share, the engine's note, (units on the GPU, all units)).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub(super) fn both_info(b: &engine::Both) -> (f32, Option<String>, (usize, usize)) {
    (b.share(), b.note().map(str::to_string), b.units())
}
#[cfg(not(all(feature = "gpu", target_os = "macos")))]
pub(super) fn both_info(b: &engine::Both) -> (f32, Option<String>, (usize, usize)) {
    match *b {}
}

/// Solves running in this process now, and how many started while another one ran: a solve learns from its own
/// cost only if it ran alone (review 2026-12-20 #11: concurrent website solves look several times slower than the
/// calibration's machine and could flip auto's device).
static RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static OVERLAPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Held for the length of one solve loop ([`SolveTicket::start`]); [`SolveTicket::alone`] at its end says whether
/// any other solve of this process overlapped it.
pub(super) struct SolveTicket {
    overlaps: u64,
    alone_at_start: bool,
}

impl SolveTicket {
    pub(super) fn start() -> Self {
        use std::sync::atomic::Ordering::SeqCst;
        // The count first, then the entry: a solve that starts in between saw none running and does not count, but
        // this one then sees it running.
        let overlaps = OVERLAPS.load(SeqCst);
        let before = RUNNING.fetch_add(1, SeqCst);
        if before > 0 {
            OVERLAPS.fetch_add(1, SeqCst);
        }
        SolveTicket { overlaps, alone_at_start: before == 0 }
    }

    /// No other solve ran at any time during this one.
    pub(super) fn alone(&self) -> bool {
        self.alone_at_start && OVERLAPS.load(std::sync::atomic::Ordering::SeqCst) == self.overlaps
    }
}

impl Drop for SolveTicket {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Whether a solve's cost stands for its class as the calibration measured it: it used the tuned thread count (or
/// more) and ran alone. A `threads: 2` solve or one beside another is several times slower and is not recorded.
pub(super) fn representative(threads_used: usize, threads_tuned: usize, alone: bool) -> bool {
    alone && threads_used >= threads_tuned.max(1)
}

/// The threads a fast-kernel solve with `requested` threads runs on, and the tuned count it is compared with.
pub(super) fn solve_threads(requested: usize) -> (usize, usize) {
    use theta_preflop::tuning::Workload;
    (theta_preflop::resources::resolve_threads_for(Workload::Postflop, requested), theta_preflop::tuning::threads(Workload::Postflop))
}

/// A real solve's cost (seconds per iteration per GB of the full tree) under its class and device, for auto to learn
/// from (theta_runtime::tuning::observe; nothing with THETA_TUNE=off or no valid tuning file, nor under 10 iterations,
/// nor when the solve was not [`representative`]).
pub(super) fn observe_solve(d: &Device, on_gpu: bool, both_share: Option<f32>, seconds: f64, iterations: u64, representative: bool) {
    let Some(class) = d.class.as_deref().filter(|_| d.tree_bytes > 0 && iterations >= 10 && representative) else { return };
    let device = match both_share {
        Some(share) => format!("both:{share:.1}"),
        None if on_gpu => "gpu".into(),
        None => "cpu".into(),
    };
    theta_preflop::tuning::observe(class, &device, seconds / iterations as f64 / (d.tree_bytes as f64 / 1e9));
}

/// Starts the GPU (device gpu, node locks included) or the CPU+GPU split (device both; no locks) of a fast-kernel solve
/// with iterations to run; a refusal leaves the spot on the CPU with the reason (an error for a required device or gpu_only).
/// Under auto, and under both, a nodelocked spot's device is chosen again for its own class ([`choose_again`]); the spot keeps the
/// device it was built with, so an unlocked solve has it back.
pub(super) fn start(spot: &mut super::Spot) -> Result<(Option<engine::Gpu>, Option<engine::Both>), String> {
    let mut gpu: Option<engine::Gpu> = None;
    // Both: the CPU and the GPU on one solve (theta-postflop gpu_split).
    let mut both: Option<engine::Both> = None;
    spot.device.solve_note = None;
    // (Only a save opened where its GPU is not: `gpu_only` refuses a new solve before its tree is built.)
    if spot.device.strict && !spot.device.gpu {
        let why = spot.device.note.as_deref().unwrap_or("no GPU here").trim_start_matches("solved on the CPU: ");
        return Err(theta_runtime::fault::said::gpu().text(format!("{DEVICE_REFUSED}gpu_only: {why}")));
    }
    spot.device.now = None;
    // Every nodelock counts, whoever set it: a player model's and UPI's are not in `spot.locked`.
    if spot.device.class.is_some() && (spot.device.auto || spot.device.both.is_some()) && spot.engine.has_nodelocks()? {
        let requested = if spot.device.auto { "auto" } else { "both" };
        spot.device.now = Some(Box::new(choose_again(spot, requested)?));
    }
    // Both: the CPU and the GPU on one solve (theta-postflop gpu_split), when the spot was built for it.
    {
        if let Some(share) = spot.device.current().both {
            let refused = match spot.engine.both_start(share, spot.threads) {
                Ok(b) => {
                    both = Some(b);
                    None
                }
                Err(e) => Some(e),
            };
            if let Some(e) = refused {
                if REQUIRED.with(|r| r.get()) {
                    return Err(theta_runtime::fault::said::gpu().text(format!("{DEVICE_REFUSED}both: {e}")));
                }
                let (class, bytes, auto, again) = (spot.device.class.take(), spot.device.tree_bytes, spot.device.auto, spot.device.again.clone());
                spot.device = Device { class, tree_bytes: bytes, auto, again, warning: loud(&format!("device both refused: {e}")), ..Device::cpu(Some(format!("device both refused: {e}; solved on the CPU"))) };
            }
        }
    }
    // Node locks run on the GPU too (Metal and CubeCL, 2026-12-21: theta-postflop `subtree_plan::lock_entry`); a kernel
    // that refuses one gives its reason and the solve runs on the CPU, loudly.
    if spot.device.current().gpu && spot.device.current().both.is_none() {
        match spot.engine.gpu_start(spot.device.current().room, spot.device.current().metal) {
            Ok(g) => gpu = Some(g),
            Err(e) if REQUIRED.with(|r| r.get()) || spot.device.strict => return Err(theta_runtime::fault::said::gpu().text(format!("{DEVICE_REFUSED}{}: {e}", spot.device.current().name()))),
            Err(e) => spot.device.solve_note = Some(format!("solved on the CPU: {e}")),
        }
    }
    Ok((gpu, both))
}

/// Whether the tests here have a GPU. With `THETA_GPU_TEST=1` (a CI job for the GPU) a build with a kernel and no device fails, and so does another device than
/// `THETA_GPU_TEST_DEVICE` names: the tests below would pass on the CPU alone.
#[cfg(test)]
pub(super) fn gpu_for_tests() -> bool {
    let ready = gpu_ready();
    let must = engine::gpu_built() && std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1");
    assert!(ready || !must, "THETA_GPU_TEST=1 and no GPU: {}", gpu_unready_reason().unwrap_or_default());
    #[cfg(feature = "gpu-cubecl")]
    if let (true, Ok((client, _))) = (ready, theta_postflop::gpu_cubecl::device()) {
        theta_runtime::cubecl_device::on_the_wanted_device(&client);
    }
    ready
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a solve at the tuned thread count (or more) that ran alone is recorded (review 2026-12-20 #11).
    #[test]
    fn only_representative_solves_are_learned_from() {
        assert!(representative(11, 11, true));
        assert!(representative(12, 11, true));
        assert!(!representative(2, 11, true), "threads: 2");
        assert!(!representative(11, 11, false), "beside another solve");
        assert!(representative(1, 0, true));
    }

    /// The size a GPU run is checked with, on a monotone flop (reduced: well under the full tree): the reduced tree's
    /// where the kernel solves it so, the full tree's on a kernel that expands it, on device both and with exact bunching.
    #[test]
    fn a_gpu_run_is_sized_on_the_tree_it_builds() {
        let mut cfg = theta_postflop::tree::TreeConfig { board: theta_postflop::cards::parse_board("Kh 7h 2h").unwrap(), pot: 100.0, eff_stack: 200.0, cap: 1, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![75.0];
            }
        }
        let r = theta_postflop::range::Range::parse("22+,A2s+,KTs+,QJs,AJo+").unwrap();
        let est = theta_postflop::estimate::estimate(&cfg, [&r, &r], 1, 1.0).unwrap();
        let (reduced, full) = (est.bytes_isomorphic as usize, est.bytes_uncompressed as usize);
        assert!(reduced < full * 3 / 4, "{reduced} of {full}");
        let size = |exact, requested: &str, keeps| gpu_tree_bytes(&est, gpu_solves_reduced(exact, requested, keeps));
        assert_eq!(size(false, "gpu", true), reduced, "a GPU");
        assert_eq!(size(false, "auto", true), reduced, "auto");
        assert_eq!(size(false, "gpu", false), full, "a kernel that expands it");
        assert_eq!(size(false, "both", true), full, "device both");
        assert_eq!(size(true, "gpu", true), full, "exact bunching");
    }

    /// A river with marginal bunching on a Mac: 96 MB counted, 143 held in every run (2026-12-26). The rest is what counting six folded players' cards leaves in the process.
    #[test]
    fn what_counting_the_folded_hands_leaves_is_counted_on_a_mac() {
        let b = serde_json::json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "marginal"});
        let cost = bunching::cost(Some(&b), [432, 333], 5).unwrap();
        let river = GpuNeed { bytes: 94_000_000, game: 15_000_000, kernel: "metal-subtree", metal: Some(theta_postflop::gpu_need::Kernel::Subtree), freed: 0 };
        let need = river.after_bunching(cost.freed);
        assert!(need.bytes + cost.held > 143_000_000 && cost.freed < 100_000_000, "{need:?} {}", cost.held);
        assert_eq!(need.room(1000.0, cost.held), Some(1_000_000_000 - 15_000_000 - cost.held - cost.freed));
        // Not in the exact method's count, whose tables are more than that, nor on another kernel.
        assert_eq!(bunching::cost(Some(&serde_json::json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"})), [432, 333], 5).unwrap().freed, 0);
        assert_eq!(GpuNeed { metal: None, kernel: "cubecl", ..river }.after_bunching(cost.freed).bytes, river.bytes);
    }

    /// Dead-card rivers are merged for every device; `theta_postflop::dead_rivers::METAL_SOLVES_DEAD_RIVERS` false takes
    /// out the solves that may run on native Metal, and a CPU solve on a Mac still merges.
    #[test]
    fn dead_rivers_are_merged_where_the_device_may_solve_them() {
        if std::env::var_os("THETA_DEAD_RIVERS").is_some() {
            return;
        }
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        let metal = gpu_ready() && theta_postflop::gpu_kernel::family() == Ok(theta_postflop::gpu_kernel::Family::Metal);
        #[cfg(not(all(feature = "gpu", target_os = "macos")))]
        let metal = false;
        assert!(merges_dead_rivers("cpu"));
        for d in ["auto", "gpu", "gpu_only", "both"] {
            assert_eq!(merges_dead_rivers(d), !metal || theta_postflop::dead_rivers::METAL_SOLVES_DEAD_RIVERS, "{d}");
        }
    }

    /// The overlap tracker: alone when nothing else ran; both of two overlapping solves are not alone, also the
    /// one that started first and the one still running after the other ended.
    #[test]
    fn overlapping_solves_are_not_alone() {
        // Other tests of this crate may run solves at the same time: only claims that hold regardless.
        let a = SolveTicket::start();
        let b = SolveTicket::start();
        assert!(!b.alone() && !a.alone());
        drop(a);
        assert!(!b.alone(), "a solve that overlapped another stays not alone after it ended");
        drop(b);
    }

    /// The reason a card is not used says what to do: Windows' own (needs Vulkan 1.2, update the driver), Linux' package, and a
    /// `WGPU_BACKEND` that rules Vulkan out by its name on both.
    #[test]
    fn a_card_without_vulkan_gets_a_plain_reason() {
        let g = theta_runtime::sysinfo::GpuHardware { vendor: "NVIDIA", name: "NVIDIA GeForce GTX 480".into(), driver: Some("391.35".into()) };
        let why = "CubeCL wgpu: NVIDIA GeForce GTX 480: no Vulkan driver here offers it. Theta's GPU kernels need Vulkan 1.2 or later: update the graphics driver";
        assert_eq!(vulkan_fix(true, &g, false, why), why["CubeCL wgpu: ".len()..]);
        assert!(vulkan_fix(true, &g, true, "").contains("software") && vulkan_fix(true, &g, true, "").contains("update the graphics driver"));
        for missing in [why, "CubeCL wgpu: no Vulkan driver found. Theta's GPU kernels need Vulkan 1.2 or later"] {
            assert!(vulkan_fix(false, &g, false, missing).contains("libnvidia-gl-391"));
        }
        // Any other reason is told as it is, on both: the package would not help.
        for other in [
            "WGPU_BACKEND=dx12: Theta runs on Vulkan",
            "NVIDIA GeForce GTX 480: its Vulkan driver is too old (it lacks buffer device addresses)",
            "no device on NVIDIA GeForce GTX 480 (lost)",
            "no adapter named like \"radeon\" (THETA_GPU_ADAPTER; found: NVIDIA GeForce GTX 480 (Vulkan))",
        ] {
            for windows in [false, true] {
                assert_eq!(vulkan_fix(windows, &g, false, &format!("CubeCL wgpu: {other}")), other);
            }
        }
    }
}
