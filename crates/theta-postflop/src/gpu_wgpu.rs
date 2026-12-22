//! The subtree-major DCFR kernel on any GPU through wgpu (feature `gpu-wgpu`, off by default; 2026-12-19): Vulkan on
//! Linux and Windows (NVIDIA, AMD, Intel), DX12 on Windows, Metal on macOS. The same walk as the Metal kernel
//! (`gpu_subtree`, results/gpu_subtree_2026-12-18) in WGSL (`gpu_wgpu.wgsl`), over the same host-side plan
//! (`subtree_plan`: the cut into units, the sweep layouts, the coefficients). Why wgpu and not CUDA / HIP (`gpu_rt`):
//! one kernel for every vendor, and its correctness runs on GitHub's GPU-less runners through software adapters (Mesa
//! lavapipe on Linux, WARP on Windows) and on this Mac's GPU; results/gpu_xplat_2026-12-19/README.md.
//!
//! What differs from the Metal kernel:
//! - **No subgroup operations.** The terminal sweep's prefix sums run serially per thread over fixed chunks (the
//!   sorted row: `ceil(n / TG)` entries per thread, then the chunk totals in groups of 32; each card segment in
//!   `PARTS` parts), so the arithmetic depends only on the threads per workgroup and the layouts: bit-identical across
//!   cuts and runs on one adapter, and the same program on every adapter (subgroup sizes are 4 to 64 across vendors
//!   and software adapters).
//! - **Workgroup memory** is the adapter's limit (WebGPU's default is 16 KB; the kernel asks for what it needs: 4n +
//!   85 floats per set of sweep rows plus the chunk totals, about 26 KB at 1326 hands, two sets when they fit) and
//!   refuses the game with the reason when the adapter has less. Node records are read from device memory (cached
//!   by the GPU), not copied into workgroup memory.
//! - **Copies.** wgpu cannot wrap host memory, so the regrets and strategy sums are copied to the GPU at the start
//!   and back (on a discrete GPU a copy is needed anyway): `sync_strategy_sums` reads only what the readers use (the
//!   sums; the regrets in the last-iterate mode), `write_back` / `finish` both. Every copy goes straight between the
//!   game's rows and wgpu's staging memory in chunks of at most 32 MB (two kept readback buffers of 16 MB, one
//!   copied into by the GPU while the CPU reads the other; upload chunks waited for one by one), so a copy never holds a second whole set of rows on the host (2026-12-20: the small flop's peak
//!   footprint and sync time, results/gpu_wgpu_vs_metal_2026-12-20).
//! - **Bounds checks off** (2026-12-20, +16-40 % on the M3 Pro: results/gpu_wgpu_vs_metal_2026-12-20). The shader is
//!   created with `create_shader_module_trusted` and no runtime checks, the module's one `unsafe` call (the unsafe
//!   gate, safety/unsafe_sites.toml). Every index the WGSL computes is in range by construction of the plan:
//!   [`shader_bounds`] checks that on every plan before the unchecked shader is used, and a plan that fails it runs
//!   on the checked shader (a debug build panics instead). wgpu's checked shader (every index clamped) runs with the
//!   `checked-kernels` feature or `THETA_WGPU_CHECKED=1`, and the tests compare the two bit for bit.
//!
//! Supported as the Metal kernel: chip EV with rake, utility tables (ICM, bounties), DCFR with sums (f32) and DCFR+
//! last iterate without sums (low_memory), chance nodes (turns, flops). Refused with the reason: compact and 16-bit
//! storage, bunching, locks (`subtree_plan::prepare`).
//!
//! Environment: `THETA_WGPU_CHECKED=1` (the bounds-checked shader), `THETA_GPU_ADAPTER` (a part of the adapter's name to pick, e.g. `nvidia`, `llvmpipe`),
//! `THETA_GPU_FALLBACK=1` (a software adapter), and wgpu's own `WGPU_BACKEND` (`vulkan`, `dx12`, `metal`),
//! `WGPU_DX12_COMPILER` (`dxc`, `fxc`).

use std::future::Future;
use std::sync::{Arc, Mutex};

use crate::subtree_plan::{self, Cut, Plan, PlanOptions};
use crate::tree::{ActionNode, Node};
use crate::Game;

const SHADER: &str = include_str!("gpu_wgpu.wgsl");
/// Bytes of one dispatch's parameters in the uniform buffer (a multiple of every adapter's offset alignment, 256).
const PARAMS_STRIDE: u64 = 256;
/// Most iterations encoded in one submission.
const MAX_BATCH: u32 = 64;
/// Most bytes of one upload or readback chunk (the staging memory a copy holds at a time).
const CHUNK: u64 = 32 << 20;

/// Polls a future that wgpu resolves on native backends without an executor (adapter, device, error scopes).
fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(x) = f.as_mut().poll(&mut cx) {
            return x;
        }
        std::thread::yield_now();
    }
}

/// The adapter `THETA_GPU_ADAPTER` / `THETA_GPU_FALLBACK` pick, else the best one: a discrete GPU, then an integrated
/// one, then a software adapter; for the same kind Vulkan, then Metal, then DX12 (DX12 needs DXC, `dxcompiler.dll`:
/// FXC rejects the kernel's barriers). `WGPU_BACKEND` limits the backends.
fn adapter() -> Result<wgpu::Adapter, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let all = block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    if all.is_empty() {
        return Err("no GPU adapter (wgpu found none: no Vulkan, Metal or DX12 driver)".into());
    }
    let names = || all.iter().map(|a| format!("{} ({:?})", a.get_info().name, a.get_info().backend)).collect::<Vec<_>>().join(", ");
    if let Some(want) = std::env::var("THETA_GPU_ADAPTER").ok().filter(|s| !s.is_empty()) {
        let want = want.to_ascii_lowercase();
        let found = names();
        return all
            .into_iter()
            .find(|a| a.get_info().name.to_ascii_lowercase().contains(&want))
            .ok_or_else(|| format!("no GPU adapter named like {want:?} (found: {found})"));
    }
    let fallback = std::env::var("THETA_GPU_FALLBACK").is_ok_and(|v| v == "1");
    let rank = |a: &wgpu::Adapter| {
        let i = a.get_info();
        let kind = match i.device_type {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu => 2,
            wgpu::DeviceType::Cpu => 3,
            wgpu::DeviceType::Other => 4,
        };
        let kind = if fallback && i.device_type == wgpu::DeviceType::Cpu { -1 } else { kind };
        let backend = match i.backend {
            wgpu::Backend::Vulkan => 0,
            wgpu::Backend::Metal => 1,
            wgpu::Backend::Dx12 => 2,
            _ => 3,
        };
        (kind, backend)
    };
    let found = names();
    all.into_iter()
        .filter(|a| matches!(a.get_info().backend, wgpu::Backend::Vulkan | wgpu::Backend::Metal | wgpu::Backend::Dx12))
        .min_by_key(rank)
        .ok_or_else(|| format!("no Vulkan, Metal or DX12 GPU adapter (found: {found})"))
}

/// The adapter this machine would use: name, backend, type, driver (`None`: no adapter).
pub fn adapter_info() -> Option<wgpu::AdapterInfo> {
    adapter().ok().map(|a| a.get_info())
}

/// The process's GPU device (one per process, made on first use and kept), its error slot, the kernel's binding
/// layout and the compiled pipelines by shader source (every cut of a game, and every game of the same shape on the
/// same adapter, reuses one; at most `PIPELINES` kept).
struct Shared {
    info: wgpu::AdapterInfo,
    limits: wgpu::Limits,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// The first device error wgpu reported outside an error scope (device lost, out of memory); the device is then
    /// dropped from the cache and the next solve makes a new one.
    errors: Arc<Mutex<Option<String>>>,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: Mutex<Vec<(u64, wgpu::ComputePipeline)>>,
}

const PIPELINES: usize = 16;
static SHARED: Mutex<Option<Arc<Shared>>> = Mutex::new(None);

/// The shared device, made with the adapter's own limits (workgroup memory, threads, buffer sizes).
fn shared() -> Result<Arc<Shared>, String> {
    let mut g = SHARED.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(s) = g.as_ref() {
        if s.errors.lock().unwrap_or_else(|p| p.into_inner()).is_none() {
            return Ok(s.clone());
        }
    }
    *g = None;
    let adapter = adapter()?;
    let info = adapter.get_info();
    let limits = adapter.limits();
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("theta subtree"),
        required_features: wgpu::Features::empty(),
        required_limits: limits.clone(),
        ..Default::default()
    }))
    .map_err(|e| format!("GPU {}: no device ({e})", info.name))?;
    let errors: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    {
        let errors = errors.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            let mut g = errors.lock().unwrap_or_else(|p| p.into_inner());
            if g.is_none() {
                *g = Some(e.to_string());
            }
        }));
    }
    let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("theta subtree"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(32) },
                count: None,
            },
            storage(1, true),
            storage(2, false),
            storage(3, false),
            storage(4, false),
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("theta subtree"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
    let s = Arc::new(Shared { info, limits, device, queue, errors, layout, pipeline_layout, pipelines: Mutex::new(vec![]) });
    *g = Some(s.clone());
    Ok(s)
}

