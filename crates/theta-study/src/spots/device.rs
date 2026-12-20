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
}

impl Device {
    pub(super) fn cpu(note: Option<String>) -> Device {
        Device { gpu: false, both: None, note }
    }
    pub(super) fn gpu(note: Option<String>) -> Device {
        Device { gpu: true, both: None, note }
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

/// Why device both (the CPU and the GPU on one solve, the river subtrees divided between them each iteration) cannot
/// run here; None when it can. The split engine is slot a's `Engine::both_start` (docs/ROADMAP.md); until it is in
/// this theta, both is refused with this reason and auto never picks it.
fn both_refusal() -> Option<String> {
    Some("the CPU+GPU split engine is not in this theta yet".into())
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
/// bytes a GPU run needs in all (the full tree in that storage and the GPU's working rows).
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
    let env = theta_preflop::tuning::value("postflop.device").and_then(|(v, src)| {
        (src == theta_preflop::tuning::Source::Environment).then(|| v.as_str().map(str::to_string)).flatten()
    });
    let requested = requested.filter(|r| *r != "auto").map(str::to_string).or(env).unwrap_or_else(|| "auto".into());
    let requested = requested.as_str();
    let exact = bunching.is_some_and(|b| b.get("method").and_then(Value::as_str) == Some("exact"));
    if !["auto", "cpu", "gpu", "both"].contains(&requested) {
        return Err(format!("device {requested:?}: auto, cpu, gpu or both"));
    }
    if requested == "cpu" {
        return Ok(Device::default());
    }
    let required = REQUIRED.with(|r| r.get());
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
    let why_not = if let Some(why) = gpu_unready_reason() {
        Some(why)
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
    // Both: the GPU's reasons first, then the split engine's own.
    let both_why = why_not.clone().or_else(|| if exact { Some("exact bunching is not on the split engine (device gpu runs it)".into()) } else { both_refusal() });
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
            return Device::cpu(if engine::gpu_built() || prefix.is_some() { with(format!("auto chose the CPU: {why}")) } else { None });
        }
        match theta_preflop::tuning::tuned_device(board_cards, full_tree_bytes, &feature) {
            Some((d, class)) => {
                let measured = |what: &str| with(format!("auto chose {what} as measured on this machine for {class} (theta tune)"));
                match d {
                    theta_preflop::tuning::TunedDevice::Cpu => Device::cpu(measured("the CPU")),
                    theta_preflop::tuning::TunedDevice::Gpu => Device::gpu(measured("the GPU")),
                    theta_preflop::tuning::TunedDevice::Both(share) => match &both_why {
                        None => Device { gpu: true, both: Some(Some(share)), note: measured(&format!("both (the GPU's share {share:.2})")) },
                        // Measured, but not possible on this spot: the CPU (never a mode not measured faster).
                        Some(why) => Device::cpu(with(format!("auto chose the CPU: both was measured fastest for {class} but {why}"))),
                    },
                }
            }
            // Not measured: Metal's built-in rule (exact bunching); the wgpu kernel never without a measurement.
            None => Device { gpu: exact && cfg!(all(feature = "gpu", target_os = "macos")), both: None, note: prefix },
        }
    };
    Ok(match requested {
        "gpu" => match why_not {
            None => Device::gpu(None),
            Some(why) => Device::cpu(Some(format!("solved on the CPU: {why}"))),
        },
        "both" => match both_why.clone() {
            None => Device { gpu: true, both: Some(gpu_share), note: None },
            Some(why) => auto(Some(format!("device both refused: {why}"))),
        },
        _ => auto(None),
    })
}

/// Whether postflop_solve can use the GPU here: built with the `gpu` feature and a Metal device.
pub fn gpu_ready() -> bool {
    engine::gpu_built() && engine::gpu_available()
}

/// Why this theta has no GPU path on this machine (None: [`gpu_ready`]): built without a GPU feature, or built with
/// one but no device found (a Linux container without the NVIDIA Vulkan driver: results/gpu_cloud_2026-12-19_nvidia_l4_phase0).
pub fn gpu_unready_reason() -> Option<String> {
    if !engine::gpu_built() {
        Some("this theta was built without the GPU (cargo build --release --features gpu on macOS, --features gpu-wgpu elsewhere)".into())
    } else if !engine::gpu_available() {
        Some(if cfg!(all(feature = "gpu", target_os = "macos")) { "no Metal device" } else { "no GPU adapter (wgpu found no Vulkan or DX12 GPU)" }.into())
    } else {
        None
    }
}

