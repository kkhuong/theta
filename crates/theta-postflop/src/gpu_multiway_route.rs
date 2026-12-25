//! Where a 3-player solve runs (`device`: "cpu", "gpu", "auto"), as `gpu_kernel` routes heads-up solves: Metal on
//! macOS (`gpu_multiway`), CubeCL off macOS (`gpu_multiway_cubecl`: CUDA; wgpu only where the device passes the
//! double-float probe `gpu_df_cube::df_refusal`), else the CPU with the reason in the returned note. `auto` takes
//! the GPU only for the spot classes measured faster than the CPU (results/gpu_3way_2026-12-21/README.md); an explicit
//! `gpu` runs on the GPU whenever it can.

use crate::gpu_multiway_plan::Solver3;
use crate::multiway::run::{self, Check, Outcome, Plan};
use crate::multiway::solver::Game;

/// From this many decisions `auto` takes `backend`: per backend, from whole solves (set-up included) measured against
/// the CPU on the same machine. `None`: not measured, `auto` stays on the CPU.
pub fn auto_min_decisions(backend: &str) -> Option<usize> {
    match backend {
        // RTX 3090 against 6 threads of a Ryzen 7 5800X (results/gpu_3way_cubecl_2026-12-21): a turn of 10,410
        // decisions 3.6x, flop trees 2.9-4.6x, a river of 65 decisions 0.56x. Nothing was measured between 65 and
        // 10,410 decisions: the break-even is somewhere in there, this is the smallest size known to win.
        "cubecl-cuda" => Some(10_000),
        // Metal: not measured on whole solves yet (results/gpu_3way_2026-12-21).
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

/// `auto` keeps payoffs that are not chip EV (ICM, bounties, FGS) on the CPU: `auto_min_decisions` was measured on chip
/// EV, and taking the GPU for them is a default the owner sets (results/3way_icm_gpu_2026-12-24).
fn auto_declines_payoffs(game: &Game) -> Option<String> {
    crate::gpu_multiway_plan::any_pairs(game)
        .then(|| "auto: 3-way solves under ICM, bounties or FGS are not taken to the GPU by auto (device gpu runs them there)".into())
}

/// Why `auto` keeps a tree of `decisions` on the CPU rather than on `backend` (`None`: it measured faster there).
fn auto_declines(decisions: usize, backend: &str, min: Option<usize>) -> Option<String> {
    match min {
        None => Some(format!("auto: whole 3-way solves on {backend} are not measured against the CPU yet (device gpu runs there)")),
        Some(m) if decisions < m => Some(format!("auto: {decisions} decisions, under the {m} from which {backend} measured faster")),
        Some(_) => None,
    }
}

/// The 3-way backend `gpu_kernel::family` picks ("" without one), by the name [`start`] returns: CubeCL by its runtime,
/// as each has its own `auto` minimum.
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
fn backend() -> &'static str {
    use crate::gpu_kernel::{family, Family};
    match family() {
        Ok(Family::Metal) => "metal",
        #[cfg(feature = "gpu-cubecl")]
        Ok(Family::Cubecl) => match crate::gpu_cubecl::device().map(|(_, info)| info.runtime).as_deref() {
            Ok("cuda") => "cubecl-cuda",
            Ok("metal") => "cubecl-metal",
            Ok("wgpu-vulkan-spirv") => "cubecl-vulkan",
            Ok("wgpu-dx12") => "cubecl-dx12",
            _ => "cubecl",
        },
        _ => "",
    }
}

#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
fn backend() -> &'static str {
    ""
}

/// The GPU's refusal of this game, `None` when it can run: what the plan refuses, then the device, found as for
/// heads-up solves (`gpu_kernel::family`, so `THETA_GPU_KERNEL` applies, and its device check).
pub fn gpu_refusal(game: &Game) -> Option<String> {
    crate::gpu_multiway_plan::unsupported(game).or_else(device_refusal)
}

#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
fn device_refusal() -> Option<String> {
    use crate::gpu_kernel::{family, Family, GpuRun};
    match family() {
        Ok(Family::Metal) => GpuRun::unavailable_reason(),
        // The device, then whether its compiler keeps double-float sums and products exact.
        #[cfg(feature = "gpu-cubecl")]
        Ok(Family::Cubecl) => cubecl_refusal(),
        #[cfg(not(feature = "gpu-cubecl"))]
        Ok(Family::Cubecl) => GpuRun::unavailable_reason(),
        Err(e) => Some(e),
    }
}

/// The process's CubeCL device (`gpu_cubecl::device`, made once), then whether its compiler keeps double-float sums
/// and products exact: probed once per process (four canary launches and syncs), not at every check and start.
#[cfg(feature = "gpu-cubecl")]
fn cubecl_refusal() -> Option<String> {
    static PROBE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PROBE
        .get_or_init(|| match crate::gpu_cubecl::device() {
            Ok((client, info)) => crate::gpu_df_cube::df_refusal(&client).map(|why| format!("{}: {why}", info.text())),
            Err(e) => Some(e),
        })
        .clone()
}