impl Shared {
    /// The compiled kernel for `src` (from the cache, or compiled now). `checked`: wgpu's bounds-checked shader;
    /// otherwise the caller has checked the plan with [`shader_bounds`].
    fn pipeline(&self, src: String, checked: bool) -> Result<wgpu::ComputePipeline, String> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        checked.hash(&mut h);
        let key = h.finish();
        if let Some((_, p)) = self.pipelines.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(k, _)| *k == key) {
            return Ok(p.clone());
        }
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let desc = wgpu::ShaderModuleDescriptor { label: Some("theta subtree walk"), source: wgpu::ShaderSource::Wgsl(src.into()) };
        let module = if checked {
            self.device.create_shader_module(desc)
        } else {
            // SAFETY: the shader is gpu_wgpu.wgsl with the constants of a plan that passed `shader_bounds` (the
            // caller's duty, see `WgpuSolver::with_options`), so every buffer, workgroup and private array index it
            // computes is in range (the proof is at `shader_bounds`), and every loop counts up or down to a bound
            // (a constant, a table entry or a node's child count), so none runs forever.
            unsafe { self.device.create_shader_module_trusted(desc, wgpu::ShaderRuntimeChecks::unchecked()) }
        };
        let pipeline = self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("theta subtree walk"),
            layout: Some(&self.pipeline_layout),
            module: &module,
            entry_point: Some("walk"),
            compilation_options: wgpu::PipelineCompilationOptions { constants: &[], zero_initialize_workgroup_memory: false },
            cache: None,
        });
        if let Some(e) = block_on(scope.pop()) {
            let e = e.to_string();
            let hint = if e.contains("FXC") { " (DX12 with FXC: put DXC's dxcompiler.dll on the PATH, or use Vulkan: WGPU_BACKEND=vulkan)" } else { "" };
            return Err(format!("GPU {}: the subtree kernel did not compile{hint}: {e}", self.info.name));
        }
        let mut c = self.pipelines.lock().unwrap_or_else(|p| p.into_inner());
        if c.len() >= PIPELINES {
            c.remove(0);
        }
        c.push((key, pipeline.clone()));
        Ok(pipeline)
    }
}

/// The subtree-major solver on wgpu (see the module comment). Same interface as the Metal `SubtreeSolver`.
pub struct WgpuSolver {
    gpu: Arc<Shared>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    bind: wgpu::BindGroup,
    params: wgpu::Buffer,
    regrets: wgpu::Buffer,
    ssum: wgpu::Buffer,
    plan: Plan,
    tg: usize,
    nb: usize,
    iteration: u32,
    info: wgpu::AdapterInfo,
    bytes: usize,
    checked: bool,
    /// The readback buffers (half a chunk each: one is copied into while the other is read), kept for every read.
    staging: [wgpu::Buffer; 2],
}

/// The shader for `plan` with `tg` threads of `hpt` hands, `nb` sets of sweep rows.
/// Depends on the game's shape (depth, actions, hands) and the adapter's limits, never on the cut.
/// `poison`: the debug pass that fills each sweep's workgroup rows with NaN before use (the tests: any read of
/// workgroup memory the sweep did not write shows as NaN).
fn shader_source(plan: &Plan, tg: usize, hpt: usize, nb: usize, parts: usize, poison: bool) -> String {
    let maxh = plan.maxh;
    let sweep = 4 * maxh + 53;
    let ng = tg.div_ceil(32);
    let mut head = String::new();
    for (k, v) in [
        ("TG", tg),
        ("HPT", hpt),
        ("MAXH", maxh),
        ("AMAX", plan.amax),
        ("DMAX", plan.depth + 2),
        ("NB", nb),
        ("SWEEP", sweep),
        ("WSIZE", nb * sweep),
        ("PARTS", parts),
        ("NCT", 52 * parts),
        ("NG", ng),
        ("LI", plan.li as usize),
        ("MRSIZE", if plan.mir.is_empty() { 1 } else { maxh }),
        ("POISON", poison as usize),
    ] {
        head.push_str(&format!("const {k}: u32 = {v}u;\n"));
    }
    let (pre, rest) = SHADER.split_once("//VISIT_BEGIN").expect("shader: VISIT_BEGIN");
    let (visit, post) = rest.split_once("//VISIT_END").expect("shader: VISIT_END");
    // One function per level of the whole tree (a unit's walk uses the first ones), so no cut changes the program.
    let levels_n = plan.depth + 1;
    let mut levels = String::new();
    for d in 0..levels_n {
        levels.push_str(&visit.replace("visit_D1(", &format!("visit_{}(", d + 1)).replace("fn visit_D(", &format!("fn visit_{d}(")));
    }
    levels.push_str(&format!("fn visit_{levels_n}(v: u32, ro: Row, rt: Row) -> Row {{ return zero_row(); }}\n"));
    format!("{head}{pre}{levels}{post}")
}

/// Workgroup memory bytes of the kernel: the sweep rows, the chunk totals, the card parts' totals, the flags (each
/// variable rounded up to 16 bytes, as wgpu counts them).
fn workgroup_bytes(maxh: usize, tg: usize, nb: usize, parts: usize, mirrors: bool) -> usize {
    [nb * (4 * maxh + 53), tg, tg.div_ceil(32), 52 * parts, 3, if mirrors { maxh } else { 1 }].iter().map(|&n| (4 * n).div_ceil(16) * 16).sum()
}

/// Whether wgpu's bounds-checked shader runs: the `checked-kernels` feature or `THETA_WGPU_CHECKED=1` (the A/B and the
/// tests' reference); otherwise the unchecked one, for a plan that passes [`shader_bounds`].
fn force_checked() -> bool {
    cfg!(feature = "checked-kernels") || std::env::var("THETA_WGPU_CHECKED").is_ok_and(|v| v == "1")
}

