//! The CubeCL device every Theta GPU kernel written in CubeCL shares (feature `cubecl`; moved here from theta-postflop's
//! `gpu_cubecl` on 2026-12-23 so that theta-preflop's Monte Carlo kernel uses the same device choice without an
//! engine-to-engine dependency; theta-postflop re-exports these names): the process's one device ([`device`]: CUDA when built and
//! its driver starts, CubeCL's native Metal runtime where built, else its wgpu runtime on a device Theta requests itself, with
//! the adapter rule [`pick_adapter`]), and [`CubeBuf`], a device buffer of four-byte words with its length.

use crate::gpu_fault::{guard_holds, GUARD, GUARD_WORD};
/// CubeCL 0.11 keeps its `Runtime` trait out of the prelude (launches take a type-erased `Client`); the runtimes'
/// `client` constructor is that trait's.
pub use cubecl::__private::Runtime;
use cubecl::prelude::*;

/// Polls a future that the runtimes resolve without an executor.
#[cfg(not(target_os = "macos"))]
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(x) = f.as_mut().poll(&mut cx) {
            return x;
        }
        std::thread::yield_now();
    }
}

/// The client of runtime `R`'s default device.
pub fn client<R: Runtime>() -> Client
where
    R::Device: Default,
{
    R::client(&Default::default())
}

/// A client of CubeCL's wgpu runtime on the adapter [`pick_adapter`] chooses: on Vulkan with CubeCL's SPIR-V compiler or an
/// error, never WGSL (the owner 2026-12-24); on DX12, which has no other compiler, with WGSL on a device with no optional
/// features. Not on macOS: wgpu is not in a Mac build (the owner 2026-12-24; [`runtimes`]).
#[cfg(not(target_os = "macos"))]
pub fn wgpu_client_minimal() -> Result<Client, String> {
    wgpu_client_minimal_backend().map(|(c, _)| c)
}

/// What [`pick_adapter`] knows of a wgpu adapter: its name, its kind and its backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterKind {
    Discrete,
    Integrated,
    Virtual,
    /// A software adapter (Mesa lavapipe / llvmpipe, WARP).
    Cpu,
    Other,
}

