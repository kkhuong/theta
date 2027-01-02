//! The record v1 pilot's target sweep (`theta datagen pilot-targets`; RECORD_V1_SPEC.md, pilot step 1): spots of a
//! mix solved at a tight reference target and at each candidate target; per target the time, iterations, and how
//! far its per-combo EVs are from the reference (range-weighted, % of the pot). The mix's accuracy target is
//! chosen from this before the mix opens. Spots are numbers from the reserved accuracy range (never data).

use theta_runtime::err;
use theta_runtime::error::Error;
use super::check;
use super::form::Spot;
use super::mixes;
use super::solve;
use serde::Serialize;
use theta_postflop::realize::FlopDevice;

/// The first pilot number: inside the reserved range 9,000,000-9,099,999 (blocks.json), clear of the eval sets.
pub const PILOT_FIRST: u64 = 9_050_000;

pub struct PilotOptions {
    pub mix: u32,
    pub count: u64,
    pub targets: Vec<f64>,
    pub reference: f64,
    /// Iteration cap for every solve (the reference needs many).
    pub max_iterations: u32,
    pub device: FlopDevice,
}

fn quantile(v: &mut [f64], q: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

/// What the sweep measured.
#[derive(Serialize)]
pub struct Sweep {
    mix: u32,
    first: u64,
    count: u64,
    reference_pct: f64,
    reference_mean_seconds: f64,
    max_iterations: u32,
    pub targets: Vec<OfATarget>,
}

/// Against the reference, % of the pot.
#[derive(Serialize)]
pub struct OfATarget {
    pub target_pct: f64,
    pub mean_seconds: f64,
    pub mean_iterations: f64,
    converged: usize,
    spots: usize,
    pub drift_pct_mean: f64,
    pub drift_pct_p95: f64,
    pub drift_pct_max: f64,
}

/// Runs the sweep; `progress` gets one line per spot.
pub fn run(o: &PilotOptions, progress: &mut dyn FnMut(&str)) -> Result<Sweep, Error> {
    let mix = mixes::find(mixes::builtin(), o.mix).ok_or_else(|| err!("mix {} is not in mixes.json", o.mix))?;
    let mut rows: Vec<Vec<(f64, f64, f64, bool)>> = vec![Vec::new(); o.targets.len()];
    let mut ref_seconds = Vec::new();
    for k in 0..o.count {
        let n = PILOT_FIRST + k;
        let spot = Spot::new(mix, n)?;
        let solve_at = |target: f64| {
            let mut s = spot.clone();
            (s.run.target.max_iterations, s.run.target.accuracy_pct) = (o.max_iterations, target);
            solve::solve_spot(&s, o.device)
        };
        let reference = solve_at(o.reference)?;
        ref_seconds.push(reference.outputs.seconds);
        for (t, &target) in o.targets.iter().enumerate() {
            let s = solve_at(target)?;
            let c = check::compare(&spot, &reference.outputs, &s.outputs, 0.0)?;
            rows[t].push((c.diff_pct, s.outputs.seconds, s.outputs.iterations as f64, s.outputs.converged));
        }
        progress(&format!("spot {n} ({}/{}) {}: reference {:.1} s", k + 1, o.count, spot.view()?.board, reference.outputs.seconds));
    }
    let per_target: Vec<OfATarget> = o
        .targets
        .iter()
        .zip(&rows)
        .map(|(&t, r)| {
            let mut d: Vec<f64> = r.iter().map(|x| x.0).collect();
            let secs: f64 = r.iter().map(|x| x.1).sum::<f64>() / r.len().max(1) as f64;
            let iters: f64 = r.iter().map(|x| x.2).sum::<f64>() / r.len().max(1) as f64;
            let conv = r.iter().filter(|x| x.3).count();
            OfATarget {
                target_pct: t, mean_seconds: secs, mean_iterations: iters, converged: conv, spots: r.len(),
                drift_pct_mean: d.iter().sum::<f64>() / d.len().max(1) as f64,
                drift_pct_p95: quantile(&mut d, 0.95), drift_pct_max: quantile(&mut d, 1.0),
            }
        })
        .collect();
    Ok(Sweep {
        mix: o.mix, first: PILOT_FIRST, count: o.count, reference_pct: o.reference,
        reference_mean_seconds: ref_seconds.iter().sum::<f64>() / ref_seconds.len().max(1) as f64,
        max_iterations: o.max_iterations, targets: per_target,
    })
}
