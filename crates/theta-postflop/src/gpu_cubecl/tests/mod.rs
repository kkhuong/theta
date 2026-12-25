//! gpu_cubecl's tests: the encoder tests and the shared helpers here; whole solves, plan bounds and readbacks in the
//! submodules (moved out of gpu_cubecl.rs 2026-12-22, the 3,000-line rule).
//!
//! **No WGSL** (the owner 2026-12-24): the `gpu_cubecl_wgpu_*` tests run CubeCL's wgpu runtime, on Vulkan with its SPIR-V
//! compiler, and fail when CubeCL chose WGSL there instead ([`gpu_or_skip`]). On Windows without Vulkan (CI's WARP) they run
//! on DX12, whose only compiler is WGSL. A Mac build does not have the runtime: wgpu compiled for Metal with fast math and
//! missed three bars on the turn Ks 7d 2c 5h (results/mac_no_wgsl_2026-12-24). Each test has a
//! `gpu_cubecl_metal_*` twin, the same suite with the same bars on CubeCL's own Metal runtime, which is what a Mac runs.
use super::*;
use crate::cards::parse_board;
use crate::range::Range;
use crate::tree::{Node, TreeConfig};

/// Whole solves against the CPU and native Metal kernels (this file keeps the encoder tests and the shared helpers).
mod solves;
/// `bounds::check` on real plans and on plans broken one index at a time (host only, no GPU).
mod plan_bounds;
/// Readbacks (sums only vs everything) and the unchecked launch against the checked one.
mod readback;

/// The adapter choice (the retired WGSL kernel's rule, 2026-12-22): a name match or an error listing the adapters,
/// discrete before integrated before software, Vulkan before Metal before DX12 for the same kind, never GL unless
/// named, software first with THETA_GPU_FALLBACK=1. No GPU needed.
#[test]
fn the_adapter_choice_follows_the_rule() {
    use AdapterKind::*;
    let a = |n: &str, k, b: &str| (n.to_string(), k, b.to_string());
    let list = vec![
        a("llvmpipe (LLVM 19)", Cpu, "Vulkan"),
        a("Intel UHD 770", Integrated, "Dx12"),
        a("Intel UHD 770", Integrated, "Vulkan"),
        a("NVIDIA GeForce RTX 4090", Discrete, "Dx12"),
        a("NVIDIA GeForce RTX 4090", Discrete, "Vulkan"),
        a("NVIDIA GeForce RTX 4090/PCIe/SSE2", Discrete, "Gl"),
    ];
    assert_eq!(pick_adapter(&list, None, false), Ok(4));
    assert_eq!(pick_adapter(&list[..4], None, false), Ok(3));
    assert_eq!(pick_adapter(&list[..3], None, false), Ok(2));
    assert_eq!(pick_adapter(&list, None, true), Ok(0));
    assert_eq!(pick_adapter(&list, Some("LLVMPIPE"), false), Ok(0));
    assert_eq!(pick_adapter(&list, Some("intel"), false), Ok(1));
    assert_eq!(pick_adapter(&list, Some(""), false), Ok(4));
    let e = pick_adapter(&list, Some("radeon"), false).unwrap_err();
    assert!(e.contains("radeon") && e.contains("llvmpipe (LLVM 19) (Vulkan)") && e.contains("(Gl)"), "{e}");
    let e = pick_adapter(&list[5..], None, false).unwrap_err();
    assert!(e.contains("no Vulkan, Metal or DX12 adapter"), "{e}");
    assert!(pick_adapter(&[], None, false).unwrap_err().contains("no adapter"));
    assert_eq!(pick_adapter(&[a("Apple M3 Pro", Integrated, "Metal")], None, false), Ok(0));
}

fn game(board: &str, bets: &[f64], cap: u32, wide: bool) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = bets.to_vec();
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let (a, b) = if wide {
        let all = "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";
        (all, all)
    } else {
        ("AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s", "AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s")
    };
    let mut g = Game::new(cfg, [&Range::parse(a).unwrap(), &Range::parse(b).unwrap()]).unwrap();
    g.rake_fraction = 0.05;
    g.rake_cap = 3.0;
    g
}

