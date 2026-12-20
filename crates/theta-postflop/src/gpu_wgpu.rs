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
//!   and back at each `sync_strategy_sums` / `finish` (on a discrete GPU a copy is needed anyway).
//! - **Bounds-checked.** The shader is created with wgpu's checked path (every buffer index clamped); no `unsafe` in
//!   this module. The unchecked variant (`create_shader_module_trusted`) is a later A/B on real hardware.
//!
//! Supported as the Metal kernel: chip EV with rake, utility tables (ICM, bounties), DCFR with sums (f32) and DCFR+
//! last iterate without sums (low_memory), chance nodes (turns, flops). Refused with the reason: compact and 16-bit
//! storage, bunching, locks (`subtree_plan::prepare`).
//!
//! Environment: `THETA_GPU_ADAPTER` (a part of the adapter's name to pick, e.g. `nvidia`, `llvmpipe`),
//! `THETA_GPU_FALLBACK=1` (a software adapter), and wgpu's own `WGPU_BACKEND` (`vulkan`, `dx12`, `metal`),
//! `WGPU_DX12_COMPILER` (`dxc`, `fxc`).

use std::future::Future;
use std::sync::{Arc, Mutex};

use crate::subtree_plan::{self, Cut, Plan, PlanOptions};
use crate::Game;

const SHADER: &str = include_str!("gpu_wgpu.wgsl");
/// Bytes of one dispatch's parameters in the uniform buffer (a multiple of every adapter's offset alignment, 256).
const PARAMS_STRIDE: u64 = 256;
/// Most iterations encoded in one submission.
const MAX_BATCH: u32 = 64;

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
    /// The compiled kernel for `src` (from the cache, or compiled now).
    fn pipeline(&self, src: String) -> Result<wgpu::ComputePipeline, String> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        src.hash(&mut h);
        let key = h.finish();
        if let Some((_, p)) = self.pipelines.lock().unwrap_or_else(|p| p.into_inner()).iter().find(|(k, _)| *k == key) {
            return Ok(p.clone());
        }
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("theta subtree walk"), source: wgpu::ShaderSource::Wgsl(src.into()) });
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
}

/// The shader for `plan` with `tg` threads of `hpt` hands, `nb` sets of sweep rows.
/// Depends on the game's shape (depth, actions, hands) and the adapter's limits, never on the cut.
fn shader_source(plan: &Plan, tg: usize, hpt: usize, nb: usize, parts: usize) -> String {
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

fn words_f32(x: &[f32]) -> impl Iterator<Item = u32> + '_ {
    x.iter().map(|v| v.to_bits())
}