/// The adapter to use among `adapters` (name, kind, backend name as wgpu prints it: "Vulkan", "Metal", "Dx12", "Gl"):
/// the one whose name contains `want` (`THETA_GPU_ADAPTER`, case ignored; none: an error listing what was found),
/// else the best kind, discrete, integrated, virtual, then software (`fallback`, `THETA_GPU_FALLBACK=1`: software
/// first), and for the same kind Vulkan, then Metal, then DX12 (DX12 needs DXC). GL adapters are never chosen
/// unless named. The rule of the retired WGSL kernel's adapter choice, kept for CubeCL (2026-12-22).
pub fn pick_adapter(
    adapters: &[(String, AdapterKind, String)],
    want: Option<&str>,
    fallback: bool,
) -> Result<usize, String> {
    let found = || {
        adapters
            .iter()
            .map(|(n, _, b)| format!("{n} ({b})"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if adapters.is_empty() {
        return Err("CubeCL wgpu: no adapter (no Vulkan, Metal or DX12 driver found)".into());
    }
    if let Some(w) = want.map(str::to_ascii_lowercase).filter(|w| !w.is_empty()) {
        return adapters
            .iter()
            .position(|(n, _, _)| n.to_ascii_lowercase().contains(&w))
            .ok_or_else(|| {
                format!(
                    "CubeCL wgpu: no adapter named like {w:?} (THETA_GPU_ADAPTER; found: {})",
                    found()
                )
            });
    }
    let rank = |(_, kind, backend): &(String, AdapterKind, String)| {
        let k = match kind {
            AdapterKind::Cpu if fallback => -1,
            AdapterKind::Discrete => 0,
            AdapterKind::Integrated => 1,
            AdapterKind::Virtual => 2,
            AdapterKind::Cpu => 3,
            AdapterKind::Other => 4,
        };
        let b = match backend.to_ascii_lowercase().as_str() {
            "vulkan" => 0,
            "metal" => 1,
            "dx12" => 2,
            _ => 3,
        };
        (k, b)
    };
    adapters
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            matches!(
                a.2.to_ascii_lowercase().as_str(),
                "vulkan" | "metal" | "dx12"
            )
        })
        .min_by_key(|(_, a)| rank(a))
        .map(|(i, _)| i)
        .ok_or_else(|| {
            format!(
                "CubeCL wgpu: no Vulkan, Metal or DX12 adapter (found: {})",
                found()
            )
        })
}

/// Why a Vulkan device is refused (the owner 2026-12-24: no WGSL): CubeCL would fall back to WGSL there without a word.
#[cfg(not(target_os = "macos"))]
const NO_SPIRV: &str = "this Vulkan driver lacks what CubeCL's SPIR-V kernels need (the Vulkan memory model with device scope, and \
    buffer device addresses; Vulkan 1.2 or later has both), and Theta does not fall back to WGSL. Update the GPU driver";

/// Why SwiftShader is refused, a Vulkan driver in software that comes with Chromium: CubeCL's SPIR-V kernels run there and give
/// wrong values (a river 43 % of the pot exploitable where Mesa's driver, WGSL and the CPU have 0.3 %; the kernels pass
/// Khronos' validator; results/no_wgsl_2026-12-24, "Independent review").
#[cfg(not(target_os = "macos"))]
const SWIFTSHADER: &str = "SwiftShader runs CubeCL's SPIR-V kernels wrongly (measured 2026-12-24); use Mesa's driver, or the CPU";

/// CubeCL picks its compiler when the runtime starts and names it in the client: on Vulkan anything but SPIR-V is refused.
/// DX12 has WGSL only (CubeCL has no other compiler for it).
#[cfg(not(target_os = "macos"))]
pub fn compiled_as_offered(vulkan: bool, name: &str) -> Result<(), String> {
    if vulkan && name != "wgpu<spirv>" {
        return Err(format!("CubeCL chose {name}: {NO_SPIRV}"));
    }
    Ok(())
}

/// Whether the adapter [`wgpu_client_minimal`] last chose is a CPU (software) adapter by its own kind.
#[cfg(not(target_os = "macos"))]
static WGPU_SOFTWARE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Whether that adapter is integrated: its buffers are in the host's memory, as a software adapter's are.
static WGPU_INTEGRATED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the device [`wgpu_client_minimal`] last made has f64 in its shaders. CubeCL says what the *adapter* lists, which a device
/// that was refused the feature does not have.
#[cfg(not(target_os = "macos"))]
static WGPU_F64: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The device with the optional features `wanted`, else the one without any: a driver that lists a feature and then refuses it
/// (Runpod's partly mounted NVIDIA one) must not take the kernels that do not need it off the GPU. With the features it has.
#[cfg(not(target_os = "macos"))]
fn plain_if_refused<T, E>(
    wanted: cubecl::wgpu::wgpu::Features,
    mut request: impl FnMut(cubecl::wgpu::wgpu::Features) -> Result<T, E>,
) -> Result<(T, cubecl::wgpu::wgpu::Features), E> {
    let none = cubecl::wgpu::wgpu::Features::empty();
    match request(wanted) {
        Err(_) if wanted != none => request(none).map(|d| (d, none)),
        answer => answer.map(|d| (d, wanted)),
    }
}

/// [`wgpu_client_minimal`] and the backend with its compiler ("vulkan-spirv", "dx12").
#[cfg(not(target_os = "macos"))]
fn wgpu_client_minimal_backend() -> Result<(Client, String), String> {
    use cubecl::wgpu::wgpu;
    let backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::all());
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    let mut all = block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let described: Vec<(String, AdapterKind, String)> = all
        .iter()
        .map(|a| {
            let i = a.get_info();
            let kind = match i.device_type {
                wgpu::DeviceType::DiscreteGpu => AdapterKind::Discrete,
                wgpu::DeviceType::IntegratedGpu => AdapterKind::Integrated,
                wgpu::DeviceType::VirtualGpu => AdapterKind::Virtual,
                wgpu::DeviceType::Cpu => AdapterKind::Cpu,
                wgpu::DeviceType::Other => AdapterKind::Other,
            };
            (i.name.clone(), kind, format!("{:?}", i.backend))
        })
        .collect();
    let want = std::env::var("THETA_GPU_ADAPTER").ok();
    let fallback = std::env::var("THETA_GPU_FALLBACK").is_ok_and(|v| v == "1");
    let pick = pick_adapter(&described, want.as_deref(), fallback)?;
    WGPU_SOFTWARE.store(described[pick].1 == AdapterKind::Cpu, std::sync::atomic::Ordering::Relaxed);
    WGPU_INTEGRATED.store(
        described[pick].1 == AdapterKind::Integrated,
        std::sync::atomic::Ordering::Relaxed,
    );
    let adapter = all.swap_remove(pick);
    let backend = adapter.get_info().backend;
    let what = format!("{} ({backend:?})", described[pick].0);
    let (device, queue) = match backend {
        wgpu::Backend::Vulkan if described[pick].0.contains("SwiftShader") => return Err(format!("CubeCL wgpu: {what}: {SWIFTSHADER}")),
        // SPIR-V needs device features wgpu's own request leaves off, so CubeCL makes the device.
        wgpu::Backend::Vulkan => block_on(cubecl::wgpu::vulkan::try_request_vulkan_device(&adapter))
            .map_err(|e| format!("CubeCL wgpu: no device on {what} ({e})"))?
            .ok_or_else(|| format!("CubeCL wgpu: {what}: {NO_SPIRV}"))?,
        // Doubles in shaders where the adapter has them (FGS's kernel); no other optional feature.
        wgpu::Backend::Dx12 => plain_if_refused(adapter.features() & wgpu::Features::SHADER_F64, |features| {
            block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("theta cubecl"),
                required_features: features,
                required_limits: adapter.limits(),
                ..Default::default()
            }))
        })
        .map(|(d, _)| d)
        .map_err(|e| format!("CubeCL wgpu: no device on {what} ({e})"))?,
        _ => return Err(format!("CubeCL wgpu: {what}: Theta runs on Vulkan or DX12 only")),
    };
    WGPU_F64.store(device.features().contains(wgpu::Features::SHADER_F64), std::sync::atomic::Ordering::Relaxed);
    let setup = cubecl::wgpu::WgpuSetup { instance, adapter, device, queue, backend };
    let dev = cubecl::wgpu::init_device(setup, Default::default());
    let client = <cubecl::wgpu::WgpuRuntime as Runtime>::client(&dev);
    compiled_as_offered(backend == wgpu::Backend::Vulkan, client.name()).map_err(|e| format!("CubeCL wgpu: {what}: {e}"))?;
    let label = if backend == wgpu::Backend::Vulkan { "vulkan-spirv" } else { "dx12" };
    Ok((client, label.to_string()))
}