/// Every index the kernel (gpu_wgpu.wgsl) computes from `plan`'s tables is in range, the condition of the unchecked
/// shader (`Shared::pipeline`). With `tg` threads of `hpt` hands, C = 2 * maxh + 52 the card segments' floats.
///
/// What is checked here, per table entry, and the index it bounds:
/// - hands: n0, n1 <= maxh <= tg * hpt; `hands` and `weights` hold n0 + n1 (the `OFF_HANDS` / `OFF_WEIGHTS` reads,
///   `h < n`); a value row is maxh floats (`vrow[slot * MAXH + h]`, `h < nt`).
/// - nodes (both tables): kind <= SHOW; a decision's player <= 1 and 1 <= actions <= amax (`buf[a]`), its row
///   `roff + actions * n[player] <= entries` (`regrets` / `ssum[roff + i * np + h]`, np = n[player], i < actions);
///   a decision's or chance node's children `v + 1`, then `+ size`, stay inside its subtree (`nd(ch, ..)`); a
///   terminal's layout < the layouts and `2 * aux + 1 < coefs` (`OFF_COEF + (aux * 2 + ct) * 4 + 3`); a unit root
///   in the top table (a leaf there) and every walk's start have `vslot < slots`.
/// - units: each < nodes, depth <= tree depth + 1 (`path[i]`, DMAX = depth + 2), the parent chain inside the table,
///   each step's edge < its decision's actions.
/// - layouts, each player c: the 54 segment words inside `seg`, ns = seg[53] <= maxh (the sorted row), seg[k] <
///   seg[k + 1] for k < 52 and seg[52] <= C (`W[cb + seg[k + 1] - 1]` never wraps); `oh` and `th` hold n[c] entries
///   from the layout's offsets; an `oh` entry's sorted place < ns and its card places < C; a `th` entry read by a
///   fold (every hand) or a showdown (hands with lo != NONE): `same` < maxh, the card places < C.
///
/// What holds by the constants alone (shader_source): the sweep set `tb * SWEEP + SWEEP <= WSIZE` (tb < NB); the
/// sorted row's chunks `i < ns`, its chunk `i / k1 < TG` (k1 = ceil(ns / TG)) and group `< NG`; `T1[lid]`, `G[lid]`
/// (lid < NG), `CT[j]` (j < NCT); `flags[k % 3]`; a row's `[q]` (q < HPT); the uniform's n0, n1 are `plan.n`. The
/// tables sit in `tab` at the header's offsets (`with_options` lays them out), the buffers are `entries` floats
/// (sums: none in the last-iterate mode, where the kernel never touches them) and `slots * maxh` value floats.
pub(crate) fn shader_bounds(plan: &Plan, tg: usize, hpt: usize) -> Result<(), String> {
    use subtree_plan::{ACTION, CHANCE, FOLD, NONE, SHOW, UNIT_ROOT};
    let maxh = plan.maxh;
    let cl = 2 * maxh + 52;
    let n = [plan.n[0] as usize, plan.n[1] as usize];
    let fail = |what: String| Err(format!("the wgpu kernel's bounds: {what}"));
    if n[0] > maxh || n[1] > maxh || maxh > tg * hpt || plan.hands.len() < n[0] + n[1] || plan.weights.len() < n[0] + n[1] {
        return fail(format!("hands {n:?}, maxh {maxh}, {tg} x {hpt} threads, {} hands and {} weights", plan.hands.len(), plan.weights.len()));
    }
    let nl = plan.loff.len() / 4;
    if plan.seg.len() < nl * 2 * 54 {
        return fail(format!("{} segment words for {nl} layouts", plan.seg.len()));
    }
    // Layouts a fold / a showdown reads.
    let (mut by_fold, mut by_show) = (vec![false; nl], vec![false; nl]);
    let tables: [(&str, &[subtree_plan::GNode]); 2] = [("nodes", &plan.nodes), ("top", if plan.single { &[] } else { &plan.topt })];
    for (name, t) in tables {
        for (v, g) in t.iter().enumerate() {
            let kind = g.kp & 15;
            let at = || format!("{name} node {v}");
            if name == "top" && v > 0 && g.kp & UNIT_ROOT != 0 {
                // A leaf of the top walk: its value row from the units' pass; never expanded there.
                if g.vslot >= plan.slots {
                    return fail(format!("{}: value slot {} of {}", at(), g.vslot, plan.slots));
                }
                continue;
            }
            match kind {
                ACTION | CHANCE => {
                    let na = (g.kp >> 16) as usize;
                    if kind == ACTION {
                        let pl = ((g.kp >> 8) & 15) as usize;
                        if pl > 1 || na == 0 || na > plan.amax || g.roff as usize + na * n[pl] > plan.entries {
                            return fail(format!("{}: player {pl}, {na} actions (amax {}), row {} + {na} x {} of {}", at(), plan.amax, g.roff, n[pl], plan.entries));
                        }
                    }
                    let end = v + g.size as usize;
                    let mut ch = v + 1;
                    for _ in 0..na {
                        if ch >= end.min(t.len()) || t[ch].size == 0 {
                            return fail(format!("{}: a child at {ch} outside its subtree (end {end}, table {})", at(), t.len()));
                        }
                        ch += t[ch].size as usize;
                    }
                }
                FOLD | SHOW => {
                    let l = (g.lc & 0xFF_FFFF) as usize;
                    if l >= nl || 2 * g.aux as usize + 1 >= plan.coefs.len() {
                        return fail(format!("{}: layout {l} of {nl}, coefficients {} of {}", at(), g.aux, plan.coefs.len()));
                    }
                    if kind == FOLD { by_fold[l] = true } else { by_show[l] = true }
                }
                _ => return fail(format!("{}: kind {kind}", at())),
            }
        }
    }
    // The walks' starts: the units, and the top tree's root.
    if !plan.single && plan.topt.first().is_none_or(|g| g.vslot >= plan.slots) {
        return fail("the top tree's root value slot".into());
    }
    let nodes = &plan.nodes;
    for &u in &plan.units {
        let u = u as usize;
        let Some(g) = nodes.get(u) else { return fail(format!("unit {u} of {} nodes", nodes.len())) };
        let du = (g.de & 0xFFFF) as usize;
        if g.vslot >= plan.slots || du > plan.depth + 1 {
            return fail(format!("unit {u}: value slot {} of {}, depth {du} of {}", g.vslot, plan.slots, plan.depth));
        }
        // path[du] = u, path[i - 1] = parent(path[i]) (path[0] is the root, 0), each read inside the table.
        let mut path = vec![0usize; du + 1];
        let mut x = u;
        for i in (1..=du).rev() {
            if x >= nodes.len() {
                return fail(format!("unit {u}: the path leaves the table at {x}"));
            }
            path[i] = x;
            x = nodes[x].parent as usize;
        }
        for i in 0..du {
            let (a, c) = (&nodes[path[i]], &nodes[path[i + 1]]);
            if a.kp & 15 == ACTION && (c.de >> 16) >= a.kp >> 16 {
                return fail(format!("unit {u}: edge {} of {} actions", c.de >> 16, a.kp >> 16));
            }
        }
    }
    for l in 0..nl {
        for c in 0..2 {
            let sg = &plan.seg[(l * 2 + c) * 54..(l * 2 + c) * 54 + 54];
            let ns = sg[53] as usize;
            if ns > maxh || (0..52).any(|k| sg[k] >= sg[k + 1]) || sg[52] as usize > cl {
                return fail(format!("layout {l} player {c}: segments {sg:?} (maxh {maxh})"));
            }
            let (o, t) = (plan.loff[(l * 2 + c) * 2] as usize, plan.loff[(l * 2 + c) * 2 + 1] as usize);
            if o + n[c] > plan.oh.len() || t + n[c] > plan.th.len() {
                return fail(format!("layout {l} player {c}: oh {o} + {} of {}, th {t} of {}", n[c], plan.oh.len(), plan.th.len()));
            }
            for (j, e) in plan.oh[o..o + n[c]].iter().enumerate() {
                let bad_ps = e.ps != NONE && e.ps as usize >= ns;
                let bad_c = e.c0 != NONE && (e.c0 as usize >= cl || e.c1 as usize >= cl);
                if bad_ps || bad_c {
                    return fail(format!("layout {l} player {c} hand {j}: {e:?} (ns {ns})"));
                }
            }
            for (h, e) in plan.th[t..t + n[c]].iter().enumerate() {
                let show = by_show[l] && e.lo != NONE;
                if !(by_fold[l] || show) {
                    continue;
                }
                let mut places = vec![e.ena, e.enb];
                if show {
                    places.extend([e.lta, e.lea, e.ltb, e.leb]);
                }
                if places.iter().any(|&x| x as usize >= cl) || (e.same >= 0 && e.same as usize >= maxh) {
                    return fail(format!("layout {l} player {c} hand {h}: {e:?}"));
                }
            }
        }
    }
    mirror_bounds(plan, &tables)
}

