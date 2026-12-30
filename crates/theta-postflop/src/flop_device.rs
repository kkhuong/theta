//! The device of the leaf-net label and realization flop solves (`realize::solve_flop_evs_on`): the shared decision
//! (`theta_runtime::device`) for classes `label/2/flop/...` and `realize/2/flop/...` (GPU everywhere phase 1,
//! 2026-12-22). Until 2026-12-22 the realization rounds always ran on the CPU (`FlopDevice::Cpu` hard-coded) and the
//! labels took the GPU only by `LEAFNET_DEVICE=gpu`, on Metal only.
//!
//! The class is the work, not the device: the payoff (chip EV, or `icm` for every tournament payoff), no bunching,
//! storage f32 (what the GPU runs; the CPU runs the same tree 16-bit), the size of the suit-isomorphic f32 tree the GPU
//! would hold. A batch of flops (a spot's flops) runs on the shared worker queue (`theta_runtime::workers`): a GPU
//! worker beside the CPU workers where the class's tuned value is `workers` (or `gpu`).

use crate::realize::{flop_gpu_ready, FlopBets, FlopDevice};
use crate::range::Range;
use theta_runtime::device::{Choice, Class, Context, Decision, Refusals};

/// The flop's class for `path` ("label" or "realize"): the suit-isomorphic f32 tree's bytes from the estimate (nothing
/// is built), and the solve's exploitability target as the extra `target=<% of the pot>`: how close a GPU answer must
/// come to the CPU's depends on how far the solve goes (the one-step spread rule of `theta tune`), so a measurement at
/// the rounds' 2 % says nothing of labels at 0.05 % (that class then runs on the CPU until it is measured).
#[allow(clippy::too_many_arguments)]
pub fn class(path: &str, board: &str, pot: f64, eff_stack: f64, bets: &FlopBets, ranges: [&[f32]; 2], tournament: bool, target_pct: f64) -> Result<Class, String> {
    let ranges = [Range(ranges[0].to_vec()), Range(ranges[1].to_vec())];
    // (The very spot that is solved: an estimate of another tree would name another class.)
    let spot = crate::realize::flop_spot(board, pot, eff_stack, Some(bets), ranges, None)?;
    let est = spot.estimate(1, 1.0, crate::dead_rivers::on_gpu())?;
    let size = crate::estimate::size_bytes(est.bytes_isomorphic, est.hands, spot.tree.board.len(), est.threads);
    Ok(Class::postflop(path, 2, spot.tree.board.len(), size, if tournament { "icm" } else { "chipev" }, "none", "f32").with_extra(&format!("target={target_pct}")))
}

/// Whether device warnings are on (`THETA_DEVICE_WARNINGS` not `off`: the test suite's setting).
fn warnings_on() -> bool {
    !std::env::var("THETA_DEVICE_WARNINGS").is_ok_and(|v| v.eq_ignore_ascii_case("off"))
}