fn averages(n: &Node, out: &mut Vec<(f32, f32)>) {
    match n {
        Node::Action(a) => {
            let nh = a.strat_sum.len() / a.children.len();
            for h in 0..nh {
                let tot: f32 = (0..a.children.len()).map(|i| a.strat_sum[i * nh + h]).sum();
                out.extend((0..a.children.len()).map(|i| (if tot > 0.0 { a.strat_sum[i * nh + h] / tot } else { 0.0 }, tot)));
            }
            a.children.iter().for_each(|c| averages(c, out));
        }
        Node::Chance(c) => c.children().iter().for_each(|c| averages(c, out)),
        _ => {}
    }
}

fn bits(n: &Node, out: &mut Vec<u32>) {
    match n {
        Node::Action(a) => {
            out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
            a.children.iter().for_each(|c| bits(c, out));
        }
        Node::Chance(c) => c.children().iter().for_each(|c| bits(c, out)),
        _ => {}
    }
}

/// `iters` iterations of the CubeCL kernel on runtime `R` (in two calls), the game after.
fn run<R: Runtime<Device: Default>>(make: &dyn Fn() -> Game, units: Option<usize>, iters: u32) -> Result<Game, String> {
    let mut g = make();
    let mut s = CubeclSolver::with_options(client::<R>(), &mut g, units)?;
    s.iterate(iters / 2)?;
    s.iterate(iters - iters / 2)?;
    s.finish(&mut g)?;
    assert_eq!(g.iteration, iters);
    Ok(g)
}

