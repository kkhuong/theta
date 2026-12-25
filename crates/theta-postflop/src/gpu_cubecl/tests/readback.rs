//! The CubeCL solver's readbacks (audit 2026-12-22, E2-E4): `sync_strategy_sums` gives the sums `write_back` gives (the
//! sums mode reads only the sums), and the unchecked launch (behind `bounds::check`, f32 sums only) gives the checked
//! launch's bits.

use super::*;

fn sums(n: &Node, out: &mut Vec<u32>) {
    match n {
        Node::Action(a) => {
            out.extend(a.strat_sum.iter().map(|x| x.to_bits()));
            a.children.iter().for_each(|c| sums(c, out));
        }
        Node::Chance(c) => c.children().iter().for_each(|c| sums(c, out)),
        _ => {}
    }
}

fn makes() -> Vec<(&'static str, Box<dyn Fn() -> Game>)> {
    let mut v: Vec<(&'static str, Box<dyn Fn() -> Game>)> = vec![
        ("river f32", Box::new(|| game("Ks 7d 2c 5h 9s", &[33.0, 75.0], 2, false))),
        ("turn f32", Box::new(|| game("Ks 7d 2c 5h", &[50.0], 2, false))),
        ("turn compact", Box::new(|| li_game_with("Ks 7d 2c 5h", true, crate::tree::CompactLevers::ON, 1.0))),
        ("river 16-bit", Box::new(|| game16("Ks 7d 2c 5h 9s", 1.0))),
        // Reduced trees (2026-12-22): the unchecked launch only behind `bounds::check`'s mirror tables.
        ("turn reduced", Box::new(|| super::plan_bounds::iso("Kh 9h 5d 2d", false))),
        ("turn reduced li", Box::new(|| super::plan_bounds::iso("Kh 9h 5d 2d", true))),
    ];
    // `THETA_GPU_TEST_SPOTS=small` (CI's WARP): rivers only.
    v.retain(|m| m.0.starts_with("river") || !crate::gpu_check::small_spots());
    v
}

/// The 16-bit storage is refused on WARP (an open bug, `CubeclSolver::with_options`): such a case is skipped there, as in
/// solves.rs.
fn warp_refused(client: &Client, e: &str, what: &str) -> bool {
    let refused = is_warp(client) && e.contains("CubeCL on WARP");
    if refused {
        eprintln!("{what}: refused on WARP ({e})");
    }
    refused
}

fn readback<R: Runtime<Device: Default>>() {
    if !gpu_or_skip::<R>() {
        return;
    }
    for (what, make) in makes() {
        // The solver's own game (the solver prepares its tree): the sums after the sums-only read, then after the full one.
        let mut g = make();
        let mut s = match CubeclSolver::with_options(client::<R>(), &mut g, Some(6)) {
            Err(e) if warp_refused(&client::<R>(), &e, what) => continue,
            r => r.unwrap(),
        };
        s.iterate(7).unwrap();
        s.iterate(13).unwrap();
        let (mut x, mut y) = (vec![], vec![]);
        s.sync_strategy_sums(&mut g).unwrap();
        assert_eq!(g.iteration, 20, "{what}");
        sums(&g.root, &mut x);
        s.write_back(&mut g).unwrap();
        sums(&g.root, &mut y);
        assert!(x == y, "{what}: sync_strategy_sums' sums differ from write_back's");
        eprintln!("{what}: {} sums the same", x.len());
    }
}

fn unchecked<R: Runtime<Device: Default>>() {
    if !gpu_or_skip::<R>() {
        return;
    }
    for (what, make) in makes() {
        // With the split sums the unchecked launch is refused (only the f32 sums are compared here).
        let mut g = make();
        let s = match CubeclSolver::with_variant(client::<R>(), &mut g, Some(6), Variant { unchecked: Some(true), ..Default::default() }) {
            Err(e) if warp_refused(&client::<R>(), &e, what) => continue,
            r => r.unwrap(),
        };
        assert!(!(s.split_sums() && s.is_unchecked()), "{what}: unchecked launch with split sums");
        drop(s);
        // The f32 sums: the unchecked launch gives the checked bits.
        let mut out = vec![];
        for un in [false, true] {
            let mut g = make();
            let v = Variant { unchecked: Some(un), f32_sums: true, ..Default::default() };
            let mut s = CubeclSolver::with_variant(client::<R>(), &mut g, Some(6), v).unwrap();
            assert_eq!(s.is_unchecked(), un, "{what}: the plan failed bounds::check");
            s.iterate(10).unwrap();
            s.iterate(10).unwrap();
            s.finish(&mut g).unwrap();
            let mut b = vec![];
            bits(&g.root, &mut b);
            out.push(b);
        }
        assert!(out[0] == out[1], "{what}: unchecked differs from checked");
    }
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_readbacks_agree() {
    readback::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_unchecked_is_the_checked_bits() {
    unchecked::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_readbacks_agree() {
    readback::<cubecl::metal::MetalRuntime>();
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_unchecked_is_the_checked_bits() {
    unchecked::<cubecl::metal::MetalRuntime>();
}

/// The one-line error names the cause, in CUDA's and wgpu's words (both seen, results/gpu_speed_2026-12-24, the review), not
/// the list of launches skipped after it.
#[test]
fn a_device_error_is_its_cause_in_one_line() {
    struct Shown(&'static str);
    impl std::fmt::Debug for Shown {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }
    let of = |x| device_error(&Shown(x));
    let skipped = "Several failures at once\nCaused by:\n  The bytes were never written (failure #347)\n  skipped `Walk`: it needed memory\nCaused by:\n  An IO error happened\nCaused by:\n  ";
    for cause in ["out of device memory allocating 181403648 bytes", "can't allocate buffer of size: 314719776"] {
        let all: &'static str = Box::leak(format!("{skipped}{cause}\nNo backtrace available").into_boxed_str());
        let e = of(all);
        assert!(e.contains("not enough memory on the GPU") && e.contains(cause) && e.lines().count() == 1, "{e}");
    }
    assert_eq!(of("Several failures at once\nCaused by:\n  the device was lost\nNo backtrace available"), "CubeCL: the device was lost");
    assert_eq!(of("the device was lost"), "CubeCL: the device was lost");
}
