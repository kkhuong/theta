//! The CubeCL kernel's whole-solve tests (split from gpu_cubecl.rs, 2026-12-21): f32, compact, 16-bit and exact
//! bunching against the CPU kernel, and the bits against native Metal.

use super::*;

/// The CPU kernel's bars (those of the retired WGSL kernel's test): exploitability and EVs within 0.2 % of the pot,
/// every average strategy entry within 0.01 on rivers (`strict`), else the reach-weighted mean gap under 6e-3.
fn compare<R: Runtime<Device: Default>>(make: &dyn Fn() -> Game, units: Option<usize>, strict: bool, what: &str) {
    let mut cpu = make();
    for _ in 0..60 {
        cpu.iterate();
    }
    let g = run::<R>(make, units, 60).unwrap();
    let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
    let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
    let tol = 2e-3 * cpu.cfg.pot;
    let (mut x, mut y) = (vec![], vec![]);
    averages(&cpu.root, &mut x);
    averages(&g.root, &mut y);
    let worst = x.iter().zip(&y).map(|(p, q)| (p.0 - q.0).abs()).fold(0.0f32, f32::max);
    let w: f64 = x.iter().map(|p| p.1 as f64).sum();
    let mean = x.iter().zip(&y).map(|(p, q)| ((p.0 - q.0).abs() * p.1) as f64).sum::<f64>() / w;
    eprintln!("{what}: exploitability {ec:.6} vs {eg:.6}, OOP EV {:.6} vs {:.6}, strategy gap largest {worst:.2e} mean {mean:.2e}", vc[0], vg[0]);
    assert!((ec - eg).abs() < tol, "{what}: exploitability {ec} vs {eg}");
    assert!((vc[0] - vg[0]).abs() < tol && (vc[1] - vg[1]).abs() < tol, "{what}: {vc:?} vs {vg:?}");
    if strict {
        assert!(worst < 1e-2, "{what}: strategy gap {worst}");
    } else {
        assert!(mean < 6e-3, "{what}: mean strategy gap {mean}");
    }
}

fn suite<R: Runtime<Device: Default>>() {
    if !gpu_or_skip::<R>() {
        return;
    }
    // THETA_GPU_TEST_SPOTS=small: the smallest river only.
    if theta_runtime::environment::GPU_TEST_SPOTS.get() == Some(theta_runtime::environment::TestSpots::Small) {
        compare::<R>(&|| game("Ks 7d 2c 5h 9s", &[50.0], 2, false), Some(1), true, "small river units 1");
        return;
    }
    for (board, bets, cap) in [("Ks 7d 2c 5h 9s", vec![50.0], 2u32), ("Qh Jd 4c 4s 9h", vec![33.0, 75.0, 150.0], 3)] {
        let make = || game(board, &bets, cap, false);
        for units in [1, 4, 48] {
            compare::<R>(&make, Some(units), true, &format!("{board} units {units}"));
        }
    }
    compare::<R>(&|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true), None, true, "wide river");
    for units in [1, 6, 48] {
        compare::<R>(&|| game("Ks 7d 2c 5h", &[50.0], 2, false), Some(units), false, &format!("turn units {units}"));
    }
    // The race detector: every cut and every repeat gives the same bits.
    let mut first: Option<Vec<u32>> = None;
    for units in [1, 4, 48] {
        for _ in 0..2 {
            let g = run::<R>(&|| game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false), Some(units), 40).unwrap();
            let mut b = vec![];
            bits(&g.root, &mut b);
            match &first {
                None => first = Some(b),
                Some(f) => assert!(f == &b, "units {units} gave other bits"),
            }
        }
    }
    // low_memory (DCFR+ last iterate, no sums): regrets stay >= 0 and finite, the answers near the CPU's.
    use crate::kernel::{CfrVariant, KernelOptions};
    let make = || {
        let mut g = crate::tree::build_without_sums(|| game("Ks 7d 2c 5h 9s", &[50.0], 2, false));
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        g
    };
    let mut cpu = make();
    for _ in 0..200 {
        cpu.iterate();
    }
    let g = run::<R>(&make, None, 200).unwrap();
    let (ec, eg) = (cpu.exploitability_per_player().iter().sum::<f64>(), g.exploitability_per_player().iter().sum::<f64>());
    eprintln!("low_memory river: exploitability {ec:.5} vs {eg:.5}");
    assert!((ec - eg).abs() <= 0.25 * ec + 0.02, "low_memory: exploitability {ec} vs {eg}");
}

/// How two runs' result words differ (a bit-equality failure's message): how many, and the largest relative difference.
fn bit_diff(x: &[u32], y: &[u32]) -> String {
    let n = x.iter().zip(y).filter(|(p, q)| p != q).count();
    let rel = x.iter().zip(y).map(|(p, q)| {
        let (p, q) = (f32::from_bits(*p) as f64, f32::from_bits(*q) as f64);
        (p - q).abs() / p.abs().max(q.abs()).max(1e-30)
    }).fold(0.0f64, f64::max);
    format!("{n} of {} words differ, relative {rel:.2e}", x.len())
}