fn bytes_of(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn f32_bytes(x: &[f32]) -> Vec<u8> {
    x.iter().flat_map(|w| w.to_le_bytes()).collect()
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
        Self::build(game, units, true)
    }

    /// `new`, a suit-isomorphic (reduced) tree expanded to the full one first when `keep_reduced` is false (the path
    /// before 2026-12-20; differential tests, A/B). By default a reduced tree stays reduced, its left-out cards read
    /// through their twins as the CPU does (`subtree_plan::Plan::mir`).
    pub fn with_isomorphism(game: &mut Game, keep_reduced: bool) -> Result<WgpuSolver, String> {
        Self::build(game, None, keep_reduced)
    }

    fn build(game: &mut Game, units: Option<usize>, keep_reduced: bool) -> Result<WgpuSolver, String> {
        let li = subtree_plan::prepare_with(game, false, keep_reduced)?;
        let gpu = shared()?;
        let info = gpu.info.clone();
        let limits = gpu.limits.clone();
        let order = subtree_plan::preorder(game);
        let plan = Plan::build(game, &order, PlanOptions { units, cap: usize::MAX, arena_offsets: false, li, rows8: false, fp8_arena_offsets: false })?;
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
        let pipeline = gpu.pipeline(shader_source(&plan, tg, hpt, nb, parts))?;
        let (device, queue) = (gpu.device.clone(), gpu.queue.clone());
        let buffer = |label: &str, size: u64, usage: wgpu::BufferUsages| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false });
        let rw = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        let tab_buf = buffer("theta tables", tab.len() as u64 * 4, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        queue.write_buffer(&tab_buf, 0, &bytes_of(&tab));
        let regrets = buffer("theta regrets", row_bytes, rw);
        let ssum = buffer("theta strategy sums", if li { 16 } else { row_bytes }, rw);
        let vrow = buffer("theta value rows", vrow_bytes, wgpu::BufferUsages::STORAGE);
        let params = buffer("theta params", PARAMS_STRIDE * MAX_BATCH as u64 * 4, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let (r, s) = plan.gather_rows(&order);
        drop(order);
        if !r.is_empty() {
            queue.write_buffer(&regrets, 0, &f32_bytes(&r));
        }
        if !s.is_empty() {
            queue.write_buffer(&ssum, 0, &f32_bytes(&s));
        }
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
        let bytes = (tab.len() * 4) as usize + row_bytes as usize * if li { 1 } else { 2 } + vrow_bytes as usize + params.size() as usize;
        let s = WgpuSolver { gpu, device, queue, pipeline, bind, params, regrets, ssum, plan, tg, nb, iteration: game.iteration, info, bytes };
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

    /// A buffer's first `len` floats, read back.
    fn read(&self, buf: &wgpu::Buffer, len: usize) -> Result<Vec<f32>, String> {
        if len == 0 {
            return Ok(vec![]);
        }
        let size = len as u64 * 4;
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("theta readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("theta readback") });
        enc.copy_buffer_to_buffer(buf, 0, &staging, 0, size);
        self.queue.submit([enc.finish()]);
        let done: Arc<Mutex<Option<Result<(), wgpu::BufferAsyncError>>>> = Arc::new(Mutex::new(None));
        {
            let done = done.clone();
            staging.slice(..).map_async(wgpu::MapMode::Read, move |r| *done.lock().unwrap_or_else(|p| p.into_inner()) = Some(r));
        }
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("GPU {}: {e}", self.info.name))?;
        match done.lock().unwrap_or_else(|p| p.into_inner()).take() {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(format!("GPU {}: readback failed ({e})", self.info.name)),
            None => return Err(format!("GPU {}: readback did not finish", self.info.name)),
        }
        let out = {
            let view = staging.slice(..).get_mapped_range().map_err(|e| format!("GPU {}: readback ({e})", self.info.name))?;
            view.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
        };
        staging.unmap();
        self.check()?;
        Ok(out)
    }

    /// The regrets, sums and iteration count back into `game` (the game this solver was built from).
    pub fn write_back(&self, game: &mut Game) -> Result<(), String> {
        let r = self.read(&self.regrets, self.plan.entries)?;
        let s = if self.plan.li { vec![] } else { self.read(&self.ssum, self.plan.entries)? };
        self.plan.scatter_rows(game, &r, &s);
        game.iteration = self.iteration;
        Ok(())
    }

    /// During a run (the solve loop reads the game between chunks): the same as `write_back`.
    pub fn sync_strategy_sums(&self, game: &mut Game) -> Result<(), String> {
        self.write_back(game)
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

    /// Whether this test runs on wgpu's Metal backend, which compiles with fast math on.
    fn metal_fast_math() -> bool {
        adapter().is_ok_and(|a| a.get_info().backend == wgpu::Backend::Metal)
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
            if metal_fast_math() && board.len() == 11 {
                // wgpu compiles Metal shaders with fast math (approximate division): a turn's last iterate drifts
                // (0.145 vs 0.49 after 200 iterations on the M3 Pro), the river does not; macOS solves on the native
                // Metal kernel (fast math off), so only Vulkan and DX12 are held to the bars here.
                eprintln!("  wgpu on Metal (fast math): the turn's bars are not checked");
                continue;
            }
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

    /// The reduced tree on the wgpu kernel (Kevin 2026-12-20): solved as it is, left-out cards read through their twins
    /// as the CPU does; it tracks the CPU's reduced solve and the expanded GPU solve (exploitability and EVs within 0.2
    /// % of the pot) and holds less GPU memory than the expanded tree.
    #[test]
    #[cfg_attr(miri, ignore = "wgpu (calls into the GPU driver), which Miri cannot run")]
    fn wgpu_reduced_trees_match_the_cpu() {
        if !gpu_or_skip() {
            return;
        }
        let boards: &[&str] = if small_only() { &["Kh 9h 5d 2d"] } else { &["7c 7d Ah", "7c 7d 7h", "Ks Kd 5h", "Kh 9h 5d 2d"] };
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
            let plan = Plan::build(&g, &order, PlanOptions { units: None, cap: usize::MAX, arena_offsets: false, li, rows8: false, fp8_arena_offsets: false }).unwrap();
            for (tg, hpt) in [(544, 2), (1088 / 2, 2), (64, 17)] {
                let parts = (tg / 52).max(1);
                let src = shader_source(&plan, tg, hpt, 1, parts);
                let module = naga::front::wgsl::parse_str(&src).unwrap_or_else(|e| panic!("{board}: {}", e.emit_to_string(&src)));
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                    .validate(&module)
                    .unwrap_or_else(|e| panic!("{board}: {}", e.emit_to_string(&src)));
            }
        }
    }
}
