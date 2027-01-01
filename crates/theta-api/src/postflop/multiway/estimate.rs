//! `postflop_solve_multiway` with `estimate_only`: the size and the time of a solve, counted without building it.

use super::{suits, Parsed};
use serde_json::{json, Value};
use theta_postflop::multiway::showdown::Kind;
use theta_runtime::warnings::Warning;

/// What of the call the estimate goes by.
pub(super) struct Run {
    pub threads: usize,
    pub iterations: u32,
    /// Iterations between two exploitability checks.
    pub every: u32,
    /// The memory limit, bytes.
    pub max_mem: usize,
    /// 16-bit rows (`None`: whichever fits).
    pub compress: Option<bool>,
    pub evaluator: Kind,
}

pub(super) fn of(parsed: &Parsed, run: Run) -> Result<Value, String> {
    let Run { threads, iterations, every, max_mem, compress, evaluator } = run;
    let e = theta_postflop::multiway::solver::estimate(&parsed.cfg, &parsed.ranges, &parsed.payoff, evaluator, max_mem, compress)?;
    let cores = threads as f64;
    // Each exploitability check costs about two iterations.
    let iters = iterations as f64 * (1.0 + 2.0 / every as f64);
    let speedup = if e.work > 1e6 { (0.75 * cores).max(1.0) } else { 1.0 };
    // This machine's one-thread postflop speed against the M3 Pro the model was fitted on (`theta tune`, measured
    // on first use; 1 untuned), as the 2-way estimate (theta-study spots) does since 2026-12-18.
    let tuned = theta_preflop::tuning::speed("postflop_estimate_scale").map(|x| x.clamp(0.25, 4.0));
    let scale = tuned.unwrap_or(1.0);
    let mut out = json!({
        "action_nodes": e.action_nodes,
        "terminals": e.terminals,
        "nodes": e.action_nodes + e.terminals,
        "rivers": e.rivers,
        "bytes": e.bytes,
        "memory_mb": e.bytes as f64 / 1048576.0,
        "memory_mb_compressed": e.bytes_packed as f64 / 1048576.0,
        "memory_limit_mb": max_mem as f64 / 1048576.0,
        "fits_in_memory": e.fits,
        "compressed": e.packed,
        "est_cpu_seconds_per_iteration": e.cpu_seconds_per_iteration * scale,
        "est_seconds": e.cpu_seconds_per_iteration * scale * iters / speedup,
        "est_model": "work units per iteration (terminal evaluations by evaluator kind, decisions, chance deals) x 2.9e-9 CPU s (M3 Pro, the 2026-12-16 kernels) x speed_scale (this machine's one-thread postflop speed against the M3 Pro's, theta tune; 1 untuned), / (0.75 x cores) above 1e6 units; 0.8 to 1.6 times what an iteration took on 15 spots with 3 and 4 players (not tried: 4 players with prizes); the first iterations take longer, and so does a loaded machine",
    });
    if let Some(x) = tuned {
        out["speed_scale"] = json!(x);
    }
    let all_ins = all_ins_not_kept(e.not_kept_bytes);
    let said: Vec<&Warning> = suits::on_the_tree(&parsed.warnings).into_iter().chain(&all_ins).collect();
    if !said.is_empty() {
        out["warnings"] = json!(said);
    }
    Ok(out)
}

/// What an estimate and an answer say where there was no memory for what speeds up the all-ins (`Game::not_kept_bytes`).
pub(super) fn all_ins_not_kept(bytes: usize) -> Option<Warning> {
    (bytes > 0).then(|| Warning {
        code: "all_ins_not_kept",
        message: format!(
            "The memory limit leaves no room for the {:.0} MB that speed up the all-ins before the river. The answer is as exact, but the solve takes longer: raise the limit, or close other solves.",
            (bytes as f64 / 1048576.0).ceil()
        ),
    })
}
