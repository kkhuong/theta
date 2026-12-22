//! Tests: one GPU-vs-CPU comparison for every GPU test (2026-12-21). It solves a spot on the CPU and on each GPU kernel
//! built (`kernels`), checks the GPU's answer against the CPU's within the bar of [`Bar`] (exploitability, both players'
//! EVs, the action frequencies near the root), checks every locked and frozen hand's rows are unchanged bit for bit,
//! and reports the gap per class and kernel: one `gpu-vs-cpu` line on stderr, and a JSON line appended to the file
//! `THETA_GPU_GAP_LOG` names (the nightly GPU-vs-CPU check reads them). A new GPU test is one call:
//!
//! ```ignore
//! gpu_check::all_kernels("river-16bit", &|| game16("Ks 7d 2c 5h 9s"), 200, Bar::Reference(&|| other_rounding()), &[]);
//! ```

use crate::tree::Node;
use crate::Game;

/// What "agrees with the CPU" means for a class.
#[derive(Clone, Copy)]
pub(crate) enum Bar<'a> {
    /// f32 with strategy sums: exploitability and EVs within 0.2 % of the pot, frequencies within 1 point.
    F32,
    /// The last iterate (low_memory, compact): exploitability within 1.5x the CPU's plus 0.02 % of the pot, EVs within
    /// 0.5 % of the pot, frequencies within 5 points.
    #[allow(dead_code)] // for callers (low_memory and compact classes)
    LastIterate,
    /// Principle 8 for a storage whose rounding the GPU does not reproduce over a solve (16-bit): the GPU tracks the
    /// CPU as closely as a second CPU solve of this game (built by the closure: the same spot with other rounding)
    /// does: exploitability within 2x that gap + 10 % + 0.02, EVs within the two exploitabilities, frequencies within
    /// 2x the reference gap + 1 point.
    Reference(&'a dyn Fn() -> Game),
}

