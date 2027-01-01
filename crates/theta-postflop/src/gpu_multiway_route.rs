//! Where a 3-player solve runs (`device`: "cpu", "gpu", "auto"), as `gpu_kernel` routes 2-way solves: Metal on
//! macOS (`gpu_multiway`), CubeCL off macOS (`gpu_multiway_cubecl`: CUDA; wgpu only where the device passes the
//! double-float probe `gpu_df_cube::df_refusal`), else the CPU with the reason in the returned note. `auto` follows this
//! machine's measurement of the solve's class (`theta tune`; [`class`]: street, size by decisions, payoff, storage), and a stated
//! default where there is none ([`unmeasured`]); an explicit `gpu` runs on the GPU whenever it can.

use theta_runtime::error::Error;
use theta_runtime::err;
use theta_runtime::choice;
use theta_runtime::device::Wanted;
use crate::gpu_multiway_plan::Solver3;
use crate::multiway::run::{self, Check, Outcome, Plan};
use crate::multiway::solver::Game;
use crate::multiway::tree::Node;
use theta_runtime::device::{decide, Choice, Class, Context, Decision, Refusals, MULTIWAY_SIZES};

/// The device class of a solve: `solve/3/<street>/<size>/<payoff>/<none or marginal>/<storage>`, the size by its decisions, `icm` for payoffs
/// that depend on the order of the opponents' hands too (ICM, bounties, FGS: another terminal kernel), `+locked` with
/// nodelocks, those lifted on the way (`until_iteration`) too.
pub fn class(game: &Game) -> Class {
    let payoff = if crate::gpu_multiway_plan::any_pairs(game) { "icm" } else { "chipev" };
    let storage = if game.last_iterate { "lowmem" } else if game.packed { "16bit" } else { "f32" };
    class_of(game.ctx.n, game.ctx.cfg.board.len(), game.action_nodes, payoff, storage, game.ctx.bunching.is_some(), locked(&game.root))
}

/// [`class`] by its parts.
pub fn class_of(players: usize, board_cards: usize, decisions: usize, payoff: &str, storage: &str, bunched: bool, locked: bool) -> Class {
    let class = Class::multiway(players, board_cards, decisions, payoff, storage);
    let class = if bunched { class.with_bunching("marginal") } else { class };
    if locked { class.with_extra("locked") } else { class }
}

/// Whether some decision is nodelocked: stops at the first.
fn locked(n: &Node) -> bool {
    match n {
        Node::Action(a) => a.lock.is_some() || a.children.iter().any(locked),
        Node::Chance(c) => c.children.iter().any(locked),
        Node::Terminal(_) => false,
    }
}

/// What `auto` does with a class nobody measured on this machine, and why (the owner 2026-12-24, on whole solves of 12 to 10,410
/// decisions on two NVIDIA cards, results/gpu_crossover_2026-12-24, and per iteration under ICM,
/// results/3way_icm_gpu_2026-12-24): on NVIDIA the CPU under 600 decisions, the GPU from 3,000, and between them the CPU for the `first`
/// 3-way solve of a process, whose GPU run would also build the kernels (1 to 2 s, more than such a solve gains), then the GPU. Else the CPU.
pub fn unmeasured(backend: &str, decisions: usize, first: bool) -> (Choice, String) {
    let [small, large] = MULTIWAY_SIZES;
    if decisions < small {
        (Choice::Cpu, "it is the default for small 3-way solves".into())
    } else if backend != "cubecl-cuda" {
        (Choice::Cpu, "it is the default for 3-way solves on this kind of GPU".into())
    } else if decisions < large && first {
        (Choice::Cpu, "it is the default for the first 3-way solve of this size, while the GPU has its set-up to do".into())
    } else if decisions < large {
        (Choice::Gpu, "it is the default for 3-way solves of this size after the first one".into())
    } else {
        (Choice::Gpu, "it is the default for big 3-way solves".into())
    }
}

