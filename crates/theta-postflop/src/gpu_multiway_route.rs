//! Where a 3-player solve runs (`device`: "cpu", "gpu", "auto"), as `gpu_kernel` routes heads-up solves: Metal on
//! macOS (`gpu_multiway`), CubeCL off macOS (CUDA, then wgpu: the CubeCL 3-way backend's arm), else the CPU with the
//! reason in the returned note. Never wgpu on Metal (its fast math breaks the compensated terminal sums). `auto` takes
//! the GPU only for the spot classes measured faster than the CPU (results/gpu_3way_2026-12-21/README.md); an explicit
//! `gpu` runs on the GPU whenever it can.

use crate::gpu_multiway_plan::Solver3;
use crate::multiway::run::{self, Check, Outcome, Plan};
use crate::multiway::solver::Game;

/// From this many decisions `auto` takes `backend`: per backend, from whole solves (set-up included) measured against
/// the CPU on the same machine. `None`: not measured, `auto` stays on the CPU.
pub fn auto_min_decisions(backend: &str) -> Option<usize> {
    match backend {
        // Metal and CubeCL (a value per runtime): not measured on whole solves yet (results/gpu_3way_2026-12-21).
        _ => None,
    }
}

/// The device asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Cpu,
    Gpu,
    /// The GPU or an error, never the CPU (benchmarks, scripts).
    GpuOnly,
    Auto,
}

impl Device {
    pub fn parse(s: &str) -> Result<Device, String> {
        match s {
            "cpu" => Ok(Device::Cpu),
            "gpu" => Ok(Device::Gpu),
            "gpu_only" => Ok(Device::GpuOnly),
            "auto" => Ok(Device::Auto),
            _ => Err(format!("device {s:?}: auto, cpu, gpu or gpu_only")),
        }
    }

    /// The name `parse` reads.
    pub fn name(self) -> &'static str {
        match self {
            Device::Cpu => "cpu",
            Device::Gpu => "gpu",
            Device::GpuOnly => "gpu_only",
            Device::Auto => "auto",
        }
    }
}

/// How a routed solve ran.
pub struct Routed {
    pub outcome: Outcome,
    /// "cpu", "metal", or the CubeCL runtime.
    pub backend: &'static str,
    /// Why a GPU was asked for (or `auto` considered it) and not used; `None` when it ran where asked.
    pub note: Option<String>,
    /// The GPU's error when it failed during the solve (the game was then built again and solved on the CPU).
    pub gpu_failure: Option<String>,
}

/// Why `auto` keeps a tree of `decisions` on the CPU rather than on `backend` (`None`: it measured faster there).
fn auto_declines(decisions: usize, backend: &str, min: Option<usize>) -> Option<String> {
    match min {
        None => Some(format!("auto: whole 3-way solves on {backend} are not measured against the CPU yet (device gpu runs there)")),
        Some(m) if decisions < m => Some(format!("auto: {decisions} decisions, under the {m} from which {backend} measured faster")),
        Some(_) => None,
    }
}

/// This build's 3-way backend ("" without one), by the name [`start`] returns.
fn backend() -> &'static str {
    if cfg!(all(feature = "gpu", target_os = "macos")) {
        "metal"
    } else {
        // The CubeCL backend names its runtime here (cubecl-cuda, cubecl-vulkan, ..): each has its own `auto` minimum.
        ""
    }
}

/// The GPU's refusal of this game, `None` when it can run: what the plan refuses, then the device, found as for
/// heads-up solves (`gpu_kernel::family`, so `THETA_GPU_KERNEL` applies, and its device check).
pub fn gpu_refusal(game: &Game) -> Option<String> {
    crate::gpu_multiway_plan::unsupported(game).or_else(device_refusal)
}

#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-wgpu", feature = "gpu-cubecl"))]
fn device_refusal() -> Option<String> {
    use crate::gpu_kernel::{family, Family, GpuRun};
    match family() {
        Ok(Family::Metal) => GpuRun::unavailable_reason(),
        // The CubeCL 3-way backend replaces this arm (off macOS: `GpuRun::unavailable_reason`).
        Ok(Family::Cubecl) => Some("the CubeCL kernel does not run 3-way solves yet".into()),
        Ok(Family::Wgsl) => Some("the WGSL kernel does not run 3-way solves".into()),
        Err(e) => Some(e),
    }
}

