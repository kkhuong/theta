//! Where a 3-player solve runs (`device`: "cpu", "gpu", "auto"), as `gpu_kernel` routes heads-up solves: Metal on
//! macOS (`gpu_multiway`), CubeCL off macOS (CUDA; wgpu only where the double-float probe `gpu_df_cube::df_refusal`
//! passes), else the CPU with the reason in the returned note. Never wgpu on Metal (its fast math breaks the terminal
//! sums). `auto` takes
//! the GPU only for the spot classes measured faster than the CPU (results/gpu_3way_2026-12-21/README.md); an explicit
//! `gpu` runs on the GPU whenever it can.

use crate::multiway::run::{self, Check, Outcome, Plan};
use crate::multiway::solver::Game;

/// The device asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Cpu,
    Gpu,
    Auto,
}

impl Device {
    pub fn parse(s: &str) -> Result<Device, String> {
        match s {
            "cpu" => Ok(Device::Cpu),
            "gpu" => Ok(Device::Gpu),
            "auto" => Ok(Device::Auto),
            _ => Err(format!("device '{s}': cpu, gpu or auto")),
        }
    }
}

/// How a routed solve ran.
pub struct Routed {
    pub outcome: Outcome,
    /// "cpu", "metal", "cubecl".
    pub backend: &'static str,
    /// Why a GPU was asked for (or `auto` considered it) and not used; `None` when it ran where asked.
    pub note: Option<String>,
}

/// Whether `auto` takes the GPU for this spot: the classes measured faster on the GPU than on every CPU core (chip EV,
/// the timings of results/gpu_3way_2026-12-21). Returns the reason when not.
pub fn auto_declines(game: &Game) -> Option<String> {
    // Measured (M3 Pro, 11 cores, 2026-12-21): river, turn and flop trees all faster on Metal; trees under ~2,000
    // nodes are not worth the set-up.
    if game.action_nodes < 64 {
        return Some(format!("auto: a small tree ({} decisions) solves as fast on the CPU", game.action_nodes));
    }
    None
}

/// The GPU backend's refusal for this game (unsupported, no device), `None` when one can run it.
pub fn gpu_refusal(game: &Game) -> Option<String> {
    if let Some(why) = crate::gpu_multiway_plan::unsupported(game) {
        return Some(why);
    }
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    {
        if !crate::gpu_multiway::GpuMultiway::available() {
            return Some("no Metal device".into());
        }
        None
    }
    #[cfg(all(feature = "gpu-cubecl", not(target_os = "macos")))]
    {
        // CubeCL's device (CUDA when built and its driver starts, else wgpu: Vulkan, DX12); a runtime that failed
        // before the one used is printed by `gpu_cubecl::device` and kept in its note.
        match crate::gpu_cubecl::device() {
            Ok((client, info)) => crate::gpu_df_cube::df_refusal(&client).map(|w| format!("{}: {w}", info.text())),
            Err(e) => Some(e),
        }
    }
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), all(feature = "gpu-cubecl", not(target_os = "macos")))))]
    {
        Some("this build has no 3-way GPU backend (features gpu on macOS, gpu-cubecl elsewhere)".into())
    }
}

#[allow(unused_variables)]
fn run_gpu(game: &mut Game, plan: &Plan, on_check: &mut dyn FnMut(&Check)) -> Result<(Outcome, &'static str), String> {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    {
        return crate::gpu_multiway::run(game, plan, false, on_check).map(|o| (o, "metal"));
    }
    #[cfg(all(feature = "gpu-cubecl", not(target_os = "macos")))]
    {
        let (client, _) = crate::gpu_cubecl::device()?;
        let mut s = crate::gpu_multiway_cubecl::GpuMultiwayCubecl::new(client, game)?;
        return crate::gpu_multiway_plan::run(&mut s, game, plan, false, on_check).map(|o| (o, "cubecl"));
    }
    #[allow(unreachable_code)]
    Err("no 3-way GPU backend".into())
}

/// Run `game` per `plan` on the device asked for: the CPU (`multiway::run::run`) for `Cpu`, for anything the GPU
/// refuses, for timed unlocks and (`Auto`) for spot classes not measured faster on the GPU, with the reason in `note`.
/// A GPU failure after the start is an error (the game may hold part of a GPU solve).
pub fn solve(game: &mut Game, plan: &Plan, device: Device, on_check: &mut dyn FnMut(&Check)) -> Result<Routed, String> {
    let declined = match device {
        Device::Cpu => Some(None),
        Device::Gpu | Device::Auto => {
            let why = gpu_refusal(game)
                .or_else(|| (!plan.unlock_at.is_empty()).then(|| "timed unlocks run on the CPU".to_string()))
                .or_else(|| if device == Device::Auto { auto_declines(game) } else { None });
            why.map(Some)
        }
    };
    match declined {
        Some(note) => {
            let outcome = run::run(game, plan, on_check)?;
            let note = note.map(|w| format!("ran on the CPU: {w}"));
            Ok(Routed { outcome, backend: "cpu", note })
        }
        None => {
            let (outcome, backend) = run_gpu(game, plan, on_check)?;
            Ok(Routed { outcome, backend, note: None })
        }
    }
}

/// The router on this build's 3-way backend: `gpu` and `auto` run there, a game it refuses runs on the CPU with the
/// reason. Without a device (or a backend) every case must fall back and say why.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu_multiway_check::turn_small;

    fn plan(pot: f64) -> Plan {
        Plan { iterations: 10, every: 10, target_pct: 0.0, stop_at_target: false, pot, mccfr_samples: 0, unlock_at: vec![], guard: crate::convergence::GuardConfig::for_last_iterate(false) }
    }

    #[test]
    #[cfg_attr(miri, ignore = "GPU drivers cannot run under Miri")]
    fn gpu3_router_runs_where_asked_or_says_why() {
        let run = |device: Device, plan: &Plan, change: &dyn Fn(&mut Game)| {
            let mut g = turn_small().game(false);
            change(&mut g);
            let r = solve(&mut g, plan, device, &mut |_| {}).unwrap();
            assert_eq!(g.iterations, 10, "{device:?}");
            eprintln!("router {device:?}: {} {:?} ev {:?}", r.backend, r.note, r.outcome.ev);
            r
        };
        let p = plan(12.0);
        let cpu = run(Device::Cpu, &p, &|_| {});
        assert!(cpu.backend == "cpu" && cpu.note.is_none());
        let have = gpu_refusal(&turn_small().game(false)).is_none();
        for device in [Device::Gpu, Device::Auto] {
            let r = run(device, &p, &|_| {});
            if have {
                assert!(r.backend != "cpu" && r.note.is_none(), "{device:?}: {} {:?}", r.backend, r.note);
                for (a, b) in r.outcome.ev.iter().zip(&cpu.outcome.ev) {
                    assert!((a - b).abs() * 100.0 / p.pot <= 0.01, "{device:?}: EV {a} vs {b}");
                }
            } else {
                assert!(r.backend == "cpu" && r.note.is_some());
            }
            // Refused games and timed unlocks: the CPU, with the reason.
            let r = run(device, &p, &|g| g.algorithm = crate::multiway::solver::Algorithm::PcfrPlus);
            assert!(r.backend == "cpu" && r.note.as_deref().unwrap().contains("algorithm"), "{:?}", r.note);
        }
    }
}
