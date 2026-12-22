//! The device of a postflop_solve (`device`: cpu, gpu, both, auto): which one runs, and why not the one asked for.
//! (Moved out of spots.rs, 2026-12-19.)

use super::engine;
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
    /// `auto` chose the device (nothing asked for the GPU by name): a locked solve then stays on the CPU ([`start`]).
    pub(super) auto: bool,
    /// Why this solve ran on the CPU although the spot is for the GPU (set by [`start`] for each solve: a lock, a
    /// kernel's refusal). The device asked for stays in the other fields, so an unlocked re-solve has it back.
    pub(super) solve_note: Option<String>,
}

impl Device {
    pub(super) fn cpu(note: Option<String>) -> Device {
        Device { gpu: false, both: None, note, ..Device::default() }
    }
    pub(super) fn gpu(note: Option<String>) -> Device {
        Device { gpu: true, both: None, note, ..Device::default() }
    }
    pub(super) fn name(&self) -> &'static str {
        match (self.gpu, self.both) {
            (_, Some(_)) => "both",
            (true, None) => "gpu",
            _ => "cpu",
        }
    }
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
/// `last_iterate`: Some((storage, bytes)) for those modes: "lowmem" or "compact" (the class's feature suffix) and the
/// bytes a GPU run needs in all (the full tree in that storage and the GPU's working rows); "16bit" for storage 16bit
/// (DCFR with sums on the subtree kernels, 2026-12-21) the same way.
#[allow(clippy::too_many_arguments)]
pub(super) fn choose_device(
    requested: Option<&str>,
    fast: bool,
    bunching: Option<&Value>,
    full_tree_bytes: u64,
    limit_mb: f64,
    board_cards: usize,
    payoffs: bool,
    last_iterate: Option<(&str, u64)>,
    gpu_share: Option<f32>,
) -> Result<Device, String> {
    if let Some(x) = gpu_share.filter(|x| !(*x > 0.0 && *x < 1.0)) {
        return Err(format!("gpu_share {x}: between 0 and 1"));
    }
    let requested = requested_device(requested);
    // gpu_only: the GPU or an error, never the CPU (benchmarks, scripts: a missing driver fails fast).
    let strict = requested == "gpu_only";
    let requested = if strict { "gpu" } else { requested.as_str() };
    let exact = bunching.is_some_and(|b| b.get("method").and_then(Value::as_str) == Some("exact"));
    if !["auto", "cpu", "gpu", "both"].contains(&requested) {
        return Err(format!("device {requested:?}: auto, cpu, gpu, gpu_only or both"));
    }
    if requested == "cpu" {
        // Recorded under its class too: explicit CPU solves are real data for auto.
        let feature = if exact { "exact" } else if payoffs { "payoffs" } else { "chipev" };
        let feature = match last_iterate {
            Some((storage, _)) => format!("{feature}-{storage}"),
            None => feature.to_string(),
        };
        return Ok(Device { class: Some(theta_preflop::tuning::device_class(board_cards, full_tree_bytes, &feature)), tree_bytes: full_tree_bytes, ..Device::default() });
    }
    let required = REQUIRED.with(|r| r.get()) || strict;
    // The GPU uses the game's own regret and strategy-sum arenas (no copies) and keeps the
    // current strategy (4 bytes per entry), reaches and a value row per node: about 1.5 times the
    // full tree in all (measured: a flop of 0.72 GB solves in 1.03 GB peak on the GPU, 2.05 GB
    // when the regrets and sums were copied; results/layout_2026-12-15).
    // The last-iterate modes: no sums, the regrets shared too, and the working rows estimated from the tree's counts
    // (theta_postflop::estimate::gpu_working_bytes).
    let gpu_mb = match last_iterate {
        Some((_, bytes)) => bytes as f64 / 1e6,
        None => full_tree_bytes as f64 * 1.5 / 1e6,
    };
    // The hardware's own line first (which GPU is there and what it lacks), probed only when the GPU is unusable.
    let unusable = !engine::gpu_built() || !gpu_available_cached();
    let why_not = if let Some(why) = unusable.then(gpu_unused_reason).flatten() {
        Some(why)
    } else if !engine::gpu_built() {
        Some(format!("this theta was built without the GPU ({})", gpu_build_hint()))
    } else if !gpu_available_cached() {
        Some(engine::gpu_unavailable_reason())
    } else if !fast {
        Some("Pio's algorithms run on the CPU".into())
    } else if bunching.is_some_and(|b| b.get("method").and_then(Value::as_str) != Some("exact")) {
        Some("bunching with the separable or marginal model is not on the GPU (method \"exact\" is)".into())
    } else if gpu_mb > limit_mb {
        Some(match last_iterate {
            Some(_) => format!("the GPU needs the full tree and its working rows, about {gpu_mb:.0} MB, over the memory limit {limit_mb:.0} MB"),
            None => format!("the GPU needs the full tree and its own copy, about {gpu_mb:.0} MB, over the memory limit {limit_mb:.0} MB"),
        })
    } else {
        None
    };
    // Both: the GPU's reasons first, then the split engine's own (the 16-bit storage's here too: auto may pick both from
    // the tuning file, after the caller's check of the device asked for).
    let sixteen = last_iterate.is_some_and(|(storage, _)| storage == "16bit");
    let both_why = why_not.clone().or_else(|| sixteen.then(|| sixteen_refusal(false, true)).flatten()).or_else(|| if exact { Some("exact bunching is not on the split engine (device gpu runs it)".into()) } else { both_refusal() });
    if required && requested != "auto" {
        let why = if requested == "both" { &both_why } else { &why_not };
        if let Some(why) = why {
            return Err(format!("{DEVICE_REFUSED}{requested}: {why}"));
        }
    }
    let feature = if exact { "exact" } else if payoffs { "payoffs" } else { "chipev" };
    let feature = match last_iterate {
        Some((storage, _)) => format!("{feature}-{storage}"),
        None => feature.to_string(),
    };
    // auto between the CPU and the GPU (and both where measured and possible); `prefix` goes before its note.
    let auto = |prefix: Option<String>| -> Device {
        let with = |note: String| Some(match &prefix {
            Some(p) => format!("{p}; {note}"),
            None => note,
        });
        if let Some(why) = &why_not {
            let mut d = Device::cpu(if engine::gpu_built() || prefix.is_some() || gpu_worth_telling() { with(format!("auto chose the CPU: {why}")) } else { None });
            // Pio's algorithms are the user's choice of algorithm, not a GPU left unused: no warning under auto.
            if fast || prefix.is_some() {
                d.warning = loud(&match &prefix {
                    Some(p) => format!("{p}; {why}"),
                    None => why.clone(),
                });
            }
            return d;
        }
        let actual = theta_preflop::tuning::device_class(board_cards, full_tree_bytes, &feature);
        // Real solves of this class that disagree with the calibration by more than the noise overrule it.
        let tuned = theta_preflop::tuning::tuned_device(board_cards, full_tree_bytes, &feature).map(|(d, class)| {
            match theta_preflop::tuning::learned_device(&actual, d).filter(|_| class == actual) {
                Some((ld, why)) => (ld, why),
                None => (d, class),
            }
        });
        match tuned {
            Some((d, class)) => {
                let low = if theta_preflop::tuning::low_confidence() { "; low confidence: measured on a busy or throttled machine" } else { "" };
                let measured = |what: &str| with(format!("auto chose {what} as measured on this machine for {class} (theta tune{low})"));
                match d {
                    theta_preflop::tuning::TunedDevice::Cpu => Device::cpu(with(match theta_preflop::tuning::measured_margin(&actual) {
                        Some((ratio, other)) => format!("CPU: measured {ratio:.1}x faster than the {other} for {class} on this machine (theta tune{low})"),
                        None => format!("CPU: measured fastest for {class} on this machine (theta tune{low})"),
                    })),
                    theta_preflop::tuning::TunedDevice::Gpu => Device::gpu(measured("the GPU")),
                    theta_preflop::tuning::TunedDevice::Both(share) => match &both_why {
                        None => Device { gpu: true, both: Some(Some(share)), note: measured(&format!("both (the GPU's share {share:.2})")), ..Device::default() },
                        // Measured, but not possible on this spot: the CPU (never a mode not measured faster).
                        Some(why) => Device { warning: loud(&format!("both was measured fastest for {class} but {why}")), ..Device::cpu(with(format!("auto chose the CPU: both was measured fastest for {class} but {why}"))) },
                    },
                }
            }
            // Not measured: Metal's built-in rule (exact bunching); the wgpu kernel never without a measurement.
            // A valid tuning file without this class (nor a smaller one): the CPU, never a guess.
            None if theta_preflop::tuning::file_valid() => {
                // A class the file does not have: measured in the background (a longer profile), the CPU until then.
                let started = theta_preflop::tuning::request_background(&format!("{actual} not measured"));
                Device::cpu(with(if started {
                    format!("CPU while the GPU is being measured for {actual} (in the background)")
                } else {
                    format!("auto chose the CPU: {actual} not measured on this machine (theta tune --thorough measures it)")
                }))
            }
            // Not measured yet (the calibration runs in the background, theta-api tune::ensure): the CPU, never a guess.
            None if !theta_preflop::tuning::disabled() => Device::cpu(with(match theta_preflop::tuning::stale_reason() {
                Some(why) => format!("CPU while the GPU is being measured (the tuning file was not used: {why})"),
                None => "CPU while the GPU is being measured (first run on this machine; theta tune to do it now)".into(),
            })),
            // THETA_TUNE=off (tests, benchmarks): Metal's built-in rule (exact bunching); the wgpu kernel never without
            // a measurement.
            None => Device {
                gpu: exact && cfg!(all(feature = "gpu", target_os = "macos")),
                both: None,
                note: match theta_preflop::tuning::stale_reason() {
                    Some(why) => with(format!("the tuning file was not used ({why}): the built-in rule")),
                    None => prefix.clone(),
                },
                ..Device::default()
            },
        }
    };
    let class = theta_preflop::tuning::device_class(board_cards, full_tree_bytes, &feature);
    let mut chosen = match requested {
        "gpu" => match why_not {
            None => Device::gpu(None),
            Some(why) => Device { warning: loud(&why), ..Device::cpu(Some(format!("solved on the CPU: {why}"))) },
        },
        "both" => match both_why.clone() {
            None => Device { gpu: true, both: Some(gpu_share), note: None, ..Device::default() },
            Some(why) => {
                let mut d = auto(Some(format!("device both refused: {why}")));
                if !d.gpu && d.warning.is_none() {
                    d.warning = loud(&format!("device both refused: {why}"));
                }
                d
            }
        },
        _ => auto(None),
    };
    chosen.class = Some(class);
    chosen.tree_bytes = full_tree_bytes;
    chosen.strict = strict;
    // A device both that was refused is auto's choice too.
    chosen.auto = requested == "auto" || (requested == "both" && chosen.both.is_none());
    Ok(chosen)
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

/// Whether the GPU is there, probed once per process: wgpu's probe makes a new instance and enumerates the adapters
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
/// lavapipe / llvmpipe, Microsoft WARP, Apple's paravirtual device in a virtual machine). theta tune never measures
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
        let g = &hw[0];
        let found = match &g.driver {
            Some(d) => format!("{} (driver {d}) found", g.name),
            None => format!("{} found", g.name),
        };
        let fix = if !engine::gpu_built() {
            format!("this theta was built without the GPU ({})", gpu_build_hint())
        } else if let Some(e) = engine::gpu_family_error() {
            e
        } else if cfg!(target_os = "macos") {
            engine::gpu_unavailable_reason()
        } else if cfg!(windows) {
            "no DX12 or Vulkan adapter (update the GPU driver)".to_string()
        } else {
            let major = g.driver.as_deref().and_then(|d| d.split('.').next()).unwrap_or("NNN").to_string();
            let what = match g.vendor {
                "NVIDIA" => format!("install the NVIDIA Vulkan ICD: libnvidia-gl-{major}, or the driver's full package"),
                "AMD" => "install Mesa's Vulkan driver RADV: mesa-vulkan-drivers".to_string(),
                "Intel" => "install Mesa's Vulkan driver ANV: mesa-vulkan-drivers".to_string(),
                _ => "install the GPU's Vulkan driver".to_string(),
            };
            if gpu_ready() { format!("only a software Vulkan adapter is visible ({what})") } else { format!("no Vulkan driver ({what})") }
        };
        Some(format!("{found}, but {fix}; solving on the CPU"))
    }).clone()
}