/// A reduced tree's twin reads (MRSIZE > 1: `plan.mir` not empty), part of [`shader_bounds`]: a decision's orbit mask
/// `lc & 63` != 0 reads `orb[(ct * 64 + mask) * maxh + h]` (h < maxh), each entry an `MR` index < maxh; a chance
/// node's list `lc & 0xFF_FFFF` != 0 reads `mir[ml - 1]` = count and `mir[ml .. ml + count]`, each entry's pair
/// `(e >> 8) & 255` < 6 picks `perm[(ct * 6 + pair) * maxh + h]`, each an `MR` index < maxh.
fn mirror_bounds(plan: &Plan, tables: &[(&str, &[subtree_plan::GNode]); 2]) -> Result<(), String> {
    use subtree_plan::{ACTION, CHANCE, UNIT_ROOT};
    if plan.mir.is_empty() {
        return Ok(()); // MRSIZE = 1: the kernel never reads orb, mir or perm
    }
    let maxh = plan.maxh;
    let fail = |what: String| Err(format!("the wgpu kernel's bounds: {what}"));
    if plan.perm.len() < 2 * 6 * maxh || plan.perm.iter().any(|&x| x as usize >= maxh) {
        return fail(format!("perm: {} entries for maxh {maxh}, or an entry >= maxh", plan.perm.len()));
    }
    let orb_ok = plan.orb.len() >= 2 * 64 * maxh && plan.orb.iter().all(|&x| (x as usize) < maxh);
    for (name, t) in tables {
        for (v, g) in t.iter().enumerate() {
            if *name == "top" && v > 0 && g.kp & UNIT_ROOT != 0 {
                continue;
            }
            match g.kp & 15 {
                ACTION if g.lc & 63 != 0 && !orb_ok => {
                    return fail(format!("{name} node {v}: orbit mask {} with orb of {} entries for maxh {maxh}", g.lc & 63, plan.orb.len()));
                }
                CHANCE if g.lc & 0xFF_FFFF != 0 => {
                    let ms = (g.lc & 0xFF_FFFF) as usize - 1;
                    let Some(&mc) = plan.mir.get(ms) else { return fail(format!("{name} node {v}: mirror list {ms} of {}", plan.mir.len())) };
                    let list = plan.mir.get(ms + 1..ms + 1 + mc as usize);
                    if list.is_none_or(|l| l.iter().any(|&e| (e >> 8) & 255 >= 6)) {
                        return fail(format!("{name} node {v}: mirror list {ms} (+{mc}) of {}, or a suit pair >= 6", plan.mir.len()));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn words_f32(x: &[f32]) -> impl Iterator<Item = u32> + '_ {
    x.iter().map(|v| v.to_bits())
}

/// A decision's rows: its offset in the packed rows, the regrets (the row the kernel updates; the last-iterate mode
/// with parked rows: the row standing in for them) and the sums (empty in the last-iterate mode).
type Rows<'g> = Vec<(usize, &'g mut [f32], &'g mut [f32])>;

/// Every decision's rows of `game` (pre-order: the plan's `act_roff` order), sorted by offset.
fn rows_of<'g>(plan: &Plan, game: &'g mut Game) -> Rows<'g> {
    let mut out: Rows<'g> = Vec::with_capacity(plan.act_roff.len());
    let mut stack: Vec<&'g mut Node> = vec![&mut game.root];
    while let Some(node) = stack.pop() {
        match node {
            Node::Action(a) => {
                let ActionNode { regrets, strat_sum, children, .. } = &mut **a;
                let off = plan.act_roff[out.len()] as usize;
                if plan.li {
                    let row = if regrets.is_empty() { &mut strat_sum[..] } else { &mut regrets[..] };
                    out.push((off, row, &mut []));
                } else {
                    out.push((off, &mut regrets[..], &mut strat_sum[..]));
                }
                stack.extend(children.iter_mut().rev());
            }
            Node::Chance(c) => stack.extend(c.built_children_mut().iter_mut().rev()),
            _ => {}
        }
    }
    debug_assert_eq!(out.len(), plan.act_roff.len());
    out.sort_unstable_by_key(|r| r.0);
    out
}

/// The rows (of `rows`, sorted) that meet the chunk `[lo, lo + n)`, as an index range.
fn rows_in(rows: &Rows, lo: usize, n: usize) -> std::ops::Range<usize> {
    let a = rows.partition_point(|r| r.0 + r.1.len().max(r.2.len()) <= lo);
    let b = rows.partition_point(|r| r.0 < lo + n);
    a..b.max(a)
}

/// The part of a row at `off` (packed floats) inside the chunk `[lo, lo + n)`: (start in the row, start in the
/// chunk, floats), if any.
fn overlap(off: usize, len: usize, lo: usize, n: usize) -> Option<(usize, usize, usize)> {
    let a = off.max(lo);
    let b = (off + len).min(lo + n);
    (a < b).then(|| (a - off, a - lo, b - a))
}

/// The game's rows into the GPU's `regrets` / `ssum` buffers, chunk by chunk straight into wgpu's staging memory
/// (each chunk submitted and waited for, so at most one chunk of staging is held).
fn upload_rows(device: &wgpu::Device, queue: &wgpu::Queue, plan: &Plan, game: &mut Game, bufs: [&wgpu::Buffer; 2], chunk: u64) -> Result<(), String> {
    let per = (chunk / 4).max(1) as usize;
    let rows = rows_of(plan, game);
    let sets: &[(bool, &wgpu::Buffer)] = if plan.li { &[(false, bufs[0])] } else { &[(false, bufs[0]), (true, bufs[1])] };
    for &(sums, buf) in sets {
        let mut lo = 0usize;
        while lo < plan.entries {
            let n = per.min(plan.entries - lo);
            {
                let size = wgpu::BufferSize::new(n as u64 * 4).expect("a chunk of one float or more");
                let mut view = queue.write_buffer_with(buf, lo as u64 * 4, size).ok_or("GPU: no staging memory for the upload")?;
                for (off, r, s) in &rows[rows_in(&rows, lo, n)] {
                    let row: &[f32] = if sums { s } else { r };
                    if let Some((a, b, m)) = overlap(*off, row.len(), lo, n) {
                        view.slice(4 * b..4 * (b + m)).copy_from_slice(bytemuck::cast_slice(&row[a..a + m]));
                    }
                }
            }
            queue.submit([]);
            device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("GPU: {e}"))?;
            lo += n;
        }
    }
    Ok(())
}

impl WgpuSolver {
    /// Whether a GPU adapter is there.
    pub fn available() -> bool {
        adapter().is_ok()
    }

    /// Flatten `game` onto the GPU (chip EV or a utility table, no bunching, no locks, f32 storage with or without
    /// strategy sums), starting from its current regrets, sums and iteration count.
    pub fn new(game: &mut Game) -> Result<WgpuSolver, String> {
        Self::with_options(game, None)
    }

    /// `new` with an explicit unit target (tests; default: the best cut, or `THETA_GPU_SUBTREE_UNITS`).
    pub fn with_options(game: &mut Game, units: Option<usize>) -> Result<WgpuSolver, String> {
        Self::build(game, units, true, force_checked(), false, CHUNK)
    }

    /// `new`, a suit-isomorphic (reduced) tree expanded to the full one first when `keep_reduced` is false (the path
    /// before 2026-12-20; differential tests, A/B). By default a reduced tree stays reduced, its left-out cards read
    /// through their twins as the CPU does (`subtree_plan::Plan::mir`).
    pub fn with_isomorphism(game: &mut Game, keep_reduced: bool) -> Result<WgpuSolver, String> {
        Self::build(game, None, keep_reduced, force_checked(), false, CHUNK)
    }

    /// `with_options`; `keep_reduced`: as [`with_isomorphism`](Self::with_isomorphism); `checked`: wgpu's
    /// bounds-checked shader whatever the plan (the tests' reference); `poison`: the NaN-filled workgroup rows of
    /// [`shader_source`] (the tests); `chunk`: the staging chunk in bytes (a multiple of 4; tests make it small so that
    /// rows straddle chunks).
    fn build(game: &mut Game, units: Option<usize>, keep_reduced: bool, checked: bool, poison: bool, chunk: u64) -> Result<WgpuSolver, String> {
        // Locks are on the Metal and CubeCL kernels only (the owner 2026-12-20: no new features in this kernel, a
        // retirement candidate): refused with the reason, before the game is touched.
        if subtree_plan::has_locks(game) {
            return Err("node locks are not on the WGSL kernel (THETA_GPU_KERNEL=cubecl runs them)".into());
        }
        let li = subtree_plan::prepare_with(game, false, keep_reduced)?;
        let gpu = shared()?;
        let info = gpu.info.clone();
        let limits = gpu.limits.clone();
        let order = subtree_plan::preorder(game);
        let plan = Plan::build(game, &order, PlanOptions { units, cap: usize::MAX, arena_offsets: false, li, rows8: false, fp8_arena_offsets: false, rows16: false })?;
        let maxh = plan.maxh;
        // Threads: one hand per thread up to the adapter's limit, else the fewest hands per thread it allows.
        let max_tg = (limits.max_compute_invocations_per_workgroup.min(limits.max_compute_workgroup_size_x) as usize).min(1024) / 32 * 32;
        if max_tg < 32 {
            return Err(format!("GPU {}: {max_tg} threads per workgroup, the kernel needs 32 or more", info.name));
        }
        let hpt = maxh.div_ceil(max_tg);
        if hpt > 4 {
            return Err(format!("GPU {}: {max_tg} threads per workgroup is too few for {maxh} hands", info.name));
        }
        let tg = maxh.div_ceil(hpt).div_ceil(32) * 32;
        let parts = (tg / 52).max(1);
        let wg_limit = limits.max_compute_workgroup_storage_size as usize;
        let mirrors = !plan.mir.is_empty();
        let nb = if workgroup_bytes(maxh, tg, 2, parts, mirrors) <= wg_limit && std::env::var("THETA_GPU_SUBTREE_NB").map_or(true, |v| v != "1") { 2 } else { 1 };
        let need = workgroup_bytes(maxh, tg, nb, parts, mirrors);
        if need > wg_limit {
            return Err(format!("GPU {}: the kernel needs {need} bytes of workgroup memory for {maxh} hands, the adapter has {wg_limit}", info.name));
        }
        // One read-only table of u32 words: a header with each table's offset (words 0 to 12, in the shader's order),
        // the node tables, the hands, the weights, the sweep layouts, the units, the coefficients, a reduced tree's
        // left-out cards, the hand permutations and the orbit representatives.
        let mut tab: Vec<u32> = vec![0; 13];
        let mut slot = 0usize;
        let mut put = |_name: &'static str, words: Vec<u32>, tab: &mut Vec<u32>| {
            tab[slot] = tab.len() as u32;
            slot += 1;
            tab.extend(words);
        };
        put("OFF_NODES", plan.nodes.iter().flat_map(|g| g.words()).collect(), &mut tab);
        put("OFF_TOPT", plan.topt.iter().flat_map(|g| g.words()).collect(), &mut tab);
        put("OFF_HANDS", plan.hands.clone(), &mut tab);
        put("OFF_WEIGHTS", words_f32(&plan.weights).collect(), &mut tab);
        put("OFF_OH", plan.oh.iter().flat_map(|o| [o.ps as u32 | (o.c0 as u32) << 16, o.c1 as u32]).collect(), &mut tab);
        put(
            "OFF_TH",
            plan.th
                .iter()
                .flat_map(|t| {
                    [
                        t.lo as u32 | (t.hi as u32) << 16,
                        t.lta as u32 | (t.lea as u32) << 16,
                        t.ena as u32 | (t.ltb as u32) << 16,
                        t.leb as u32 | (t.enb as u32) << 16,
                        t.same as u16 as u32,
                    ]
                })
                .collect(),
            &mut tab,
        );
        put("OFF_LOFF", plan.loff.clone(), &mut tab);
        put("OFF_SEG", plan.seg.iter().map(|&s| s as u32).collect(), &mut tab);
        put("OFF_UNITS", plan.units.clone(), &mut tab);
        put("OFF_COEF", plan.coefs.iter().flat_map(|c| c.map(f32::to_bits)).collect(), &mut tab);
        put("OFF_MIR", plan.mir.clone(), &mut tab);
        put("OFF_PERM", if mirrors { plan.perm.clone() } else { vec![] }, &mut tab);
        put("OFF_ORB", plan.orb.clone(), &mut tab);
        tab.push(0);
        let entries = plan.entries.max(1);
        let row_bytes = entries as u64 * 4;
        let vrow_bytes = (plan.slots as u64 * maxh as u64 * 4).max(16);
        let storage_limit = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
        for (what, b) in [("regret rows", row_bytes), ("tables", tab.len() as u64 * 4), ("value rows", vrow_bytes)] {
            if b > storage_limit {
                return Err(format!("GPU {}: the {what} need {b} bytes in one buffer, the adapter allows {storage_limit}", info.name));
            }
        }
        if limits.max_storage_buffers_per_shader_stage < 4 {
            return Err(format!("GPU {}: 4 storage buffers per shader needed", info.name));
        }
        if (plan.units.len() as u32) > limits.max_compute_workgroups_per_dimension {
            return Err(format!("GPU {}: {} units, the adapter dispatches {} workgroups at most", info.name, plan.units.len(), limits.max_compute_workgroups_per_dimension));
        }
        // The unchecked shader only for a plan whose every index is in range (`shader_bounds`).
        let checked = checked || {
            let b = shader_bounds(&plan, tg, hpt);
            debug_assert!(b.is_ok(), "the wgpu kernel's index bounds: {}", b.as_ref().err().map_or("", |e| e.as_str()));
            b.is_err()
        };
        let pipeline = gpu.pipeline(shader_source(&plan, tg, hpt, nb, parts, poison), checked)?;
        let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false });
        let rw = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        let tab_buf = buffer("theta tables", tab.len() as u64 * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        queue.write_buffer(&tab_buf, 0, bytemuck::cast_slice(&tab));
        let regrets = buffer("theta regrets", row_bytes, rw);
        let ssum = buffer("theta strategy sums", if li { 16 } else { row_bytes }, rw);
        let vrow = buffer("theta value rows", vrow_bytes, wgpu::BufferUsages::STORAGE);
        let params = buffer("theta params", PARAMS_STRIDE * MAX_BATCH as u64 * 4, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        drop(order);
        upload_rows(&device, &queue, &plan, game, [&regrets, &ssum], chunk)?;
        drop(tab);
        let half = (plan.entries as u64 * 4).div_ceil(2).next_multiple_of(4).clamp(4, (chunk / 2).max(4) / 4 * 4);
        let staging = [0, 1].map(|_| buffer("theta readback", half, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST));
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("theta subtree"),
            layout: &gpu.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &params, offset: 0, size: wgpu::BufferSize::new(32) }) },
                wgpu::BindGroupEntry { binding: 1, resource: tab_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: regrets.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: ssum.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: vrow.as_entire_binding() },
            ],
        });
        let bytes = tab_buf.size() as usize + row_bytes as usize * if li { 1 } else { 2 } + vrow_bytes as usize + params.size() as usize + 2 * half as usize;
        let s = WgpuSolver { gpu, device, queue, pipeline, bind, params, regrets, ssum, plan, tg, nb, iteration: game.iteration, info, bytes, checked, staging };
        s.check()?;
        Ok(s)
    }

    fn check(&self) -> Result<(), String> {
        match self.gpu.errors.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            Some(e) => Err(format!("GPU {}: {e}", self.info.name)),
            None => Ok(()),
        }
    }

    /// How the tree was cut.
    pub fn cut(&self) -> &Cut {
        &self.plan.cut
    }

    /// Units (workgroups of the first dispatch of a pass).
    pub fn units(&self) -> usize {
        self.plan.cut.units
    }

    /// Threads per workgroup.
    pub fn threads(&self) -> usize {
        self.tg
    }

    /// Sets of sweep rows in workgroup memory (2 when they fit: one barrier fewer per terminal).
    pub fn sweep_sets(&self) -> usize {
        self.nb
    }

    /// The adapter: name, backend (Vulkan, Dx12, Metal), type (discrete, integrated, CPU), driver.
    pub fn adapter(&self) -> &wgpu::AdapterInfo {
        &self.info
    }

    /// Whether the shader is wgpu's bounds-checked one (`THETA_WGPU_CHECKED=1`, the `checked-kernels` feature, or a
    /// plan `shader_bounds` rejected); otherwise the unchecked one.
    pub fn bounds_checked(&self) -> bool {
        self.checked
    }

    /// The game's rows are never wrapped in place (wgpu copies them).
    pub fn is_shared(&self) -> bool {
        false
    }

    /// Bytes held on the GPU (the copies of the rows included).
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// `count` iterations (batches of up to 64 per submission, fewer on big trees so that no submission runs long
    /// enough for a driver's watchdog), then waits for them.
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
        let per = (MAX_BATCH as usize).min((20_000 / self.plan.cut.terminals.max(1)).max(1)) as u32;
        let units = self.plan.units.len() as u32;
        let mut left = count;
        while left > 0 {
            let batch = left.min(per);
            left -= batch;
            let mut words: Vec<u8> = vec![0; (PARAMS_STRIDE * batch as u64 * 4) as usize];
            let mut slots = 0u64;
            let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("theta subtree") });
            {
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("theta subtree"), timestamp_writes: None });
                pass.set_pipeline(&self.pipeline);
                for _ in 0..batch {
                    self.iteration += 1;
                    let t = self.iteration as f64;
                    let prev = t - 1.0;
                    let pos = if prev > 0.0 {
                        let q = prev * prev.sqrt();
                        (q / (q + 1.0)) as f32
                    } else {
                        0.0
                    };
                    let neg = if prev > 0.0 && !self.plan.li { 0.5f32 } else { 0.0 };
                    let gamma = {
                        let r = prev / t;
                        (r * r) as f32
                    };
                    for trav in 0..2u32 {
                        for top in 0..2u32 {
                            if top == 1 && self.plan.single {
                                continue;
                            }
                            let p = [trav, self.plan.n[0], self.plan.n[1], pos.to_bits(), neg.to_bits(), gamma.to_bits(), top, 0];
                            let at = (slots * PARAMS_STRIDE) as usize;
                            for (i, w) in p.iter().enumerate() {
                                words[at + 4 * i..at + 4 * i + 4].copy_from_slice(&w.to_le_bytes());
                            }
                            pass.set_bind_group(0, &self.bind, &[(slots * PARAMS_STRIDE) as u32]);
                            pass.dispatch_workgroups(if top == 1 { 1 } else { units }, 1, 1);
                            slots += 1;
                        }
                    }
                }
            }
            self.queue.write_buffer(&self.params, 0, &words[..(slots * PARAMS_STRIDE) as usize]);
            self.queue.submit([enc.finish()]);
        }
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("GPU {}: {e}", self.info.name))?;
        self.check()
    }

    /// The GPU's rows back into `game`'s rows (the game this solver was built from): the regrets (`regrets`, the
    /// last-iterate mode's row) and the sums (`sums`; none in that mode). Chunk by chunk through the two kept staging
    /// buffers: while the CPU copies one chunk from mapped memory straight into the rows it covers (in parallel, the
    /// rows are disjoint), the GPU copies the next chunk into the other buffer.
    fn read_rows(&self, game: &mut Game, regrets: bool, sums: bool) -> Result<(), String> {
        use rayon::prelude::*;
        game.unpark_last_iterate();
        let mut rows = rows_of(&self.plan, game);
        let per = (self.staging[0].size() / 4) as usize;
        let name = &self.info.name;
        type Done = Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>>;
        for (is_sums, buf, wanted) in [(false, &self.regrets, regrets), (true, &self.ssum, sums && !self.plan.li)] {
            if !wanted || self.plan.entries == 0 {
                continue;
            }
            let chunks: Vec<(usize, usize)> = (0..self.plan.entries).step_by(per).map(|lo| (lo, per.min(self.plan.entries - lo))).collect();
            // Chunk k's copy into staging[k % 2], then its mapping requested.
            let start = |k: usize| -> (Option<wgpu::SubmissionIndex>, Done) {
                let (lo, n) = chunks[k];
                let st = &self.staging[k % 2];
                let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("theta readback") });
                enc.copy_buffer_to_buffer(buf, lo as u64 * 4, st, 0, n as u64 * 4);
                let idx = self.queue.submit([enc.finish()]);
                let done: Done = Arc::new(Mutex::new(None));
                let d = done.clone();
                st.slice(..n as u64 * 4).map_async(wgpu::MapMode::Read, move |r| *d.lock().unwrap_or_else(|p| p.into_inner()) = Some(r));
                (idx, done)
            };
            let mut inflight = std::collections::VecDeque::new();
            for k in 0..chunks.len().min(2) {
                inflight.push_back(start(k));
            }
            for k in 0..chunks.len() {
                let (lo, n) = chunks[k];
                let (idx, done) = inflight.pop_front().expect("a chunk in flight");
                self.device.poll(wgpu::PollType::Wait { submission_index: idx, timeout: None }).map_err(|e| format!("GPU {name}: {e}"))?;
                match done.lock().unwrap_or_else(|p| p.into_inner()).take() {
                    Some(Ok(())) => {}
                    Some(Err(e)) => return Err(format!("GPU {name}: readback failed ({e})")),
                    None => return Err(format!("GPU {name}: readback did not finish")),
                }
                let st = &self.staging[k % 2];
                {
                    let view = st.slice(..n as u64 * 4).get_mapped_range().map_err(|e| format!("GPU {name}: readback ({e})"))?;
                    let bytes: &[u8] = &view;
                    let r = rows_in(&rows, lo, n);
                    rows[r].par_iter_mut().with_min_len(64).for_each(|(off, rg, sm)| {
                        let row: &mut [f32] = if is_sums { sm } else { rg };
                        if let Some((a, b, m)) = overlap(*off, row.len(), lo, n) {
                            bytemuck::cast_slice_mut::<f32, u8>(&mut row[a..a + m]).copy_from_slice(&bytes[4 * b..4 * (b + m)]);
                        }
                    });
                }
                st.unmap();
                if k + 2 < chunks.len() {
                    inflight.push_back(start(k + 2));
                }
            }
        }
        self.check()
    }

    /// The regrets, sums and iteration count back into `game` (the game this solver was built from).
    pub fn write_back(&self, game: &mut Game) -> Result<(), String> {
        self.read_rows(game, true, true)?;
        game.iteration = self.iteration;
        Ok(())
    }

    /// During a run (the solve loop reads the game between chunks): what the readers use, the strategy sums (the
    /// last-iterate mode: the regrets, which stand in for them), and the iteration count. The regrets of the sums'
    /// mode stay on the GPU until `write_back` / `finish` (as the breadth-first Metal kernel's `sync_strategy_sums`).
    pub fn sync_strategy_sums(&self, game: &mut Game) -> Result<(), String> {
        self.read_rows(game, self.plan.li, true)?;
        game.iteration = self.iteration;
        Ok(())
    }

    /// Whether this solver runs the last-iterate mode (DCFR+ without sums: low_memory).
    pub fn is_last_iterate(&self) -> bool {
        self.plan.li
    }

    /// The end of a run: the state back into the game.
    pub fn finish(self, game: &mut Game) -> Result<(), String> {
        self.write_back(game)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::{Node, TreeConfig};

    /// Whether the GPU tests run: an adapter is there, or `THETA_GPU_TEST=1` makes a missing one fail the test.
    fn gpu_or_skip() -> bool {
        match adapter() {
            Ok(a) => {
                let i = a.get_info();
                eprintln!("adapter: {} ({:?}, {:?}, {} {})", i.name, i.backend, i.device_type, i.driver, i.driver_info);
                true
            }
            Err(e) => {
                assert!(std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and {e}");
                eprintln!("{e}: skipped");
                false
            }
        }
    }

    /// `THETA_GPU_TEST_SPOTS=small`: only the smallest river (Ks7d2c5h9s, one bet size), for a slow adapter (CI's
    /// WARP compiles a deep tree's kernel for many minutes); everything else runs every spot.
    fn small_only() -> bool {
        std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small")
    }

    /// `THETA_GPU_TEST_SPOTS=medium` (slow software adapters such as lavapipe): fewer of the large spots.
    fn medium_only() -> bool {
        std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "medium")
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

    /// Average strategies entry by entry (the strategy sums normalised per hand), and each entry's sum total.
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

    /// Largest and reach-weighted mean difference of the average strategies of two games.
    fn strategy_gaps(a: &Game, b: &Game) -> (f32, f64) {
        let (mut x, mut y) = (vec![], vec![]);
        averages(&a.root, &mut x);
        averages(&b.root, &mut y);
        assert_eq!(x.len(), y.len());
        let worst = x.iter().zip(&y).map(|(p, q)| (p.0 - q.0).abs()).fold(0.0f32, f32::max);
        let w: f64 = x.iter().map(|p| p.1 as f64).sum();
        let mean = x.iter().zip(&y).map(|(p, q)| ((p.0 - q.0).abs() * p.1) as f64).sum::<f64>() / w;
        (worst, mean)
    }

    /// 60 iterations on the CPU and on the wgpu kernel: exploitability and EVs within 0.2 % of the pot, and the average
    /// strategies every entry within 0.01 (`strict`, rivers), else the reach-weighted mean gap under 6e-3 (turns: exact
    /// ties the CPU's f64 sums keep and f32 splits; the breadth-first Metal path measured 5.77e-3, the Metal subtree
    /// kernel 1.25e-3; results/gpu_subtree_2026-12-18).
    fn compare(make: &dyn Fn() -> Game, units: Option<usize>, strict: bool, what: &str) {
        let (mut cpu, mut g) = (make(), make());
        for _ in 0..60 {
            cpu.iterate();
        }
        let mut s = WgpuSolver::with_options(&mut g, units).unwrap();
        let cut = s.cut().clone();
        s.iterate(25).unwrap();
        s.iterate(35).unwrap();
        s.finish(&mut g).unwrap();
        assert_eq!(g.iteration, 60);
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        let tol = 2e-3 * cpu.cfg.pot;
        let (worst, mean) = strategy_gaps(&cpu, &g);
        eprintln!("{what}: {cut:?}; exploitability {ec:.6} vs {eg:.6}, OOP EV {:.6} vs {:.6}, strategy gap largest {worst:.2e} mean {mean:.2e}", vc[0], vg[0]);
        assert!((ec - eg).abs() < tol, "{what}: exploitability {ec} vs {eg}");
        assert!((vc[0] - vg[0]).abs() < tol && (vc[1] - vg[1]).abs() < tol, "{what}: {vc:?} vs {vg:?}");
        if strict {
            assert!(worst < 1e-2, "{what}: strategy gap {worst}");
        } else {
            assert!(mean < 6e-3, "{what}: mean strategy gap {mean}");
        }
    }

    /// The wgpu kernel tracks the CPU's DCFR (with rake) on rivers cut into one unit, a few and many; with every hand
    /// in both ranges (1081 combos: two hands per thread when the adapter allows fewer than 1081 threads); on a turn
    /// (chance nodes in the units and in the top tree).
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_matches_the_cpu_kernel() {
        if !gpu_or_skip() {
            return;
        }
        for (board, bets, cap) in [("Ks 7d 2c 5h 9s", vec![50.0], 2u32), ("Qh Jd 4c 4s 9h", vec![33.0, 75.0, 150.0], 3)] {
            let make = || game(board, &bets, cap, false);
            for units in [1, 4, 48] {
                compare(&make, Some(units), true, &format!("{board} units {units}"));
            }
            if small_only() {
                return;
            }
        }
        compare(&|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true), None, true, "wide river");
        for units in [1, 6, 48] {
            compare(&|| game("Ks 7d 2c 5h", &[50.0], 2, false), Some(units), false, &format!("turn units {units}"));
        }
    }

    /// Race detector: the kernel's arithmetic does not depend on the cut or on scheduling (each hand's sums in a fixed
    /// order in one thread, the prefix sums in fixed chunks), so every cut and every repeat gives the same bits:
    /// rivers, a 1081-hand river and a turn, 1, 4 and 48 units, each twice.
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_is_bit_identical_across_cuts_and_runs() {
        if !gpu_or_skip() {
            return;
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
        let spots: [(&str, Vec<f64>, u32, bool, u32); 3] =
            [("Qh Jd 4c 4s 9h", vec![33.0, 75.0, 150.0], 3, false, 40), ("Ks 7d 2c 5h 9s", vec![50.0], 2, !small_only(), 20), ("Ks 7d 2c 5h", vec![50.0], 2, false, 6)];
        for (board, bets, cap, wide, iters) in spots {
            if small_only() && board != "Ks 7d 2c 5h 9s" {
                continue;
            }
            let mut first: Option<Vec<u32>> = None;
            for units in [1, 4, 48] {
                for _ in 0..2 {
                    let mut g = game(board, &bets, cap, wide);
                    let mut s = WgpuSolver::with_options(&mut g, Some(units)).unwrap();
                    s.iterate(iters).unwrap();
                    s.finish(&mut g).unwrap();
                    let mut b = vec![];
                    bits(&g.root, &mut b);
                    match &first {
                        None => first = Some(b),
                        Some(f) => assert!(f == &b, "{board}: units {units} gave other bits"),
                    }
                }
            }
        }
    }

    /// The unchecked shader (no bounds checks, `create_shader_module_trusted`) gives the same bits as wgpu's checked
    /// one: rivers (one unit, many, 1081 hands), a turn, the last-iterate mode; and `shader_bounds` passes on each plan.
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_unchecked_matches_checked() {
        if !gpu_or_skip() {
            return;
        }
        use crate::kernel::{CfrVariant, KernelOptions};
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
        let li_game = |board: &str| {
            let mut g = crate::tree::build_without_sums(|| game(board, &[50.0], 2, false));
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        };
        type Make = Box<dyn Fn() -> Game>;
        let spots: Vec<(&str, Make, Option<usize>, u32)> = vec![
            ("river 1 unit", Box::new(|| game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false)), Some(1), 30),
            ("river 48 units", Box::new(|| game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false)), Some(48), 30),
            ("wide river", Box::new(|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true)), None, 20),
            ("turn", Box::new(|| game("Ks 7d 2c 5h", &[50.0], 2, false)), Some(6), 8),
            ("turn low_memory", Box::new(move || li_game("Ks 7d 2c 5h")), None, 8),
        ];
        for (what, make, units, iters) in spots.into_iter().take(if small_only() { 1 } else { 5 }) {
            let mut out = vec![];
            for checked in [true, false] {
                let mut g = make();
                let mut s = WgpuSolver::build(&mut g, units, false, checked, false, CHUNK).unwrap();
                if !checked {
                    shader_bounds(&s.plan, s.tg, s.plan.maxh.div_ceil(s.tg)).unwrap();
                }
                s.iterate(iters).unwrap();
                s.finish(&mut g).unwrap();
                let mut b = vec![];
                bits(&g.root, &mut b);
                out.push(b);
            }
            eprintln!("{what}: {} values, checked and unchecked {}", out[0].len(), if out[0] == out[1] { "the same bits" } else { "differ" });
            assert!(out[0] == out[1], "{what}: the unchecked shader gave other bits");
        }
    }

    /// The chunked copies (upload, `sync_strategy_sums`, `finish`) with tiny chunks, so that rows straddle chunk
    /// edges, give the same bits as one chunk: f32 with sums (a sync mid-run, then more iterations) and low_memory.
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_chunked_copies_keep_every_bit() {
        if !gpu_or_skip() {
            return;
        }
        use crate::kernel::{CfrVariant, KernelOptions};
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
        // small (WARP, which compiles a turn's kernel for many minutes and timed out here on 2026-12-20): the smallest
        // river; its rows still straddle the small chunks.
        let board = if small_only() { "Ks 7d 2c 5h 9s" } else { "Ks 7d 2c 5h" };
        for li in [false, true] {
            let make = || {
                if li {
                    let mut g = crate::tree::build_without_sums(|| game(board, &[50.0], 2, false));
                    g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
                    g
                } else {
                    game(board, &[50.0], 2, false)
                }
            };
            let mut out = vec![];
            for chunk in [CHUNK, 4 * 37, 4096 + 4] {
                let mut g = make();
                let mut s = WgpuSolver::build(&mut g, Some(6), false, false, false, chunk).unwrap();
                s.iterate(4).unwrap();
                s.sync_strategy_sums(&mut g).unwrap();
                let mid = g.exploitability_fast().0;
                g.park_last_iterate();
                s.iterate(3).unwrap();
                s.finish(&mut g).unwrap();
                let mut b = vec![];
                bits(&g.root, &mut b);
                out.push((b, mid.to_bits()));
            }
            assert!(out[1] == out[0] && out[2] == out[0], "li {li}: chunked copies changed the rows");
        }
    }

    /// `shader_bounds` catches a plan entry out of range (a row past the regrets, a layout past the tables, a unit's
    /// value slot), so the unchecked shader never sees it (no GPU needed).
    #[test]
    fn wgpu_shader_bounds_catch_bad_plans() {
        let g = game("Ks 7d 2c 5h", &[50.0], 2, false);
        let order = subtree_plan::preorder(&g);
        let plan = Plan::build(&g, &order, PlanOptions { units: Some(6), cap: usize::MAX, arena_offsets: false, li: false, rows8: false, fp8_arena_offsets: false, rows16: false }).unwrap();
        let tg = plan.maxh.div_ceil(32) * 32;
        shader_bounds(&plan, tg, 1).unwrap();
        let act = plan.nodes.iter().position(|g| g.kp & 15 == subtree_plan::ACTION).unwrap();
        let term = plan.nodes.iter().position(|g| g.kp & 15 == subtree_plan::SHOW).unwrap();
        let mut bad: Vec<(&str, Plan)> = vec![];
        let mut p = plan.clone();
        p.nodes[act].roff = plan.entries as u32;
        bad.push(("row", p));
        let mut p = plan.clone();
        p.nodes[term].lc = (plan.loff.len() / 4) as u32;
        bad.push(("layout", p));
        let mut p = plan.clone();
        p.nodes[plan.units[0] as usize].vslot = plan.slots;
        bad.push(("value slot", p));
        let mut p = plan.clone();
        p.th[0].ena = (2 * plan.maxh + 52) as u16;
        bad.push(("card place", p));
        let mut p = plan.clone();
        p.seg[5] = p.seg[4];
        bad.push(("segment", p));
        for (what, p) in bad {
            assert!(shader_bounds(&p, tg, 1).is_err(), "{what}: not caught");
        }
        assert!(shader_bounds(&plan, 1, 1).is_err(), "too few threads: not caught");
    }

    /// A river with tiny ranges (KK,65s vs QQ, as wgpu_bench's river_polar: 32 threads, one hand per thread, two
    /// actions at most): exploitability and EVs as the CPU's. NVIDIA driver 595.112.07 got this spot wrong (78.6 %
    /// of the pot against 0.005 %) through the kernel's nested private array, now flat.
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_matches_the_cpu_kernel_on_tiny_ranges() {
        if !gpu_or_skip() {
            return;
        }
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
        let (mut cpu, mut g) = (make(), make());
        for _ in 0..300 {
            cpu.iterate();
        }
        let mut s = WgpuSolver::new(&mut g).unwrap();
        s.iterate(300).unwrap();
        s.finish(&mut g).unwrap();
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        eprintln!("tiny ranges: exploitability {ec:.6} vs {eg:.6}, EV {vc:?} vs {vg:?}");
        assert!((ec - eg).abs() < 2e-3 * cpu.cfg.pot, "tiny ranges: exploitability {ec} vs {eg}");
        assert!((vc[0] - vg[0]).abs() < 2e-3 * cpu.cfg.pot && (vc[1] - vg[1]).abs() < 2e-3 * cpu.cfg.pot, "tiny ranges: {vc:?} vs {vg:?}");
    }

    /// The kernel reads no workgroup memory it did not write in the same sweep: with every sweep's workgroup rows
    /// filled with NaN first (`POISON`), the bits are the ones of the plain kernel, on a river, a 1081-hand river and
    /// a turn (the pipeline does not zero workgroup memory, so such a read would be undefined).
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_reads_no_unwritten_workgroup_memory() {
        if !gpu_or_skip() {
            return;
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
        let spots: [(&str, Vec<f64>, u32, bool, u32); 3] =
            [("Qh Jd 4c 4s 9h", vec![33.0, 75.0, 150.0], 3, false, 20), ("Ks 7d 2c 5h 9s", vec![50.0], 2, true, 10), ("Ks 7d 2c 5h", vec![50.0], 2, false, 4)];
        for (board, bets, cap, wide, iters) in spots.into_iter().take(if small_only() { 1 } else { 3 }) {
            let mut out = vec![];
            for poison in [false, true] {
                let mut g = game(board, &bets, cap, wide);
                let mut s = WgpuSolver::build(&mut g, None, false, false, poison, CHUNK).unwrap();
                s.iterate(iters).unwrap();
                s.finish(&mut g).unwrap();
                let mut b = vec![];
                bits(&g.root, &mut b);
                assert!(b.iter().all(|&x| f32::from_bits(x).is_finite()), "{board}: poison {poison}: a NaN");
                out.push(b);
            }
            assert!(out[0] == out[1], "{board}: the poisoned run gave other bits");
        }
    }

    /// ICM (a utility table, general-sum): per-player gains, values and every hand's EV at the root agree with the CPU
    /// kernel within the Metal kernels' bars, river and turn; the strategy sums read between chunks as the solve loop
    /// does.
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_matches_the_cpu_kernel_under_icm() {
        if !gpu_or_skip() {
            return;
        }
        const ITERS: u32 = 300;
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"].into_iter().take(if small_only() { 1 } else { 2 }) {
            let make = || {
                let mut g = game(board, &[50.0], 2, false);
                g.rake_fraction = 0.0;
                g.set_icm([150.0, 220.0], &[300.0, 80.0], &[50.0, 30.0, 20.0]).unwrap();
                g
            };
            let (mut cpu, mut g) = (make(), make());
            for _ in 0..ITERS {
                cpu.iterate();
            }
            let mut s = WgpuSolver::new(&mut g).unwrap();
            s.iterate(ITERS / 2).unwrap();
            s.sync_strategy_sums(&mut g).unwrap();
            let mid = g.exploitability_per_player();
            assert!(mid[0].is_finite() && mid[1].is_finite());
            s.iterate(ITERS / 2).unwrap();
            s.finish(&mut g).unwrap();
            let (gc, gg) = (cpu.exploitability_per_player(), g.exploitability_per_player());
            let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
            eprintln!("{board} ICM: gains {gc:?} vs {gg:?}, values {vc:?} vs {vg:?}");
            let tol = 0.01 + 0.1 * (gc[0] + gc[1]);
            for p in 0..2 {
                assert!((gc[p] - gg[p]).abs() < tol, "{board}: gains {gc:?} vs {gg:?}");
                assert!((vc[p] - vg[p]).abs() < tol, "{board}: values {vc:?} vs {vg:?}");
                let (ec, wc) = cpu.node_hand_evs("r:0", p).unwrap();
                let (eg, _) = g.node_hand_evs("r:0", p).unwrap();
                for h in 0..ec.len() {
                    if wc[h] > 0.0 && ec[h].is_finite() {
                        assert!((ec[h] - eg[h]).abs() < 0.05 + 0.1 * (gc[0] + gc[1]), "{board} player {p} hand {h}: {} vs {}", ec[h], eg[h]);
                    }
                }
            }
        }
    }

    /// low_memory (DCFR+ last iterate, no sums): regrets stay >= 0 and finite, exploitability and EVs agree with the
    /// CPU kernel within the Metal kernels' bars (a last iterate swings between equally correct runs), river and turn.
    /// On wgpu's Metal backend too: Theta's wgpu-hal copy compiles with IEEE math (third_party/README.md; under
    /// Metal's fast math this turn drifted to 0.49 against the CPU's 0.145).
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_low_memory_matches_the_cpu_kernel() {
        if !gpu_or_skip() {
            return;
        }
        use crate::kernel::{CfrVariant, KernelOptions};
        const ITERS: u32 = 200;
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"].into_iter().take(if small_only() { 1 } else { 2 }) {
            let make = || {
                let mut g = crate::tree::build_without_sums(|| game(board, &[50.0], 2, false));
                g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
                g
            };
            let (mut cpu, mut g) = (make(), make());
            for _ in 0..ITERS {
                cpu.iterate();
            }
            let mut s = WgpuSolver::new(&mut g).unwrap();
            assert!(s.is_last_iterate());
            s.iterate(ITERS / 2).unwrap();
            s.sync_strategy_sums(&mut g).unwrap();
            assert!(g.exploitability_fast().0.is_finite());
            s.iterate(ITERS / 2).unwrap();
            s.finish(&mut g).unwrap();
            assert_eq!(g.iteration, ITERS);
            fn rows(n: &Node, out: &mut Vec<f32>) {
                match n {
                    Node::Action(a) => {
                        out.extend(a.regrets.iter().chain(a.strat_sum.iter()).copied());
                        a.children.iter().for_each(|c| rows(c, out));
                    }
                    Node::Chance(c) => c.children().iter().for_each(|c| rows(c, out)),
                    _ => {}
                }
            }
            let mut r = vec![];
            rows(&g.root, &mut r);
            assert!(r.iter().all(|&x| x >= 0.0 && x.is_finite()), "{board}: a regret below 0 or not finite");
            let answer = |g: &Game| {
                let e = g.exploitability_per_player();
                (e[0] + e[1], g.ev_fast())
            };
            let ((ec, vc), (eg, vg)) = (answer(&cpu), answer(&g));
            eprintln!("{board} low_memory: exploitability {ec:.5} vs {eg:.5}, EV {vc:?} vs {vg:?}");
            assert!((ec - eg).abs() <= 0.25 * ec + 0.02, "{board}: exploitability {ec} vs {eg}");
            for p in 0..2 {
                assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?}");
            }
        }
    }

    /// Debugging aid: the first decisions (pre-order) whose regrets or sums differ from the CPU's after `SUBTREE_ITERS`
    /// iterations (`SUBTREE_UNITS` units, `SUBTREE_LI=1` the last-iterate mode, `SUBTREE_BOARD`).
    #[test]
    #[ignore = "debugging aid"]
    fn wgpu_first_difference() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let iters: u32 = std::env::var("SUBTREE_ITERS").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let units: usize = std::env::var("SUBTREE_UNITS").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let board = std::env::var("SUBTREE_BOARD").unwrap_or_else(|_| "Ks 7d 2c 5h".into());
        let li = std::env::var("SUBTREE_LI").is_ok_and(|v| v == "1");
        let make = || {
            if li {
                let mut g = crate::tree::build_without_sums(|| game(&board, &[50.0], 2, false));
                g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
                g
            } else {
                game(&board, &[50.0], 2, false)
            }
        };
        let (mut cpu, mut g) = (make(), make());
        for _ in 0..iters {
            cpu.iterate();
        }
        let mut s = WgpuSolver::with_options(&mut g, Some(units)).unwrap();
        eprintln!("{:?}", s.cut());
        s.iterate(iters).unwrap();
        s.finish(&mut g).unwrap();
        cpu.unpark_last_iterate();
        g.unpark_last_iterate();
        fn rows(n: &Node, d: usize, path: String, out: &mut Vec<(String, usize, Vec<f32>, Vec<f32>)>) {
            match n {
                Node::Action(a) => {
                    out.push((path.clone(), d, a.regrets.to_vec(), a.strat_sum.to_vec()));
                    for (i, c) in a.children.iter().enumerate() {
                        rows(c, d + 1, format!("{path} a{i}"), out);
                    }
                }
                Node::Chance(c) => {
                    for (ch, card) in c.children().iter().zip(c.cards.iter()) {
                        rows(ch, d + 1, format!("{path} c{card}"), out);
                    }
                }
                _ => {}
            }
        }
        let (mut rc, mut rg) = (vec![], vec![]);
        rows(&cpu.root, 0, String::new(), &mut rc);
        rows(&g.root, 0, String::new(), &mut rg);
        let mut shown = 0;
        for (x, y) in rc.iter().zip(&rg) {
            let dr = x.2.iter().zip(&y.2).map(|(a, b)| (a - b).abs() / (1.0 + a.abs())).fold(0.0f32, f32::max);
            let ds = x.3.iter().zip(&y.3).map(|(a, b)| (a - b).abs() / (1.0 + a.abs())).fold(0.0f32, f32::max);
            if dr > 1e-3 || ds > 1e-3 {
                let nh = x.2.len() / 2;
                let k = (0..x.2.len()).max_by(|&i, &j| ((x.2[i] - y.2[i]).abs()).partial_cmp(&(x.2[j] - y.2[j]).abs()).unwrap()).unwrap();
                eprintln!("{} depth {}: regrets {dr:.3e} sums {ds:.3e}; worst entry {k} (hand {}): cpu r {} gpu r {}", x.0, x.1, k % nh.max(1), x.2[k], y.2[k]);
                shown += 1;
                if shown > 12 {
                    break;
                }
            }
        }
        eprintln!("{} decisions, {shown} shown", rc.len());
    }

    /// The kernel refuses what it does not support, with the reason (no GPU needed for the checks before the adapter).
    #[test]
    fn wgpu_refuses_unsupported_games() {
        let mut g = game("Ks 7d 2c 5h 9s", &[50.0], 2, false);
        g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: false });
        let e = WgpuSolver::new(&mut g).err().unwrap();
        assert!(e.contains("dcfr"), "{e}");
    }

    /// The generated shader parses and validates (naga, no adapter needed) for a river, a turn and both modes, so a
    /// machine without any GPU still checks the WGSL.
    /// A suit-isomorphic (reduced) game: a paired rainbow or trips flop with all-in runouts and river bets, or a turn,
    /// with symmetric ranges.
    fn reduced(board: &str, li: bool) -> Game {
        built(board, li, true)
    }

    /// `reduced`'s game, built reduced or in full.
    fn built(board: &str, li: bool, isomorphic: bool) -> Game {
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
        let build = || Game::with_options(cfg.clone(), [&r, &r], crate::solver::BuildOptions { compressed: false, isomorphic }).unwrap();
        if li {
            let mut g = crate::tree::build_without_sums(build);
            g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        } else {
            build()
        }
    }

    /// The reduced tree on the wgpu kernel (the owner 2026-12-20): solved as it is, left-out cards read through their twins
    /// as the CPU does; it tracks the CPU's reduced solve and the expanded GPU solve (exploitability and EVs within 0.2
    /// % of the pot) and holds less GPU memory than the expanded tree.
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_reduced_trees_match_the_cpu() {
        if !gpu_or_skip() {
            return;
        }
        // A reduced tree needs a chance node (a turn at least), whose kernel a software adapter like WARP compiles for
        // many minutes (THETA_GPU_TEST_SPOTS=small: the smallest river's tests only; it timed out the windows-warp job
        // on 2026-12-20). lavapipe and real GPUs run it.
        if small_only() {
            eprintln!("skipped: THETA_GPU_TEST_SPOTS=small (a reduced tree needs a turn)");
            return;
        }
        // medium (lavapipe, which timed out on main's CI with all four): the smallest paired flop and the two-tone turn.
        let boards: &[&str] = if medium_only() { &["7c 7d 7h", "Kh 9h 5d 2d"] } else { &["7c 7d Ah", "7c 7d 7h", "Ks Kd 5h", "Kh 9h 5d 2d"] };
        for &board in boards {
            for li in [false, true] {
                let mut cpu = reduced(board, li);
                let mut g = reduced(board, li);
                let mut s = WgpuSolver::new(&mut g).unwrap();
                assert!(g.is_isomorphic(), "{board}: expanded");
                let rb = s.bytes();
                // The path before: the full tree built as such.
                let mut f = built(board, li, false);
                let mut t = WgpuSolver::new(&mut f).unwrap();
                let fb = t.bytes();
                eprintln!("{board} li {li}: bytes reduced {rb} vs full {fb}");
                assert!(rb < fb, "{board} li {li}: {rb} vs {fb}");
                if li {
                    // The last iterate: the best of the checkpoints (`crate::li_best`).
                    let (cb, cl) = crate::li_best(&mut cpu, |g, n| (0..n).for_each(|_| g.iterate()));
                    let (gb, gl) = crate::li_best(&mut g, |g, n| {
                        s.iterate(n).unwrap();
                        s.sync_strategy_sums(g).unwrap();
                        g.park_last_iterate();
                    });
                    s.finish(&mut g).unwrap();
                    eprintln!("  best exploitability: wgpu reduced {gb:.5}, CPU reduced {cb:.5}");
                    assert!(gb <= 1.5 * cb + 2e-4 * cpu.cfg.pot, "{board}: wgpu reduced best {gb} vs CPU best {cb}");
                    let (vg, vc) = (g.ev_fast(), cpu.ev_fast());
                    assert!((0..2).all(|p| (vg[p] - vc[p]).abs() <= gl + cl), "{board}: EV {vg:?} vs {vc:?}");
                    continue;
                }
                for _ in 0..40 {
                    cpu.iterate();
                }
                s.iterate(40).unwrap();
                s.finish(&mut g).unwrap();
                t.iterate(40).unwrap();
                t.finish(&mut f).unwrap();
                for (name, x) in [("CPU reduced", &cpu), ("wgpu full", &f)] {
                    match crate::gpu_answer_agrees(&g, x) {
                        Ok(w) => eprintln!("  vs {name}: {w}"),
                        Err(w) => panic!("{board}: wgpu reduced vs {name}: {w}"),
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "experiment"]
    fn wgpu_li_reduced_over_time() {
        let (mut cpu, mut red, mut full) = (built("Ks Kd 5h", true, true), built("Ks Kd 5h", true, true), built("Ks Kd 5h", true, false));
        let mut sr = WgpuSolver::new(&mut red).unwrap();
        let mut sf = WgpuSolver::new(&mut full).unwrap();
        let mut done = 0u32;
        for step in [100u32, 200, 400, 600, 800, 1200, 1600] {
            while done < step {
                cpu.iterate();
                done += 1;
            }
            let k = if step == 100 { 100 } else { step - [100u32, 200, 400, 600, 800, 1200, 1600][[100u32, 200, 400, 600, 800, 1200, 1600].iter().position(|&x| x == step).unwrap() - 1] };
            sr.iterate(k).unwrap();
            sf.iterate(k).unwrap();
            sr.sync_strategy_sums(&mut red).unwrap();
            sf.sync_strategy_sums(&mut full).unwrap();
            red.park_last_iterate();
            full.park_last_iterate();
            let e = |g: &Game| g.exploitability_fast().0;
            eprintln!("{step}: CPU {:.5} wgpu reduced {:.5} wgpu full {:.5}", e(&cpu), e(&red), e(&full));
            red.unpark_last_iterate();
            full.unpark_last_iterate();
        }
    }

    #[test]
    fn wgpu_shader_validates() {
        for (board, li) in [("Ks 7d 2c 5h 9s", false), ("Ks 7d 2c 5h", false), ("Ks 7d 2c 5h", true), ("Kh 9h 5d 2d", false)] {
            let mut g = game(board, &[50.0], 2, true);
            if li {
                g = crate::tree::build_without_sums(|| game(board, &[50.0], 2, true));
                g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            }
            if board == "Kh 9h 5d 2d" {
                // A reduced turn: the left-out cards' path of the shader (MRSIZE = MAXH).
                g = reduced(board, false);
                assert!(g.is_isomorphic());
            }
            let li = subtree_plan::prepare_with(&mut g, false, true).unwrap();
            let order = subtree_plan::preorder(&g);
            let plan = Plan::build(&g, &order, PlanOptions { units: None, cap: usize::MAX, arena_offsets: false, li, rows8: false, fp8_arena_offsets: false, rows16: false }).unwrap();
            for (tg, hpt) in [(544, 2), (1088 / 2, 2), (64, 17)] {
                let parts = (tg / 52).max(1);
                let src = shader_source(&plan, tg, hpt, 1, parts, true);
                let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{board}: {}", e.emit_to_string(&src)));
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                    .validate(&module)
                    .unwrap_or_else(|e| panic!("{board}: {}", e.emit_to_string(&src)));
            }
        }
    }
}