/// The device a solver run uses (`gpu_kernel`'s CubeCL kernel): which runtime, the device's name, whether it is a
/// software GPU, and why a preferred runtime was not used.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    /// "cuda", "metal" (CubeCL's native Metal runtime) or "wgpu-vulkan-spirv" / "wgpu-dx12".
    pub runtime: String,
    /// The device as it names itself ("NVIDIA GeForce RTX 4090", "Apple M3 Pro", "llvmpipe (LLVM 19.1.1, 256 bits)").
    pub name: String,
    /// A software GPU (Mesa lavapipe / llvmpipe, Microsoft WARP): never faster than the CPU it runs on.
    pub software: bool,
    /// Its buffers take the host's memory (a software or an integrated GPU), so the copies a run makes count there.
    pub host_memory: bool,
    /// Its kernels can use f64.
    pub f64: bool,
    /// Why the preferred runtime was not used (CUDA built but its driver did not start): a loud note, never silent.
    pub fallback: Option<String>,
}

impl DeviceInfo {
    /// One line: "CubeCL cuda: NVIDIA GeForce RTX 4090" (and the fallback's reason).
    pub fn text(&self) -> String {
        match &self.fallback {
            Some(f) => format!("CubeCL {}: {} ({f})", self.runtime, self.name),
            None => format!("CubeCL {}: {}", self.runtime, self.name),
        }
    }
}

/// A device buffer of four-byte elements with its length, for the CubeCL kernels. The fields are private and the only
/// constructor uploads exactly `len` elements, so the length [`CubeBuf::arg`] states is always the buffer's own.
pub struct CubeBuf {
    h: cubecl::server::Handle,
    len: usize,
    /// Guard words behind the `len` elements: 0 or [`GUARD`].
    guard: usize,
}

