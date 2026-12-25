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
    /// f32 with strategy sums: exploitability and EVs within 0.2 % of the pot, frequencies within 1 point. With a payoff
    /// table (ICM, bounties): each player's best-response gain and EV within 0.1 % of what the pot is worth to that player
    /// (measured on CubeCL: up to 0.03 %). Prize units say nothing: 0.2 of them was more than the whole pot (review, 2026-12-24).
    F32,
    /// [`Bar::F32`] without the frequency bar, for a kernel whose terminal sums fell back to plain f32 (`f32_sums`): a
    /// hand facing no compatible reach then has regrets of about 1e-6 where the CPU's f64 sums give exactly 0, regret
    /// matching turns that residue into a pure strategy, and the solve can settle on another, equally good equilibrium.
    /// Only for a spot where a CPU solve with f32 terminal sums does the same; the caller also checks that the
    /// exploitability keeps falling with the CPU's.
    F32Sums,
    /// The last iterate (low_memory, compact): exploitability within 1.5x the CPU's plus 0.02 % of the pot, EVs within
    /// 0.5 % of the pot, frequencies within 5 points.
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
    /// With a payoff table every number is in chips of the player's own pot swing, exploitability the larger gain.
    /// Largest |EV difference| over the two players.
    pub ev: f64,
    /// Largest action-frequency difference near the root, points.
    pub freq: f64,
    /// The reference CPU-vs-CPU frequency gap (`Bar::Reference`).
    pub ref_freq: Option<f64>,
}

/// `THETA_GPU_TEST_SPOTS`: `small` (CI's WARP: a chance node's kernel compiles for many minutes) runs rivers only,
/// `medium` (lavapipe) one board per chance class, else all.
pub(crate) fn spots() -> &'static str {
    match std::env::var("THETA_GPU_TEST_SPOTS").as_deref() {
        Ok("small") => "small",
        Ok("medium") => "medium",
        _ => "all",
    }
}

/// `spots()` is `small`: rivers only.
pub(crate) fn small_spots() -> bool {
    spots() == "small"
}

/// `THETA_GPU_TEST_DEVICE`: words that must all stand in the runtime's and the device's name (gpu.yml: `wgpu<spirv> llvmpipe`;
/// CubeCL has SPIR-V on Vulkan only). Unset: any device will do.
#[cfg(feature = "gpu-cubecl")]
pub(crate) fn wanted_device() -> Option<String> {
    std::env::var("THETA_GPU_TEST_DEVICE").ok().filter(|w| !w.trim().is_empty())
}

/// The first word of `wanted` that `device` lacks.
#[cfg(feature = "gpu-cubecl")]
fn missing_word<'a>(wanted: &'a str, device: &str) -> Option<&'a str> {
    wanted.split_whitespace().find(|w| !device.contains(w))
}

/// Fails on another device than [`wanted_device`]. CubeCL picks its own for the `gpu_cubecl_wgpu_*` tests and knows neither
/// `WGPU_BACKEND` nor `THETA_GPU_ADAPTER`: on Windows it goes on to DX12 (WGSL) without a word when Vulkan has no adapter.
#[cfg(feature = "gpu-cubecl")]
pub(crate) fn on_the_wanted_device(client: &cubecl::prelude::Client) {
    let Some(wanted) = wanted_device() else { return };
    let device = format!("{} on {}", client.name(), client.properties().identity.name);
    assert_eq!(missing_word(&wanted, &device), None, "THETA_GPU_TEST_DEVICE={wanted}, and the tests run on {device}");
}

