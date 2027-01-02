//! The CubeCL device every Theta GPU kernel written in CubeCL shares (feature `cubecl`; moved here from theta-postflop's
//! `gpu_cubecl` on 2026-12-23 so that theta-preflop's Monte Carlo kernel uses the same device choice without an
//! engine-to-engine dependency; theta-postflop re-exports these names): the process's one device ([`device`]: CUDA when built and
//! its driver starts, CubeCL's native Metal runtime where built, else its wgpu runtime on a device Theta requests itself, with
//! the adapter rule [`pick_adapter`]), and [`CubeBuf`], a device buffer of four-byte words with its length.

#[cfg(not(target_os = "macos"))]
use crate::error::Context;
use crate::error::Error;
use crate::err;
use crate::gpu_fault::{guard_holds, DeviceError, GUARD, GUARD_WORD};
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

/// A client of CubeCL's wgpu runtime on the adapter [`first_usable`] finds: Vulkan with CubeCL's SPIR-V compiler or an error, never
/// WGSL (the owner 2026-12-24) nor DirectX 12 (the owner 2026-12-25, results/drop_dx12_2026-12-25). Not on macOS: wgpu is not in a Mac build (the owner 2026-12-24; [`runtimes`]).
#[cfg(not(target_os = "macos"))]
pub fn wgpu_client_minimal() -> Result<Client, Error> {
    wgpu_client_and_note().map(|(c, _)| c)
}

/// What [`pick_adapter`] knows of a wgpu adapter: its name, its kind and its backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterKind {
    Discrete,
    Integrated,
    Virtual,
    /// A software adapter (Mesa lavapipe / llvmpipe).
    Cpu,
    Other,
}

/// What a GPU needs to run Theta's kernels, for the person at the machine.
pub const NEEDS_VULKAN: &str = "Theta's GPU kernels need Vulkan 1.2 or later: update the graphics driver (from the card's maker)";

/// What is known of a card that Vulkan does not list: no driver for it, or one that does not start (a container without the
/// device, a user without the right to open it).
const NOT_OFFERED: &str = "no Vulkan driver here offers it";

/// Why a Vulkan device is refused (the owner 2026-12-24: no WGSL): CubeCL would fall back to WGSL there without a word.
const NO_SPIRV: &str = "its Vulkan driver is too old (it lacks the Vulkan memory model with device scope, or buffer device addresses)";

/// The value of `WGPU_BACKEND` that rules Vulkan out, as an error: wgpu would find no adapter and the reason would send people to
/// their driver. Unset, empty, or a list with Vulkan in it: fine.
pub fn backend_refusal(asked: &str) -> Option<String> {
    let names: Vec<String> = asked.split(',').map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
    if names.is_empty() || names.iter().any(|n| n == "vulkan" || n == "vk") {
        return None;
    }
    let gone = if names.iter().any(|n| n == "dx12" || n == "d3d12") { " and no longer on DirectX 12" } else { "" };
    Some(format!("WGPU_BACKEND={asked}: Theta runs on Vulkan{gone}. Unset WGPU_BACKEND. {NEEDS_VULKAN}"))
}