/// The cut (one walk over 256 units at most, or tiers of any size) and the walk without recursion change no bit: every
/// storage, reduced trees, locks, rake, tournament payouts, on a river and a turn; `bunched`: the games with exact and marginal
/// bunching, a test of their own (together they took 15 minutes on CI's Windows runner, half each).
#[cfg_attr(target_os = "macos", allow(dead_code))] // (a Mac build without `gpu-cubecl-metal` or CUDA)
fn cut_and_flat_keep_the_bits<R: Runtime<Device: Default>>(bunched: bool) {
    use crate::tree::CompactLevers;
    if !gpu_or_skip::<R>() {
        return;
    }
    let locked = |board: &str| {
        let mut g = game(board, &[50.0], 2, false);
        let (p, mut st) = g.strategy_at("r:0").unwrap();
        let n = g.t.hands[p].len();
        st.iter_mut().enumerate().for_each(|(i, x)| *x = 1.0 + ((i / n + i % n) % 3) as f32);
        let mask: Vec<bool> = (0..n).map(|h| h % 4 != 0).collect();
        g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
        g
    };
    let mut makes: Vec<(String, Box<dyn Fn() -> Game>)> = vec![];
    for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
        makes.push((format!("{board} f32"), Box::new(move || game(board, &[33.0, 75.0], 2, false))));
        makes.push((format!("{board} low_memory"), Box::new(move || li_game_with(board, false, CompactLevers::OFF, 1.0))));
        makes.push((format!("{board} compact"), Box::new(move || li_game_with(board, true, CompactLevers { trim: true, share: false }, 1.0))));
        makes.push((format!("{board} 16-bit"), Box::new(move || game16(board, 1.0))));
        makes.push((format!("{board} locked"), Box::new(move || locked(board))));
    }
    makes.push(("raked turn".into(), Box::new(|| {
        let mut g = game("Ks 7d 2c 5h", &[50.0], 2, false);
        (g.rake_fraction, g.rake_cap) = (0.05, 4.0);
        g
    })));
    makes.push(("tournament payouts, turn".into(), Box::new(|| {
        let mut g = game("Ks 7d 2c 5h", &[50.0], 2, false);
        g.set_icm([250.0, 250.0], &[180.0], &[50.0, 30.0, 20.0]).unwrap();
        g
    })));
    makes.push(("reduced turn".into(), Box::new(|| plan_bounds::iso("Kh 9h 5d 2d", false))));
    makes.push(("dead-card rivers, turn".into(), Box::new(|| crate::gpu_dead_rivers_tests::dead_game("Ks 7d 2c 4h", false, true))));
    makes.push(("dead-card rivers, flop, low_memory".into(), Box::new(|| crate::gpu_dead_rivers_tests::dead_game("Ks 7d 2c", true, true))));
    // The averages weighted by t^3 and t^4 (t^4 is the default on turns since 2026-12-24); with 16-bit rows; with locks and
    // dead-card rivers together.
    let weigh = |mut g: Game, v: crate::kernel::CfrVariant| {
        g.set_kernel_options(crate::kernel::KernelOptions { variant: v, ..Default::default() });
        g
    };
    use crate::kernel::CfrVariant::{DcfrG3, DcfrG4};
    makes.push(("turn, t^3".into(), Box::new(move || weigh(game("Ks 7d 2c 5h", &[33.0, 75.0], 2, false), DcfrG3))));
    makes.push(("turn, t^4".into(), Box::new(move || weigh(game("Ks 7d 2c 5h", &[33.0, 75.0], 2, false), DcfrG4))));
    makes.push(("turn, t^4, 16-bit".into(), Box::new(move || weigh(game16("Ks 7d 2c 5h", 1.0), DcfrG4))));
    makes.push(("dead-card rivers, turn, locked, t^4".into(), Box::new(move || {
        let mut g = crate::gpu_dead_rivers_tests::dead_game("Ks 7d 2c 4h", false, true);
        let (_, mut st) = g.strategy_at("r:0").unwrap();
        st.iter_mut().enumerate().for_each(|(i, x)| *x = 1.0 + (i % 3) as f32);
        g.lock_strategy("r:0", &st, None).unwrap();
        weigh(g, DcfrG4)
    })));
    // The default bunching with what it meets on an ordinary turn: dead-card rivers, a nodelock and t^4 averages.
    makes.push(("marginal bunching, dead-card rivers, turn, locked, t^4".into(), Box::new(move || {
        let mut g = crate::gpu_dead_rivers_tests::dead_game("Ks 7d 2c 4h", false, true);
        g.set_bunching(&crate::bunching_spots::weights("Ks 7d 2c 4h", 3)).unwrap();
        let (_, mut st) = g.strategy_at("r:0").unwrap();
        st.iter_mut().enumerate().for_each(|(i, x)| *x = 1.0 + (i % 3) as f32);
        g.lock_strategy("r:0", &st, None).unwrap();
        weigh(g, DcfrG4)
    })));
    makes.push(("bunched river".into(), Box::new(|| plan_bounds::bunched("Ks 7d 2c 5h 9s", false))));
    // Marginal bunching, the default wherever the folds are known: every storage, a reduced turn, ICM, a nodelock.
    for s in crate::bunching_spots::spots(false) {
        makes.push((format!("marginal bunching, {}", s.name), Box::new(move || s.make(true))));
    }
    makes.retain(|m| m.0.contains("bunch") == bunched);
    if crate::gpu_check::small_spots() {
        makes.retain(|m| m.0 == "bunched river" || m.0.starts_with("Ks 7d 2c 5h 9s"));
        makes.truncate(2);
    }
    assert!(!makes.is_empty());
    for (what, make) in &makes {
        let run = |units: Option<usize>, tier: Option<(usize, usize)>, flat: bool| {
            let mut g = make();
            let v = Variant { tier, flat: Some(flat), ..Default::default() };
            let marginal = g.bunching().is_some_and(|b| b.method == crate::bunching::BunchingMethod::Marginal);
            let mut s = CubeclSolver::with_variant(client::<R>(), &mut g, units, v).unwrap();
            assert!(s.shape().flat == flat && s.shape().mq == marginal && !(s.shape().mq && s.shape().bx), "{what}");
            // The marginal weights keep the split sums (only exact bunching's terminals have none).
            assert!(!marginal || s.split_sums() || !s.sums_note().unwrap_or("").contains("bunching"), "{what}: {:?}", s.sums_note());
            // Two steps: the value rows and marks are used again.
            s.iterate(4).unwrap();
            s.iterate(3).unwrap();
            let cut = s.cut().clone();
            s.finish(&mut g).unwrap();
            let mut b = vec![];
            bits_c(&g.root, &mut b);
            (b, cut)
        };
        let (want, one) = run(Some(8), None, false);
        assert!(one.walks.len() <= 1 && want.iter().any(|&x| x != 0), "{what}");
        for (units, tier, flat) in [(Some(8), None, true), (None, None, false), (None, None, true), (None, Some((1, 2)), true), (None, Some((3, 4)), false), (None, Some((usize::MAX, 1)), true)] {
            let (got, cut) = run(units, tier, flat);
            if tier == Some((1, 2)) {
                assert!(cut.walks.len() > 1, "{what}: {cut:?} has no tiers, the case tests nothing");
            }
            assert!(want == got, "{what}, units {units:?} tier {tier:?} flat {flat} ({cut:?}): {}", bit_diff(&want, &got));
        }
        eprintln!("{what}: {} words the same", want.len());
    }
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_cut_and_flat_keep_the_bits() {
    cut_and_flat_keep_the_bits::<cubecl::wgpu::WgpuRuntime>(false);
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_cut_and_flat_keep_the_bits_with_bunching() {
    cut_and_flat_keep_the_bits::<cubecl::wgpu::WgpuRuntime>(true);
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
fn gpu_cubecl_cuda_cut_and_flat_keep_the_bits() {
    cut_and_flat_keep_the_bits::<cubecl::cuda::CudaRuntime>(false);
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
fn gpu_cubecl_cuda_cut_and_flat_keep_the_bits_with_bunching() {
    cut_and_flat_keep_the_bits::<cubecl::cuda::CudaRuntime>(true);
}

/// The caching (node records, coefficients, layouts) changes no bit, with and without the plane sweep, at the
/// device's workgroup memory and at smaller devices' (mixed cached and uncached units, one set of sweep rows), and
/// garbage in workgroup memory changes nothing either. On a Mac with the native kernel
/// built, the plane sweep with the cache gives the native Metal kernel's bits (river, wide river, turn; f32 and
/// low_memory).
fn cache_bits<R: Runtime<Device: Default>>(native: bool) {
    let _ = native; // read only where the native Metal kernel is built
    if !gpu_or_skip::<R>() {
        return;
    }
    use crate::kernel::{CfrVariant, KernelOptions};
    let li = |g: Game| {
        let mut g = crate::tree::build_without_sums(|| g);
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        g
    };
    let mut makes: Vec<(&str, Box<dyn Fn() -> Game>)> = vec![
        ("river", Box::new(|| game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false))),
        ("wide river", Box::new(|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true))),
        ("turn", Box::new(|| game("Ks 7d 2c 5h", &[50.0], 2, false))),
        ("river li", Box::new(move || li(game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false)))),
    ];
    // `THETA_GPU_TEST_SPOTS=small`: rivers only.
    makes.retain(|m| m.0 != "turn" || !crate::gpu_check::small_spots());
    let run = |make: &dyn Fn() -> Game, v: Variant| -> Option<(Shape, Vec<u32>, f64)> {
        let mut g = make();
        let mut s = CubeclSolver::with_variant(client::<R>(), &mut g, None, v).ok()?;
        let shape = s.shape();
        s.iterate(20).unwrap();
        s.finish(&mut g).unwrap();
        let mut b = vec![];
        bits(&g.root, &mut b);
        Some((shape, b, g.exploitability_per_player().iter().sum::<f64>()))
    };
    // How two runs differ: a few ulps (the compiler fused differently) or wrong values.
    let props = client::<R>().properties().hardware.clone();
    eprintln!("device: {} bytes of workgroup memory, {} threads per cube, planes {}-{}", props.max_shared_memory_size, props.max_units_per_cube, props.plane_size_min, props.plane_size_max);
    let mut bad: Vec<String> = vec![];
    for (what, make) in &makes {
        let mut out: Vec<Vec<u32>> = vec![];
        // The device's own limit, then smaller devices' shapes (fewer cached records, units that do not fit beside
        // units that do, one set of sweep rows).
        for limit in [None, Some(24576usize), Some(20480), Some(16384), Some(12288)] {
            for plane in [false, true] {
                let Some((s0, b0, e0)) = run(&**make, Variant { plane: Some(plane), cache: Some(false), wg_limit: limit, ..Default::default() }) else { continue };
                let Some((s1, b1, e1)) = run(&**make, Variant { plane: Some(plane), cache: Some(true), wg_limit: limit, ..Default::default() }) else { continue };
                assert!(s0.ncap == 0 && s1.ncap > 0, "{what}");
                eprintln!("{what} limit {limit:?} plane {plane}: nb {}/{} ncap {} wrows {}/{} exploitability {e0:.6}/{e1:.6}", s0.nb, s1.nb, s1.ncap, s0.wrows, s1.wrows);
                if limit.is_none() {
                    // The kernel reads no workgroup memory it did not write first.
                    for (cache, b) in [(false, &b0), (true, &b1)] {
                        let p = run(&**make, Variant { plane: Some(plane), cache: Some(cache), wg_limit: None, poison: true, ..Default::default() }).unwrap().1;
                        if &p != b {
                            bad.push(format!("{what}: garbage in workgroup memory changed the bits (plane {plane}, cache {cache}): {}", bit_diff(b, &p)));
                        }
                    }
                    out.push(b0.clone());
                    out.push(b1.clone());
                } else if b0 != out[if plane { 2 } else { 0 }] {
                    bad.push(format!("{what}: {limit:?} bytes of workgroup memory changed the bits (plane {plane}): {}", bit_diff(&out[if plane { 2 } else { 0 }], &b0)));
                }
                if b0 != b1 {
                    let again = run(&**make, Variant { plane: Some(plane), cache: Some(true), wg_limit: limit, ..Default::default() }).unwrap().1;
                    bad.push(format!("{what}: the cache changed the bits (limit {limit:?}, plane {plane}): {}; cached again: {}", bit_diff(&b0, &b1), bit_diff(&b1, &again)));
                }
            }
        }
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        if native {
            let mut g = make();
            let mut m = crate::gpu_subtree::SubtreeSolver::with_options(&mut g, false, None).unwrap();
            // The same bits only from the same sums: a range the split sums fit on Metal (32 KB) but not beside
            // CubeCL's rows keeps f32 there (theta-gpu-df).
            let cube_split = CubeclSolver::with_variant(client::<R>(), &mut make(), None, Variant { plane: Some(true), cache: Some(true), ..Default::default() }).map(|s| s.sums_note().is_none()).unwrap_or(false);
            if m.split_sums() != cube_split {
                eprintln!("{what}: native Metal split sums {}, CubeCL {cube_split}: bits not compared", m.split_sums());
                continue;
            }
            m.iterate(20).unwrap();
            m.finish(&mut g);
            let mut b = vec![];
            bits(&g.root, &mut b);
            let same = b.iter().zip(&out[3]).filter(|(p, q)| p == q).count();
            eprintln!("{what}: CubeCL plane+cache vs native Metal: {same} of {} identical", b.len());
            assert!(b == out[3], "{what}: not the native Metal kernel's bits");
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_cache_keeps_the_bits() {
    cache_bits::<cubecl::metal::MetalRuntime>(true);
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_cache_keeps_the_bits() {
    cache_bits::<cubecl::wgpu::WgpuRuntime>(false);
}

/// The CubeCL kernel on CubeCL's wgpu runtime (Linux, Windows: SPIR-V on Vulkan).
#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_matches_the_cpu_kernel() {
    suite::<cubecl::wgpu::WgpuRuntime>();
}

/// The same on CubeCL's native Metal runtime.
#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_matches_the_cpu_kernel() {
    suite::<cubecl::metal::MetalRuntime>();
}

/// The same on CubeCL's CUDA runtime.
#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_matches_the_cpu_kernel() {
    suite::<cubecl::cuda::CudaRuntime>();
}

/// The compact storage on CubeCL tracks the CPU kernel with the native Metal subtree kernel's bars
/// (`gpu_subtree::tests::subtree_compact_matches_the_cpu_kernel`): exploitability, EVs within the epsilon-equilibrium
/// bound, action frequencies against the CPU's own rounding noise; river and turn, every set of compact levers
/// (trimmed rows read in place through `lt8`, shared rivers built for good), read back between chunks. Then the
/// race detector: every cut and repeat gives the same bits (the encoder's byte writes through u32 words).
fn compact_suite<R: Runtime<Device: Default>>() {
    if !gpu_or_skip::<R>() {
        return;
    }
    const ITERS: u32 = 200;
    let small = theta_runtime::environment::GPU_TEST_SPOTS.get() == Some(theta_runtime::environment::TestSpots::Small);
    let boards: &[&str] = if small { &["Ks 7d 2c 5h 9s"] } else { &["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] };
    let levers_all: &[crate::tree::CompactLevers] = if small { &[crate::tree::CompactLevers::ON] } else { &crate::tree::CompactLevers::ALL };
    for &board in boards {
        let mut other = li_game_with(board, true, crate::tree::CompactLevers::ON, 1.0 + 1.0 / (1u32 << 20) as f32);
        for _ in 0..ITERS {
            other.iterate();
        }
        for &levers in levers_all {
            let (mut cpu, mut g) = (li_game_with(board, true, levers, 1.0), li_game_with(board, true, levers, 1.0));
            for _ in 0..ITERS {
                cpu.iterate();
            }
            let mut s = CubeclSolver::new(client::<R>(), &mut g).unwrap();
            assert!(s.is_last_iterate() && s.shape().r8, "{board}");
            s.iterate(ITERS / 2).unwrap();
            s.sync_strategy_sums(&mut g).unwrap();
            assert!(g.exploitability_fast().0.is_finite());
            s.iterate(ITERS / 2).unwrap();
            s.finish(&mut g).unwrap();
            assert_eq!(g.iteration, ITERS);
            let (rg, rows8) = regrets_of(&g);
            assert!(rows8 > 0 && rg.iter().all(|&x| x >= 0.0 && x.is_finite()), "{board}: 8-bit rows {rows8}");
            let ((eo, _), (ec, vc), (eg, vg)) = (answer(&other), answer(&cpu), answer(&g));
            let (ref_gap, gap) = (strategy_gap(&cpu, &other), strategy_gap(&cpu, &g));
            eprintln!(
                "{board} {levers:?}: compact exploitability CPU {ec:.5}, other rounding {eo:.5}, CubeCL {eg:.5}; EV OOP {:.5} / {:.5}; \
                 action frequencies CPU-vs-other {ref_gap:.3} points, CubeCL-vs-CPU {gap:.3}",
                vc[0], vg[0]
            );
            assert!((ec - eg).abs() <= 2.0 * (ec - eo).abs() + 0.25 * ec + 0.02, "{board}: exploitability {ec} vs {eg} (other rounding {eo})");
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?} (exploitability {ec} + {eg})");
            }
            assert!(gap <= 2.0 * ref_gap + 1.0, "{board}: action frequencies differ by {gap} points (other rounding {ref_gap})");
        }
    }
    for (board, iters) in [("Ks 7d 2c 5h 9s", 40u32), ("Ks 7d 2c 5h", 8)] {
        if small && board.len() < 14 {
            continue;
        }
        let mut first: Option<Vec<u32>> = None;
        for units in [1, 4, 48] {
            for _ in 0..2 {
                let mut g = li_game_with(board, true, crate::tree::CompactLevers::ON, 1.0);
                let mut s = CubeclSolver::with_options(client::<R>(), &mut g, Some(units)).unwrap();
                s.iterate(iters).unwrap();
                s.finish(&mut g).unwrap();
                let mut b = vec![];
                bits_c(&g.root, &mut b);
                assert!(b.iter().any(|&x| x != 0));
                match &first {
                    None => first = Some(b),
                    Some(f) => assert!(f == &b, "{board}: units {units} gave other bits"),
                }
            }
        }
    }
}

/// [`crate::gpu_step_check::steps_agree`] with CubeCL's kernel on runtime `R`.
fn steps_agree<R: Runtime<Device: Default>>(name: &str, game: impl Fn() -> Game, at: &[u32], bar: f32) -> usize {
    let step = |g: &mut Game| {
        let mut s = CubeclSolver::new(client::<R>(), g).unwrap();
        s.iterate(1).unwrap();
        s.finish(g).unwrap();
    };
    crate::gpu_step_check::steps_agree(name, game, step, at, bar)
}

/// Exact bunching on CubeCL agrees with the CPU kernel (the breadth-first Metal kernel's bars,
/// `gpu::tests::gpu_matches_the_cpu_kernel_with_exact_bunching`): exploitability, values and per-hand EVs at the
/// root; river and turn, DCFR with sums and low_memory; one iteration from the CPU's own states, row by row
/// (`steps_agree`); every cut gives the same bits.
fn bunching_suite<R: Runtime<Device: Default>>() {
    use crate::bunching::{Bunching, BunchingMethod};
    if !gpu_or_skip::<R>() {
        return;
    }
    let small = theta_runtime::environment::GPU_TEST_SPOTS.get() == Some(theta_runtime::environment::TestSpots::Small);
    let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo"].iter().map(|r| Range::parse(r).unwrap()).collect();
    let boards: &[&str] = if small { &["Ks 7d 2c 5h 9s"] } else { &["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] };
    for &board in boards {
        let b = Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap();
        for li in [false, true] {
            let game = || {
                let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
                for p in 0..2 {
                    for st in 0..3 {
                        cfg.sizes[p][st].bet = vec![50.0];
                        cfg.sizes[p][st].raise = vec![100.0];
                        cfg.sizes[p][st].allin = true;
                    }
                }
                let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
                let mut g = if li {
                    let mut g = crate::tree::build_without_sums(|| Game::new(cfg.clone(), [&r, &r]).unwrap());
                    g.set_kernel_options(LI);
                    g
                } else {
                    Game::new(cfg.clone(), [&r, &r]).unwrap()
                };
                g.set_bunching(&b).unwrap();
                g
            };
            // Row by row from one state: at most 1.6e-6 of the largest regret apart on software Vulkan (2026-12-24).
            let at = [0, 1, 2, 4, 9, 39];
            let n = steps_agree::<R>(&format!("bunching {board} li {li}"), game, &at, 1e-5);
            assert!(n * 2 > at.len(), "{board} li {li}: the second player compared at {n} of {} states only", at.len());
            // What a solver carries from one iteration to the next (the count, the discounts, its rows): five iterations of one
            // solver are five solvers of one iteration each, bit for bit, so agreement step by step is agreement of the path.
            let path = |steps: &[u32]| {
                let mut g = game();
                for &n in steps {
                    let mut s = CubeclSolver::new(client::<R>(), &mut g).unwrap();
                    s.iterate(n).unwrap();
                    s.finish(&mut g).unwrap();
                }
                let mut b = vec![];
                bits(&g.root, &mut b);
                b
            };
            let (whole, steps) = (path(&[5]), path(&[1; 5]));
            assert!(whole == steps, "{board} li {li}: five iterations at once are not five of one: {}", bit_diff(&whole, &steps));
            // Then whole solves. The turn's last iterate has exact ties that rounding decides: which path it takes is no
            // error (at 80 iterations the CPU alone ends anywhere from 0.24 to 0.88 when its input moves by f32 steps, at
            // 320 from 0.04 to 0.07; results/cuda_bunching_2026-12-24), so it is compared where it has converged.
            let late = li && board.len() < 14;
            let iters = if late { 320 } else { 80 };
            let (mut cpu, mut g) = (game(), game());
            for _ in 0..iters {
                cpu.iterate();
            }
            let mut s = CubeclSolver::new(client::<R>(), &mut g).unwrap();
            assert!(s.shape().bx);
            s.iterate(iters).unwrap();
            s.finish(&mut g).unwrap();
            let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
            let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
            eprintln!("bunching {board} li {li}: exploitability {ec:.5} vs {eg:.5}, OOP EV {:.5} vs {:.5}", vc[0], vg[0]);
            let tol = 2e-3 * cpu.cfg.pot + 0.1 * ec;
            assert!(!late || (ec < 0.12 && eg < 0.12), "{board}: not converged: {ec} and {eg}");
            assert!((ec - eg).abs() < tol, "{board}: exploitability {ec} vs {eg}");
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() < tol, "{board}: values {vc:?} vs {vg:?}");
                let (hc, wc) = cpu.node_hand_evs("r:0", p).unwrap();
                let (hg, _) = g.node_hand_evs("r:0", p).unwrap();
                let hand_tol = 0.5 + ec;
                let gap = (0..hc.len()).filter(|&h| wc[h] > 0.0 && hc[h].is_finite()).map(|h| (hc[h] - hg[h]).abs()).fold(0.0, f64::max);
                eprintln!("  player {p}: largest hand EV gap {gap:.2e} (bar {hand_tol:.2e})");
                for h in 0..hc.len() {
                    if wc[h] > 0.0 && hc[h].is_finite() {
                        assert!((hc[h] - hg[h]).abs() < hand_tol, "{board} player {p} hand {h}: {} vs {}", hc[h], hg[h]);
                    }
                }
            }
            // Every cut: the same bits.
            let mut first: Option<Vec<u32>> = None;
            for units in [1, 6, 48] {
                let mut g = game();
                let mut s = CubeclSolver::with_options(client::<R>(), &mut g, Some(units)).unwrap();
                s.iterate(20).unwrap();
                s.finish(&mut g).unwrap();
                let mut b = vec![];
                bits(&g.root, &mut b);
                match &first {
                    None => first = Some(b),
                    Some(f) => assert!(f == &b, "bunching {board} li {li}: units {units} gave other bits: {}", bit_diff(f, &b)),
                }
            }
        }
    }
}

/// Every (decision, hand) of two solves of one tree in pre-order: how far the strategies regret matching gives are apart, and
/// a line with the regrets of both.
#[cfg_attr(target_os = "macos", allow(dead_code))] // (a Mac build without `gpu-cubecl-metal` or CUDA)
fn parted(g: &Game, x: &Node, y: &Node, path: String, out: &mut Vec<(f32, String)>) {
    match (x, y) {
        (Node::Action(a), Node::Action(b)) => {
            let (na, n) = (a.actions.len(), g.t.hands[a.player].len());
            for h in 0..n {
                let row = |r: &[f32]| (0..na).map(|k| r[k * n + h]).collect::<Vec<f32>>();
                let play = |r: &[f32]| {
                    let s: f32 = r.iter().map(|v| v.max(0.0)).sum();
                    r.iter().map(|v| if s > 0.0 { v.max(0.0) / s } else { 1.0 / na as f32 }).collect::<Vec<f32>>()
                };
                let (ra, rb) = (row(&a.regrets), row(&b.regrets));
                let far = play(&ra).iter().zip(play(&rb)).map(|(p, q)| (p - q).abs()).fold(0.0, f32::max);
                let cards = g.t.hands[a.player][h];
                out.push((far, format!("{path} player {} hand {cards:?} {:?}: cpu {ra:?} gpu {rb:?}", a.player, a.actions)));
            }
            for (k, (c, d)) in a.children.iter().zip(&b.children).enumerate() {
                parted(g, c, d, format!("{path}:{k}"), out);
            }
        }
        (Node::Chance(a), Node::Chance(b)) => {
            for (k, (c, d)) in a.children().iter().zip(b.children().iter()).enumerate() {
                parted(g, c, d, format!("{path}:c{k}"), out);
            }
        }
        _ => {}
    }
}

/// The (decision, hand) rows where an action's regret is above zero in one solve and not in the other.
#[cfg_attr(target_os = "macos", allow(dead_code))] // (a Mac build without `gpu-cubecl-metal` or CUDA)
fn seeds_of(g: &Game, x: &Node, y: &Node, path: String, out: &mut Vec<String>) {
    match (x, y) {
        (Node::Action(a), Node::Action(b)) => {
            let (na, n) = (a.actions.len(), g.t.hands[a.player].len());
            for h in 0..n {
                let row = |r: &[f32]| (0..na).map(|k| r[k * n + h]).collect::<Vec<f32>>();
                let (ra, rb) = (row(&a.regrets), row(&b.regrets));
                if ra.iter().zip(&rb).any(|(p, q)| (*p > 0.0) != (*q > 0.0)) {
                    out.push(format!("{path} player {} hand {:?} {:?}: cpu {ra:?} gpu {rb:?}", a.player, g.t.hands[a.player][h], a.actions));
                }
            }
            for (k, (c, d)) in a.children.iter().zip(&b.children).enumerate() {
                seeds_of(g, c, d, format!("{path}:{k}"), out);
            }
        }
        (Node::Chance(a), Node::Chance(b)) => {
            for (k, (c, d)) in a.children().iter().zip(b.children().iter()).enumerate() {
                seeds_of(g, c, d, format!("{path}:c{k}"), out);
            }
        }
        _ => {}
    }
}

/// The averaging weight (t^2, t^3, t^4) in both walks: from the CPU's own state after some iterations, one more on each side gives
/// the CPU's strategy sums, on a turn. A walk that kept another weight's factor would miss them by far more than the bar.
fn averaging_suite<R: Runtime<Device: Default>>() {
    use crate::kernel::{CfrVariant, KernelOptions};
    if !gpu_or_skip::<R>() {
        return;
    }
    // `THETA_GPU_TEST_SPOTS=small`: rivers only.
    let board = if crate::gpu_check::small_spots() { "Ks 7d 2c 5h 9s" } else { "Ks 7d 2c 5h" };
    let make = |variant: CfrVariant, at: u32| {
        let mut g = game(board, &[50.0], 2, false);
        g.set_kernel_options(KernelOptions { variant, ..Default::default() });
        (0..at).for_each(|_| g.iterate());
        g
    };
    let sums = |g: &Game| {
        let (mut st, mut v) = (vec![&g.root], vec![]);
        while let Some(n) = st.pop() {
            match n {
                Node::Action(a) => {
                    v.extend_from_slice(&a.strat_sum);
                    st.extend(a.children.iter());
                }
                Node::Chance(c) => st.extend(c.children().iter()),
                _ => {}
            }
        }
        v
    };
    let apart = |a: &[f32], b: &[f32]| a.iter().zip(b).fold(0.0f32, |m, (x, y)| m.max((x - y).abs())) / a.iter().fold(0.0f32, |m, x| m.max(*x));
    for variant in [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4] {
        for at in [1, 4, 12] {
            let want = sums(&make(variant, at + 1));
            for flat in [false, true] {
                let mut g = make(variant, at);
                let mut s = CubeclSolver::with_variant(client::<R>(), &mut g, None, Variant { flat: Some(flat), ..Default::default() }).unwrap();
                s.iterate(1).unwrap();
                s.finish(&mut g).unwrap();
                let gap = apart(&want, &sums(&g));
                eprintln!("{} after {at}, flat {flat}: sums {gap:.1e} apart", variant.name());
                assert!(gap < 1e-5, "{} after {at}, flat {flat}: {gap}", variant.name());
            }
        }
    }
    // The bar tells the weights apart.
    let (two, four) = (sums(&make(CfrVariant::Dcfr, 13)), sums(&make(CfrVariant::DcfrG4, 13)));
    assert!(apart(&two, &four) > 1e-2, "t^2 and t^4 look the same here");
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_averaging_matches_the_cpu() {
    averaging_suite::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_averaging_matches_the_cpu() {
    averaging_suite::<cubecl::metal::MetalRuntime>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_averaging_matches_the_cpu() {
    averaging_suite::<cubecl::cuda::CudaRuntime>();
}

/// Diagnostic, not a check: the bunching suite's spot iteration by iteration, exploitability (the CPU's best response) of
/// the CPU, of the CPU with rounding-sized nudges, and of CubeCL. `BUN=0`: without bunching. `BOARD`, `NUDGES` (12), `AT`.
#[cfg_attr(target_os = "macos", allow(dead_code))] // (a Mac build without `gpu-cubecl-metal` or CUDA)
fn bunching_trace<R: Runtime<Device: Default>>() {
    use crate::bunching::{Bunching, BunchingMethod};
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.to_string());
    let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo"].iter().map(|r| Range::parse(r).unwrap()).collect();
    let board = env("BOARD", "Ks 7d 2c 5h");
    let at: Vec<u32> = env("AT", "1,2,3,4,5,6,7,8,9,10,12,15,20,40,80,160,320,640").split(',').map(|x| x.parse().unwrap()).collect();
    let nudges: u32 = env("NUDGES", "12").parse().unwrap();
    let from: u32 = env("FROM", "0").parse().unwrap();
    let method = match env("BUN", "exact").as_str() {
        "0" => None,
        "marginal" => Some(BunchingMethod::Marginal),
        "separable" => Some(BunchingMethod::Separable),
        _ => Some(BunchingMethod::Exact),
    };
    let b = method.map(|m| Bunching::new(&folds, &parse_board(&board).unwrap(), m).unwrap());
    for storage in env("STORAGES", "li,f32,compact").split(',') {
        // nudge k: 0 none; odd: every (k+1)/2 + 1-th weight one f32 step up; even: the pot times 1 + k 2^-22.
        let game = |k: u32| {
            let pot = 100.0 * if k.is_multiple_of(2) { 1.0 + k as f64 / (1u64 << 22) as f64 } else { 1.0 };
            let mut cfg = TreeConfig { board: parse_board(&board).unwrap(), pot, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![50.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
            let build = || Game::new(cfg.clone(), [&r, &r]).unwrap();
            let mut g = match storage {
                "li" => crate::tree::build_without_sums(build),
                "compact" => crate::tree::build_compact(build),
                _ => build(),
            };
            if storage != "f32" {
                g.set_kernel_options(LI);
            }
            if let Some(b) = &b {
                g.set_bunching(b).unwrap();
            }
            // Nudges 1000 and up: each weight 0 to 3 f32 steps up, by a hash of its hand and the nudge.
            if k >= 1000 {
                for (i, w) in g.t.weights.iter_mut().flat_map(|w| w.iter_mut()).enumerate() {
                    let z = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_mul(k as u64 | 1);
                    *w = f32::from_bits(w.to_bits() + (z >> 62) as u32);
                }
            } else if k % 2 == 1 {
                for w in g.t.weights.iter_mut().flat_map(|w| w.iter_mut().step_by((k as usize).div_ceil(2) + 1)) {
                    *w = f32::from_bits(w.to_bits() + 1);
                }
            }
            g
        };
        let cpu: Vec<Vec<f64>> = (0..=nudges)
            .map(|k| if k == 0 { 0 } else { k + from })
            .map(|k| {
                let mut g = game(k);
                let mut t = 0;
                at.iter()
                    .map(|&n| {
                        while t < n {
                            g.iterate();
                            t += 1;
                        }
                        g.exploitability_fast().0
                    })
                    .collect()
            })
            .collect();
        let gpu: Vec<f64> = if method.is_some_and(|m| m != BunchingMethod::Exact) {
            vec![f64::NAN; at.len()]
        } else {
            at.iter()
                .map(|&n| {
                    let mut g = game(0);
                    let mut s = CubeclSolver::new(client::<R>(), &mut g).unwrap();
                    s.iterate(n).unwrap();
                    s.finish(&mut g).unwrap();
                    if storage != "compact" && std::env::var("DUMP").is_ok() {
                        let mut c = game(0);
                        (0..n).for_each(|_| c.iterate());
                        let mut out = vec![];
                        parted(&c, &c.root, &g.root, "r".into(), &mut out);
                        let far = out.iter().filter(|x| x.0 > 0.01).count();
                        eprintln!("DUMP {storage} it {n}: {far} of {} (decision, hand) rows play an action 1 % apart or more", out.len());
                        // Where it starts: an action one side never plays and the other plays with a rounding-sized regret.
                        let mut seeds = vec![];
                        seeds_of(&c, &c.root, &g.root, "r".into(), &mut seeds);
                        eprintln!("  {} rows with an action played on one side only; the first:", seeds.len());
                        seeds.iter().take(6).for_each(|x| eprintln!("  seed {x}"));
                        out.iter().filter(|x| x.0 > 0.01).take(12).for_each(|x| eprintln!("  {}", x.1));
                    }
                    g.exploitability_fast().0
                })
                .collect()
        };
        if std::env::var("ALL").is_ok() {
            for (i, n) in at.iter().enumerate() {
                let mut v: Vec<String> = cpu.iter().map(|c| format!("{:.2}", c[i])).collect();
                v.sort();
                let mut out: Vec<(String, u32)> = vec![];
                for x in v {
                    match out.last_mut() {
                        Some(l) if l.0 == x => l.1 += 1,
                        _ => out.push((x, 1)),
                    }
                }
                eprintln!("ALL {storage} it {n}: {out:?}");
            }
        }
        for (i, n) in at.iter().enumerate() {
            let mut v: Vec<f64> = cpu[1..].iter().map(|c| c[i]).collect();
            v.sort_by(f64::total_cmp);
            eprintln!("TRACE {storage} it {n:4}: cpu {:.5} gpu {:.5} | nudged cpu {:.5} .. {:.5} .. {:.5}", cpu[0][i], gpu[i], v[0], v[v.len() / 2], v[v.len() - 1]);
        }
    }
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[ignore = "diagnostic: BUN, BOARD, STORAGES, NUDGES, AT"]
fn bunching_trace_wgpu() {
    bunching_trace::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[ignore = "diagnostic: BUN, BOARD, STORAGES, NUDGES, AT"]
fn bunching_trace_cuda() {
    bunching_trace::<cubecl::cuda::CudaRuntime>();
}

/// On a Mac with the native kernel and CubeCL's native Metal runtime: the compact storage on CubeCL (plane sweep and
/// cache, the native kernel's design) gives the native Metal subtree kernel's bits, 8-bit words and scales included.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_compact_is_the_native_kernels_bits() {
    if !gpu_or_skip::<cubecl::metal::MetalRuntime>() {
        return;
    }
    for (board, iters) in [("Ks 7d 2c 5h 9s", 40u32), ("Ks 7d 2c 5h", 10)] {
        for levers in crate::tree::CompactLevers::ALL {
            let mut a = li_game_with(board, true, levers, 1.0);
            let mut s = CubeclSolver::with_variant(client::<cubecl::metal::MetalRuntime>(), &mut a, None, Variant { plane: Some(true), cache: Some(true), ..Default::default() }).unwrap();
            s.iterate(iters).unwrap();
            s.finish(&mut a).unwrap();
            let mut b = li_game_with(board, true, levers, 1.0);
            let mut m = crate::gpu_subtree::SubtreeSolver::with_options(&mut b, false, None).unwrap();
            crate::gpu_commands::in_commands(iters, |n| m.iterate(n)).unwrap();
            m.finish(&mut b);
            let (mut x, mut y) = (vec![], vec![]);
            bits_c(&a.root, &mut x);
            bits_c(&b.root, &mut y);
            let same = x.iter().zip(&y).filter(|(p, q)| p == q).count();
            eprintln!("{board} {levers:?}: CubeCL compact vs native Metal: {same} of {} words identical", x.len());
            assert!(x == y, "{board} {levers:?}: not the native Metal kernel's bits");
        }
    }
}

/// The 16-bit storage on CubeCL tracks a CPU 16-bit solve as closely as a second CPU 16-bit solve with other
/// rounding does (the native Metal kernel's bars, `gpu_subtree::tests16`): exploitability, EVs, action frequencies
/// near the root, read back mid-run; river and turn; every cut and repeat gives the same bits.
fn sixteen_suite<R: Runtime<Device: Default>>() {
    if !gpu_or_skip::<R>() {
        return;
    }
    const ITERS: u32 = 200;
    let small = theta_runtime::environment::GPU_TEST_SPOTS.get() == Some(theta_runtime::environment::TestSpots::Small);
    let boards: &[&str] = if small { &["Ks 7d 2c 5h 9s"] } else { &["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] };
    let plain = |mut g: Game| {
        g.set_compression(false);
        let e = g.exploitability_per_player();
        let v = g.ev_fast();
        (e[0] + e[1], v, g)
    };
    for &board in boards {
        let (mut cpu, mut other, mut g) = (game16(board, 1.0), game16(board, 1.0 + 1.0 / (1u32 << 20) as f32), game16(board, 1.0));
        for _ in 0..ITERS {
            cpu.iterate();
            other.iterate();
        }
        let mut s = CubeclSolver::new(client::<R>(), &mut g).unwrap();
        assert!(!s.is_last_iterate() && s.shape().r16, "{board}");
        s.iterate(ITERS / 2).unwrap();
        s.sync_strategy_sums(&mut g).unwrap();
        assert!(g.exploitability_fast().0.is_finite());
        s.iterate(ITERS / 2).unwrap();
        s.finish(&mut g).unwrap();
        assert_eq!(g.iteration, ITERS);
        let ((ec, vc, cpu), (eo, _, other), (eg, vg, g)) = (plain(cpu), plain(other), plain(g));
        let (ref_gap, gap) = (strategy_gap(&cpu, &other), strategy_gap(&cpu, &g));
        eprintln!(
            "{board}: 16-bit exploitability CPU {ec:.5}, other rounding {eo:.5}, CubeCL {eg:.5}; EV OOP {:.5} / {:.5}; action \
             frequencies CPU-vs-other {ref_gap:.3} points, CubeCL-vs-CPU {gap:.3}",
            vc[0], vg[0]
        );
        assert!((ec - eg).abs() <= 2.0 * (ec - eo).abs() + 0.1 * ec + 0.02, "{board}: exploitability {ec} vs {eg} (other rounding {eo})");
        for p in 0..2 {
            assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?} (exploitability {ec} + {eg})");
        }
        assert!(gap <= 2.0 * ref_gap + 1.0, "{board}: action frequencies differ by {gap} points (other rounding {ref_gap})");
    }
    for (board, iters) in [("Ks 7d 2c 5h 9s", 30u32), ("Ks 7d 2c 5h", 6)] {
        if small && board.len() < 14 {
            continue;
        }
        let mut first: Option<Vec<u32>> = None;
        for units in [1, 4, 48] {
            for _ in 0..2 {
                let mut g = game16(board, 1.0);
                let mut s = CubeclSolver::with_options(client::<R>(), &mut g, Some(units)).unwrap();
                s.iterate(iters).unwrap();
                s.finish(&mut g).unwrap();
                let mut b = vec![];
                bits_c(&g.root, &mut b);
                assert!(b.iter().any(|&x| x != 0));
                match &first {
                    None => first = Some(b),
                    Some(f) => assert!(f == &b, "{board}: units {units} gave other bits"),
                }
            }
        }
    }
}

/// CubeCL's native Metal runtime against the native Metal subtree kernel's 16-bit words and scales, plain and with
/// the plane and cache variant: after one iteration nearly every word equal (asserted), after many the share
/// reported. With the plane and cache variant (the native kernel's design) the whole difference is multiply-add
/// contraction, measured 2026-12-21: with it off on both sides (CubeCL's `InstCombinePass`, Metal's `fp contract`)
/// every word is equal, 30 iterations included (results/gpu_cubecl_storage_2026-12-21). The plain variant still
/// parts with it off.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_16bit_is_the_native_kernels_bits() {
    if !gpu_or_skip::<cubecl::metal::MetalRuntime>() {
        return;
    }
    for (board, iters) in [("Ks 7d 2c 5h 9s", 1u32), ("Ks 7d 2c 5h 9s", 2), ("Ks 7d 2c 5h 9s", 30), ("Ks 7d 2c 5h", 1), ("Ks 7d 2c 5h", 8)] {
        for variant in [Variant::default(), Variant { plane: Some(true), cache: Some(true), ..Default::default() }] {
            let mut a = game16(board, 1.0);
            let mut s = CubeclSolver::with_variant(client::<cubecl::metal::MetalRuntime>(), &mut a, None, variant).unwrap();
            s.iterate(iters).unwrap();
            s.finish(&mut a).unwrap();
            let mut b = game16(board, 1.0);
            let mut m = crate::gpu_subtree::SubtreeSolver::with_options(&mut b, false, None).unwrap();
            crate::gpu_commands::in_commands(iters, |n| m.iterate(n)).unwrap();
            m.finish(&mut b);
            let (mut x, mut y) = (vec![], vec![]);
            bits_c(&a.root, &mut x);
            bits_c(&b.root, &mut y);
            let same = x.iter().zip(&y).filter(|(p, q)| p == q).count();
            eprintln!("{board} {iters} iterations {variant:?}: CubeCL 16-bit vs native Metal: {same} of {} words identical", x.len());
            // One iteration: 99.6 % and more of the words on an M3 Pro (2026-12-21). Later the stochastic sums carry each 1-ulp difference into other codes,
            // and the two part as two CPU solves with other rounding do (both within principle 8's bar:
            // `gpu_cubecl_metal_16bit_matches_a_cpu_16bit_solve`, `subtree_16bit_matches_a_cpu_16bit_solve`).
            if iters == 1 {
                assert!(same * 100 >= x.len() * 99, "{board}: one iteration, under 99 % of the native Metal kernel's bits");
            }
        }
    }
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_16bit_matches_a_cpu_16bit_solve() {
    sixteen_suite::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_16bit_matches_a_cpu_16bit_solve() {
    sixteen_suite::<cubecl::metal::MetalRuntime>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_16bit_matches_a_cpu_16bit_solve() {
    sixteen_suite::<cubecl::cuda::CudaRuntime>();
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_compact_matches_the_cpu_kernel() {
    compact_suite::<cubecl::wgpu::WgpuRuntime>();
}

/// Marginal bunching (`Shape::mq`) against the CPU kernel on every storage, reduced trees, ICM and a nodelock
/// (`bunching_spots`), with the same bits for any cut of a turn. `THETA_GPU_TEST_SPOTS=small`: no flops.
#[cfg_attr(target_os = "macos", allow(dead_code))] // (a Mac build without `gpu-cubecl-metal` or CUDA)
fn marginal_suite<R: Runtime<Device: Default>>() {
    use crate::bunching_spots::{agrees_with_the_cpu, spots};
    if !gpu_or_skip::<R>() {
        return;
    }
    let small = theta_runtime::environment::GPU_TEST_SPOTS.get() == Some(theta_runtime::environment::TestSpots::Small);
    let list = spots(!small);
    agrees_with_the_cpu(&list, &mut |g, iters| {
        let reduced = g.is_isomorphic();
        let mut s = CubeclSolver::new(client::<R>(), g)?;
        assert!(s.shape().mq && !s.shape().bx && s.shape().mr == reduced);
        s.iterate(iters)?;
        s.finish(g)
    });
    let turn = list.iter().find(|s| s.name == "two-tone turn f32").unwrap();
    let mut first: Option<Vec<u32>> = None;
    for units in [1, 6, 48] {
        let mut g = turn.make(true);
        let mut s = CubeclSolver::with_options(client::<R>(), &mut g, Some(units)).unwrap();
        s.iterate(10).unwrap();
        s.finish(&mut g).unwrap();
        let mut b = vec![];
        bits(&g.root, &mut b);
        match &first {
            None => first = Some(b),
            Some(f) => assert!(f == &b, "marginal bunching: units {units} gave other bits: {}", bit_diff(f, &b)),
        }
    }
}

/// 16-bit rows of every spot of `bunching_spots`: suit twins play alike in what the kernel gives back.
#[cfg_attr(target_os = "macos", allow(dead_code))] // (a Mac build without `gpu-cubecl-metal` or CUDA)
fn sixteen_bit_twins_suite<R: Runtime<Device: Default>>() {
    if !gpu_or_skip::<R>() {
        return;
    }
    let small = theta_runtime::environment::GPU_TEST_SPOTS.get() == Some(theta_runtime::environment::TestSpots::Small);
    crate::bunching_spots::sixteen_bit_twins_stay_alike(!small, &mut |g, iters| {
        let mut s = CubeclSolver::new(client::<R>(), g)?;
        s.iterate(iters)?;
        s.finish(g)
    });
    // Both walks round at the first twin's place.
    for flat in [false, true] {
        crate::bunching_spots::sixteen_bit_codes_are_the_cpus(!small, &mut |a, b| divided(&client::<R>(), a, b), &mut |g| {
            let reduced = g.is_isomorphic();
            let mut s = CubeclSolver::with_variant(client::<R>(), g, None, Variant { flat: Some(flat), ..Default::default() })?;
            assert!(s.shape().mr == reduced && s.shape().r16 && s.shape().flat == flat);
            s.iterate(1)?;
            s.finish(g)
        });
    }
}

/// Rounding at the second twin's place is caught, though twins get one code.
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_16bit_rounding_at_the_second_twin_is_caught() {
    let Ok((client, _)) = crate::gpu_cubecl::device() else {
        assert!(!theta_runtime::environment::GPU_TEST.on(), "THETA_GPU_TEST=1 and no CubeCL device");
        return;
    };
    let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::bunching_spots::sixteen_bit_codes_are_the_cpus(false, &mut |a, b| divided(&client, a, b), &mut |g| {
            TAMPER.set(Some(crate::bunching_spots::round_at_the_second_twin));
            let mut s = CubeclSolver::new(client.clone(), g)?;
            s.iterate(1)?;
            s.finish(g)?;
            assert_eq!(g.check_twin_codes(), Ok(()));
            Ok(())
        })
    }));
    assert!(said.unwrap_err().downcast::<String>().unwrap().contains("however the sum is added up"));
}

/// A device that treats suit twins each on its own (every hand its own first twin) is an error when the rows come back, not an answer.
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_16bit_twins_that_come_back_apart_are_an_error() {
    use crate::gpu_kernel::{Family, GpuRun};
    if let Err(e) = crate::gpu_cubecl::device() {
        assert!(!theta_runtime::environment::GPU_TEST.on(), "THETA_GPU_TEST=1 and no CubeCL device: {e}");
        return;
    }
    let spot = || crate::bunching_spots::spots(false).into_iter().find(|s| s.name == "two-tone turn 16bit").unwrap().make(false);
    for broken in [false, true] {
        let mut g = spot();
        if broken {
            TAMPER.set(Some(|p| {
                let maxh = p.maxh;
                p.orb.iter_mut().enumerate().for_each(|(i, x)| *x = (i % maxh) as u32);
            }));
        }
        let mut run = GpuRun::start_with(&mut g, Family::Cubecl).unwrap();
        run.iterate(5).unwrap();
        for back in [run.sync_strategy_sums(&mut g), run.write_back(&mut g), run.finish(&mut g)] {
            assert_eq!(back.is_err(), broken);
            assert!(back.err().is_none_or(|e| e.to_string().contains("suit twins")));
        }
    }
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_16bit_suit_twins_stay_alike() {
    sixteen_bit_twins_suite::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(feature = "gpu-cubecl-metal")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_16bit_suit_twins_stay_alike() {
    sixteen_bit_twins_suite::<cubecl::metal::MetalRuntime>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_16bit_suit_twins_stay_alike() {
    sixteen_bit_twins_suite::<cubecl::cuda::CudaRuntime>();
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_marginal_bunching_matches_the_cpu_kernel() {
    marginal_suite::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(feature = "gpu-cubecl-metal")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_marginal_bunching_matches_the_cpu_kernel() {
    marginal_suite::<cubecl::metal::MetalRuntime>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_marginal_bunching_matches_the_cpu_kernel() {
    marginal_suite::<cubecl::cuda::CudaRuntime>();
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_bunching_matches_the_cpu_kernel() {
    bunching_suite::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_compact_matches_the_cpu_kernel() {
    compact_suite::<cubecl::metal::MetalRuntime>();
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_bunching_matches_the_cpu_kernel() {
    bunching_suite::<cubecl::metal::MetalRuntime>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_compact_matches_the_cpu_kernel() {
    compact_suite::<cubecl::cuda::CudaRuntime>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_bunching_matches_the_cpu_kernel() {
    bunching_suite::<cubecl::cuda::CudaRuntime>();
}

/// The f32 rows go to and from the device in chunks (`CHUNK`, 2026-12-22; the retired WGSL kernel's rule): any chunk
/// size gives the same bits, rows split across chunks included (f32 with sums on a turn, the last iterate on a river).
fn chunked_bits<R: Runtime<Device: Default>>() {
    if !gpu_or_skip::<R>() {
        return;
    }
    use crate::kernel::{CfrVariant, KernelOptions};
    let li = || {
        let mut g = crate::tree::build_without_sums(|| game("Ks 7d 2c 5h 9s", &[50.0], 2, false));
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        g
    };
    let mut makes: Vec<(&str, Box<dyn Fn() -> Game>)> = vec![("turn", Box::new(|| game("Ks 7d 2c 5h", &[50.0], 2, false))), ("river li", Box::new(li))];
    // `THETA_GPU_TEST_SPOTS=small`: rivers only.
    makes.retain(|m| m.0 != "turn" || !crate::gpu_check::small_spots());
    for (what, make) in &makes {
        let mut out: Vec<Vec<u32>> = vec![];
        // One float per chunk (a device sync each) only on the river: on wgpu the turn's ~10^5 syncs take minutes.
        let one = (*what == "river li").then_some(4);
        for chunk in [None, Some(4 * 37), Some(4096 + 4)].into_iter().chain([one].into_iter().filter(Option::is_some)) {
            let mut g = make();
            let mut s = CubeclSolver::with_variant(client::<R>(), &mut g, None, Variant { chunk, ..Default::default() }).unwrap();
            s.iterate(10).unwrap();
            // A mid-run readback, then more iterations: the rows read back are what the device holds.
            s.sync_strategy_sums(&mut g).unwrap();
            s.iterate(10).unwrap();
            s.finish(&mut g).unwrap();
            let mut b = vec![];
            bits(&g.root, &mut b);
            assert!(b.iter().any(|&w| w != 0), "{what}: all zero");
            if let Some(f) = out.first() {
                assert!(f == &b, "{what}: chunk {chunk:?} changed the bits: {}", bit_diff(f, &b));
            }
            out.push(b);
        }
        eprintln!("{what}: {} chunk sizes, the same bits", out.len());
    }
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_chunked_copies_keep_every_bit() {
    chunked_bits::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_chunked_copies_keep_every_bit() {
    chunked_bits::<cubecl::metal::MetalRuntime>();
}