#[cfg(feature = "gpu-cubecl")]
#[test]
fn another_device_than_the_wanted_one_is_seen() {
    let wanted = "wgpu<spirv> llvmpipe";
    assert_eq!(missing_word(wanted, "wgpu<spirv> on llvmpipe (LLVM 21.1.7, 256 bits)"), None);
    assert_eq!(missing_word(wanted, "wgpu<wgsl> on llvmpipe (LLVM 21.1.7, 256 bits)"), Some("wgpu<spirv>"));
    assert_eq!(missing_word(wanted, "wgpu<wgsl> on Microsoft Basic Render Driver"), Some("wgpu<spirv>"));
    assert_eq!(missing_word(wanted, "wgpu<spirv> on SwiftShader Device"), Some("llvmpipe"));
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
        Ok((client, _)) => {
            on_the_wanted_device(&client);
            v.push(("cubecl", |g, n| {
                let (client, _) = crate::gpu_cubecl::device()?;
                let mut s = crate::gpu_cubecl::CubeclSolver::new(client, g)?;
                s.iterate(n)?;
                s.finish(g)
            }))
        }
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

/// Why kernel `name` solves `game` with plain f32 terminal sums (None: the split, double-float ones). CubeCL falls back
/// to f32 where the device's compiler breaks double-float arithmetic (`gpu_df_cube::df_refusal`: Vulkan on NVIDIA,
/// lavapipe, wgpu on Metal); Metal's kernels and CUDA run the split sums. A device that cannot be opened: None, the
/// check itself then reports it.
#[allow(unused_variables)]
pub(crate) fn f32_sums(name: &str, game: &mut Game) -> Option<String> {
    #[cfg(feature = "gpu-cubecl")]
    if name == "cubecl" {
        let (client, info) = crate::gpu_cubecl::device().ok()?;
        let note = crate::gpu_cubecl::CubeclSolver::new(client, game)
            .ok()?
            .sums_note()
            .map(str::to_string);
        // CUDA keeps the split sums: f32 there is a fault to report, not a reason for the looser bar.
        assert!(
            note.is_none() || !info.runtime.contains("cuda"),
            "CubeCL on CUDA fell back to f32 terminal sums: {note:?}"
        );
        return note;
    }
    None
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
    let pot = cpu.cfg.pot;
    // Chips per unit of each player's payoffs: with a table, a pot is what winning it is worth to that player.
    let chips = cpu.payoff.as_deref().map(|t| [0, 1].map(|p| pot / t.swing(p).abs()));
    // (exploitability, each player's gain, EVs)
    let measure = |g: &Game| match chips {
        None => (g.exploitability_fast().0, [0.0; 2], g.ev_fast()),
        Some(k) => {
            let (gain, ev) = (g.exploitability_per_player(), g.ev_fast());
            let gain = [0, 1].map(|p| gain[p] * k[p]);
            (gain[0].max(gain[1]), gain, [0, 1].map(|p| ev[p] * k[p]))
        }
    };
    let ((ec, gc, vc), (eg, gg, vg)) = (measure(cpu), measure(&g));
    // A NaN stays one (a plain max would drop it) and fails every bar.
    let worst = |a: [f64; 2], b: [f64; 2]| (0..2).map(|p| (a[p] - b[p]).abs()).fold(0.0, |m: f64, x| if x.is_nan() || x > m { x } else { m });
    let ev = worst(vc, vg);
    let freq = freq_gap(cpu, &g);
    let (ok, ref_freq) = match bar {
        Bar::F32 if chips.is_some() => (worst(gc, gg) < 1e-3 * pot && ev < 1e-3 * pot && freq <= 1.0, None),
        Bar::F32 => ((eg - ec).abs() < 2e-3 * pot && ev < 2e-3 * pot && freq <= 1.0, None),
        Bar::F32Sums => ((eg - ec).abs() < 2e-3 * pot && ev < 2e-3 * pot, None),
        Bar::LastIterate => (eg <= 1.5 * ec + 2e-4 * pot && ev < 5e-3 * pot && freq <= 5.0, None),
        Bar::Reference(_) => {
            let o = reference.expect("Bar::Reference needs the reference solve");
            let (eo, rf) = (measure(o).0, freq_gap(cpu, o));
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

    /// The WGSL kernel's test spots (retired 2026-12-22), on every kernel: a river or turn with one 50 % bet, a 100 %
    /// raise and all-in, cap 2; a flop with all-in runouts (no flop or turn bets) and a river bet. Ranges as the WGSL
    /// kernel's reduced-tree test.
    fn spot(board: &str, li: bool, isomorphic: bool) -> Game {
        spot_with(board, li, isomorphic, None)
    }

    /// [`spot`] with dead-card rivers merged or not (`None`: as every isomorphic build).
    fn spot_with(board: &str, li: bool, isomorphic: bool, dead: Option<bool>) -> Game {
        let flop = board.split_whitespace().count() == 3;
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: if flop { 80.0 } else { 150.0 }, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
        let opts = crate::solver::BuildOptions { compressed: false, isomorphic };
        let build = || match dead {
            None => Game::with_options(cfg.clone(), [&r, &r], opts),
            Some(on) => Game::with_dead_rivers(cfg.clone(), [&r, &r], opts, on),
        }
        .unwrap();
        if li {
            let mut g = crate::tree::build_without_sums(build);
            g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        } else {
            build()
        }
    }

    /// Every kernel's last iterate against the CPU's at five stops, 400 to 800 iterations (lavapipe: 240 to 400). One stop is a coin toss: now and
    /// then the last iterate's exploitability jumps for some tens of iterations and falls back, at a place one bit of
    /// rounding moves (KsKd5h, M3 Pro, 2026-12-24: Metal breadth-first 0.018 at 380 iterations, 0.271 at 400, 0.029 at
    /// 500, 0.010 at 800; without dead-card rivers the subtree kernel 0.523 at 450, 0.011 at 800). So
    /// `Bar::LastIterate`'s limit on exploitability holds the best stop against the CPU's best (as `crate::li_best`), its
    /// limits on EVs and frequencies the median stop: one jump passes, a solve that stays wrong does not. The better of
    /// the last two stops keeps the limits on EVs and
    /// frequencies too, and exploitability below 1 % of the pot, so a solve that breaks only there fails. Not each stop:
    /// on 7c7dAh the CPU's own last iterate jumps for 10 to 30 iterations, less than the distance between two stops, to as
    /// much as 13 % of the pot, its EVs 6 % and its frequencies 30 points from a solve one bit of rounding away.
    fn last_iterate_stops(class: &str, make: &dyn Fn() -> Game) {
        // On lavapipe (`medium`) 400 iterations of the flop take eight minutes of the step's forty: the stops end there.
        let stops: [u32; 5] = if spots() == "medium" { [240, 280, 320, 360, 400] } else { [400, 500, 600, 700, 800] };
        let median = |mut x: Vec<f64>| {
            assert!(x.iter().all(|v| v.is_finite()), "{class}: {x:?}");
            x.sort_by(f64::total_cmp);
            x[x.len() / 2]
        };
        let mut done = 0;
        let mut cpu = make();
        let pot = cpu.cfg.pot;
        let mut runs: Vec<_> = kernels()
            .into_iter()
            .map(|(name, run)| {
                let mut g = make();
                g.unpark_last_iterate();
                g.settle();
                (name, run, g, vec![])
            })
            .collect();
        let mut ecs = vec![];
        for stop in stops {
            for _ in done..stop {
                cpu.iterate();
            }
            let (ec, vc) = (cpu.exploitability_fast().0, cpu.ev_fast());
            ecs.push(ec);
            for (name, run, g, gaps) in &mut runs {
                run(g, stop - done).unwrap_or_else(|e| panic!("{class} on {name}: {e}"));
                g.unpark_last_iterate();
                assert_eq!(g.iteration, cpu.iteration, "{class} on {name}: iterations");
                let (eg, vg) = (g.exploitability_fast().0, g.ev_fast());
                let ev = (0..2).map(|p| (vc[p] - vg[p]).abs()).fold(0.0, f64::max);
                let freq = freq_gap(&cpu, g);
                eprintln!("{class} on {name}, {stop} iterations: exploitability CPU {ec:.5} GPU {eg:.5}, EV gap {ev:.5}, frequencies {freq:.3} points");
                assert!(vg.iter().chain([&eg, &freq]).all(|v| v.is_finite()), "{class} on {name}, {stop} iterations: EVs {vg:?}");
                gaps.push([eg, ev, freq]);
            }
            done = stop;
        }
        assert!(ecs.iter().all(|e| e.is_finite()), "{class}: CPU {ecs:?}");
        let best = |x: &[f64]| x.iter().copied().fold(f64::INFINITY, f64::min);
        let ec = best(&ecs);
        // (what, the limit on the best stop (exploitability) or the median one, the limit on the better of the last two)
        let limits = [("exploitability", 1.5 * ec + 2e-4 * pot, 1e-2 * pot), ("EV gap", 5e-3 * pot, 5e-3 * pot), ("frequencies (points)", 5.0, 5.0)];
        for (name, _, _, gaps) in runs {
            for (k, (what, mid, late)) in limits.into_iter().enumerate() {
                let x: Vec<f64> = gaps.iter().map(|g| g[k]).collect();
                let last = best(&x[x.len() - 2..]);
                let (typical, which) = if k == 0 { (best(&x), "best") } else { (median(x.clone()), "median") };
                eprintln!("{class} on {name}: {what} at the stops {x:.5?}, limits {mid:.5} ({which}) and {late:.5} (better of the last two)");
                assert!(last <= late, "{class} on {name}: {what} at the stops {x:?}, above {late} at the last two (exploitability CPU {ec})");
                assert!(typical <= mid, "{class} on {name}: {what} at the stops {x:?}, the {which} above {mid} (exploitability CPU {ec})");
            }
        }
    }

    /// KsKd5h (paired, two suits alike) with its dead-card rivers merged and unmerged, the first iterations on each
    /// kernel: the same EVs (M3 Pro: at most 1e-8 of the pot apart after 5). Later one bit of rounding moves the last iterate's jumps (`last_iterate_stops`).
    #[test]
    #[cfg_attr(miri, ignore = "GPU")]
    fn a_paired_flop_with_dead_rivers_starts_as_the_unmerged_one() {
        if spots() != "all" {
            eprintln!("skipped: THETA_GPU_TEST_SPOTS (a flop with two river deals)");
            return;
        }
        for (name, run) in kernels() {
            for li in [false, true] {
                // The last iterate after 5 is inside rounding: one bit in the weights moves its EVs by up to 7e-5 of the pot.
                for &n in if li { &[1u32, 2][..] } else { &[1, 2, 5] } {
                    let [x, y] = [true, false].map(|dead| {
                        let mut g = spot_with("Ks Kd 5h", li, true, Some(dead));
                        assert_eq!(g.has_dead_rivers(), dead);
                        g.unpark_last_iterate();
                        g.settle();
                        run(&mut g, n).unwrap_or_else(|e| panic!("{name}: {e}"));
                        assert_eq!(g.has_dead_rivers(), dead, "{name}: the merged tree is solved as it is");
                        g.unpark_last_iterate();
                        g
                    });
                    let (vx, vy) = (x.ev_fast(), y.ev_fast());
                    assert!(vx.iter().chain(&vy).all(|v| v.is_finite()), "{name}, last iterate {li}, {n} iterations: EV {vx:?} merged, {vy:?} unmerged");
                    let gap = (0..2).map(|p| (vx[p] - vy[p]).abs()).fold(0.0, f64::max) / x.cfg.pot;
                    eprintln!("{name}, last iterate {li}, {n} iterations: EVs {gap:.1e} of the pot apart, exploitability merged {:.6} unmerged {:.6}", x.exploitability_fast().0, y.exploitability_fast().0);
                    assert!(gap < 1e-6, "{name}, last iterate {li}, {n} iterations: EV {vx:?} merged, {vy:?} unmerged");
                }
            }
        }
    }

    /// Payoffs from a utility table, as the WGSL kernel's ICM test (50/30/20, a third stack of 80, rake off), on a
    /// river and a turn; and a bounty-shaped table (chips plus 40 for busting the opponent: not monotone) on a river.
    /// Every kernel against the CPU (WGSL parity before its retirement, 2026-12-22).
    #[test]
    #[cfg_attr(miri, ignore = "GPU")]
    fn utility_tables_against_the_cpu() {
        let boards: &[&str] = if spots() == "small" { &["Ks 7d 2c 5h 9s"] } else { &["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] };
        for &board in boards {
            let icm = || {
                let mut g = river_or_turn(board);
                g.rake_fraction = 0.0;
                g.set_icm([150.0, 220.0], &[300.0, 80.0], &[50.0, 30.0, 20.0]).unwrap();
                g
            };
            all_kernels(&format!("icm {board}"), &icm, 300, Bar::F32, &[]);
            // A field of 120, 18 paid: DE-ICM's table (2026-12-23).
            let field: Vec<f64> = (0..118).map(|k| 40.0 + (k * 53 % 300) as f64).collect();
            let prizes: Vec<f64> = (0..18).map(|k| 100.0 / (k + 2) as f64).collect();
            let mtt = || {
                let mut g = river_or_turn(board);
                g.rake_fraction = 0.0;
                g.set_icm([150.0, 220.0], &field, &prizes).unwrap();
                g
            };
            all_kernels(&format!("tournament icm {board}"), &mtt, 300, Bar::F32, &[]);
            // A big stack almost sure of a seat: the pot is worth a few millionths of the equity, so the table counts the
            // values from losing it (`TerminalTable::zero`).
            let satellite = || {
                let mut g = river_or_turn(board);
                g.rake_fraction = 0.0;
                g.set_icm([2800.0, 3200.0], &satellite_field(), &[1.0; 100]).unwrap();
                g
            };
            let t = satellite().payoff.clone().unwrap();
            assert!((0..2).all(|p| t.zero(p) != 0.0 && t.swing(p) < 1e-4), "the pot is worth little: {t:?}");
            all_kernels(&format!("satellite icm {board}"), &satellite, 300, Bar::F32, &[]);
            // The largest equities the table still holds whole (`payoff::FAR`): the f32 kernels' worst case.
            let whole = || {
                let mut g = river_or_turn(board);
                g.rake_fraction = 0.0;
                whole_equities(&mut g, [150.0, 220.0], 0.99 * crate::payoff::FAR);
                g
            };
            assert_eq!(whole().payoff.as_ref().unwrap().zero(0), 0.0);
            all_kernels(&format!("whole equities {board}"), &whole, 300, Bar::F32, &[]);
        }
        all_kernels("tournament icm, split pots", &split_pots, 300, Bar::F32, &[]);
        let bounty = || {
            let mut g = river_or_turn("Ks 7d 2c 5h 9s");
            g.set_utility([150.0, 150.0], |p, fin| fin[p] + if fin[1 - p] <= 0.0 { 40.0 } else { 0.0 }).unwrap();
            g
        };
        all_kernels("bounty river", &bounty, 300, Bar::F32, &[]);
    }

    /// ICM (four left, 50 / 30 / 20) with a constant added per player, so that losing the pot leaves `far` times what the pot
    /// is worth.
    fn whole_equities(g: &mut Game, start: [f64; 2], far: f64) {
        let pot = g.cfg.pot;
        let equity = |s: [f64; 2]| crate::payoff::icm_equity(&[s[0], s[1], 300.0, 80.0], &[50.0, 30.0, 20.0]);
        let add = [0, 1].map(|p| {
            let end = |winner: usize| equity([0, 1].map(|q| start[q] + if q == winner { pot } else { 0.0 }))[p];
            far * (end(p) - end(1 - p)) - end(1 - p)
        });
        g.set_utility(start, move |p, s| equity(s)[p] + add[p]).unwrap();
    }

    /// A tournament answer solved with suits reduced is as good written out on the full tree, on every kernel and on both
    /// sides of `payoff::FAR`. Whole equities in f32 set suit twins apart in the 3-way kernels, and a reduced tree is poker only
    /// while twins play alike (results/3way_icm_gpu_2026-12-24); the Metal kernels and CubeCL, which keep the tree reduced,
    /// tie them (`subtree_plan::orbit_table`).
    #[test]
    #[cfg_attr(miri, ignore = "GPU")]
    fn a_reduced_tournament_answer_is_as_good_on_the_full_tree() {
        if spots() == "small" {
            eprintln!("skipped: THETA_GPU_TEST_SPOTS=small (chance nodes)");
            return;
        }
        // The larger gain in % of what the pot is worth to that player.
        let gain = |g: &Game| {
            let (t, x) = (g.payoff.clone().unwrap(), g.exploitability_per_player());
            (0..2).map(|p| 100.0 * x[p] / t.swing(p)).fold(0.0, f64::max)
        };
        for (name, run) in kernels() {
            for board in ["Kh 9h 5d 2d", "Kh 9h 5h 2h"] {
                for far in [0.99, 1.01].map(|x| x * crate::payoff::FAR) {
                    let mut g = spot(board, false, true);
                    whole_equities(&mut g, [150.0, 220.0], far);
                    run(&mut g, 300).unwrap();
                    let said = gain(&g);
                    g.expand_isomorphic();
                    let truly = gain(&g);
                    eprintln!("reduced tournament {board} on {name}, {far} times the pot: gain reported {said:.4} %, true {truly:.4} %");
                    assert!(truly < 0.3 && (truly - said).abs() < 0.05, "{board} on {name}, {far} times the pot: reported {said} %, true {truly} %");
                }
            }
        }
    }

    fn satellite_field() -> Vec<f64> {
        (0..148).map(|k| 40.0 + (k * 53 % 300) as f64).collect()
    }

    /// A river that plays the board for most hands (kings and sevens, an ace), so split pots decide the EVs; 32 players
    /// left and 60 paid, so busting pays too.
    fn split_pots() -> Game {
        let mut g = river_or_turn("Kc Kd 7h 7s Ac");
        g.rake_fraction = 0.0;
        let field: Vec<f64> = (0..30).map(|k| 40.0 + (k * 53 % 300) as f64).collect();
        let prizes: Vec<f64> = (0..60).map(|k| 100.0 / (k + 2) as f64).collect();
        g.set_icm([150.0, 220.0], &field, &prizes).unwrap();
        g
    }

    thread_local! {
        /// The error of [`wrong_table`]: (kind, size in pots).
        static ERROR: std::cell::Cell<(u8, f64)> = const { std::cell::Cell::new((0, 0.0)) };
    }

    /// The CPU posing as a GPU kernel that solves with a wrong payoff table ([`ERROR`]).
    fn wrong_table(g: &mut Game, iters: u32) -> Result<(), String> {
        use crate::payoff::TerminalKind::Showdown;
        let good = g.payoff.clone().unwrap();
        let (kind, x) = ERROR.with(|e| e.get());
        g.set_terminal_values(good.start, |t| {
            [0, 1].map(|p| {
                let off = x * good.swing(p);
                let v = match t.kind {
                    Showdown => {
                        let [w, l, tie] = good.showdown(p, t.pot, t.invested);
                        let l = if kind == 1 { l + off } else { l };
                        let tie = if kind == 2 { tie + off } else { tie };
                        if p == 0 { [w, l, tie] } else { [l, w, tie] }
                    }
                    crate::payoff::TerminalKind::Fold { folder } => [good.fold(p, folder, t.pot, t.invested) + if kind == 3 { off } else { 0.0 }; 3],
                };
                v.map(|v| good.zero(p) + v)
            })
        })?;
        for _ in 0..iters {
            g.iterate();
        }
        g.payoff = Some(good);
        Ok(())
    }

    /// The payoff bar catches a kernel whose terminals pay a few hundredths of a pot wrong: losing a showdown, folding,
    /// and (where the board makes them common) split pots. Errors of a hundredth can pass: they move the strategies too
    /// little to cost anyone 0.1 % of a pot. Until 2026-12-24 it was in prize units and let 30 % of a pot by.
    #[test]
    fn the_payoff_bar_catches_a_wrong_terminal() {
        let mut cpu = split_pots();
        for _ in 0..300 {
            cpu.iterate();
        }
        let passes = |cpu: &mut Game, kind: u8, x: f64| {
            ERROR.with(|e| e.set((kind, x)));
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gpu_vs_cpu("wrong table", &split_pots, cpu, None, 300, ("wrong", wrong_table), Bar::F32))).is_ok()
        };
        assert!(passes(&mut cpu, 0, 0.0), "a right table passes");
        for (kind, what) in [(1, "losing a showdown"), (2, "split pots"), (3, "folds")] {
            for x in [0.03, 0.1, 0.3] {
                assert!(!passes(&mut cpu, kind, x), "{what} off by {x} pots passes");
            }
        }
    }

    fn river_or_turn(board: &str) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s").unwrap();
        let ip = Range::parse("AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s").unwrap();
        Game::new(cfg, [&oop, &ip]).unwrap()
    }

    /// Tiny ranges (KK,65s vs QQ on KcQd7h4s2c, one pot-sized bet), as the WGSL kernel's test: every kernel against
    /// the CPU.
    #[test]
    #[cfg_attr(miri, ignore = "GPU")]
    fn tiny_ranges_against_the_cpu() {
        let make = || {
            let mut cfg = TreeConfig { board: parse_board("Kc Qd 7h 4s 2c").unwrap(), pot: 100.0, eff_stack: 100.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            Game::new(cfg, [&Range::parse("KK,65s").unwrap(), &Range::parse("QQ").unwrap()]).unwrap()
        };
        all_kernels("tiny ranges", &make, 300, Bar::F32, &[]);
    }

    /// Flops (two chance levels) and suit-isomorphic (reduced) trees, f32 with sums and the last iterate, as the WGSL
    /// kernel's reduced-tree test: every kernel against a CPU solve of the same reduced tree (the Metal kernels and
    /// CubeCL keep it reduced), and the full flop tree as such.
    #[test]
    #[cfg_attr(miri, ignore = "GPU")]
    fn flops_and_reduced_trees_against_the_cpu() {
        let boards: &[&str] = match spots() {
            "small" => {
                eprintln!("skipped: THETA_GPU_TEST_SPOTS=small (chance nodes)");
                return;
            }
            "medium" => &["7c 7d 7h", "Kh 9h 5d 2d"],
            _ => &["7c 7d Ah", "7c 7d 7h", "Ks Kd 5h", "Kh 9h 5d 2d"],
        };
        for &board in boards {
            all_kernels(&format!("reduced {board}"), &|| spot(board, false, true), 40, Bar::F32, &[]);
            last_iterate_stops(&format!("reduced {board} li"), &|| spot(board, true, true));
        }
        // The compact storage (8-bit river rows, the last iterate) on a reduced turn.
        let compact = || {
            let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::ON, || spot("Kh 9h 5d 2d", false, true));
            g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        };
        last_iterate_stops("reduced Kh 9h 5d 2d compact", &compact);
        all_kernels("full flop 7c 7d 7h", &|| spot("7c 7d 7h", false, false), 40, Bar::F32, &[]);
    }
}