/// The Vulkan adapters among `adapters` (name, kind, who sees it: "Vulkan"; "Dx12" or "pci" for a card Vulkan may lack), best first: with `want`
/// (`THETA_GPU_ADAPTER`, case ignored) the first whose name contains it and no other, else by kind: discrete, integrated, virtual,
/// then software (`fallback`, `THETA_GPU_FALLBACK=1`: software first). Without one, the reason: a card that Vulkan
/// does not list is named with what it lacks. A software adapter never stands in for such a card; it takes `want` or `fallback`.
pub fn pick_adapter(
    adapters: &[(String, AdapterKind, String)],
    want: Option<&str>,
    fallback: bool,
) -> Result<Vec<usize>, Error> {
    let vulkan = |i: &usize| adapters[*i].2.eq_ignore_ascii_case("vulkan");
    let all = || 0..adapters.len();
    if let Some(w) = want.map(str::to_ascii_lowercase).filter(|w| !w.is_empty()) {
        let named = |i: &usize| adapters[*i].0.to_ascii_lowercase().contains(&w);
        if let Some(i) = all().filter(named).find(vulkan) {
            return Ok(vec![i]);
        }
        if let Some(i) = all().find(named) {
            return Err(err!("CubeCL wgpu: {}: {NOT_OFFERED} (THETA_GPU_ADAPTER={w}). {NEEDS_VULKAN}", adapters[i].0));
        }
        let found: Vec<String> = adapters.iter().map(|(n, _, b)| format!("{n} ({b})")).collect();
        return Err(err!("CubeCL wgpu: no adapter named like {w:?} (THETA_GPU_ADAPTER; found: {})", found.join(", ")));
    }
    let mut order: Vec<usize> = all().filter(vulkan).collect();
    order.sort_by_key(|&i| rank(adapters[i].1, fallback));
    let software = |i: &usize| adapters[*i].1 == AdapterKind::Cpu;
    // A card without Vulkan: a software adapter does not stand in for it.
    let card = all().filter(|i| !software(i)).min_by_key(|&i| rank(adapters[i].1, false));
    match card {
        Some(i) if order.iter().all(software) && (order.is_empty() || !fallback) => {
            Err(err!("CubeCL wgpu: {}: {NOT_OFFERED}. {NEEDS_VULKAN}", adapters[i].0))
        }
        None if order.is_empty() => Err(err!("CubeCL wgpu: no Vulkan driver found. {NEEDS_VULKAN}")),
        _ => Ok(order),
    }
}

/// The PCI `cards` that are no adapter of `listed` (vendor and device numbers), as [`pick_adapter`] takes them. The bus does not say
/// what is integrated: an Intel GPU on bus 0 is; anything else counts as a card of its own.
#[cfg(any(test, not(target_os = "macos")))]
fn cards_not_listed(cards: &[crate::sysinfo::PciCard], listed: &[(u32, u32)]) -> Vec<(String, AdapterKind, String)> {
    cards
        .iter()
        .filter(|c| !listed.contains(&(c.vendor_id, c.device_id)))
        .map(|c| {
            let integrated = c.vendor_id == 0x8086 && c.slot.starts_with("0000:00:");
            let kind = if integrated { AdapterKind::Integrated } else { AdapterKind::Discrete };
            (c.name.clone(), kind, "pci".to_string())
        })
        .collect()
}

/// The order of the kinds: the lowest is taken.
fn rank(kind: AdapterKind, fallback: bool) -> i32 {
    match kind {
        AdapterKind::Cpu if fallback => -1,
        AdapterKind::Discrete => 0,
        AdapterKind::Integrated => 1,
        AdapterKind::Virtual => 2,
        AdapterKind::Cpu => 3,
        AdapterKind::Other => 4,
    }
}

/// How an adapter that [`pick_adapter`] offered was not opened.
pub enum NotOpened {
    /// Its driver is too old for the kernels, whatever is tried: the next adapter's turn.
    TooOld,
    /// Anything else (a lost device, no memory): the machine's best GPU failed, and no other takes its place.
    Failed(Error),
}

