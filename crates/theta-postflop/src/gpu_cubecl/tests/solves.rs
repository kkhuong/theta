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
    // THETA_GPU_TEST_SPOTS=small (CI's WARP: a deep tree's kernel compiles for many minutes): the smallest river only.
    if std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small") {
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
/// storage, reduced trees, locks, rake, tournament payouts and exact bunching, on a river and a turn.
fn cut_and_flat_keep_the_bits<R: Runtime<Device: Default>>() {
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
    makes.push(("bunched river".into(), Box::new(|| plan_bounds::bunched("Ks 7d 2c 5h 9s", false))));
    if std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small") {
        makes.truncate(2);
    }
    for (what, make) in &makes {
        let run = |units: Option<usize>, tier: Option<(usize, usize)>, flat: bool| {
            let mut g = make();
            let v = Variant { tier, flat: Some(flat), ..Default::default() };
            let mut s = CubeclSolver::with_variant(client::<R>(), &mut g, units, v).unwrap();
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

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgsl_cut_and_flat_keep_the_bits() {
    cut_and_flat_keep_the_bits::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
fn gpu_cubecl_cuda_cut_and_flat_keep_the_bits() {
    cut_and_flat_keep_the_bits::<cubecl::cuda::CudaRuntime>();
}

/// The caching (node records, coefficients, layouts) changes no bit, with and without the plane sweep, at the
/// device's workgroup memory and at smaller devices' (mixed cached and uncached units, one set of sweep rows), and
/// garbage in workgroup memory changes nothing either; WARP refuses the cache. On a Mac with the native kernel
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
    let makes: Vec<(&str, Box<dyn Fn() -> Game>)> = vec![
        ("river", Box::new(|| game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false))),
        ("wide river", Box::new(|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true))),
        ("turn", Box::new(|| game("Ks 7d 2c 5h", &[50.0], 2, false))),
        ("river li", Box::new(move || li(game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false)))),
    ];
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
    let warp = is_warp(&client::<R>());
    let mut bad: Vec<String> = vec![];
    for (what, make) in &makes {
        let mut out: Vec<Vec<u32>> = vec![];
        // The device's own limit, then smaller devices' shapes (fewer cached records, units that do not fit beside
        // units that do, one set of sweep rows).
        for limit in [None, Some(24576usize), Some(20480), Some(16384), Some(12288)] {
            for plane in [false, true] {
                let Some((s0, b0, e0)) = run(&**make, Variant { plane: Some(plane), cache: Some(false), wg_limit: limit, ..Default::default() }) else { continue };
                let Some((s1, b1, e1)) = run(&**make, Variant { plane: Some(plane), cache: Some(true), wg_limit: limit, ..Default::default() }) else { continue };
                // WARP refuses the cache (`with_variant`): the "cached" run is the uncached kernel there.
                assert!(s0.ncap == 0 && (s1.ncap > 0) != warp, "{what}");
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

#[cfg(feature = "gpu-cubecl-metal")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_cache_keeps_the_bits() {
    cache_bits::<cubecl::metal::MetalRuntime>(true);
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgsl_cache_keeps_the_bits() {
    cache_bits::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>(false);
}

/// The CubeCL kernel on CubeCL's wgpu runtime with its WGSL compiler (every platform with a wgpu adapter).
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgsl_matches_the_cpu_kernel() {
    suite::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>();
}

/// The same on the wgpu runtime's native compiler (MSL on Metal with gpu-cubecl-msl, SPIR-V on Vulkan with
/// gpu-cubecl-spirv; else WGSL again).
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_auto_matches_the_cpu_kernel() {
    suite::<cubecl::wgpu::WgpuRuntime>();
}

/// The same on CubeCL's native Metal runtime.
#[cfg(feature = "gpu-cubecl-metal")]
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
    let small = std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small");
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

/// Exact bunching on CubeCL agrees with the CPU kernel (the breadth-first Metal kernel's bars,
/// `gpu::tests::gpu_matches_the_cpu_kernel_with_exact_bunching`): exploitability, values and per-hand EVs at the
/// root; river and turn, DCFR with sums and low_memory; every cut gives the same bits.
fn bunching_suite<R: Runtime<Device: Default>>() {
    use crate::bunching::{Bunching, BunchingMethod};
    if !gpu_or_skip::<R>() {
        return;
    }
    let small = std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small");
    let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo"].iter().map(|r| Range::parse(r).unwrap()).collect();
    let boards: &[&str] = if small { &["Ks 7d 2c 5h 9s"] } else { &["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] };
    for &board in boards {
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
                let b = Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap();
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
            // The turn's last iterate is compared early: from about iteration 20 rounding decides where it is. At 80 the
            // CPU alone ends anywhere from 0.25 to 0.81 when the pot moves by 1e-6 of itself, at 10 within 0.001 of 9.26
            // (results/zero_reach_landing_2026-12-23.md).
            let early = li && board.len() < 14;
            let iters = if early { 10 } else { 80 };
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
            let tol = if early { 0.01 } else { 2e-3 * cpu.cfg.pot + 0.1 * ec };
            assert!((ec - eg).abs() < tol, "{board}: exploitability {ec} vs {eg}");
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() < tol, "{board}: values {vc:?} vs {vg:?}");
                let (hc, wc) = cpu.node_hand_evs("r:0", p).unwrap();
                let (hg, _) = g.node_hand_evs("r:0", p).unwrap();
                let hand_tol = if early { 0.05 } else { 0.5 + ec };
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

/// On a Mac with the native kernel and CubeCL's native Metal runtime: the compact storage on CubeCL (plane sweep and
/// cache, the native kernel's design) gives the native Metal subtree kernel's bits, 8-bit words and scales included.
#[cfg(all(feature = "gpu", target_os = "macos", feature = "gpu-cubecl-metal"))]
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
            m.iterate(iters).unwrap();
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
    let small = std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small");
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
        let mut s = match CubeclSolver::new(client::<R>(), &mut g) {
            Err(e) if is_warp(&client::<R>()) && e.contains("CubeCL on WARP") => {
                eprintln!("{board}: refused on WARP ({e})");
                return;
            }
            r => r.unwrap(),
        };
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
#[cfg(all(feature = "gpu", target_os = "macos", feature = "gpu-cubecl-metal"))]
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
            m.iterate(iters).unwrap();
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

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgsl_16bit_matches_a_cpu_16bit_solve() {
    sixteen_suite::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>();
}

#[cfg(feature = "gpu-cubecl-metal")]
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

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgsl_compact_matches_the_cpu_kernel() {
    compact_suite::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>();
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgsl_bunching_matches_the_cpu_kernel() {
    bunching_suite::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>();
}

#[cfg(feature = "gpu-cubecl-metal")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_compact_matches_the_cpu_kernel() {
    compact_suite::<cubecl::metal::MetalRuntime>();
}

#[cfg(feature = "gpu-cubecl-metal")]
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
    let makes: Vec<(&str, Box<dyn Fn() -> Game>)> = vec![("turn", Box::new(|| game("Ks 7d 2c 5h", &[50.0], 2, false))), ("river li", Box::new(li))];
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

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgsl_chunked_copies_keep_every_bit() {
    chunked_bits::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>();
}

#[cfg(feature = "gpu-cubecl-metal")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_chunked_copies_keep_every_bit() {
    chunked_bits::<cubecl::metal::MetalRuntime>();
}