/// A kernel a check runs: (name, run `iters` iterations of the game on it and write back).
pub(crate) type Kernel = (&'static str, fn(&mut Game, u32) -> Result<(), String>);

/// The GPU's gap to the CPU on one class and kernel.
#[derive(Clone, Debug)]
pub(crate) struct Gap {
    pub exploit_cpu: f64,
    pub exploit_gpu: f64,
    /// Largest |EV difference| over the two players.
    pub ev: f64,
    /// Largest action-frequency difference near the root, points.
    pub freq: f64,
    /// The reference CPU-vs-CPU frequency gap (`Bar::Reference`).
    pub ref_freq: Option<f64>,
}

/// `THETA_GPU_TEST_SPOTS=small` (CI's WARP, which compiles a deep tree's kernel for many minutes): rivers only.
pub(crate) fn small_spots() -> bool {
    std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small")
}

/// Every GPU kernel this build has and this machine runs (none: the checks are skipped with a note; with
/// `THETA_GPU_TEST=1` a missing CubeCL device fails instead).
pub(crate) fn kernels() -> Vec<Kernel> {
    #[allow(unused_mut)]
    let mut v: Vec<Kernel> = vec![];
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    if crate::gpu::GpuSolver::available() {
        v.push(("metal breadth-first", |g, n| {
            let mut s = crate::gpu::GpuSolver::new(g)?;
            s.iterate(n)?;
            s.finish(g)
        }));
        v.push(("metal subtree", |g, n| {
            let mut s = crate::gpu_subtree::SubtreeSolver::new(g)?;
            s.iterate(n)?;
            s.finish(g);
            Ok(())
        }));
    }
    #[cfg(feature = "gpu-cubecl")]
    match crate::gpu_cubecl::device() {
        Ok(_) => v.push(("cubecl", |g, n| {
            let (client, _) = crate::gpu_cubecl::device()?;
            let mut s = crate::gpu_cubecl::CubeclSolver::new(client, g)?;
            s.iterate(n)?;
            s.finish(g)
        })),
        Err(e) => {
            assert!(std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and no CubeCL device: {e}");
            eprintln!("no CubeCL device ({e}): CubeCL skipped");
        }
    }
    if v.is_empty() {
        eprintln!("no GPU: skipped");
    }
    v
}

/// [`gpu_vs_cpu`] on every kernel of [`kernels`]; a kernel whose refusal is listed in `refused` (its name and a part
/// of the reason) is skipped, any other refusal fails. Returns the gaps by kernel.
pub(crate) fn all_kernels(class: &str, make: &dyn Fn() -> Game, iters: u32, bar: Bar, refused: &[(&str, &str)]) -> Vec<(&'static str, Gap)> {
    let mut cpu = make();
    for _ in 0..iters {
        cpu.iterate();
    }
    // Measured in f32 (a 16-bit game decoded once its solve is done).
    cpu.set_compression(false);
    let reference = match bar {
        Bar::Reference(other) => {
            let mut o = other();
            for _ in 0..iters {
                o.iterate();
            }
            o.set_compression(false);
            Some(o)
        }
        _ => None,
    };
    let mut out = vec![];
    for k in kernels() {
        match gpu_vs_cpu(class, make, &mut cpu, reference.as_ref(), iters, k, bar) {
            Ok(gap) => out.push((k.0, gap)),
            Err(e) if refused.iter().any(|&(name, why)| name == k.0 && e.contains(why)) => {
                eprintln!("{class} on {}: refused as expected ({e})", k.0)
            }
            Err(e) => panic!("{class} on {}: {e}", k.0),
        }
    }
    out
}

/// One kernel against a CPU solve already run (`cpu`, `iters` iterations of `make()`; `reference`: the second CPU
/// solve of `Bar::Reference`). Err: the kernel refused the game (its reason). Panics when the GPU is outside the bar
/// or a locked / frozen row changed.
pub(crate) fn gpu_vs_cpu(class: &str, make: &dyn Fn() -> Game, cpu: &mut Game, reference: Option<&Game>, iters: u32, k: Kernel, bar: Bar) -> Result<Gap, String> {
    let (name, run) = k;
    let mut g = make();
    // As the CPU's `iterate` and every GPU's set-up: unparked, then the pending restart of the averages.
    g.unpark_last_iterate();
    g.settle();
    let before = frozen_rows(&g);
    run(&mut g, iters)?;
    assert_eq!(g.iteration, cpu.iteration, "{class} on {name}: iterations");
    g.unpark_last_iterate();
    g.set_compression(false);
    let after = frozen_rows(&g);
    assert_eq!(before.len(), after.len(), "{class} on {name}");
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(b, a, "{class} on {name}: a locked or frozen hand's row changed ({} hand {})", b.0, b.1);
    }
    let measure = |g: &Game| (g.exploitability_fast().0, g.ev_fast());
    let ((ec, vc), (eg, vg)) = (measure(cpu), measure(&g));
    let ev = (0..2).map(|p| (vc[p] - vg[p]).abs()).fold(0.0, f64::max);
    let freq = freq_gap(cpu, &g);
    let pot = cpu.cfg.pot;
    let (ok, ref_freq) = match bar {
        Bar::F32 => ((eg - ec).abs() < 2e-3 * pot && ev < 2e-3 * pot && freq <= 1.0, None),
        Bar::LastIterate => (eg <= 1.5 * ec + 2e-4 * pot && ev < 5e-3 * pot && freq <= 5.0, None),
        Bar::Reference(_) => {
            let o = reference.expect("Bar::Reference needs the reference solve");
            let (eo, rf) = (o.exploitability_fast().0, freq_gap(cpu, o));
            ((ec - eg).abs() <= 2.0 * (ec - eo).abs() + 0.1 * ec + 0.02 && ev <= ec + eg && freq <= 2.0 * rf + 1.0, Some(rf))
        }
    };
    let gap = Gap { exploit_cpu: ec, exploit_gpu: eg, ev, freq, ref_freq };
    report(class, name, &gap, ok);
    assert!(ok, "{class} on {name}: outside the bar: {gap:?}");
    Ok(gap)
}

/// The `gpu-vs-cpu` line, and the JSON line in `THETA_GPU_GAP_LOG`.
pub(crate) fn report(class: &str, kernel: &str, g: &Gap, ok: bool) {
    let rf = g.ref_freq.map_or("null".to_string(), |x| format!("{x:.4}"));
    eprintln!(
        "gpu-vs-cpu {class} on {kernel}: exploitability CPU {:.5} GPU {:.5}, EV gap {:.5}, frequencies {:.3} points (reference {rf}){}",
        g.exploit_cpu,
        g.exploit_gpu,
        g.ev,
        g.freq,
        if ok { "" } else { " OUTSIDE THE BAR" }
    );
    if let Ok(path) = std::env::var("THETA_GPU_GAP_LOG") {
        use std::io::Write;
        let line = format!(
            "{{\"class\":\"{class}\",\"kernel\":\"{kernel}\",\"exploit_cpu\":{:.6},\"exploit_gpu\":{:.6},\"ev_gap\":{:.6},\"freq_gap\":{:.4},\"ref_freq_gap\":{rf},\"ok\":{ok}}}\n",
            g.exploit_cpu, g.exploit_gpu, g.ev, g.freq
        );
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

/// The largest difference in an action's frequency (points, over the acting player's range at the node) at the root
/// and its children, nodes reached by under 2 % of the root's weight left out.
pub(crate) fn freq_gap(a: &Game, b: &Game) -> f64 {
    let Node::Action(root) = &a.root else { return 0.0 };
    let mut paths = vec!["r:0".to_string()];
    paths.extend(root.children.iter().filter(|c| matches!(c, Node::Action(_))).map(|c| format!("r:0:{}", crate::tree::child_id(root.invested, c))));
    let root_w: f64 = a.node_hand_evs("r:0", 0).map(|(_, w)| w.iter().sum()).unwrap_or(0.0);
    let mut worst = 0.0f64;
    for path in paths {
        let (Ok((p, x)), Ok((_, y))) = (a.strategy_at(&path), b.strategy_at(&path)) else { continue };
        let Ok((_, w)) = a.node_hand_evs(&path, p) else { continue };
        let total: f64 = w.iter().sum();
        if total.is_nan() || total <= 0.02 * root_w {
            continue;
        }
        let n = w.len();
        for act in 0..x.len() / n {
            let f = |s: &[f32]| (0..n).map(|h| w[h] * s[act * n + h] as f64).sum::<f64>() / total;
            worst = worst.max(100.0 * (f(&x) - f(&y)).abs());
        }
    }
    worst
}

/// The rows (regrets or what stands for them, and the sums) of every locked or frozen hand: (path, hand, value bits).
pub(crate) fn frozen_rows(g: &Game) -> Vec<(String, usize, Vec<u32>)> {
    fn walk(g: &Game, n: &Node, path: &mut String, out: &mut Vec<(String, usize, Vec<u32>)>) {
        match n {
            Node::Action(a) => {
                let np = g.t.hands[a.player].len();
                if let Some(e) = crate::subtree_plan::lock_entry(a, np) {
                    let na = a.actions.len();
                    for h in (0..np).filter(|&h| e[h] != crate::subtree_plan::LK_LEARNS) {
                        let mut v: Vec<u32> = (0..na).map(|i| a.regrets.get(i * np + h).copied().unwrap_or(0.0).to_bits()).collect();
                        v.extend((0..na).map(|i| a.strat_sum.get(i * np + h).copied().unwrap_or(0.0).to_bits()));
                        out.push((path.clone(), h, v));
                    }
                }
                for c in &a.children {
                    let len = path.len();
                    path.push(':');
                    path.push_str(&crate::tree::child_id(a.invested, c));
                    walk(g, c, path, out);
                    path.truncate(len);
                }
            }
            Node::Chance(c) => {
                for (ch, &card) in c.built_children().iter().zip(&c.cards) {
                    let len = path.len();
                    path.push(':');
                    path.push_str(&crate::cards::card_str(card));
                    walk(g, ch, path, out);
                    path.truncate(len);
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    walk(g, &g.root, &mut "r:0".to_string(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    fn river(sixteen: bool, rounded: bool) -> Game {
        let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h 9s").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,A8o+,KTo+,QTo+,JTo").unwrap();
        let ip = Range::parse("99-22,A9s-A2s,K9s-K5s,QTs+,JTs,T9s,98s,87s,76s,ATo+,KJo+,QJo").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        if rounded {
            for w in g.t.weights[0].iter_mut() {
                *w *= 1.0 + 1.0 / (1u32 << 20) as f32;
            }
        }
        if sixteen {
            g.set_compression(true);
        }
        g
    }

    /// The helper on two classes: f32 with sums, and 16-bit against principle 8's reference (the breadth-first kernel
    /// refuses 16-bit).
    #[test]
    #[cfg_attr(miri, ignore = "GPU")]
    fn river_f32_and_16bit_against_the_cpu() {
        all_kernels("river-f32", &|| river(false, false), 200, Bar::F32, &[]);
        all_kernels("river-16bit", &|| river(true, false), 200, Bar::Reference(&|| river(true, true)), &[("metal breadth-first", "16-bit"), ("cubecl", "CubeCL on WARP")]);
    }
}