/// Opens the adapters of [`pick_adapter`] in turn until one has what the kernels need: the opened device, its place in the list, and
/// the better cards passed over on the way with the reason (too old a Vulkan driver, or none). A software
/// adapter never stands in for a card that was passed over: that is an error, and the CPU solves.
pub fn first_usable<T>(
    adapters: &[(String, AdapterKind, String)],
    want: Option<&str>,
    fallback: bool,
    mut open: impl FnMut(usize) -> Result<T, NotOpened>,
) -> Result<(T, usize, Option<String>), Error> {
    let mut old: Vec<String> = Vec::new();
    for i in pick_adapter(adapters, want, fallback)? {
        let (name, kind, _) = &adapters[i];
        if !old.is_empty() && *kind == AdapterKind::Cpu {
            break;
        }
        match open(i) {
            Ok(device) => {
                let better = |a: &&(String, AdapterKind, String)| {
                    a.1 != AdapterKind::Cpu
                        && rank(a.1, fallback) < rank(*kind, fallback)
                        && !adapters.iter().any(|v| v.2.eq_ignore_ascii_case("vulkan") && v.0 == a.0)
                };
                let mut passed = old;
                if want.is_none_or(str::is_empty) {
                    passed.extend(adapters.iter().filter(better).map(|a| format!("{}: {NOT_OFFERED}", a.0)));
                }
                let note = (!passed.is_empty()).then(|| format!("not on {}. {NEEDS_VULKAN}", passed.join("; ")));
                return Ok((device, i, note));
            }
            Err(NotOpened::TooOld) => old.push(format!("{name}: {NO_SPIRV}")),
            Err(NotOpened::Failed(e)) => return Err(e),
        }
    }
    Err(err!("CubeCL wgpu: {}. {NEEDS_VULKAN}", old.join("; ")))
}

/// Why SwiftShader is refused, a Vulkan driver in software that comes with Chromium: CubeCL's SPIR-V kernels run there and give
/// wrong values (a river 43 % of the pot exploitable where Mesa's driver, WGSL and the CPU have 0.3 %; the kernels pass
/// Khronos' validator; results/no_wgsl_2026-12-24, "Independent review").
#[cfg(not(target_os = "macos"))]
const SWIFTSHADER: &str = "SwiftShader runs CubeCL's SPIR-V kernels wrongly (measured 2026-12-24); use Mesa's driver, or the CPU";