impl CubeBuf {
    /// Uploads the words `f(0) .. f(n - 1)` (one zero word for `n` = 0), written straight into the upload's bytes.
    pub fn from_words(client: &Client, n: usize, f: impl Fn(usize) -> u32 + Sync) -> CubeBuf {
        Self::upload(client, n, 0, f)
    }

    /// [`Self::from_words`] with [`GUARD`] marked words behind them: for buffers a kernel writes.
    pub fn guarded(client: &Client, n: usize, f: impl Fn(usize) -> u32 + Sync) -> CubeBuf {
        Self::upload(client, n, GUARD, f)
    }

    fn upload(client: &Client, n: usize, guard: usize, f: impl Fn(usize) -> u32 + Sync) -> CubeBuf {
        use rayon::prelude::*;
        let len = n.max(1);
        let mut bytes = vec![0u8; (len + guard) * 4];
        bytes[..n * 4]
            .par_chunks_mut(1 << 20)
            .enumerate()
            .for_each(|(c, out)| {
                for (i, w) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    *w = f((c << 18) + i).to_le_bytes();
                }
            });
        for w in bytes[len * 4..].as_chunks_mut::<4>().0 {
            *w = GUARD_WORD.to_le_bytes();
        }
        CubeBuf {
            h: client.create(cubecl::bytes::Bytes::from_bytes_vec(bytes)),
            len,
            guard,
        }
    }

    /// A buffer of `n` words (at least 1) whose contents are not set: for kernels that write what is read back.
    pub fn empty(client: &Client, n: usize) -> CubeBuf {
        let len = n.max(1);
        CubeBuf {
            h: client.empty(4 * len),
            len,
            guard: 0,
        }
    }

    /// [`Self::empty`] with [`GUARD`] marked words behind it (only they are uploaded).
    pub fn empty_guarded(client: &Client, n: usize) -> CubeBuf {
        let len = n.max(1);
        let h = client.empty(4 * (len + GUARD));
        let marks = GUARD_WORD.to_le_bytes().repeat(GUARD);
        client.write(
            &h.clone().offset_start(4 * len as u64),
            cubecl::bytes::Bytes::from_bytes_vec(marks),
        );
        CubeBuf {
            h,
            len,
            guard: GUARD,
        }
    }

    /// Tests: changes the last guard word, as a kernel that wrote past the buffer would.
    #[doc(hidden)]
    pub fn spoil_guard(&self, client: &Client) {
        assert!(self.guard > 0, "no guard");
        client.write(
            &self
                .h
                .clone()
                .offset_start(4 * (self.len + self.guard - 1) as u64),
            cubecl::bytes::Bytes::from_bytes_vec(vec![0; 4]),
        );
    }

    /// The first `n` words of each buffer (0: none of them), in one read, and every guard: an error names the buffer a kernel
    /// wrote past. A buffer without a guard is only read.
    pub fn read_guarded(
        client: &Client,
        buffers: &[(&str, &CubeBuf, usize)],
    ) -> Result<Vec<Vec<u32>>, String> {
        let mut handles = Vec::new();
        for (_, b, n) in buffers {
            let (n, all) = ((*n).min(b.len), b.len + b.guard);
            if n > 0 {
                handles.push(b.h.clone().offset_end(4 * (all - n) as u64));
            }
            if b.guard > 0 {
                handles.push(b.h.clone().offset_start(4 * b.len as u64));
            }
        }
        let mut read = client
            .read(handles)
            .map_err(|e| format!("CubeCL: {e:?}"))?
            .into_iter();
        let mut words = |wanted: usize| -> Result<Vec<u32>, String> {
            let bytes = read.next().ok_or("CubeCL: a buffer was not read back")?;
            let w = bytes.as_chunks::<4>().0;
            if w.len() != wanted {
                return Err(format!("CubeCL: {} words read of {wanted}", w.len()));
            }
            Ok(w.iter().map(|&c| u32::from_le_bytes(c)).collect())
        };
        let mut out = Vec::with_capacity(buffers.len());
        for (what, b, n) in buffers {
            let n = (*n).min(b.len);
            out.push(if n > 0 { words(n)? } else { Vec::new() });
            if b.guard > 0 {
                guard_holds(&words(b.guard)?, what)?;
            }
        }
        Ok(out)
    }

    /// Elements (at least 1).
    pub fn len(&self) -> usize {
        self.len
    }

    /// Never: a buffer has at least one element.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The whole buffer, as f32.
    pub fn read_f32(&self, client: &Client) -> Result<Vec<f32>, String> {
        let bytes = client
            .read_one(self.h.clone().offset_end(4 * self.guard as u64))
            .map_err(|e| device_error(&e))?;
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f32::from_le_bytes(c))
            .collect())
    }

    /// The first `n` words of the buffer (a read copies `n` words, not the whole buffer), as u32.
    pub fn read_u32(&self, client: &Client, n: usize) -> Result<Vec<u32>, String> {
        let bytes = client
            .read_one(
                self.h
                    .clone()
                    .offset_end(((self.len + self.guard - n.min(self.len)) * 4) as u64),
            )
            .map_err(|e| device_error(&e))?;
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| u32::from_le_bytes(c))
            .collect())
    }

    /// The buffer as a launch argument.
    pub fn arg(&self) -> BufferArg {
        // SAFETY: every constructor made the handle from `len` four-byte elements (and `guard` more behind them), nothing
        // resizes it, and the fields are private.
        unsafe { BufferArg::from_raw_parts(self.h.clone(), self.len) }
    }

    /// The buffer as a launch argument of eight-byte elements (f64: low word first), two words each.
    pub fn arg_wide(&self) -> BufferArg {
        // SAFETY: as `arg`: the buffer holds `len` words, so at least `len / 2` eight-byte elements.
        unsafe { BufferArg::from_raw_parts(self.h.clone(), self.len / 2) }
    }
}