pub fn gpu_identity() -> Option<GpuIdentity> {
    static ID: std::sync::OnceLock<Option<GpuIdentity>> = std::sync::OnceLock::new();
    ID.get_or_init(gpu_identity_probe).clone()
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
    #[cfg(any(feature = "gpu-wgpu", feature = "gpu-cubecl"))]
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
    let env = || {
        theta_preflop::tuning::value("postflop.device").and_then(|(v, src)| {
            (src == theta_preflop::tuning::Source::Environment).then(|| v.as_str().map(str::to_string)).flatten()
        })
    };
    argument.filter(|r| *r != "auto").map(str::to_string).or_else(env).unwrap_or_else(|| "auto".into())
}

/// Whether a GPU run solves a suit-isomorphic tree reduced, as built: not with bunching, on device both, in the 16-bit
/// storage or on a kernel that expands it (`kernel_keeps`: [`keeps_reduced_trees`]).
pub(super) fn gpu_solves_reduced(bunching: bool, requested: &str, sixteen: bool, kernel_keeps: bool) -> bool {
    kernel_keeps && !bunching && requested != "both" && !sixteen
}

/// The f32 tree a GPU run holds, in bytes: what the memory check and the device class go by.
pub(super) fn gpu_tree_bytes(est: &theta_postflop::estimate::Estimate, reduced: bool) -> usize {
    (if reduced { est.bytes_isomorphic } else { est.bytes_uncompressed }) as usize
}