/// CubeCL picks its compiler when the runtime starts and names it in the client: anything but SPIR-V is refused.
#[cfg(not(target_os = "macos"))]
pub fn compiled_as_spirv(name: &str) -> Result<(), Error> {
    if name != "wgpu<spirv>" {
        return Err(err!("CubeCL chose {name}, and Theta does not fall back to WGSL. {NEEDS_VULKAN}"));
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

/// [`wgpu_client_minimal`] and the better cards it passed over, if any ([`first_usable`]).
#[cfg(not(target_os = "macos"))]
fn wgpu_client_and_note() -> Result<(Client, Option<String>), Error> {
    use cubecl::wgpu::wgpu;
    if let Some(why) = std::env::var("WGPU_BACKEND").ok().and_then(|b| backend_refusal(&b)) {
        return Err(Error::new(why));
    }
    // DirectX 12 is asked for names only: a card it alone sees is one to tell about. (wgpu's listing opens each adapter there for a
    // moment to see what it can do; Theta makes no device on it and runs nothing.)
    let backends = wgpu::Backends::VULKAN | wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    let mut all = block_on(instance.enumerate_adapters(backends));
    let mut described: Vec<(String, AdapterKind, String)> = all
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
    // Linux has no second API to ask: the cards on the PCI bus that no Vulkan adapter is.
    let listed: Vec<(u32, u32)> = all.iter().map(|a| a.get_info()).map(|i| (i.vendor, i.device)).collect();
    described.extend(cards_not_listed(&crate::sysinfo::pci_cards(), &listed));
    let want = crate::environment::GPU_ADAPTER.get();
    let fallback = crate::environment::GPU_FALLBACK.on();
    let ((device, queue), pick, note) = first_usable(&described, want.as_deref(), fallback, |i| {
        let name = &described[i].0;
        if name.contains("SwiftShader") {
            return Err(NotOpened::Failed(err!("CubeCL wgpu: {name}: {SWIFTSHADER}")));
        }
        // SPIR-V needs device features wgpu's own request leaves off, so CubeCL makes the device.
        block_on(cubecl::wgpu::vulkan::try_request_vulkan_device(&all[i]))
            .map_err(|e| NotOpened::Failed(err!("CubeCL wgpu: no device on {name} ({e})").caused_by(e)))?
            .ok_or(NotOpened::TooOld)
    })?;
    WGPU_SOFTWARE.store(described[pick].1 == AdapterKind::Cpu, std::sync::atomic::Ordering::Relaxed);
    WGPU_INTEGRATED.store(
        described[pick].1 == AdapterKind::Integrated,
        std::sync::atomic::Ordering::Relaxed,
    );
    WGPU_F64.store(device.features().contains(wgpu::Features::SHADER_F64), std::sync::atomic::Ordering::Relaxed);
    let adapter = all.swap_remove(pick);
    let setup = cubecl::wgpu::WgpuSetup { instance, adapter, device, queue, backend: wgpu::Backend::Vulkan };
    let dev = cubecl::wgpu::init_device(setup, Default::default());
    let client = <cubecl::wgpu::WgpuRuntime as Runtime>::client(&dev);
    compiled_as_spirv(client.name()).context(format_args!("CubeCL wgpu: {}", described[pick].0))?;
    Ok((client, note))
}

/// The device a solver run uses (`gpu_kernel`'s CubeCL kernel): which runtime, the device's name, whether it is a
/// software GPU, and why a preferred runtime was not used.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    /// "cuda", "metal" (CubeCL's native Metal runtime) or "wgpu-vulkan-spirv".
    pub runtime: String,
    /// The device as it names itself ("NVIDIA GeForce RTX 4090", "Apple M3 Pro", "llvmpipe (LLVM 19.1.1, 256 bits)").
    pub name: String,
    /// A software GPU (Mesa lavapipe / llvmpipe): never faster than the CPU it runs on.
    pub software: bool,
    /// Its buffers take the host's memory (a software or an integrated GPU), so the copies a run makes count there.
    pub host_memory: bool,
    /// Its kernels can use f64.
    pub f64: bool,
    /// Why a better device was not used (CUDA built but its driver did not start; a card without a usable Vulkan driver beside the
    /// one taken): a loud note, never silent.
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
/// A clone is the same buffer.
#[derive(Clone)]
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

    /// Uploads these words.
    pub fn of_words(client: &Client, x: &[u32]) -> CubeBuf {
        Self::from_words(client, x.len(), |i| x[i])
    }

    /// Uploads these numbers.
    pub fn of_floats(client: &Client, x: &[f32]) -> CubeBuf {
        Self::from_words(client, x.len(), |i| x[i].to_bits())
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
    ) -> Result<Vec<Vec<u32>>, DeviceError> {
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
            .map_err(|e| device_error(&e))?
            .into_iter();
        let mut words = |wanted: usize| -> Result<Vec<u32>, Error> {
            let bytes = read.next().ok_or("CubeCL: a buffer was not read back")?;
            let w = bytes.as_chunks::<4>().0;
            if w.len() != wanted {
                return Err(err!("CubeCL: {} words read of {wanted}", w.len()));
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
    pub fn read_f32(&self, client: &Client) -> Result<Vec<f32>, DeviceError> {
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
    pub fn read_u32(&self, client: &Client, n: usize) -> Result<Vec<u32>, DeviceError> {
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

    /// `f` with this buffer's stream as the thread's own: what `f` makes and launches goes there, whichever thread it is on, and
    /// reuses that stream's free pages (`crate::cubecl_memory`).
    pub fn on_its_stream<T>(&self, f: impl FnOnce() -> T) -> T {
        self.h.stream.executes(f)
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
pub fn device_error(e: &dyn std::fmt::Debug) -> DeviceError {
    let all = format!("{e:?}");
    let lines: Vec<&str> = all.lines().map(str::trim).collect();
    let cut = |l: &str| l.chars().take(300).collect::<String>();
    if let Some(l) = lines.iter().find(|l| l.contains("out of device memory") || l.contains("can't allocate buffer")) {
        return DeviceError::no_memory(&cut(l));
    }
    let cause = lines.iter().rposition(|l| *l == "Caused by:").and_then(|i| lines.get(i + 1));
    DeviceError::Other(err!("CubeCL: {}", cut(cause.or(lines.first()).unwrap_or(&""))))
}

/// `f`, with a panic of the CubeCL runtime (some report a lost device, a launch or a failed allocation so) as an error. What panicked is
/// not used again.
pub fn no_panic<T>(f: impl FnOnce() -> Result<T, DeviceError>) -> Result<T, DeviceError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        Err(DeviceError::Other(err!("CubeCL: the runtime panicked ({})", msg.lines().next().unwrap_or("no message"))))
    })
}

/// The runtimes `THETA_CUBECL_RUNTIME` may name, in the order tried without it: on macOS CubeCL's native Metal runtime
/// and nothing else (wgpu is not in a Mac build); elsewhere CUDA (feature `gpu-cubecl-cuda`) when its driver
/// starts, else wgpu (`wgpu_client_minimal`: SPIR-V on Vulkan).
pub fn runtimes() -> Vec<&'static str> {
    if cfg!(target_os = "macos") {
        vec!["metal"]
    } else if cfg!(feature = "cubecl-cuda") {
        vec!["cuda", "wgpu"]
    } else {
        vec!["wgpu"]
    }
}

/// A client of `runtime` ("cuda", "metal", "wgpu") with its label and the better cards it passed over, or why not. CubeCL panics when a runtime finds no device (CUDA's
/// `cuInit` failing, no Metal device): caught here and returned as the error.
fn client_of(runtime: &str) -> Result<(Client, &'static str, Option<String>), Error> {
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
            err!(
                "CubeCL {runtime}: no device ({})",
                msg.lines().next().unwrap_or("the runtime panicked")
            )
        })
    };
    match runtime {
        #[cfg(feature = "cubecl-cuda")]
        "cuda" => {
            caught(&|| client::<cubecl::cuda::CudaRuntime>()).map(|c| (c, "cuda", None))
        }
        #[cfg(target_os = "macos")]
        "metal" => {
            caught(&|| client::<cubecl::metal::MetalRuntime>()).map(|c| (c, "metal", None))
        }
        #[cfg(not(target_os = "macos"))]
        "wgpu" => std::panic::catch_unwind(wgpu_client_and_note)
            .unwrap_or_else(|_| Err("CubeCL wgpu: the runtime panicked".into()))
            .map(|(c, note)| (c, "wgpu-vulkan-spirv", note)),
        other => Err(Error::new(crate::device::wgpu_refused_here().unwrap_or_else(|| {
            format!(
            "THETA_CUBECL_RUNTIME={other}: this theta has the CubeCL runtimes {} (wgpu: on Vulkan)",
            runtimes().join(", ")
        )
        }))),
    }
}

/// The process's CubeCL device (made on first use and kept, so its compiled kernels are reused by every later solve of
/// the same shape): `THETA_CUBECL_RUNTIME` when set, else the first runtime of [`runtimes`] that starts. Every runtime
/// that failed before the one used is named in [`DeviceInfo::fallback`] (and printed on stderr once).
pub fn device() -> Result<(Client, DeviceInfo), Error> {
    static DEV: std::sync::OnceLock<Result<(Client, DeviceInfo), Error>> =
        std::sync::OnceLock::new();
    DEV.get_or_init(|| {
        let asked = crate::environment::CUBECL_RUNTIME.get();
        let order: Vec<String> = match asked {
            Some(r) => vec![crate::choice::Choice::name(r).to_string()],
            None => runtimes().into_iter().map(str::to_string).collect(),
        };
        let mut failed: Vec<String> = vec![];
        for r in &order {
            match client_of(r) {
                Ok((c, label, passed_over)) => {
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
                        "swiftshader",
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
                    failed.extend(passed_over);
                    let fallback = (!failed.is_empty()).then(|| failed.join("; "));
                    if let Some(f) = &fallback {
                        eprintln!("theta: GPU kernel: {f}; using {name} (CubeCL {r}) instead");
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
                        runtime: label.to_string(),
                        name,
                        software,
                        host_memory,
                        fallback,
                    };
                    return Ok((c, info));
                }
                Err(e) => failed.push(e.to_string()),
            }
        }
        Err(Error::new(failed.join("; ")))
    })
    .clone()
}

/// For tests of every crate. `THETA_GPU_TEST_DEVICE`: words that must all stand in the runtime's and the device's name (gpu.yml: `wgpu<spirv> llvmpipe`;
/// CubeCL has SPIR-V on Vulkan only). Unset: any device will do.
#[doc(hidden)]
pub fn wanted_device() -> Option<String> {
    crate::environment::GPU_TEST_DEVICE.get()
}

/// The first word of `wanted` that `device` lacks.
fn missing_word<'a>(wanted: &'a str, device: &str) -> Option<&'a str> {
    wanted.split_whitespace().find(|w| !device.contains(w))
}