/// A runtime's error in one line. CubeCL lists every launch skipped after the first failure (thousands of lines on a flop);
/// the cause is what a reader needs: a buffer the device had no room for (CUDA's and wgpu's words for it) is said as such,
/// else the last of the causes it names.
pub fn device_error(e: &dyn std::fmt::Debug) -> String {
    let all = format!("{e:?}");
    let lines: Vec<&str> = all.lines().map(str::trim).collect();
    let cut = |l: &str| l.chars().take(300).collect::<String>();
    if let Some(l) = lines.iter().find(|l| l.contains("out of device memory") || l.contains("can't allocate buffer")) {
        return format!("CubeCL: not enough memory on the GPU ({})", cut(l));
    }
    let cause = lines.iter().rposition(|l| *l == "Caused by:").and_then(|i| lines.get(i + 1));
    format!("CubeCL: {}", cut(cause.or(lines.first()).unwrap_or(&"")))
}

/// The runtimes `THETA_CUBECL_RUNTIME` may name, in the order tried without it: on macOS CubeCL's native Metal runtime
/// and nothing else (wgpu is not in a Mac build); elsewhere CUDA (feature `gpu-cubecl-cuda`) when its driver
/// starts, else wgpu (`wgpu_client_minimal`: SPIR-V on Vulkan, WGSL on DX12).
pub fn runtimes() -> Vec<&'static str> {
    if cfg!(target_os = "macos") {
        vec!["metal"]
    } else if cfg!(feature = "cubecl-cuda") {
        vec!["cuda", "wgpu"]
    } else {
        vec!["wgpu"]
    }
}

/// A client of `runtime` ("cuda", "metal", "wgpu"), or why not. CubeCL panics when a runtime finds no device (CUDA's
/// `cuInit` failing, no Metal device): caught here and returned as the error.
fn client_of(runtime: &str) -> Result<(Client, String), String> {
    #[cfg_attr(
        not(any(feature = "cubecl-cuda", target_os = "macos")),
        allow(unused_variables)
    )]
    let caught = |f: &dyn Fn() -> Client| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|p| {
            let msg = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            format!(
                "CubeCL {runtime}: no device ({})",
                msg.lines().next().unwrap_or("the runtime panicked")
            )
        })
    };
    match runtime {
        #[cfg(feature = "cubecl-cuda")]
        "cuda" => {
            caught(&|| client::<cubecl::cuda::CudaRuntime>()).map(|c| (c, "cuda".to_string()))
        }
        #[cfg(target_os = "macos")]
        "metal" => {
            caught(&|| client::<cubecl::metal::MetalRuntime>()).map(|c| (c, "metal".to_string()))
        }
        #[cfg(not(target_os = "macos"))]
        "wgpu" => std::panic::catch_unwind(wgpu_client_minimal_backend)
            .unwrap_or_else(|_| Err("CubeCL wgpu: the runtime panicked".into()))
            .map(|(c, b)| (c, format!("wgpu-{b}"))),
        other => Err(crate::device::wgpu_refusal("", other, cfg!(target_os = "macos")).unwrap_or_else(|| {
            format!(
            "THETA_CUBECL_RUNTIME={other}: this theta has the CubeCL runtimes {}",
            runtimes().join(", ")
        )
        })),
    }
}

