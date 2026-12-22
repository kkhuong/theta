//! The device of the leaf-net label and realization flop solves (`realize::solve_flop_evs_on`): the shared decision
//! (`theta_runtime::device`) for classes `label/2/flop/...` and `realize/2/flop/...` (GPU everywhere phase 1,
//! 2026-12-22). Until 2026-12-22 the realization rounds always ran on the CPU (`FlopDevice::Cpu` hard-coded) and the
//! labels took the GPU only by `LEAFNET_DEVICE=gpu`, on Metal only.
//!
//! The class is the work, not the device: the payoff (chip EV, or `icm` for every tournament payoff), no bunching,
//! storage f32 (what the GPU runs; the CPU runs the same tree 16-bit), the size of the suit-isomorphic f32 tree the GPU
//! would hold. A batch of flops (a spot's flops) runs on the shared worker queue (`theta_runtime::workers`): a GPU
//! worker beside the CPU workers where the class's tuned value is `workers` (or `gpu`).

use crate::realize::{flop_gpu_ready, sizes, FlopBets, FlopDevice};
use crate::range::Range;
use crate::TreeConfig;
use theta_runtime::device::{Choice, Class, Context, Decision, Refusals};

/// The flop's class for `path` ("label" or "realize"): the suit-isomorphic f32 tree's bytes from the estimate (nothing
/// is built).
pub fn class(path: &str, board: &str, pot: f64, eff_stack: f64, bets: &FlopBets, ranges: [&[f32]; 2], tournament: bool) -> Result<Class, String> {
    let ranges = [Range(ranges[0].to_vec()), Range(ranges[1].to_vec())];
    let cfg = TreeConfig { board: crate::cards::parse_board(board)?, pot, eff_stack, cap: bets.cap, chip_unit: 0.01, sizes: sizes(bets), ..Default::default() };
    let est = crate::estimate::estimate(&cfg, [&ranges[0], &ranges[1]], 1, 1.0)?;
    Ok(Class::postflop(path, 2, cfg.board.len(), est.bytes_isomorphic, if tournament { "icm" } else { "chipev" }, "none", "f32"))
}

/// Whether device warnings are on (`THETA_DEVICE_WARNINGS` not `off`: the test suite's setting).
fn warnings_on() -> bool {
    !std::env::var("THETA_DEVICE_WARNINGS").is_ok_and(|v| v.eq_ignore_ascii_case("off"))
}

/// The decision for a flop solve of `class`: `requested` as `theta_runtime::device::requested` gives it (argument,
/// `THETA_DEVICE`, auto). No split form for flop solves (device both is refused with the reason, auto decides).
pub fn decide(requested: &str, class: &Class) -> Result<Decision, String> {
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

/// A batch's workers under `d`: a GPU worker beside `cpu_workers` CPU workers for a workers choice; for a GPU choice
/// the GPU worker alone takes every flop it can (one CPU worker stays for what it hands back).
pub fn plan(d: &Decision, cpu_workers: usize) -> theta_runtime::workers::Plan {
    match d.choice {
        Choice::Workers { .. } => theta_runtime::workers::Plan { cpu_workers, gpu_worker: true },
        _ => theta_runtime::workers::Plan { cpu_workers, gpu_worker: false },
    }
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
        let c = class("realize", "Kh7d2c", 6.0, 20.0, &bets(), [&r, &r], false).unwrap();
        assert_eq!(c.key(), "realize/2/flop/small/chipev/none/f32");
        let c = class("label", "Kh7d2c", 6.0, 20.0, &bets(), [&r, &r], true).unwrap();
        assert_eq!(c.key(), "label/2/flop/small/icm/none/f32");
        assert!(class("label", "Kh7d", 6.0, 20.0, &bets(), [&r, &r], true).is_err());
    }

    /// auto: the CPU unless the class was measured; a GPU or workers choice only where the GPU is there (else the CPU
    /// with the reason); `cpu` always the CPU.
    #[test]
    fn labels_and_rounds_follow_the_decision() {
        let c = Class::postflop("label", 2, 3, 1 << 20, "chipev", "none", "f32");
        with_override("device", serde_json::json!({"label/2/flop/small/chipev/none/f32": {"workers": {"gpu": 1}}}), || {
            let d = decide("auto", &c).unwrap();
            match flop_gpu_ready() {
                Ok(()) => {
                    assert_eq!(d.choice, Choice::Workers { gpu: 1, cpu_threads: 0 });
                    assert_eq!(device_for(&d, Some(theta_runtime::workers::Worker::Gpu)), FlopDevice::Gpu);
                    assert_eq!(device_for(&d, Some(theta_runtime::workers::Worker::Cpu)), FlopDevice::Cpu);
                    assert!(plan(&d, 2).gpu_worker);
                }
                Err(why) => {
                    assert_eq!(d.choice, Choice::Cpu);
                    assert!(d.note.unwrap().contains(&why));
                }
            }
            let other = Class::postflop("realize", 2, 3, 1 << 20, "chipev", "none", "f32");
            assert_eq!(decide("auto", &other).unwrap().choice, Choice::Cpu, "labels' measurement says nothing of the rounds");
            assert_eq!(decide("cpu", &c).unwrap().choice, Choice::Cpu);
            let both = decide("both", &c).unwrap();
            assert!(!matches!(both.choice, Choice::Both(_)));
        });
    }
}