/// What `auto` takes for a game the GPU can run.
fn auto(class: &Class, backend: &str, decisions: usize, first: bool) -> Result<Decision, Error> {
    let cx = Context { gpu_built: true, unmeasured: Some(unmeasured(backend, decisions, first)), ..Context::default() };
    let refusals = Refusals { gpu: None, split: Some("the CPU+GPU split is not on 3-way solves".into()) };
    decide(theta_runtime::device::Wanted::Auto, class, &refusals, &cx)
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

impl choice::Choice for Device {
    const ALL: &'static [Device] = &[Device::Auto, Device::Cpu, Device::Gpu, Device::GpuOnly];

    fn name(self) -> &'static str {
        Device::name(self)
    }

    fn unknown(word: &str) -> Error {
        err!("device {word:?}: auto, cpu, gpu or gpu_only")
    }
}

impl serde::Serialize for Device {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        choice::write(self, s)
    }
}

impl<'de> serde::Deserialize<'de> for Device {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Device, D::Error> {
        choice::take(d)
    }
}

impl Device {
    pub fn parse(s: &str) -> Result<Device, Error> {
        choice::Choice::read(s)
    }

    /// The device of a call that names `named`; none: `THETA_DEVICE`, else auto, as every other solve.
    pub fn asked(named: Option<Device>) -> Result<Device, Error> {
        match named {
            Some(Device::Auto) | None => Ok(match theta_runtime::device::requested(None)? {
                Wanted::Cpu => Device::Cpu,
                Wanted::Gpu => Device::Gpu,
                Wanted::GpuOnly => Device::GpuOnly,
                // The variable's `both` is another path's: no split solves 3-way.
                Wanted::Auto | Wanted::Both => Device::Auto,
            }),
            Some(d) => Ok(d),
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
    /// Why a GPU was asked for and not used, or how `auto` chose; `None` when it ran where asked.
    pub note: Option<String>,
    /// The GPU's error when it failed during the solve (the game was then built again and solved on the CPU).
    pub gpu_failure: Option<String>,
}

/// The backend `gpu_kernel::family` picks ("" without one), by the name [`start`] returns: CubeCL by its runtime,
/// as the default without a measurement goes by it ([`unmeasured`]).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub fn backend() -> &'static str {
    use crate::gpu_kernel::{family, Family};
    match family() {
        Ok(Family::Metal) => "metal",
        #[cfg(feature = "gpu-cubecl")]
        Ok(Family::Cubecl) => match crate::gpu_cubecl::device().map(|(_, info)| info.runtime).as_deref() {
            Ok("cuda") => "cubecl-cuda",
            Ok("metal") => "cubecl-metal",
            Ok("wgpu-vulkan-spirv") => "cubecl-vulkan",
            _ => "cubecl",
        },
        _ => "",
    }
}

#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
pub fn backend() -> &'static str {
    ""
}

/// The GPU's refusal of this game, `None` when it can run: what the plan refuses, then the device, found as for
/// 2-way solves (`gpu_kernel::family`, so `THETA_GPU_KERNEL` applies, and its device check).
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
        Err(e) => Some(e.to_string()),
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
            Err(e) => Some(e.to_string()),
        })
        .clone()
}

#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
fn device_refusal() -> Option<String> {
    Some("this theta was built without a GPU kernel (cargo feature gpu on macOS)".into())
}