fn gpu_or_skip<R: Runtime<Device: Default>>() -> bool {
    // CubeCL panics when no device is there; a test machine without a GPU skips unless THETA_GPU_TEST=1.
    let ok = std::panic::catch_unwind(|| {
        let c = client::<R>();
        eprintln!("CubeCL runtime {}: {:?}", c.name(), c.properties().hardware.max_units_per_cube);
        c
    });
    assert!(ok.is_ok() || std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and no CubeCL device");
    let Ok(c) = ok else { return false };
    // Off Windows the wgpu runtime is on Vulkan: a fall-back to WGSL is a failure, not a pass.
    assert!(cfg!(windows) || c.name() != "wgpu<wgsl>", "CubeCL fell back to WGSL");
    crate::gpu_check::on_the_wanted_device(&c);
    true
}

/// What this machine offers and what Theta and CubeCL each take of it, printed: a CI job runs it before the suites.
#[cfg(not(target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_the_adapters_and_the_device() {
    use cubecl::wgpu::wgpu;
    let backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    for a in block_on(instance.enumerate_adapters(backends)) {
        let i = a.get_info();
        eprintln!("ADAPTER {:?} {:?} {}: driver {} {}", i.backend, i.device_type, i.name, i.driver, i.driver_info);
    }
    match device() {
        Ok((c, info)) => {
            let hw = &c.properties().hardware;
            eprintln!(
                "THETA {} (software {}, f64 {}): {} threads a group, {} bytes of workgroup memory, subgroups {} to {}",
                info.text(), info.software, info.f64, hw.max_units_per_cube, hw.max_shared_memory_size, hw.plane_size_min, hw.plane_size_max
            );
            crate::gpu_check::on_the_wanted_device(&c);
        }
        Err(e) => {
            eprintln!("THETA no device: {e}");
            assert!(std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and no CubeCL device: {e}");
        }
    }
    gpu_or_skip::<cubecl::wgpu::WgpuRuntime>();
}

/// On Vulkan the solver takes CubeCL's SPIR-V compiler or refuses; DX12 has WGSL only.
#[cfg(not(target_os = "macos"))]
#[test]
fn vulkan_never_falls_back_to_wgsl() {
    assert_eq!(compiled_as_offered(true, "wgpu<spirv>"), Ok(()));
    let e = compiled_as_offered(true, "wgpu<wgsl>").unwrap_err();
    assert!(e.contains("wgpu<wgsl>") && e.contains("does not fall back to WGSL"), "{e}");
    assert_eq!(compiled_as_offered(false, "wgpu<wgsl>"), Ok(()));
}

thread_local! {
    /// Breaks the next plan a solver builds, after the planner and before `bounds::check`.
    static TAMPER: std::cell::Cell<Option<fn(&mut Plan)>> = const { std::cell::Cell::new(None) };
}

/// The plan as built, or broken by [`TAMPER`].
pub(super) fn tampered(mut plan: Plan) -> Plan {
    if let Some(f) = TAMPER.take() {
        f(&mut plan);
    }
    plan
}

/// A plan with an index past a buffer is refused before anything is launched, on every runtime: CubeCL's own launch
/// checks are not what stands between a bad plan and the memory next to a buffer.
fn broken_plans_are_refused<R: Runtime<Device: Default>>() {
    if !gpu_or_skip::<R>() {
        return;
    }
    let make = || game("Ks 7d 2c 5h", &[50.0], 2, false);
    type Break = fn(&mut Plan);
    let cases: [(&str, Break); 3] = [
        ("a row past the regrets", |p| {
            let v = p.nodes.iter().position(|n| n.kp & 15 == ACTION).unwrap();
            p.nodes[v].roff = p.entries as u32;
        }),
        ("a value row past its buffer", |p| {
            let u = p.units[0] as usize;
            p.nodes[u].vslot = p.slots;
        }),
        ("fewer entries than the rows", |p| p.entries /= 2),
    ];
    for (what, f) in cases {
        TAMPER.set(Some(f));
        let e = CubeclSolver::new(client::<R>(), &mut make()).err().unwrap_or_else(|| panic!("{what}: a broken plan was accepted"));
        assert!(e.contains("kernel's bounds"), "{what}: refused for another reason: {e}");
    }
    assert!(CubeclSolver::new(client::<R>(), &mut make()).is_ok());
}

#[cfg(not(target_os = "macos"))]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_broken_plans_are_refused() {
    broken_plans_are_refused::<cubecl::wgpu::WgpuRuntime>();
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_broken_plans_are_refused() {
    broken_plans_are_refused::<cubecl::metal::MetalRuntime>();
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_broken_plans_are_refused() {
    broken_plans_are_refused::<cubecl::cuda::CudaRuntime>();
}

/// Writes `out[i + shift]` (`shift` 0 .. the buffer's length: past its end).
#[cube(launch, launch_unchecked)]
fn write_past(out: &mut [f32], shift: u32) {
    out[ABSOLUTE_POS + shift as usize] = 5.0f32;
}

/// A whole buffer length written past the end of a buffer of 4096 floats between two others: how many of its neighbours'
/// 8192 floats changed. 0: something kept the writes in (or the neighbours lie elsewhere: see the unchecked launch's count).
fn neighbours_changed(client: &Client, checked: bool) -> usize {
    let n = 4096usize;
    let full = |x: f32| client.create_from_slice(bytes_f32(&[x; 4096]));
    let (before, out, after) = (full(7.0), full(2.0), full(9.0));
    let (count, dim) = (CubeCount::Static(64, 1, 1), CubeDim::new_1d(64));
    // SAFETY: the buffer holds `n` floats. The kernel writes the next `n` on purpose; the neighbours are this test's own.
    unsafe {
        let arg = BufferArg::from_raw_parts(out, n);
        if checked {
            write_past::launch(client, count, dim, arg, n as u32);
        } else {
            write_past::launch_unchecked(client, count, dim, arg, n as u32);
        }
    }
    let changed = |h: &Handle, x: f32| f32_of(&client.read_one(h.clone()).unwrap())[..n].iter().filter(|&&v| v != x).count();
    changed(&before, 7.0) + changed(&after, 9.0)
}

/// What docs/PLATFORMS.md's bounds-check table says of each runtime, measured: run by name on a new machine or a new CubeCL.
#[test]
#[ignore = "a measurement, run by name"]
fn which_checked_launches_check() {
    #[allow(unused_mut)]
    let mut clients = crate::gpu_multiway_cubecl::test_clients();
    // What Vulkan ran before SPIR-V. (CubeCL calls this client "wgpu<spirv>" too; its type fixes the compiler.)
    #[cfg(not(target_os = "macos"))]
    if clients.iter().any(|(n, _)| *n == "wgpu") {
        clients.push(("wgpu, WGSL forced", client::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>()));
    }
    for (name, c) in clients {
        let [checked, unchecked] = [true, false].map(|k| neighbours_changed(&c, k));
        eprintln!("BOUNDS CubeCL {name} on {:?}: 4096 floats written past a buffer: checked launch changed {checked} floats of its neighbours, unchecked {unchecked}", c.properties().identity.name);
    }
}

// ---------------------------------------------------------------- the compact storage and exact bunching (2026-12-21)

/// The 8-bit encoder's pieces (`seed8`, `bits8`, `enc8`, the guard, the byte writes through u32 words) on rows given
/// by the host: one cube per row (`desc`: start in `src`, length, hands per action row, first byte in `out`), every
/// thread computing the row's maximum itself (the solver's `encode8` reduces it across the cube).
#[cube(launch)]
fn enc_rows(src: &[f32], desc: &[u32], out: &mut [Atomic<u32>], scale: &mut [f32]) {
    let r = CUBE_POS_X as usize;
    let lid = UNIT_POS as usize;
    let tg = CUBE_DIM_X as usize;
    let st = desc[r * 4] as usize;
    let len = desc[r * 4 + 1] as usize;
    let n = desc[r * 4 + 2] as usize;
    let base = desc[r * 4 + 3] as usize;
    let mut mx = 0.0f32;
    for e in 0..len {
        mx = max(mx, src[st + e]);
    }
    let ok = mx > 0.0 && mx <= f32::new(3.402_823_5e38_f32);
    let mut sc = 0.0f32;
    let mut inv = 0.0f32;
    let mut seed = 0u32;
    if ok {
        sc = mx / f32::new(1.875_f32);
        inv = 1.0f32 / sc;
        seed = seed8(sc, src[st], src[st + len - 1], len as u32);
    }
    let na = len / n;
    let mut h = lid;
    while h < n {
        let mut any = 0u32;
        let mut arg = 255u32;
        let mut best = 0.0f32;
        for a in 0..na {
            let y = src[st + a * n + h];
            if ok {
                any |= enc8(y * inv, bits8(seed, (a * n + h) as u32));
            }
            if y > best {
                best = y;
                arg = a as u32;
            }
        }
        for a in 0..na {
            let y = src[st + a * n + h];
            let mut x = 0u32;
            if ok {
                x = enc8(y * inv, bits8(seed, (a * n + h) as u32));
                if any == 0 && arg == a as u32 {
                    x |= 1u32;
                }
            }
            let b = base + a * n + h;
            if x != 0 {
                out[b / 4].fetch_xor(x << (((b % 4) * 8) as u32));
            }
        }
        h += tg;
    }
    if lid == 0 {
        scale[r] = sc;
    }
}

/// Rows encoded by [`enc_rows`] on runtime `R`: (16-bit words, scale) per row.
fn cubecl_encode<R: Runtime<Device: Default>>(rows: &[(Vec<f32>, usize)]) -> Vec<(Vec<i16>, f32)> {
    let client = client::<R>();
    let (mut src, mut desc, mut words) = (vec![], vec![], 0usize);
    for (r, n) in rows {
        desc.extend([src.len() as u32, r.len() as u32, *n as u32, 2 * words as u32]);
        src.extend_from_slice(r);
        words += crate::fp8::words(r.len());
    }
    let nw = words.div_ceil(2).max(1);
    let (sh, dh) = (client.create_from_slice(&bytes_f32(&src)), client.create_from_slice(&bytes_u32(&desc)));
    let oh = client.create_from_slice(&bytes_u32(&vec![0u32; nw]));
    let ch = client.create_from_slice(&bytes_f32(&vec![0f32; rows.len()]));
    // SAFETY: each buffer's element count is the length of the vector it was made from.
    unsafe {
        enc_rows::launch(
            &client,
            CubeCount::Static(rows.len() as u32, 1, 1),
            CubeDim::new_1d(64),
            BufferArg::from_raw_parts(sh, src.len()),
            BufferArg::from_raw_parts(dh, desc.len()),
            BufferArg::from_raw_parts(oh.clone(), nw),
            BufferArg::from_raw_parts(ch.clone(), rows.len()),
        );
    }
    let w32 = u32_of(&client.read_one(oh).unwrap());
    let w16: Vec<i16> = w32.iter().flat_map(|&w| [w as u16 as i16, (w >> 16) as u16 as i16]).collect();
    let sc = f32_of(&client.read_one(ch).unwrap());
    let mut at = 0usize;
    rows.iter()
        .enumerate()
        .map(|(i, (r, _))| {
            let k = crate::fp8::words(r.len());
            let w = w16[at..at + k].to_vec();
            at += k;
            (w, sc[i])
        })
        .collect()
}

/// The CubeCL 8-bit encoder gives the CPU's codes and scale bit for bit (`crate::fp8::encode_words`; the native
/// Metal kernel's `gpu_encoder_matches_the_cpu_bit_for_bit` rows): the 64-bit seed in u32 pairs, stochastic rounding
/// from the same hash, the per-hand guard, an odd row's last word, all-zero and infinite rows. A runtime whose
/// division is not IEEE's (WGSL allows 2.5 ulp) may differ in the scale's last bit: reported, asserted only with
/// `THETA_CUBECL_BITS=1` there; asserted always on CUDA and CubeCL's native Metal runtime.
fn encoder_bits<R: Runtime<Device: Default>>(strict: bool) {
    if !gpu_or_skip::<R>() {
        return;
    }
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut rows: Vec<(Vec<f32>, usize)> = vec![];
    for &n in &[1usize, 2, 7, 64, 255, 300, 1081, 1326] {
        for &na in &[1usize, 2, 3, 6] {
            for kind in 0..5 {
                let r: Vec<f32> = (0..n * na)
                    .map(|_| {
                        let u = rnd();
                        match kind {
                            0 => (u * 100.0) as f32,
                            1 => if u < 0.7 { 0.0 } else { (rnd() * 3.0) as f32 },
                            2 => (2f64.powf(-40.0 * u) * 1e3) as f32,
                            3 => if u < 0.01 { 1e6 } else { (rnd() * 1e-3) as f32 },
                            _ => (u * 4.0).floor() as f32,
                        }
                    })
                    .collect();
                rows.push((r, n));
            }
        }
    }
    rows.push((vec![0.0; 3 * 50], 50));
    rows.push((vec![1.0, f32::INFINITY, 2.0, 0.0], 2));
    rows.push((vec![0.0, 1e-30, 0.0, 2e-30, 0.0, 0.0], 3));
    let gpu = cubecl_encode::<R>(&rows);
    let (mut bad, mut codes) = (vec![], 0usize);
    for (i, ((r, n), (gw, gs))) in rows.iter().zip(&gpu).enumerate() {
        let mut cw = vec![0i16; crate::fp8::words(r.len())];
        let cs = crate::fp8::encode_words(r, *n, &mut cw);
        if gs.to_bits() != cs.to_bits() || gw != &cw {
            let diff = gw.iter().zip(&cw).filter(|(a, b)| a != b).count();
            bad.push(format!("row {i} ({n} hands, {} entries): scale {gs} vs {cs}, {diff} words differ", r.len()));
        }
        codes += r.len();
    }
    eprintln!("CubeCL 8-bit encoder: {} of {} rows differ from the CPU ({codes} codes)", bad.len(), rows.len());
    if strict || std::env::var("THETA_CUBECL_BITS").is_ok_and(|v| v == "1") {
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}

const LI: crate::kernel::KernelOptions =
    crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true };

/// The native Metal tests' compact spot (`gpu::tests::li_game_with`; that module is Mac-only): a turn or river with
/// ranges of a few hundred hands, compact (with these levers) or low_memory, DCFR+ for the last iterate. `scale`
/// multiplies OOP's range weights (1 + 2^-20: the same game with other rounding, an independent stream of the
/// stochastic rounding).
fn li_game_with(board: &str, compact: bool, levers: crate::tree::CompactLevers, scale: f32) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0];
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let oop = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,A8o+,KTo+,QTo+,JTo").unwrap();
    let ip = Range::parse("99-22,A9s-A2s,K9s-K5s,QTs+,JTs,T9s,98s,87s,76s,ATo+,KJo+,QJo").unwrap();
    let build = || Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    let mut g = if compact { crate::tree::build_compact_with(levers, build) } else { crate::tree::build_without_sums(build) };
    g.set_kernel_options(LI);
    for w in g.t.weights[0].iter_mut() {
        *w *= scale;
    }
    g
}