#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-wgpu", feature = "gpu-cubecl")))]
fn device_refusal() -> Option<String> {
    Some("this theta was built without a GPU kernel (cargo feature gpu on macOS)".into())
}

/// `game` on this build's 3-way GPU backend (its name first), for callers that iterate themselves (the leaf-net label
/// generator) and for [`solve`]; the reason when it cannot run. The one place a backend is chosen.
pub fn start(game: &Game) -> Result<(&'static str, Box<dyn Solver3>), String> {
    if let Some(why) = gpu_refusal(game) {
        return Err(why);
    }
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    {
        Ok((backend(), Box::new(crate::gpu_multiway::GpuMultiway::new(game)?)))
    }
    // The CubeCL 3-way backend's arm (off macOS) goes here.
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    Err("no 3-way GPU kernel in this build".into())
}

/// Run `game` per `plan` on the device asked for: the CPU (`multiway::run::run`) for `Cpu`, for anything the GPU
/// refuses, for timed unlocks and (`Auto`) for spot classes not measured faster on the GPU, with the reason in `note`.
///
/// When the GPU fails during the solve (the device's error, work it never wrote, values that are not numbers, or a
/// final gain the CPU measures far above the GPU's: `gpu_multiway_plan::run`), the game may hold part of a GPU solve,
/// so `restart` builds it again from the start (the caller's construction: arguments, setup, save) and the CPU solves
/// that, with the reason in `note` and `gpu_failure`; under `GpuOnly` the failure is an error. As heads-up solves do
/// (theta-study `after_gpu_failure`).
pub fn solve(
    game: &mut Game,
    plan: &Plan,
    device: Device,
    restart: &mut dyn FnMut() -> Result<Game, String>,
    on_check: &mut dyn FnMut(&Check),
) -> Result<Routed, String> {
    let asked = match device {
        Device::Cpu => Err(None),
        _ if !plan.unlock_at.is_empty() => Err(Some("timed unlocks run on the CPU".to_string())),
        // A refusal first: it says more than the size does.
        Device::Auto => match gpu_refusal(game).or_else(|| auto_declines(game.action_nodes, backend(), auto_min_decisions(backend()))) {
            Some(why) => Err(Some(why)),
            None => start(game).map_err(Some),
        },
        _ => start(game).map_err(Some),
    };
    match asked {
        Ok((backend, mut s)) => {
            // The answer's EVs and gains are the CPU's, from the written-back strategy: a failed GPU command cannot pass
            // for a solved spot.
            let failed = match crate::gpu_multiway_plan::run(s.as_mut(), game, plan, true, on_check) {
                Ok(outcome) => return Ok(Routed { outcome, backend, note: None, gpu_failure: None }),
                Err(why) => why,
            };
            drop(s);
            if device == Device::GpuOnly {
                return Err(format!("device gpu_only refused: the GPU failed during the solve: {failed}"));
            }
            *game = restart().map_err(|e| format!("the GPU failed during the solve ({failed}); {e}"))?;
            let note = format!("the GPU failed during the solve ({failed}); solved again from the start on the CPU");
            Ok(Routed { outcome: run::run(game, plan, on_check)?, backend: "cpu", note: Some(note), gpu_failure: Some(failed) })
        }
        Err(Some(why)) if device == Device::GpuOnly => Err(format!("device gpu_only refused: {why}")),
        Err(note) => Ok(Routed { outcome: run::run(game, plan, on_check)?, backend: "cpu", note, gpu_failure: None }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_needs_a_measured_minimum() {
        assert!(auto_declines(1 << 30, "metal", None).unwrap().contains("not measured"));
        assert!(auto_declines(65, "metal", Some(66)).unwrap().contains("under the 66"));
        assert!(auto_declines(66, "metal", Some(66)).is_none());
        assert_eq!(auto_min_decisions("a backend nobody measured"), None);
    }
}
