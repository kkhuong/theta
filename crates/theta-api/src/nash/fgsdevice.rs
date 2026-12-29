//! The device of FGS's future hands in the `nash` operation (class `preflop.fgs`, theta-preflop `fgs::gpu`): decided before
//! the tree is built, which is when they are solved. The engines' own device decisions (`preflop.nash`, `preflop.mc`) come after
//! it, from the same `device` argument.

use serde_json::{json, Value};
use std::sync::Arc;
use theta_preflop::betting::HandSetup;
use theta_preflop::fgs::gpu::{self, Run};
use theta_preflop::nash::EquityModel;

/// The decision for a hand (`None`: its equity model simulates no hands).
pub(super) struct FgsDevice(Option<Arc<Run>>);

impl FgsDevice {
    /// `engine_refusal`: why the hand's engine cannot use the GPU in this build or mode at all. Under gpu_only the call then
    /// fails anyway, so it does before the simulation, which can take long.
    pub(super) fn choose(
        model: &EquityModel,
        setup: &HandSetup,
        device: Option<theta_runtime::device::Wanted>,
        engine_refusal: Option<String>,
    ) -> Result<FgsDevice, String> {
        let depth = match model {
            EquityModel::Fgs { depth, .. } if *depth > 0 => *depth,
            _ => return Ok(FgsDevice(None)),
        };
        let requested = theta_runtime::device::requested(device)?;
        if let (theta_runtime::device::Wanted::GpuOnly, Some(why)) = (requested, engine_refusal) {
            return Err(theta_runtime::fault::said::gpu().text(format!(
                "{}gpu_only: {why}",
                theta_runtime::device::DEVICE_REFUSED
            )));
        }
        let d = gpu::decide(requested, setup.players(), depth, setup.compat)?;
        if let Some(w) = &d.warning {
            // On stderr once per process, as the engines' decisions do.
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| eprintln!("theta: FGS: {w}"));
        }
        let shown =
            requested != theta_runtime::device::Wanted::Auto || d.choice.uses_gpu() || d.note.is_some() || d.warning.is_some();
        Ok(FgsDevice(Some(Arc::new(Run::of(&d, shown)))))
    }

    /// `build` (it makes the hand's valuation on this thread) under the decision.
    pub(super) fn build<T>(&self, build: impl FnOnce() -> T) -> T {
        match &self.0 {
            Some(run) => gpu::with(run, build),
            None => build(),
        }
    }
}

/// Adds where the future hands were solved to an answer as `run.fgs`.
pub(super) fn describe(block: Option<Value>, answer: &mut Value) {
    if let Some(block) = block {
        if answer["run"].is_null() {
            // The engine's own decision had nothing to say: the CPU.
            answer["run"] = json!({"device": "cpu"});
        }
        answer["run"]["fgs"] = block;
    }
}