/// Every regret, the 8-bit rows decoded (scales checked), and the number of 8-bit rows.
fn regrets_of(g: &Game) -> (Vec<f32>, usize) {
    fn go(n: &Node, out: &mut Vec<f32>, rows8: &mut usize) {
        match n {
            Node::Action(a) => {
                match a.packed.as_deref() {
                    Some(pk) => {
                        assert!(pk.is_fp8() && pk.regret_scale >= 0.0 && pk.regret_scale.is_finite(), "scale {}", pk.regret_scale);
                        let mut d = vec![0f32; pk.entries()];
                        pk.load_regrets(&mut d);
                        out.extend(d);
                        *rows8 += 1;
                    }
                    None => out.extend(a.regrets.iter().copied()),
                }
                a.children.iter().for_each(|c| go(c, out, rows8));
            }
            Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| go(x, out, rows8))),
            _ => {}
        }
    }
    let (mut out, mut rows8) = (vec![], 0);
    go(&g.root, &mut out, &mut rows8);
    (out, rows8)
}

/// The bits of a compact game: f32 rows, and each 8-bit row's words and scale.
fn bits_c(n: &Node, out: &mut Vec<u32>) {
    match n {
        Node::Action(a) => {
            match a.packed.as_deref() {
                Some(pk) => {
                    out.extend(pk.regrets.iter().map(|&w| w as u16 as u32));
                    out.push(pk.regret_scale.to_bits());
                    // A 16-bit row's sums (an 8-bit row has none) and the sums' scale (the 8-bit marker).
                    out.extend(pk.strat.iter().map(|&w| w as u32));
                    out.push(pk.strat_scale.to_bits());
                }
                None => out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits())),
            }
            a.children.iter().for_each(|c| bits_c(c, out));
        }
        Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| bits_c(x, out))),
        _ => {}
    }
}