/// The process's CubeCL device (made on first use and kept, so its compiled kernels are reused by every later solve of
/// the same shape): `THETA_CUBECL_RUNTIME` when set, else the first runtime of [`runtimes`] that starts. Every runtime
/// that failed before the one used is named in [`DeviceInfo::fallback`] (and printed on stderr once).
pub fn device() -> Result<(Client, DeviceInfo), String> {
    static DEV: std::sync::OnceLock<Result<(Client, DeviceInfo), String>> =
        std::sync::OnceLock::new();
    DEV.get_or_init(|| {
        let asked = std::env::var("THETA_CUBECL_RUNTIME")
            .ok()
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_lowercase());
        let order: Vec<String> = match &asked {
            Some(r) => vec![r.clone()],
            None => runtimes().into_iter().map(str::to_string).collect(),
        };
        let mut failed: Vec<String> = vec![];
        for r in &order {
            match client_of(r) {
                Ok((c, label)) => {
                    let id = &c.properties().identity;
                    let name = if id.name.is_empty() {
                        c.name().to_string()
                    } else {
                        id.name.clone()
                    };
                    let lower = name.to_ascii_lowercase();
                    // By name, and (wgpu) by the adapter's own kind: a CPU adapter is software whatever its name.
                    let software = [
                        "llvmpipe",
                        "lavapipe",
                        "warp",
                        "swiftshader",
                        "basic render",
                    ]
                    .iter()
                    .any(|s| lower.contains(s));
                    #[cfg(not(target_os = "macos"))]
                    let software = software
                        || (r == "wgpu"
                            && WGPU_SOFTWARE.load(std::sync::atomic::Ordering::Relaxed));
                    let host_memory = software
                        || (r == "wgpu"
                            && WGPU_INTEGRATED.load(std::sync::atomic::Ordering::Relaxed));
                    let fallback = (!failed.is_empty()).then(|| failed.join("; "));
                    if let Some(f) = &fallback {
                        eprintln!("theta: GPU kernel: {f}; using CubeCL {r} instead");
                    }
                    let f64_listed = c
                        .properties()
                        .supports_type(cubecl::ir::ElemType::Float(cubecl::ir::FloatKind::F64));
                    // (The device wgpu made may lack what its adapter lists.)
                    #[cfg(not(target_os = "macos"))]
                    let f64_listed = f64_listed
                        && (r != "wgpu" || WGPU_F64.load(std::sync::atomic::Ordering::Relaxed));
                    let info = DeviceInfo {
                        f64: f64_listed,
                        runtime: label,
                        name,
                        software,
                        host_memory,
                        fallback,
                    };
                    return Ok((c, info));
                }
                Err(e) => failed.push(e),
            }
        }
        Err(failed.join("; "))
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev() -> Option<Client> {
        match device() {
            Ok((c, _)) => Some(c),
            Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => {
                panic!("THETA_GPU_TEST=1 and no CubeCL device: {e}")
            }
            Err(_) => None,
        }
    }

    /// What `CubeBuf::from_words` uploads is what the device holds: read back whole, and as a prefix (`read_u32`), the
    /// words are the ones written; the buffer's length is the one `arg` states (the unsafe site's invariant).
    #[test]
    fn cubebuf_holds_what_was_uploaded() {
        let Some(c) = dev() else { return };
        let words: Vec<u32> = (0..1000u32)
            .map(|i| i.wrapping_mul(2_654_435_761))
            .collect();
        let b = CubeBuf::from_words(&c, words.len(), |i| words[i]);
        assert_eq!(b.len(), 1000);
        assert_eq!(b.read_u32(&c, 1000).unwrap(), words);
        assert_eq!(b.read_u32(&c, 10).unwrap(), words[..10]);
        let e = CubeBuf::empty(&c, 0);
        assert_eq!(e.len(), 1);
        let z = CubeBuf::from_words(&c, 0, |_| 7);
        assert_eq!(z.len(), 1);
    }

    #[cube(launch)]
    fn write_at(out: &mut [u32], at: u32, n: u32) {
        let pos = ABSOLUTE_POS as u32;
        if pos < n {
            out[(at + pos) as usize] = 7u32;
        }
    }

    /// The second barrier: a kernel that writes to the end of a guarded buffer passes, one that writes a word further is told apart, by
    /// name; the guard is no part of what is read.
    #[test]
    fn a_write_past_a_guarded_buffer_is_seen() {
        let Some(c) = dev() else { return };
        let go = |b: &CubeBuf, at: usize, n: u32| {
            let (one, dim) = (CubeCount::Static(1, 1, 1), CubeDim::new_1d(64));
            write_at::launch(&c, one, dim, b.arg(), at as u32, n);
        };
        for n in [1, 100, 5000] {
            let filled = CubeBuf::guarded(&c, n, |i| i as u32);
            let empty = CubeBuf::empty_guarded(&c, n);
            for (what, b) in [("filled", &filled), ("empty", &empty)] {
                assert_eq!(b.len(), n);
                go(b, n - 1, 1);
                let got = CubeBuf::read_guarded(&c, &[(what, b, n), ("again", b, 0)]).unwrap();
                assert_eq!((got[0].len(), got[0][n - 1], got[1].len()), (n, 7, 0));
                assert_eq!(b.read_u32(&c, n).unwrap(), got[0]);
                assert_eq!(b.read_f32(&c).unwrap().len(), n);
                go(b, n + GUARD - 1, 1);
                let e = CubeBuf::read_guarded(&c, &[(what, b, n)]).unwrap_err();
                assert!(e.contains(&format!("`{what}`")), "{e}");
            }
            assert_eq!(
                filled.read_u32(&c, n).unwrap()[..n - 1],
                *(0..n as u32 - 1).collect::<Vec<_>>()
            );
        }
    }

    /// A driver that lists f64 and refuses it: the plain device postflop's kernels had before f64 was asked for.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_refused_feature_leaves_the_plain_device() {
        use cubecl::wgpu::wgpu::Features;
        let mut asked = vec![];
        let mut request = |f: Features| {
            asked.push(f);
            f.is_empty().then_some("plain").ok_or("refused")
        };
        assert_eq!(
            plain_if_refused(Features::SHADER_F64, &mut request),
            Ok(("plain", Features::empty()))
        );
        assert_eq!(asked, [Features::SHADER_F64, Features::empty()]);
        assert_eq!(
            plain_if_refused(Features::SHADER_F64, |_| Ok::<_, ()>("whole")),
            Ok(("whole", Features::SHADER_F64))
        );
        let mut tries = 0;
        let lost = plain_if_refused(Features::empty(), |_| {
            tries += 1;
            Err::<(), _>("lost")
        });
        assert_eq!((lost, tries), (Err("lost"), 1));
    }

    /// The adapter rule: a named adapter wins, else the best kind (discrete, integrated, virtual, software), Vulkan first.
    #[test]
    fn the_adapter_rule_prefers_real_gpus() {
        let a = |n: &str, k, b: &str| (n.to_string(), k, b.to_string());
        let list = [
            a("llvmpipe", AdapterKind::Cpu, "Vulkan"),
            a("NVIDIA L4", AdapterKind::Discrete, "Vulkan"),
            a("Apple M3", AdapterKind::Integrated, "Metal"),
        ];
        assert_eq!(pick_adapter(&list, None, false).unwrap(), 1);
        assert_eq!(pick_adapter(&list, None, true).unwrap(), 0);
        assert_eq!(pick_adapter(&list, Some("apple"), false).unwrap(), 2);
        assert!(pick_adapter(&list, Some("radeon"), false).is_err());
        assert!(pick_adapter(&[], None, false).is_err());
    }
}