/// `game` on this build's 3-way GPU backend (its name first), for callers that iterate themselves (the leaf-net label
/// generator) and for [`solve`]; the reason when it cannot run. The one place a backend is chosen.
pub fn start(game: &Game) -> Result<(&'static str, Box<dyn Solver3>), Error> {
    if let Some(why) = gpu_refusal(game) {
        return Err(Error::new(why));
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

/// Run `game` per `plan` on the device asked for (`postflop_solve_multiway` and `postflop_load_multiway` ask for `Auto` where the call names none,
/// the owner 2026-12-25; before, for the CPU): the CPU (`multiway::run::run`) for `Cpu`, for anything the GPU
/// refuses and (`Auto`) where this machine measured the CPU faster ([`auto`]), with the reason in `note`.
///
/// When the GPU fails during the solve (the device's error, work it never wrote, values that are not numbers, or a
/// final gain the CPU measures far above the GPU's: `gpu_multiway_plan::run`), the game may hold part of a GPU solve,
/// so `restart` builds it again from the start (the caller's construction: arguments, setup, save) and the CPU solves
/// that, with the reason in `note` and `gpu_failure`; under `GpuOnly` the failure is an error. As 2-way solves do
/// (theta-study `after_gpu_failure`).
pub fn solve(
    game: &mut Game,
    plan: &Plan,
    device: Device,
    restart: &mut dyn FnMut() -> Result<Game, Error>,
    on_check: &mut dyn FnMut(&Check),
) -> Result<Routed, Error> {
    // Whether this process has started no 3-way solve yet ([`unmeasured`]).
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let first = !STARTED.swap(true, std::sync::atomic::Ordering::Relaxed);
    // What `auto` says of its choice, also when it is the GPU.
    let mut chosen = None;
    let asked = match device {
        Device::Cpu => Err(None),
        // A refusal first: it says more than the class does.
        Device::Auto => match gpu_refusal(game) {
            Some(why) => Err(Some(Error::new(why))),
            None => {
                let d = auto(&class(game), backend(), game.action_nodes, first)?;
                if d.choice.uses_gpu() {
                    // The kernels work in f32, the CPU in the storage asked for: before a solve settles the two part.
                    chosen = d.note.map(|n| format!("{n}; after few iterations its answer can differ a little from the CPU's"));
                    start(game).map_err(Some)
                } else {
                    Err(d.note.map(Error::new))
                }
            }
        },
        _ => start(game).map_err(Some),
    };
    match asked {
        Ok((backend, mut s)) => {
            // The answer's EVs and gains are the CPU's, from the written-back strategy: a failed GPU command cannot pass
            // for a solved spot.
            let failed = match crate::gpu_multiway_plan::run(s.as_mut(), game, plan, true, on_check) {
                Ok(outcome) => return Ok(Routed { outcome, backend, note: chosen, gpu_failure: None }),
                Err(why) => why,
            };
            drop(s);
            if device == Device::GpuOnly {
                return Err(theta_runtime::fault::said::gpu().error(format!("device gpu_only refused: the GPU failed during the solve: {failed}")).caused_by(failed));
            }
            *game = restart().map_err(|e| err!("the GPU failed during the solve ({failed}); {e}").caused_by(e))?;
            let note = format!("the GPU failed during the solve ({failed}); solved again from the start on the CPU");
            Ok(Routed { outcome: run::run(game, plan, on_check)?, backend: "cpu", note: Some(note), gpu_failure: Some(failed.to_string()) })
        }
        Err(Some(why)) if device == Device::GpuOnly => Err(theta_runtime::fault::said::gpu().error(format!("device gpu_only refused: {why}")).caused_by(why)),
        Err(note) => Ok(Routed { outcome: run::run(game, plan, on_check)?, backend: "cpu", note: note.map(|n| n.to_string()), gpu_failure: None }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game's class: tournament payoffs apart, the size by decisions, the storage it is solved in.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    #[test]
    #[cfg_attr(miri, ignore = "builds a river: too slow under Miri")]
    fn a_game_gets_its_class() {
        use crate::{gpu_multiway_check::river_wide, gpu_multiway_pays::river_icm};
        assert_eq!(class(&river_wide().game(false)).key(), "solve/3/river/small/chipev/none/f32");
        let g = river_icm().game(true);
        assert_eq!(class(&g).key(), "solve/3/river/small/icm/none/16bit");
        assert_eq!(crate::gpu_multiway_plan::unsupported(&g), None);
        let mut g = river_wide().game(true);
        g.set_bunching(3, &|dead: u64| 1.0 / (1.0 + dead.count_ones() as f64)).unwrap();
        assert_eq!(class(&g).key(), "solve/3/river/small/chipev/marginal/16bit");
    }

    /// `auto` follows this machine's measurement, whatever the backend, the payoff or the size, and says so; nothing is learned from
    /// a bigger tree, another payoff or a 2-way solve.
    #[test]
    fn auto_follows_the_measurement() {
        let _serial = theta_runtime::tuning::device_test_guard();
        let of = |cards, decisions, payoff| Class::multiway(3, cards, decisions, payoff, "16bit");
        let table = serde_json::json!({"solve/3/turn/medium/icm/none/16bit": "gpu", "solve/3/turn/medium/chipev/none/16bit": "cpu", "solve/2/river/small/chipev/none/16bit": "gpu"});
        theta_runtime::tuning::with_override("device", table, || {
            for backend in ["metal", "cubecl-vulkan", "cubecl-cuda"] {
                let auto = |c: &Class, backend: &str, n: usize| theta_runtime::device::as_on_a_mac(backend == "metal", || auto(c, backend, n, true));
                let d = auto(&of(4, 700, "icm"), backend, 700).unwrap();
                assert!(d.choice == Choice::Gpu && d.note.as_deref().unwrap().contains("measured on this machine"), "{backend}: {d:?}");
                // A bigger tree of the class: the smaller one's win carries up, but not on a Mac.
                assert_eq!(auto(&of(4, 50_000, "icm"), backend, 50_000).unwrap().choice == Choice::Gpu, backend != "metal", "{backend}");
                // The CPU measured faster at this size: also where the default for later solves is the GPU. On a smaller tree only: not
                // against a GPU default, and the note says what was measured.
                let d = super::auto(&of(4, 700, "chipev"), backend, 700, false).unwrap();
                assert!(d.choice == Choice::Cpu && d.note.as_deref().unwrap().contains("measured fastest"), "{backend}: {d:?}");
                let d = auto(&of(4, 50_000, "chipev"), backend, 50_000).unwrap();
                assert_eq!(d.choice == Choice::Gpu, backend == "cubecl-cuda", "{backend}: {d:?}");
                assert!(d.note.as_deref().unwrap().contains(if backend == "cubecl-cuda" { "not measured on this machine" } else { "nearest smaller class" }), "{d:?}");
                for (cards, n, payoff) in [(4, 100, "icm"), (5, 700, "icm"), (5, 100, "chipev")] {
                    let d = auto(&of(cards, n, payoff), backend, n).unwrap();
                    assert!(d.choice == Choice::Cpu && d.note.as_deref().unwrap().contains("not measured on this machine"), "{backend}: {d:?}");
                }
            }
        });
    }

    /// A river of 5,000 decisions on NVIDIA after `theta tune`, which races a small river only: still the GPU, and the note says what
    /// measures this size.
    #[test]
    fn a_small_river_does_not_speak_for_a_big_one() {
        let _serial = theta_runtime::tuning::device_test_guard();
        theta_runtime::tuning::with_override("device", serde_json::json!({"solve/3/river/small/chipev/none/16bit": "cpu"}), || {
            let d = auto(&Class::multiway(3, 5, 5_000, "chipev", "16bit"), "cubecl-cuda", 5_000, false).unwrap();
            assert!(d.choice == Choice::Gpu && d.note.as_deref().unwrap().contains("theta tune --thorough"), "{d:?}");
        });
    }

    /// Not measured: the CPU under 600 decisions, the GPU from 3,000 on NVIDIA and from 600 after a process's first 3-way solve (the owner 2026-12-24), the CPU elsewhere; each time
    /// the note says that it was not measured, why this device, and what measures it.
    #[test]
    fn without_a_measurement_the_default_is_said() {
        let _serial = theta_runtime::tuning::device_test_guard();
        let nvidia = [(599, true, false), (599, false, false), (600, true, false), (600, false, true), (2_999, true, false), (2_999, false, true), (3_000, true, true)];
        let elsewhere = ["metal", "cubecl-vulkan"].into_iter().flat_map(|b| [(b, 599, false, false), (b, 2_000, false, false), (b, 100_000, false, false)]);
        for (backend, n, first, gpu) in nvidia.into_iter().map(|(n, f, g)| ("cubecl-cuda", n, f, g)).chain(elsewhere) {
            for payoff in ["chipev", "icm"] {
                let d = auto(&Class::multiway(3, 4, n, payoff, "16bit"), backend, n, first).unwrap();
                assert_eq!(d.choice.uses_gpu(), gpu, "{backend}, {n} decisions");
                let note = d.note.unwrap();
                assert!(note.contains("not measured on this machine") && note.contains("default") && note.contains("theta tune"), "{note}");
            }
        }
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
                    g.set_bunching(3, &rho).unwrap();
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
                        // auto's choice names what was not measured, bunching with it; a refusal must have another reason.
                        let chosen = device == Device::Auto && note.contains("is not measured on this machine");
                        assert!(!note.is_empty() && (chosen || !note.contains("bunching")), "{name} {device:?}: {note}");
                        assert_eq!(r.outcome.ev, cpu.outcome.ev, "{name} {device:?}");
                    }
                    Ok(r) => {
                        let near = apart(&r.outcome.ev);
                        eprintln!("{name} {device:?} on {}: {near:.1e} of {pot} from the CPU, without the weights {far:.1e}", r.backend);
                        assert!(100.0 * near < far, "{name} {device:?}: {near} apart, without the weights {far}");
                    }
                    // Only where no device can answer; a solve that failed on one is no refusal.
                    Err(e) => assert!(device == Device::GpuOnly && !e.to_string().contains("failed during the solve") && gpu_refusal(&make(true)).is_some_and(|why| e.to_string().contains(&why)), "{name} {device:?}: {e}"),
                }
            }
            #[cfg(feature = "gpu-cubecl")]
            if let Some(client) = crate::gpu_cubecl::device().ok().map(|d| d.0) {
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

    /// What `theta tune` holds the devices of a 3-way race to: after 10 iterations in f32 the EVs and the gains are within 0.1 % of the pot.
    /// The kernel itself with compensated f32 sums, so that a device the router refuses for its double-float (software Vulkan) shows it too.
    #[cfg(feature = "gpu-cubecl")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU drivers cannot run under Miri")]
    fn the_devices_agree_after_ten_iterations() {
        use crate::{gpu_multiway_check::{river_wide, turn_small}, gpu_multiway_pays::river_icm};
        let Ok((client, _)) = crate::gpu_cubecl::device() else { return };
        // Under ICM the pot is worth one to two of the prize pool's units: the smaller.
        for (name, spot, pot) in [("river", river_wide as fn() -> crate::gpu_multiway_check::Spot, 9.0), ("river, ICM", river_icm, 1.0), ("turn", turn_small, 12.0)] {
            let guard = crate::convergence::GuardConfig::for_last_iterate(false);
            let p = Plan { iterations: 10, every: 10, target_pct: 0.0, stop_at_target: false, pot, mccfr_samples: 0, unlock_at: vec![], guard };
            let mut g = spot().game(false);
            let cpu = run::run(&mut g, &p, &mut |_| {}).unwrap();
            let mut g = spot().game(false);
            let mut k = crate::gpu_multiway_cubecl::GpuMultiwayCubecl::with_options(client.clone(), &g, false).unwrap();
            let gpu = crate::gpu_multiway_plan::run(&mut k, &mut g, &p, true, &mut |_| {}).unwrap();
            let apart = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) * 100.0 / pot;
            let (ev, gain) = (apart(&cpu.ev, &gpu.ev), apart(&cpu.gain, &gpu.gain));
            eprintln!("{name}: EV {ev:.6} %, gain {gain:.6} % of the pot apart");
            assert!(ev < 0.1 && gain < 0.1, "{name}: EV {ev} %, gain {gain} % of the pot apart");
        }
    }

    /// `gpu` runs on this build's backend, `auto` by its default without a tuning file; a game it refuses, or no device,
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
        let there = refusal.is_none() && unmeasured(backend(), g.action_nodes, false).0.uses_gpu();
        assert!(r.backend == if there { backend() } else { "cpu" } && r.note.is_some(), "{} {:?}", r.backend, r.note);
        same(&r, &cpu);
        for device in [Device::Gpu, Device::Auto] {
            let r = run(device, &|g| g.algorithm = crate::multiway::solver::Algorithm::PcfrPlus);
            assert!(r.backend == "cpu" && r.note.as_deref().unwrap().contains("algorithm"), "{:?}", r.note);
        }
    }
}