/// Largest difference of two games' action frequencies at the root and one action below it, in points (the native
/// Metal tests' `strategy_gap`).
fn strategy_gap(a: &Game, b: &Game) -> f64 {
    let mut worst = 0.0f64;
    let mut paths = vec!["r:0".to_string()];
    for k in ["c", "b50", "b150"] {
        paths.push(format!("r:0:{k}"));
    }
    let root_w: f64 = a.node_hand_evs("r:0", 0).map(|(_, w)| w.iter().sum()).unwrap_or(0.0);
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

fn answer(g: &Game) -> (f64, [f64; 2]) {
    let e = g.exploitability_per_player();
    (e[0] + e[1], g.ev_fast())
}

/// One cube per row, lane 0 alone: the row's scales (the largest |entry|, the largest entry), then every entry's
/// regret and sum code through `code16` with `encode16`'s seeds; (regret, sum) in one word as the kernel stores
/// them. `desc`: (first entry, entries) per row; `flags` bit 0: regrets stochastic, bit 1: sums stochastic.
#[cube(launch)]
fn enc16_rows(src: &[f32], desc: &[u32], out: &mut [u32], scale: &mut [f32], flags: u32) {
    let r = CUBE_POS_X as usize;
    if UNIT_POS == 0 {
        let st = desc[r * 2] as usize;
        let len = desc[r * 2 + 1] as usize;
        let mut sr = 0.0f32;
        let mut ss = 0.0f32;
        for e in 0..len {
            sr = max(sr, src[st + e].abs());
            ss = max(ss, src[st + e]);
        }
        let mut er = 0.0f32;
        if sr > 0.0f32 {
            er = f32::new(32767.0_f32) / sr;
        }
        let mut es = 0.0f32;
        if ss > 0.0f32 {
            es = f32::new(65535.0_f32) / ss;
        }
        let (rl, rh) = seed16(sr, src[st], src[st + len - 1]);
        let (sl, sh) = seed16(ss, src[st], src[st + len - 1]);
        for e in 0..len {
            let x = src[st + e];
            let cr = code16(x, er, rl, rh, e as u32, (flags & 1u32) != 0, (flags & 4u32) != 0, f32::new(-32768.0_f32), f32::new(32767.0_f32));
            let cs = code16(x, es, sl, sh, e as u32, (flags & 2u32) != 0, (flags & 4u32) != 0, 0.0f32, f32::new(65535.0_f32));
            out[st + e] = cr | (cs << 16u32);
        }
        scale[2 * r] = sr;
        scale[2 * r + 1] = ss;
    }
}

/// The CubeCL 16-bit rounding (`code16`, `seed16`, `dither16`: the 64-bit seed and Weyl step in u32 pairs) gives the
/// CPU's codes and scales bit for bit (`Packed::store_regrets` / `store_strat` in the default mode, the other modes
/// against tree.rs's `dither_seed` / `dither`): rows of 1 to 6630 entries, signed and positive, ties at half a code
/// (Rust's half away from zero, which WGSL's `round` is not), 40 binades. A runtime whose division or
/// multiply-add is not IEEE's (WGSL allows 2.5 ulp division; CUDA may fuse `x f + dither`) may differ in a code's
/// last bit: reported, asserted with `strict` (native Metal) or `THETA_CUBECL_BITS=1`.
fn encoder16_bits<R: Runtime<Device: Default>>(strict: bool) {
    if !gpu_or_skip::<R>() {
        return;
    }
    let strict = strict || std::env::var("THETA_CUBECL_BITS").is_ok_and(|v| v == "1");
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut rnd = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut rows: Vec<Vec<f32>> = vec![];
    for &n in &[1usize, 2, 7, 64, 300, 1081, 6630] {
        for kind in 0..5 {
            let mut r: Vec<f32> = (0..n)
                .map(|_| {
                    let u = rnd();
                    let sign = if rnd() < 0.5 { -1.0 } else { 1.0 };
                    match kind {
                        0 => ((u - 0.5) * 200.0) as f32,
                        1 => (u * 1e4) as f32,
                        2 => (2f64.powf(-40.0 * u) * 1e3 * sign) as f32,
                        3 => (((u * 32766.0).floor() + 0.5) * sign) as f32,
                        _ => (u * 4.0).floor() as f32,
                    }
                })
                .collect();
            if kind == 3 && n > 1 {
                // Scale 32767: the regrets' codes are the values, so x.5 is a tie.
                r[0] = 32767.0;
            }
            rows.push(r);
        }
    }
    rows.push(vec![0.0; 50]);
    let client = client::<R>();
    let (mut src, mut desc) = (vec![], vec![]);
    for r in &rows {
        desc.extend([src.len() as u32, r.len() as u32]);
        src.extend_from_slice(r);
    }
    let (mut differ, mut total) = (0usize, 0usize);
    // flags 4..8: the same with `THETA_EXACT_DITHER`'s rounding (`tree::sr16_exact`).
    for flags in 0..8u32 {
        let (sh, dh) = (client.create_from_slice(&bytes_f32(&src)), client.create_from_slice(&bytes_u32(&desc)));
        let oh = client.create_from_slice(&bytes_u32(&vec![0u32; src.len()]));
        let ch = client.create_from_slice(&bytes_f32(&vec![0f32; 2 * rows.len()]));
        // SAFETY: each buffer's element count is the length of the vector it was made from.
        unsafe {
            enc16_rows::launch(
                &client,
                CubeCount::Static(rows.len() as u32, 1, 1),
                CubeDim::new_1d(32),
                BufferArg::from_raw_parts(sh, src.len()),
                BufferArg::from_raw_parts(dh, desc.len()),
                BufferArg::from_raw_parts(oh.clone(), src.len()),
                BufferArg::from_raw_parts(ch.clone(), 2 * rows.len()),
                flags,
            );
        }
        let words = u32_of(&client.read_one(oh).unwrap());
        let sc = f32_of(&client.read_one(ch).unwrap());
        let mut at = 0usize;
        for (i, r) in rows.iter().enumerate() {
            let n = r.len();
            let w = &words[at..at + n];
            at += n;
            let mut pk = crate::tree::Packed::new16(vec![0i16; n].into(), vec![0u16; n].into());
            pk.store_regrets(r, 0);
            pk.store_strat(r);
            let (sr, ss) = (pk.regret_scale, pk.strat_scale);
            let er = if sr > 0.0 { 32767.0 / sr } else { 0.0 };
            let es = if ss > 0.0 { 65535.0 / ss } else { 0.0 };
            let code = |scale: f32, f: f32, stoch: bool, lo: f32, hi: f32| -> Vec<f32> {
                let seed = crate::tree::dither_seed(scale, r);
                let u = |k| crate::tree::dither(seed, k);
                let st = |k, v: f32| if flags & 4 != 0 { crate::tree::sr16_exact(v, f, u(k)) } else { (v * f + u(k)).floor() };
                r.iter().enumerate().map(|(k, &v)| if stoch { st(k, v) } else { (v * f).round() }.clamp(lo, hi)).collect()
            };
            let want_r: Vec<i16> = code(sr, er, flags & 1 != 0, -32768.0, 32767.0).iter().map(|&v| v as i16).collect();
            let want_s: Vec<u16> = code(ss, es, flags & 2 != 0, 0.0, 65535.0).iter().map(|&v| v as u16).collect();
            if flags == 2 {
                assert_eq!((&pk.regrets[..], &pk.strat[..]), (&want_r[..], &want_s[..]), "row {i}: the reference is the CPU's store");
            }
            let bad_scale = (sc[2 * i].to_bits(), sc[2 * i + 1].to_bits()) != (sr.to_bits(), ss.to_bits());
            let bad = (0..n).filter(|&k| (w[k] as u16 as i16, (w[k] >> 16) as u16) != (want_r[k], want_s[k])).count();
            differ += bad + bad_scale as usize;
            total += n;
            if strict {
                assert!(!bad_scale, "row {i} flags {flags}: scales {:?} vs {:?}", (sc[2 * i], sc[2 * i + 1]), (sr, ss));
                assert_eq!(bad, 0, "row {i} ({n} entries, flags {flags}): {bad} codes differ");
            }
        }
    }
    eprintln!("CubeCL 16-bit rounding: {differ} of {total} codes and scales differ from the CPU");
    assert!(total > 100_000);
}

/// A DCFR game in the 16-bit storage: `li_game_with`'s spot with strategy sums, OOP's weights times `scale`.
fn game16(board: &str, scale: f32) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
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
    for w in g.t.weights[0].iter_mut() {
        *w *= scale;
    }
    g.set_compression(true);
    g
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_16bit_rounding_matches_the_cpu() {
    encoder16_bits::<cubecl::wgpu::WgpuRuntime>(false);
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_16bit_rounding_matches_the_cpu() {
    encoder16_bits::<cubecl::metal::MetalRuntime>(true);
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_16bit_rounding_matches_the_cpu() {
    encoder16_bits::<cubecl::cuda::CudaRuntime>(false);
}

#[cfg(not(target_os = "macos"))] // no wgpu on a Mac: see tests/mod.rs
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_wgpu_encoder_matches_the_cpu() {
    encoder_bits::<cubecl::wgpu::WgpuRuntime>(false);
}

#[cfg(target_os = "macos")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_metal_encoder_matches_the_cpu() {
    encoder_bits::<cubecl::metal::MetalRuntime>(true);
}

#[cfg(feature = "gpu-cubecl-cuda")]
#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn gpu_cubecl_cuda_encoder_matches_the_cpu() {
    encoder_bits::<cubecl::cuda::CudaRuntime>(true);
}