/// The decision for a flop solve of `class`: `requested` as `theta_runtime::device::requested` gives it (argument,
/// `THETA_DEVICE`, auto). No split form for flop solves (device both is refused with the reason, auto decides).
pub fn decide(requested: theta_runtime::device::Wanted, class: &Class) -> Result<Decision, String> {
    let ready = flop_gpu_ready();
    let cx = Context {
        gpu_worth_telling: ready.is_ok() && warnings_on(),
        gpu_built: cfg!(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")),
        warn_on_refusal: true,
        ..Context::default()
    };
    let refusals = Refusals { gpu: ready.err(), split: Some("the CPU+GPU split is not on flop solves (device gpu, or GPU workers, run them)".into()) };
    theta_runtime::device::decide(requested, class, &refusals, &cx)
}

/// The device one flop solve runs on under `d`, on the worker `w` of a batch (None: not in a batch): the GPU for a GPU
/// choice, and for a workers choice on the GPU worker only.
pub fn device_for(d: &Decision, w: Option<theta_runtime::workers::Worker>) -> FlopDevice {
    match (d.choice, w) {
        (Choice::Gpu | Choice::GpuKernel(_), _) => FlopDevice::Gpu,
        (Choice::Workers { .. }, Some(theta_runtime::workers::Worker::Gpu)) => FlopDevice::Gpu,
        _ => FlopDevice::Cpu,
    }
}

/// A batch's workers under `d`: a GPU worker beside `cpu_workers` CPU workers for any choice that uses the GPU (a
/// batch never idles the CPU: the queue gives the GPU worker only the flops it finishes before the CPU would), the CPU
/// workers alone otherwise.
pub fn plan(d: &Decision, cpu_workers: usize) -> theta_runtime::workers::Plan {
    theta_runtime::workers::Plan { cpu_workers, gpu_worker: d.choice.uses_gpu() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_runtime::tuning::with_override;

    fn bets() -> FlopBets {
        FlopBets { flop: vec![50.0], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 1 }
    }

    #[test]
    fn a_flop_class_is_the_work_not_the_device() {
        let r: Vec<f32> = (0..1326).map(|i| if i % 7 == 0 { 1.0 } else { 0.0 }).collect();
        let c = class("realize", "Kh7d2c", 6.0, 20.0, &bets(), [&r, &r], false, 2.0).unwrap();
        let size = c.size.clone();
        assert!(theta_runtime::device::SIZES.contains(&size.as_str()));
        assert_eq!(c.key(), format!("realize/2/flop/{size}/chipev/none/f32+target=2"));
        let c = class("label", "Kh7d2c", 6.0, 20.0, &bets(), [&r, &r], true, 0.05).unwrap();
        assert_eq!(c.key(), format!("label/2/flop/{size}/icm/none/f32+target=0.05"), "the payoff does not change the tree");
        // The size is the GPU's f32 suit-isomorphic tree: a wider range is never a smaller class.
        let wide: Vec<f32> = vec![1.0; 1326];
        let w = class("realize", "Kh7d2c", 6.0, 20.0, &bets(), [&wide, &wide], false, 2.0).unwrap();
        let at = |s: &str| theta_runtime::device::SIZES.iter().position(|x| *x == s);
        assert!(at(&w.size) >= at(&size), "{} vs {size}", w.size);
        assert!(class("label", "Kh7d", 6.0, 20.0, &bets(), [&r, &r], true, 2.0).is_err());
    }

    /// auto: the CPU unless the class was measured; a GPU or workers choice only where the GPU is there (else the CPU
    /// with the reason); `cpu` always the CPU.
    #[test]
    fn labels_and_rounds_follow_the_decision() {
        let _serial = theta_runtime::tuning::device_test_guard();
        // The classes the program asks with: they name the accuracy.
        let r: Vec<f32> = (0..1326).map(|i| if i % 7 == 0 { 1.0 } else { 0.0 }).collect();
        let of = |path: &str| class(path, "Kh7d2c", 6.0, 20.0, &bets(), [&r, &r], false, 2.0).unwrap();
        let c = of("label");
        with_override("device", serde_json::json!({c.key(): {"workers": {"gpu": 1}}}), || {
            let d = decide(theta_runtime::device::Wanted::Auto, &c).unwrap();
            match flop_gpu_ready() {
                Ok(()) => {
                    assert_eq!(d.choice, Choice::Workers { gpu: 1, cpu_threads: 0 });
                    assert_eq!(device_for(&d, Some(theta_runtime::workers::Worker::Gpu)), FlopDevice::Gpu);
                    assert_eq!(device_for(&d, Some(theta_runtime::workers::Worker::Cpu)), FlopDevice::Cpu);
                    assert!(plan(&d, 2).gpu_worker);
                }
                Err(why) => {
                    assert_eq!(d.choice, Choice::Cpu);
                    // A build with a GPU kernel says why; one without stays quiet (nothing to tell).
                    if cfg!(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")) {
                        assert!(d.note.unwrap().contains(&why));
                    }
                }
            }
            let other = of("realize");
            assert_eq!(decide(theta_runtime::device::Wanted::Auto, &other).unwrap().choice, Choice::Cpu, "labels' measurement says nothing of the rounds");
            assert_eq!(decide(theta_runtime::device::Wanted::Cpu, &c).unwrap().choice, Choice::Cpu);
            let both = decide(theta_runtime::device::Wanted::Both, &c).unwrap();
            assert!(!matches!(both.choice, Choice::Both(_)));
        });
    }
}