/// Fails on another device than [`wanted_device`].
#[doc(hidden)]
pub fn on_the_wanted_device(client: &Client) {
    let Some(wanted) = wanted_device() else { return };
    let device = format!("{} on {}", client.name(), client.properties().identity.name);
    assert_eq!(missing_word(&wanted, &device), None, "THETA_GPU_TEST_DEVICE={wanted}, and the tests run on {device}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_device_than_the_wanted_one_is_seen() {
        let wanted = "wgpu<spirv> llvmpipe";
        assert_eq!(missing_word(wanted, "wgpu<spirv> on llvmpipe (LLVM 21.1.7, 256 bits)"), None);
        assert_eq!(missing_word(wanted, "wgpu<wgsl> on llvmpipe (LLVM 21.1.7, 256 bits)"), Some("wgpu<spirv>"));
        assert_eq!(missing_word(wanted, "wgpu<spirv> on SwiftShader Device"), Some("llvmpipe"));
    }

    fn dev() -> Option<Client> {
        match device() {
            Ok((c, _)) => Some(c),
            Err(e) if crate::environment::GPU_TEST.on() => {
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
                assert_eq!(e, DeviceError::PastEnd(err!("the kernel wrote past the end of its buffer `{what}`")));
            }
            assert_eq!(
                filled.read_u32(&c, n).unwrap()[..n - 1],
                *(0..n as u32 - 1).collect::<Vec<_>>()
            );
        }
    }

    use AdapterKind::*;

    type Adapters<'a> = [(&'a str, AdapterKind, &'a str)];

    fn list(adapters: &Adapters) -> Vec<(String, AdapterKind, String)> {
        adapters.iter().map(|(n, k, b)| (n.to_string(), *k, b.to_string())).collect()
    }

    /// What [`first_usable`] takes where the drivers named in `old` are too old: the adapter's name and the note.
    fn taken(adapters: &Adapters, want: Option<&str>, fallback: bool, old: &[&str]) -> Result<(String, Option<String>), Error> {
        let l = list(adapters);
        first_usable(&l, want, fallback, |i| if old.contains(&l[i].0.as_str()) { Err(NotOpened::TooOld) } else { Ok(i) })
            .map(|(opened, i, note)| {
                assert!(opened == i && l[i].2 == "Vulkan", "{:?}", l[i]);
                (l[i].0.clone(), note)
            })
    }

    const RTX: &str = "NVIDIA GeForce RTX 4090";
    const UHD: &str = "Intel(R) UHD Graphics 770";
    const LAVA: &str = "llvmpipe (LLVM 20.1.2, 256 bits)";
    const WARP: &str = "Microsoft Basic Render Driver";

    /// The adapter rule: a named adapter wins, else the best kind (discrete, integrated, virtual, software).
    #[test]
    fn the_adapter_rule_prefers_real_gpus() {
        let all = [(LAVA, Cpu, "Vulkan"), (UHD, Integrated, "Dx12"), (UHD, Integrated, "Vulkan"), (RTX, Discrete, "Dx12"), (RTX, Discrete, "Vulkan"), (RTX, Discrete, "Gl")];
        let name = |want, fallback| taken(&all, want, fallback, &[]).unwrap();
        assert_eq!(name(None, false), (RTX.into(), None));
        assert_eq!(name(Some(""), false), (RTX.into(), None));
        assert_eq!(name(None, true), (LAVA.into(), None));
        assert_eq!(name(Some("LLVMPIPE"), false), (LAVA.into(), None));
        assert_eq!(name(Some("intel"), false), (UHD.into(), None));
        assert_eq!(pick_adapter(&list(&all), None, false), Ok(vec![4, 2, 0]));
        let e = pick_adapter(&list(&all), Some("radeon"), false).unwrap_err();
        assert!(e.to_string().contains("radeon") && e.to_string().contains("llvmpipe (LLVM 20.1.2, 256 bits) (Vulkan)"), "{e}");
        assert_eq!(taken(&[(LAVA, Cpu, "Vulkan")], None, false, &[]).unwrap().0, LAVA);
    }

    /// No usable Vulkan anywhere: an error in plain words that names the card, whatever DirectX 12 or OpenGL offers.
    #[test]
    fn without_vulkan_the_reason_names_the_card_and_the_fix() {
        let cases: [(&Adapters, &[&str], &str); 7] = [
            (&[(RTX, Discrete, "Dx12"), (WARP, Cpu, "Dx12")], &[], RTX),
            (&[(RTX, Discrete, "Vulkan"), (RTX, Discrete, "Dx12")], &[RTX], RTX),
            (&[(UHD, Integrated, "Vulkan"), (RTX, Discrete, "Vulkan")], &[UHD, RTX], RTX),
            // A software adapter does not stand in for a card.
            (&[(RTX, Discrete, "Vulkan"), (LAVA, Cpu, "Vulkan")], &[RTX], RTX),
            (&[(RTX, Discrete, "Dx12"), (LAVA, Cpu, "Vulkan")], &[], RTX),
            (&[(WARP, Cpu, "Dx12")], &[], "no Vulkan driver found"),
            (&[], &[], "no Vulkan driver found"),
        ];
        for (adapters, old, says) in cases {
            let e = taken(adapters, None, false, old).unwrap_err();
            assert!(e.to_string().contains(says) && e.to_string().contains("need Vulkan 1.2 or later") && e.to_string().contains("update the graphics driver"), "{adapters:?}: {e}");
        }
        for (adapters, old) in [([(RTX, Discrete, "Dx12"), (UHD, Integrated, "Vulkan")], vec![]), ([(RTX, Discrete, "Vulkan"), (UHD, Integrated, "Vulkan")], vec![RTX])] {
            let e = taken(&adapters, Some("nvidia"), false, &old).unwrap_err();
            assert!(e.to_string().contains(RTX) && !e.to_string().contains(UHD) && e.to_string().contains(NEEDS_VULKAN), "{e}");
        }
    }

    /// A better card without usable Vulkan beside an integrated GPU with it: the integrated one, and the card is named.
    #[test]
    fn the_integrated_gpu_is_taken_and_the_card_passed_over_is_named() {
        for (adapters, old) in [
            (vec![(RTX, Discrete, "Dx12"), (UHD, Integrated, "Vulkan"), (UHD, Integrated, "Dx12")], vec![]),
            (vec![(RTX, Discrete, "Vulkan"), (RTX, Discrete, "Dx12"), (UHD, Integrated, "Vulkan")], vec![RTX]),
        ] {
            let (name, note) = taken(&adapters, None, false, &old).unwrap();
            let note = note.unwrap();
            assert!(name == UHD && note.contains(RTX) && !note.contains(UHD) && note.contains(NEEDS_VULKAN), "{name}: {note}");
        }
        // Nothing to tell: the card DirectX 12 sees as well has Vulkan, whatever kind each calls it.
        let same = [(RTX, Discrete, "Dx12"), (RTX, Virtual, "Vulkan"), (WARP, Cpu, "Dx12")];
        assert_eq!(taken(&same, None, false, &[]).unwrap(), (RTX.into(), None));
        // A card that is there and failed (no memory, lost) is an error, not a reason to take another.
        let l = list(&[(RTX, Discrete, "Vulkan"), (UHD, Integrated, "Vulkan")]);
        let e = first_usable(&l, None, false, |_| Err::<(), _>(NotOpened::Failed("lost".into()))).unwrap_err();
        assert_eq!(e.to_string(), "lost");
    }

    /// Linux: the cards on the PCI bus that Vulkan does not list are told about as DirectX 12's are on Windows, and a software adapter
    /// does not stand in for them unless it is asked for.
    #[test]
    fn a_card_on_the_bus_without_vulkan_is_known() {
        let card = |vendor_id, device_id, slot: &str, name: &str| crate::sysinfo::PciCard { vendor_id, device_id, slot: slot.into(), name: name.into() };
        let cards = [card(0x8086, 0x4680, "0000:00:02.0", "Intel GPU"), card(0x10de, 0x2684, "0000:01:00.0", RTX)];
        // Vulkan has both: nothing to add.
        assert!(cards_not_listed(&cards, &[(0x10de, 0x2684), (0x8086, 0x4680), (0x10005, 0)]).is_empty());
        let mut l = list(&[(UHD, Integrated, "Vulkan"), (LAVA, Cpu, "Vulkan")]);
        l.extend(cards_not_listed(&cards, &[(0x8086, 0x4680), (0x10005, 0)]));
        let (_, i, note) = first_usable(&l, None, false, Ok).unwrap();
        assert!(l[i].0 == UHD && note.as_deref().is_some_and(|n| n.contains(RTX) && n.contains(NEEDS_VULKAN)), "{note:?}");
        // Beside llvmpipe alone: an error that names the best card; llvmpipe by name or with the fallback.
        let mut l = list(&[(LAVA, Cpu, "Vulkan")]);
        l.extend(cards_not_listed(&cards, &[(0x10005, 0)]));
        let e = first_usable(&l, None, false, Ok).unwrap_err();
        assert!(e.to_string().contains(RTX) && e.to_string().contains(NOT_OFFERED), "{e}");
        assert_eq!(first_usable(&l, Some("llvmpipe"), false, Ok).unwrap().1, 0);
        assert_eq!(first_usable(&l, None, true, Ok).unwrap().1, 0);
    }

    /// `WGPU_BACKEND` without Vulkan is refused by name: DirectX 12 is gone, and the setting is what to change.
    #[test]
    fn a_backend_setting_without_vulkan_is_refused() {
        for fine in ["", " ", "vulkan", "VK", "vulkan,dx12"] {
            assert_eq!(backend_refusal(fine), None, "{fine:?}");
        }
        for asked in ["dx12", "D3D12", "dx12,gl"] {
            let e = backend_refusal(asked).unwrap();
            assert!(e.contains(&format!("WGPU_BACKEND={asked}")) && e.contains("no longer on DirectX 12") && e.contains("Unset") && e.contains(NEEDS_VULKAN), "{e}");
        }
        let e = backend_refusal("gl").unwrap();
        assert!(e.contains("WGPU_BACKEND=gl") && !e.contains("DirectX"), "{e}");
    }

    /// A runtime that names DirectX 12 is refused with the ones there are.
    #[test]
    fn dx12_is_no_runtime() {
        let e = client_of("dx12").err().unwrap();
        assert!(e.to_string().contains("THETA_CUBECL_RUNTIME=dx12") && e.to_string().contains(&runtimes().join(", ")) && e.to_string().contains("Vulkan"), "{e}");
    }

    /// Only CubeCL's SPIR-V compiler is accepted.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn wgsl_is_refused() {
        assert_eq!(compiled_as_spirv("wgpu<spirv>"), Ok(()));
        assert!(compiled_as_spirv("wgpu<wgsl>").unwrap_err().to_string().contains("does not fall back to WGSL"));
    }
}