#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
fn device_refusal() -> Option<String> {
    Some("this theta was built without a GPU kernel (cargo feature gpu on macOS)".into())
}

/// `game` on this build's 3-way GPU backend (its name first), for callers that iterate themselves (the leaf-net label
/// generator) and for [`solve`]; the reason when it cannot run. The one place a backend is chosen.
pub fn start(game: &Game) -> Result<(&'static str, Box<dyn Solver3>), String> {
    if let Some(why) = gpu_refusal(game) {
        return Err(why);
    }
    match backend() {
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        "metal" => Ok(("metal", Box::new(crate::gpu_multiway::GpuMultiway::new(game)?))),
        #[cfg(feature = "gpu-cubecl")]
        name if name.starts_with("cubecl") => {
            let (client, _) = crate::gpu_cubecl::device()?;
            // `gpu_refusal` above probed this device's double-float (`cubecl_refusal`): not again.
            Ok((name, Box::new(crate::gpu_multiway_cubecl::GpuMultiwayCubecl::new_probed(client, game)?)))
        }
        _ => Err("no 3-way GPU kernel in this build".into()),
    }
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
            None => match auto_declines_payoffs(game) {
                None => start(game).map_err(Some),
                why => Err(why),
            },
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
                return Err(theta_runtime::fault::said::gpu().text(format!("device gpu_only refused: the GPU failed during the solve: {failed}")));
            }
            *game = restart().map_err(|e| format!("the GPU failed during the solve ({failed}); {e}"))?;
            let note = format!("the GPU failed during the solve ({failed}); solved again from the start on the CPU");
            Ok(Routed { outcome: run::run(game, plan, on_check)?, backend: "cpu", note: Some(note), gpu_failure: Some(failed) })
        }
        Err(Some(why)) if device == Device::GpuOnly => Err(theta_runtime::fault::said::gpu().text(format!("device gpu_only refused: {why}"))),
        Err(note) => Ok(Routed { outcome: run::run(game, plan, on_check)?, backend: "cpu", note, gpu_failure: None }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    #[test]
    #[cfg_attr(miri, ignore = "builds a river: too slow under Miri")]
    fn auto_keeps_tournament_payoffs_on_the_cpu() {
        use crate::{gpu_multiway_check::river_wide, gpu_multiway_pays::river_icm};
        assert!(auto_declines_payoffs(&river_wide().game(false)).is_none());
        let g = river_icm().game(false);
        assert!(auto_declines_payoffs(&g).unwrap().contains("ICM"));
        assert_eq!(crate::gpu_multiway_plan::unsupported(&g), None);
    }

    #[test]
    fn auto_needs_a_measured_minimum() {
        assert!(auto_declines(1 << 30, "metal", None).unwrap().contains("not measured"));
        assert!(auto_declines(65, "metal", Some(66)).unwrap().contains("under the 66"));
        assert!(auto_declines(66, "metal", Some(66)).is_none());
        assert_eq!(auto_min_decisions("a backend nobody measured"), None);
    }

    /// Bunching, under ICM and in chips: whatever answers, the weights are in the answer (they move it). A GPU's is a hundred times nearer to
    /// the CPU's than a solve without them; the CPU's own, where the device or the kernel refuses, is the same to the bit and says why. The
    /// kernel itself too, in f32, so that a device the router refuses (software Vulkan) shows it.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    #[test]
    #[cfg_attr(miri, ignore = "GPU drivers cannot run under Miri")]
    fn bunching_is_never_solved_without_its_weights() {
        use crate::{gpu_multiway_check::river_wide, gpu_multiway_pays::river_icm};
        // Folded hands with fewer aces and kings than random ones.
        let rho = |dead: u64| 1.0 / (1.0 + (dead >> 44).count_ones() as f64);
        let guard = crate::convergence::GuardConfig::for_last_iterate(false);
        let p = Plan { iterations: 20, every: 20, target_pct: 0.0, stop_at_target: false, pot: 12.0, mccfr_samples: 0, unlock_at: vec![], guard };
        for (name, spot) in [("ICM", river_icm as fn() -> crate::gpu_multiway_check::Spot), ("chips", river_wide)] {
            let make = |bunched: bool| {
                let mut g = spot().game(false);
                if bunched {
                    g.set_bunching(3, &rho);
                }
                g
            };
            let run = |bunched: bool, device: Device| solve(&mut make(bunched), &p, device, &mut || Ok(make(bunched)), &mut |_| {});
            let (cpu, plain) = (run(true, Device::Cpu).unwrap(), run(false, Device::Cpu).unwrap());
            assert_ne!(cpu.outcome.ev, plain.outcome.ev, "{name}: the weights should move this spot");
            let pot = p.pot;
            let apart = |ev: &[f64]| ev.iter().zip(&cpu.outcome.ev).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
            let far = apart(&plain.outcome.ev);
            let refused = crate::gpu_multiway_plan::unsupported(&make(true));
            assert_eq!(refused, None, "{name}: the 3-way kernels take bunching under every payoff");
            for device in [Device::Gpu, Device::GpuOnly, Device::Auto] {
                match run(true, device) {
                    Ok(r) if r.backend == "cpu" => {
                        // (A kernel that broke is not one that refused.)
                        assert!(r.gpu_failure.is_none(), "{name} {device:?}: {:?}", r.gpu_failure);
                        let note = r.note.as_deref().unwrap_or_default();
                        assert!(!note.is_empty() && !note.contains("bunching"), "{name} {device:?}: {note}");
                        assert_eq!(r.outcome.ev, cpu.outcome.ev, "{name} {device:?}");
                    }
                    Ok(r) => {
                        let near = apart(&r.outcome.ev);
                        eprintln!("{name} {device:?} on {}: {near:.1e} of {pot} from the CPU, without the weights {far:.1e}", r.backend);
                        assert!(100.0 * near < far, "{name} {device:?}: {near} apart, without the weights {far}");
                    }
                    // Only where no device can answer; a solve that failed on one is no refusal.
                    Err(e) => assert!(device == Device::GpuOnly && !e.contains("failed during the solve") && gpu_refusal(&make(true)).is_some_and(|why| e.contains(&why)), "{name} {device:?}: {e}"),
                }
            }
            #[cfg(feature = "gpu-cubecl")]
            if let Some(client) = crate::gpu_cubecl::device().ok().map(|d| d.0).filter(|c| !crate::gpu_multiway_cubecl::warp_refuses(c, &make(true))) {
                let mut g = make(true);
                match crate::gpu_multiway_cubecl::GpuMultiwayCubecl::with_options(client, &g, false) {
                    Ok(mut k) => {
                        crate::gpu_multiway_plan::solve_to(&mut k, &mut g, p.iterations).unwrap();
                        let near = apart(&g.exploitability().0);
                        eprintln!("{name}, the kernel in f32: {near:.1e} from the CPU, without the weights {far:.1e}");
                        assert!(100.0 * near < far, "{name}: {near} apart, without the weights {far}");
                    }
                    Err(e) => panic!("{name}: the kernel itself: {e}"),
                }
            }
        }
    }

    /// `gpu` runs on this build's backend, `auto` there from its measured minimum; a game it refuses, or no device,
    /// runs on the CPU with the reason.
    #[cfg(feature = "gpu-cubecl")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU drivers cannot run under Miri")]
    fn gpu3_router_runs_where_asked_or_says_why() {
        use crate::gpu_multiway_check::turn_small;
        let guard = crate::convergence::GuardConfig::for_last_iterate(false);
        let p = Plan { iterations: 10, every: 10, target_pct: 0.0, stop_at_target: false, pot: 12.0, mccfr_samples: 0, unlock_at: vec![], guard };
        let run = |device: Device, change: &dyn Fn(&mut Game)| {
            let mut g = turn_small().game(false);
            change(&mut g);
            let r = solve(&mut g, &p, device, &mut || Ok(turn_small().game(false)), &mut |_| {}).unwrap();
            assert_eq!(g.iterations, 10, "{device:?}");
            eprintln!("router {device:?}: {} {:?} ev {:?}", r.backend, r.note, r.outcome.ev);
            r
        };
        let same = |a: &Routed, b: &Routed| {
            for (x, y) in a.outcome.ev.iter().zip(&b.outcome.ev) {
                assert!((x - y).abs() * 100.0 / p.pot <= 0.01, "{}: EV {x} vs {y}", a.backend);
            }
        };
        let cpu = run(Device::Cpu, &|_| {});
        assert!(cpu.backend == "cpu" && cpu.note.is_none());
        let g = turn_small().game(false);
        let refusal = gpu_refusal(&g);
        let r = run(Device::Gpu, &|_| {});
        assert_eq!(r.backend, if refusal.is_none() { backend() } else { "cpu" });
        assert_eq!(r.note, refusal);
        same(&r, &cpu);
        let r = run(Device::Auto, &|_| {});
        let there = refusal.is_none() && auto_min_decisions(backend()).is_some_and(|m| g.action_nodes >= m);
        assert!(if there { r.backend == backend() && r.note.is_none() } else { r.backend == "cpu" && r.note.is_some() });
        same(&r, &cpu);
        for device in [Device::Gpu, Device::Auto] {
            let r = run(device, &|g| g.algorithm = crate::multiway::solver::Algorithm::PcfrPlus);
            assert!(r.backend == "cpu" && r.note.as_deref().unwrap().contains("algorithm"), "{:?}", r.note);
        }
    }
}