/// Why storage 16bit cannot run on the GPU here (None: it can, on the subtree kernels: native Metal and CubeCL since
/// 2026-12-21, results/gpu_cubecl_storage_2026-12-21): with bunching (neither subtree kernel takes it with 16-bit rows
/// yet), on device both (the split engine walks the top tree on the CPU in f32), or on the WGSL kernel.
pub(super) fn sixteen_refusal(bunching: bool, both: bool) -> Option<String> {
    if bunching {
        Some("storage 16bit with bunching runs on the CPU kernel only".into())
    } else if both {
        Some("storage 16bit is not on the CPU+GPU split (device gpu runs it)".into())
    } else if wgsl_family() {
        Some("the WGSL kernel has no 16-bit storage (THETA_GPU_KERNEL=cubecl or metal runs it)".into())
    } else {
        None
    }
}

#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-wgpu", feature = "gpu-cubecl"))]
fn wgsl_family() -> bool {
    theta_postflop::gpu_kernel::family() == Ok(theta_postflop::gpu_kernel::Family::Wgsl)
}
/// Whether the GPU kernel solves a suit-isomorphic tree as it is: Metal and WGSL; CubeCL expands it to the full tree.
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-wgpu", feature = "gpu-cubecl"))]
pub(super) fn keeps_reduced_trees() -> bool {
    theta_postflop::gpu_kernel::family() != Ok(theta_postflop::gpu_kernel::Family::Cubecl)
}
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-wgpu", feature = "gpu-cubecl")))]
pub(super) fn keeps_reduced_trees() -> bool {
    true
}
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-wgpu", feature = "gpu-cubecl")))]
fn wgsl_family() -> bool {
    false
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
pub(super) fn start(spot: &mut super::Spot) -> Result<(Option<engine::Gpu>, Option<engine::Both>), String> {
    let mut gpu: Option<engine::Gpu> = None;
    // Both: the CPU and the GPU on one solve (theta-postflop gpu_split).
    let mut both: Option<engine::Both> = None;
    // Auto runs a solve on the GPU only where it was measured faster, and locked solves are not measured yet
    // (results/gpu_parity_2026-12-21, Timings): the CPU. Device gpu runs them on the GPU.
    spot.device.solve_note = None;
    if spot.device.auto && spot.device.gpu && !spot.locked.is_empty() {
        spot.device.solve_note = Some("auto chose the CPU: node locks are not measured on the GPU yet (device gpu runs them there)".into());
        return Ok((None, None));
    }
    // Both: the CPU and the GPU on one solve (theta-postflop gpu_split), when the spot was built for it.
    {
        if let Some(share) = spot.device.both {
            if !spot.locked.is_empty() {
                let e = "node locks are not on the CPU+GPU split (device gpu runs them)";
                if REQUIRED.with(|r| r.get()) {
                    return Err(format!("{DEVICE_REFUSED}both: {e}"));
                }
                spot.device.solve_note = Some(format!("device both refused: {e}; solved on the CPU"));
                return Ok((None, None));
            }
            let refused = match spot.engine.both_start(share, spot.threads) {
                Ok(b) => {
                    both = Some(b);
                    None
                }
                Err(e) => Some(e),
            };
            if let Some(e) = refused {
                if REQUIRED.with(|r| r.get()) {
                    return Err(format!("{DEVICE_REFUSED}both: {e}"));
                }
                let (class, bytes) = (spot.device.class.take(), spot.device.tree_bytes);
                spot.device = Device { class, tree_bytes: bytes, warning: loud(&format!("device both refused: {e}")), ..Device::cpu(Some(format!("device both refused: {e}; solved on the CPU"))) };
            }
        }
    }
    // Node locks run on the GPU too (Metal and CubeCL, 2026-12-21: theta-postflop `subtree_plan::lock_entry`); a kernel
    // that refuses them (the WGSL kernel) gives its reason and the solve runs on the CPU, loudly.
    if spot.device.gpu && spot.device.both.is_none() {
        match spot.engine.gpu_start() {
            Ok(g) => gpu = Some(g),
            Err(e) if REQUIRED.with(|r| r.get()) || spot.device.strict => return Err(format!("{DEVICE_REFUSED}{}: {e}", spot.device.name())),
            Err(e) => spot.device.solve_note = Some(format!("solved on the CPU: {e}")),
        }
    }
    Ok((gpu, both))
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
    /// where the kernel solves it so (Metal), the full tree's on CubeCL, on device both, with bunching and in 16-bit.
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
        let size = |bunching, requested: &str, sixteen, keeps| gpu_tree_bytes(&est, gpu_solves_reduced(bunching, requested, sixteen, keeps));
        assert_eq!(size(false, "gpu", false, true), reduced, "native GPU");
        assert_eq!(size(false, "auto", false, true), reduced, "auto");
        assert_eq!(size(false, "gpu", false, false), full, "CubeCL");
        assert_eq!(size(false, "both", false, true), full, "device both");
        assert_eq!(size(true, "gpu", false, true), full, "bunching");
        assert_eq!(size(false, "gpu", true, true), full, "16-bit");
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
}
