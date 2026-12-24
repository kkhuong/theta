//! The GPU kernels on the random spots: every kernel this build and machine has (Metal's breadth-first and subtree kernels,
//! CubeCL; the 3-way Metal and CubeCL solvers), one iteration against the reference's own from the same state, then a solve
//! judged by the reference. `THETA_GPU_TEST=1` makes a missing CubeCL device an error; `THETA_FUZZ_SEEDS` sets how many spots
//! (default 40 heads-up, 40 for 3 players).

use super::super::game::RNode;
use super::super::multi::RNode3;
use super::super::solve::Variant;
use super::spot2::{self, Extra, Spec2, Storage};
use super::spot3::{self, Extra3, Spec3};
use super::{gen, Report, Tally};
use crate::gpu_check;
use crate::kernel::CfrVariant;
use crate::multiway::showdown::Kind;
use crate::multiway::solver::Algorithm;

/// The GPU adds the same f32 numbers in another order, partly without the f64 accumulators the CPU uses.
const LOOSE: f64 = 2.0;

/// Plain f32 (no f64, no double-float): no wider so far (400 seeds on lavapipe).
const PLAIN: f64 = 1.0;

fn seeds() -> u64 {
    std::env::var("THETA_FUZZ_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40)
}

fn finish(name: &str, t: &Tally, bad: &[String]) {
    for (k, v) in &t.counts {
        eprintln!("  {k}: {v}");
    }
    for (k, v) in &t.worst {
        eprintln!("  worst {k}: {:.3} of its bar (seed {})", v.0, v.1);
    }
    assert!(
        bad.is_empty(),
        "{name}: {} mismatches\n{}",
        bad.len(),
        bad.join("\n\n")
    );
}

/// The spot as the GPU kernels take it: DCFR with sums (f32 or 16-bit rows), or DCFR+ for the last iterate.
fn gpu_spec(seed: u64) -> Spec2 {
    let mut s = Spec2::random(seed);
    s.extra = Extra::None;
    (s.prune, s.fast_iso) = (false, false);
    s.storage = match s.storage {
        Storage::Compact(_) | Storage::CompactAvg => Storage::LowMemory,
        x => x,
    };
    s.variant = if s.storage == Storage::LowMemory {
        CfrVariant::DcfrPlus
    } else {
        CfrVariant::Dcfr
    };
    for l in s.locks.iter_mut() {
        // Before the first iteration, or once in the middle (the GPU solve starts again from the rows it wrote).
        l.at = if l.at == 0 { 0 } else { 2 };
        l.until = None;
    }
    s
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn random_spots_on_every_gpu_kernel() {
    let kernels = gpu_check::kernels();
    let mut t = Tally::default();
    let mut bad = vec![];
    for (name, run) in &kernels {
        for seed in 0..seeds() {
            let spec = gpu_spec(seed);
            if spec.has_deal() != [true; 3] {
                continue;
            }
            let mut r = Report::new(seed);
            let Ok(mut g) = spec.game(spec.iso) else {
                continue;
            };
            let brute = spec.brute();
            let paths: Vec<String> = {
                let rg = spec.reference(&g, brute.clone()).unwrap();
                if !(rg.pair_weight() > 0.0) {
                    continue;
                }
                let acts = rg
                    .nodes
                    .iter()
                    .zip(&rg.paths)
                    .filter(|(n, _)| matches!(n, RNode::Act { .. }));
                acts.map(|x| x.1.clone()).collect()
            };
            let variant = if spec.variant == CfrVariant::DcfrPlus {
                Variant::DcfrPlus
            } else {
                Variant::Dcfr
            };
            let mut refused = None;
            for part in [0u32, 2] {
                spec.apply_locks(&mut g, &paths, part, &mut r);
                g.unpark_last_iterate();
                g.settle();
                let rg = spec.reference(&g, brute.clone()).unwrap();
                let mut one = |g: &mut crate::Game| {
                    if let Err(e) = run(g, 1) {
                        refused = Some(e);
                    }
                };
                spot2::step(&spec, &mut g, &rg, variant, &mut r, &mut one, LOOSE);
                if refused.is_some() || !r.bad.is_empty() {
                    break;
                }
                if let Err(e) = run(&mut g, 30) {
                    refused = Some(e);
                    break;
                }
            }
            if let Some(e) = refused {
                let e = e
                    .replace("a OOP hand (", "a hand keeps too little of the opponent's range (")
                    .replace("a IP hand (", "a hand keeps too little of the opponent's range (")
                    .split(|c| c == '(' || c == ':')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                t.count(format!("{name} refused: {e}"));
                continue;
            }
            if r.bad.is_empty() {
                g.unpark_last_iterate();
                let rg = spec.reference(&g, brute.clone()).unwrap();
                spot2::judge(&spec, &g, &rg, &mut r, &mut gen::rng(seed, 77));
            }
            t.count(format!(
                "{name}: spots {:?}{}",
                spec.storage,
                if spec.locks.is_empty() {
                    ""
                } else {
                    " with nodelocks"
                }
            ));
            t.merge(&r.tally);
            if !r.bad.is_empty() {
                bad.push(format!(
                    "{name}, {}\n  {}",
                    spec.text(),
                    r.bad[..r.bad.len().min(3)].join("\n  ")
                ));
            }
        }
    }
    finish("heads-up GPU fuzz", &t, &bad);
}

type Run3 = Box<dyn Fn(&mut crate::multiway::solver::Game, u32) -> Result<(), String>>;

/// The 3-way GPU solvers, with a factor on the bars. A wgpu device whose compiler breaks double-float sums is refused by the
/// product (`gpu_df_cube::df_refusal`); its kernel is still run here with plain f32 sums, which checks everything but
/// the double-float arithmetic.
fn solvers3() -> Vec<(String, f64, Run3)> {
    #[allow(unused_mut)]
    let mut v: Vec<(String, f64, Run3)> = vec![];
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    if crate::gpu::GpuSolver::available() {
        v.push((
            "metal 3-way".into(),
            LOOSE,
            Box::new(|g, n| crate::gpu_multiway::solve_to(g, g.iterations + n)),
        ));
    }
    #[cfg(feature = "gpu-cubecl")]
    for (rt, c) in crate::gpu_multiway_cubecl::test_clients() {
        let df = crate::gpu_df_cube::df_refusal(&c).is_none();
        let name = format!("cubecl 3-way {rt}{}", if df { "" } else { " (plain f32)" });
        v.push((
            name,
            if df { LOOSE } else { PLAIN },
            Box::new(move |g, n| {
                let mut s =
                    crate::gpu_multiway_cubecl::GpuMultiwayCubecl::with_options(c.clone(), g, df)?;
                s.iterate(n)?;
                s.write_back(g)
            }),
        ));
    }
    v
}

/// The same tree in f32 with `g`'s regrets, sums and iteration count.
fn in_f32(spec: &Spec3, g: &crate::multiway::solver::Game) -> crate::multiway::solver::Game {
    let mut wide = spec.clone();
    wide.packed = false;
    let mut out = wide.game().unwrap();
    let p = crate::gpu_multiway_plan::build(g).unwrap();
    let mut regrets = vec![0f32; p.state_len as usize];
    let mut sums = regrets.clone();
    crate::gpu_multiway_plan::gather_state(g, &p, &mut regrets, &mut sums);
    crate::gpu_multiway_plan::scatter_state(&mut out, &p, &regrets, &sums);
    out.iterations = g.iterations;
    out
}

/// The 3-way GPU solvers keep f32 from one iteration to the next and round to 16 bits only when they copy back, so the
/// reference cannot start player 1's and 2's passes from the rounded regrets of the players before: near a tie the
/// rounding changes a strategy (seed 341: a quarter of a regret). A 16-bit spot takes its step in f32 (`in_f32`) and
/// its own copy back must be those rows, rounded once.
fn same_rounded(
    spec: &Spec3,
    packed: &crate::multiway::solver::Game,
    wide: &crate::multiway::solver::Game,
    r: &mut Report,
) {
    let rows = |g| spot3::rows(g, &spec.reference(g, None).unwrap().0);
    let (p, w) = (rows(packed), rows(wide));
    for i in 0..p.regrets.len() {
        for (what, a, b, step) in [
            ("16-bit copy back, regrets", &p.regrets[i], &w.regrets[i], p.step[i][0]),
            ("16-bit copy back, sums", &p.sums[i], &w.sums[i], p.step[i][1]),
        ] {
            for (x, (a, b)) in a.iter().zip(b).enumerate() {
                r.bar(what, (a - b).abs(), 1.01 * step + 1e-6 * b.abs(), || {
                    format!("node {i} entry {x}: 16-bit {a}, f32 {b}")
                });
            }
        }
    }
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn random_3way_spots_on_every_gpu_solver() {
    let mut t = Tally::default();
    let mut bad = vec![];
    for (name, loose, run) in solvers3() {
        for seed in 0..seeds() {
            let mut spec = Spec3::random(seed);
            spec.extra = Extra3::None;
            spec.kind = Kind::Fast;
            (spec.prizes, spec.out, spec.folded, spec.last_iterate) =
                (None, (vec![], vec![]), None, false);
            if spot3::step_variant(spec.algorithm).is_none() {
                spec.algorithm = Algorithm::Dcfr;
            }
            if spec.cfg.stacks.len() != 3 || !spec.has_deal() {
                continue;
            }
            let mut r = Report::new(seed);
            let mut g = spec.game().unwrap();
            let (mut rg, _) = spec.reference(&g, None).unwrap();
            if !rg.nodes.iter().any(|n| matches!(n, RNode3::Act { .. })) {
                continue;
            }
            // The 3-way GPU kernels take nodelocks since `theta-3way-nodelocks` (they refused them before).
            if spot3::BEST_RESPONSE_HONOURS_LOCKS && !rg.lines.iter().any(Option::is_none) {
                for l in spec.locks.iter_mut() {
                    (l.at, l.until) = (0, None);
                }
                spec.apply_locks(&mut g, &spot3::decisions(&rg), 0, &mut r);
                rg = spec.reference(&g, None).unwrap().0;
            }
            let variant = spot3::step_variant(spec.algorithm).unwrap();
            let mut refused = None;
            for n in [3, 30] {
                let mut one = |g: &mut crate::multiway::solver::Game| {
                    if let Err(e) = run(g, 1) {
                        refused = Some(e);
                    }
                };
                if spec.packed {
                    let mut wide = in_f32(&spec, &g);
                    if spot3::BEST_RESPONSE_HONOURS_LOCKS && !rg.lines.iter().any(Option::is_none) {
                        spec.apply_locks(&mut wide, &spot3::decisions(&rg), 0, &mut r);
                    }
                    let own = spec.reference(&wide, None).unwrap().0;
                    spot3::step(&spec, &mut wide, &own, variant, &mut r, &mut one, loose);
                    one(&mut g);
                    if refused.is_none() {
                        same_rounded(&spec, &g, &wide, &mut r);
                    }
                } else {
                    spot3::step(&spec, &mut g, &rg, variant, &mut r, &mut one, loose);
                }
                if refused.is_some() || !r.bad.is_empty() {
                    break;
                }
                run(&mut g, n).unwrap();
            }
            if let Some(e) = refused {
                t.count(format!("{name} refused: {e}"));
                continue;
            }
            if r.bad.is_empty() {
                let (rg, prof) = spec.reference(&g, None).unwrap();
                if spot3::frequencies(&rg, &prof, &mut r) {
                    spot3::judge(&spec, &g, &rg, &prof, &mut r);
                }
            }
            t.count(format!(
                "{name}: spots{}",
                if spec.packed { " 16-bit" } else { "" }
            ));
            t.merge(&r.tally);
            if !r.bad.is_empty() {
                bad.push(format!(
                    "{name}, {}\n  {}",
                    spec.text(),
                    r.bad[..r.bad.len().min(3)].join("\n  ")
                ));
            }
        }
    }
    finish("3-way GPU fuzz", &t, &bad);
}

