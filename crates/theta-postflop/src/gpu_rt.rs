//! GPU runtime layer for Linux and Windows: NVIDIA (CUDA driver API + NVRTC) and AMD (HIP +
//! hipRTC), loaded at run time, one small API over both. Feature `gpu-rt` (off by default); Metal
//! (`gpu`, macOS) stays the Apple path.
//!
//! **Untested on real hardware**: this Mac has neither CUDA nor ROCm. It compiles for Linux and
//! Windows, its unit tests run without a GPU, and `smoke_kernels_match_the_cpu` runs two kernels
//! against the CPU wherever a driver is found (set `THETA_GPU_TEST=1` to make a missing GPU fail
//! that test instead of skipping it).
//!
//! The idea is GTOpen's (github.com/MatthewPDingle/GTOpen, Apache-2.0, PR #220 "gpu_rt": one
//! runtime over CUDA and HIP / hipRTC, the libraries loaded dynamically so no SDK is needed to
//! build). Re-implemented for theta, not copied: GTOpen's layer mirrors the `cudarc` API its CUDA
//! solver is written against (streams, graphs, views), theta's GPU code has no CUDA side yet, so
//! this is the smaller part theta needs: open a device, compile kernel source at run time, move
//! buffers, launch, synchronise.
//!
//! Both vendors' APIs have the same shape (`cuModuleLoadData` / `hipModuleLoadData`, ...), so one
//! table of function pointers holds either. Kernel source is written once in the CUDA dialect
//! (`extern "C" __global__`, `blockIdx`, `threadIdx`), which hipRTC also compiles; [`source`]
//! adds `THETA_GPU_CUDA` or `THETA_GPU_HIP` for the rare difference.
//!
//! Environment: `THETA_GPU_BACKEND` = `auto` (default: CUDA, then HIP) | `cuda` | `hip`;
//! `THETA_CUDA_LIB`, `THETA_NVRTC_LIB`, `THETA_HIP_LIB`, `THETA_HIPRTC_LIB` name the libraries
//! when they are not found under their usual names.

//!
//! Unsafe gate (safety/unsafe_sites.toml): every call into a vendor library is its own `unsafe` block with a
//! `SAFETY` note (clippy's `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block`, denied here). The
//! contract each relies on is the vendor API's: out-parameters point at live locals, buffers are sized by the API's
//! own size calls, handles are used between their create and destroy calls, once.
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::marker::PhantomData;

/// Which vendor runtime a [`Gpu`] uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Cuda,
    Hip,
}

impl std::fmt::Display for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Backend::Cuda => "CUDA",
            Backend::Hip => "HIP",
        })
    }
}

/// `THETA_GPU_BACKEND`: `None` for auto (also when unset or not understood).
pub fn preference(raw: Option<&str>) -> Option<Backend> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("cuda" | "nvidia") => Some(Backend::Cuda),
        Some("hip" | "amd" | "rocm") => Some(Backend::Hip),
        _ => None,
    }
}

/// Library names to try, `(driver, compiler)`, for `backend` on `os` (`std::env::consts::OS`).
pub fn library_names(backend: Backend, os: &str) -> (Vec<&'static str>, Vec<&'static str>) {
    match (backend, os) {
        (Backend::Cuda, "windows") => (vec!["nvcuda.dll"], vec!["nvrtc64_120_0.dll", "nvrtc64_112_0.dll", "nvrtc64_111_0.dll", "nvrtc64_110_0.dll"]),
        (Backend::Cuda, _) => (vec!["libcuda.so.1", "libcuda.so"], vec!["libnvrtc.so", "libnvrtc.so.12", "libnvrtc.so.11.2", "libnvrtc.so.11.1"]),
        (Backend::Hip, "windows") => (vec!["amdhip64_6.dll", "amdhip64.dll"], vec!["hiprtc0602.dll", "hiprtc0601.dll", "hiprtc0600.dll", "hiprtc0507.dll", "hiprtc.dll"]),
        (Backend::Hip, _) => (vec!["libamdhip64.so", "libamdhip64.so.6", "libamdhip64.so.5"], vec!["libhiprtc.so", "libhiprtc.so.6", "libhiprtc.so.5"]),
    }
}

/// The CUDA dialect kernel `body` with the backend's define in front.
pub fn source(backend: Backend, body: &str) -> String {
    let define = match backend {
        Backend::Cuda => "THETA_GPU_CUDA",
        Backend::Hip => "THETA_GPU_HIP",
    };
    format!("#define {define} 1\n{body}")
}

type Res = c_int;
type Ptr = u64;

/// The driver and compiler functions, the same shape for both vendors.
#[derive(Clone, Copy)]
struct Fns {
    init: unsafe extern "C" fn(c_uint) -> Res,
    device_count: unsafe extern "C" fn(*mut c_int) -> Res,
    device_get: unsafe extern "C" fn(*mut c_int, c_int) -> Res,
    device_name: unsafe extern "C" fn(*mut c_char, c_int, c_int) -> Res,
    device_memory: unsafe extern "C" fn(*mut usize, c_int) -> Res,
    module_load: unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> Res,
    module_unload: unsafe extern "C" fn(*mut c_void) -> Res,
    module_function: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *const c_char) -> Res,
    alloc: unsafe extern "C" fn(*mut Ptr, usize) -> Res,
    free: unsafe extern "C" fn(Ptr) -> Res,
    to_device: unsafe extern "C" fn(Ptr, *const c_void, usize) -> Res,
    to_host: unsafe extern "C" fn(*mut c_void, Ptr, usize) -> Res,
    #[allow(clippy::type_complexity)]
    launch: unsafe extern "C" fn(*mut c_void, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, *mut c_void, *mut *mut c_void, *mut *mut c_void) -> Res,
    synchronize: unsafe extern "C" fn() -> Res,
    rtc_create: unsafe extern "C" fn(*mut *mut c_void, *const c_char, *const c_char, c_int, *const *const c_char, *const *const c_char) -> Res,
    rtc_compile: unsafe extern "C" fn(*mut c_void, c_int, *const *const c_char) -> Res,
    rtc_code_size: unsafe extern "C" fn(*mut c_void, *mut usize) -> Res,
    rtc_code: unsafe extern "C" fn(*mut c_void, *mut c_char) -> Res,
    rtc_log_size: unsafe extern "C" fn(*mut c_void, *mut usize) -> Res,
    rtc_log: unsafe extern "C" fn(*mut c_void, *mut c_char) -> Res,
    rtc_destroy: unsafe extern "C" fn(*mut *mut c_void) -> Res,
    /// CUDA: `cuDevicePrimaryCtxRetain` + `cuCtxSetCurrent`, `cuDeviceGetAttribute`.
    #[allow(clippy::type_complexity)]
    cuda_ctx: Option<(unsafe extern "C" fn(*mut *mut c_void, c_int) -> Res, unsafe extern "C" fn(*mut c_void) -> Res, unsafe extern "C" fn(*mut c_int, c_int, c_int) -> Res)>,
    /// HIP: `hipSetDevice`.
    hip_set_device: Option<unsafe extern "C" fn(c_int) -> Res>,
}

/// Symbol names, in `Fns` order: driver then compiler.
fn symbols(backend: Backend) -> ([&'static str; 14], [&'static str; 7]) {
    match backend {
        Backend::Cuda => (
            [
                "cuInit", "cuDeviceGetCount", "cuDeviceGet", "cuDeviceGetName", "cuDeviceTotalMem_v2", "cuModuleLoadData", "cuModuleUnload",
                "cuModuleGetFunction", "cuMemAlloc_v2", "cuMemFree_v2", "cuMemcpyHtoD_v2", "cuMemcpyDtoH_v2", "cuLaunchKernel", "cuCtxSynchronize",
            ],
            ["nvrtcCreateProgram", "nvrtcCompileProgram", "nvrtcGetPTXSize", "nvrtcGetPTX", "nvrtcGetProgramLogSize", "nvrtcGetProgramLog", "nvrtcDestroyProgram"],
        ),
        Backend::Hip => (
            [
                "hipInit", "hipGetDeviceCount", "hipDeviceGet", "hipDeviceGetName", "hipDeviceTotalMem", "hipModuleLoadData", "hipModuleUnload",
                "hipModuleGetFunction", "hipMalloc", "hipFree", "hipMemcpyHtoD", "hipMemcpyDtoH", "hipModuleLaunchKernel", "hipDeviceSynchronize",
            ],
            ["hiprtcCreateProgram", "hiprtcCompileProgram", "hiprtcGetCodeSize", "hiprtcGetCode", "hiprtcGetProgramLogSize", "hiprtcGetProgramLog", "hiprtcDestroyProgram"],
        ),
    }
}

fn open_first(env: &str, names: &[&str]) -> Result<libloading::Library, String> {
    let mut tried: Vec<String> = Vec::new();
    let given = std::env::var(env).ok().filter(|s| !s.is_empty());
    for name in given.iter().map(String::as_str).chain(names.iter().copied()) {
        // SAFETY: loading a vendor runtime runs its initialisers; that is what using it means.
        match unsafe { libloading::Library::new(name) } {
            Ok(lib) => return Ok(lib),
            Err(_) => tried.push(name.to_string()),
        }
    }
    Err(format!("none of {} could be loaded (set {env} to the library's path)", tried.join(", ")))
}

/// The device-name buffer as bytes (c_char is i8 or u8 by platform).
fn name_bytes(name: &[c_char; 256]) -> Vec<u8> {
    name.iter().map(|&c| c as u8).collect()
}

/// A function pointer of type `T` named `name` in `lib`.
fn sym<T: Copy>(lib: &libloading::Library, name: &str) -> Result<T, String> {
    // SAFETY: `T` is the C signature of `name` in the vendor's headers (the `Fns` fields).
    unsafe { lib.get::<T>(name.as_bytes()).map(|s| *s).map_err(|e| format!("{name}: {e}")) }
}

/// An open device: its runtime libraries, function table and current context.
pub struct Gpu {
    backend: Backend,
    fns: Fns,
    name: String,
    memory: usize,
    arch: Option<(c_int, c_int)>,
    _driver: libloading::Library,
    _rtc: libloading::Library,
}

// SAFETY: a `Gpu` holds the loaded libraries and plain function pointers into them; the CUDA driver API and HIP
// are thread-safe (any thread may call them; the primary context is made current on open), so moving it is fine.
unsafe impl Send for Gpu {}
// SAFETY: `&Gpu` only calls the thread-safe driver functions above; it has no interior state of its own.
unsafe impl Sync for Gpu {}

impl Gpu {
    /// The first device of `backend` (`None`: `THETA_GPU_BACKEND`, else CUDA then HIP).
    pub fn open(backend: Option<Backend>) -> Result<Gpu, String> {
        let want = backend.or_else(|| preference(std::env::var("THETA_GPU_BACKEND").ok().as_deref()));
        let order = match want {
            Some(b) => vec![b],
            None => vec![Backend::Cuda, Backend::Hip],
        };
        let mut errors = Vec::new();
        for b in order {
            match Gpu::open_backend(b) {
                Ok(g) => return Ok(g),
                Err(e) => errors.push(format!("{b}: {e}")),
            }
        }
        Err(format!("no GPU runtime: {}", errors.join("; ")))
    }

    fn open_backend(backend: Backend) -> Result<Gpu, String> {
        let (drivers, compilers) = library_names(backend, std::env::consts::OS);
        let (denv, renv) = match backend {
            Backend::Cuda => ("THETA_CUDA_LIB", "THETA_NVRTC_LIB"),
            Backend::Hip => ("THETA_HIP_LIB", "THETA_HIPRTC_LIB"),
        };
        let driver = open_first(denv, &drivers)?;
        let rtc = open_first(renv, &compilers)?;
        let (d, r) = symbols(backend);
        let fns = Fns {
            init: sym(&driver, d[0])?,
            device_count: sym(&driver, d[1])?,
            device_get: sym(&driver, d[2])?,
            device_name: sym(&driver, d[3])?,
            device_memory: sym(&driver, d[4])?,
            module_load: sym(&driver, d[5])?,
            module_unload: sym(&driver, d[6])?,
            module_function: sym(&driver, d[7])?,
            alloc: sym(&driver, d[8])?,
            free: sym(&driver, d[9])?,
            to_device: sym(&driver, d[10])?,
            to_host: sym(&driver, d[11])?,
            launch: sym(&driver, d[12])?,
            synchronize: sym(&driver, d[13])?,
            rtc_create: sym(&rtc, r[0])?,
            rtc_compile: sym(&rtc, r[1])?,
            rtc_code_size: sym(&rtc, r[2])?,
            rtc_code: sym(&rtc, r[3])?,
            rtc_log_size: sym(&rtc, r[4])?,
            rtc_log: sym(&rtc, r[5])?,
            rtc_destroy: sym(&rtc, r[6])?,
            cuda_ctx: match backend {
                Backend::Cuda => Some((sym(&driver, "cuDevicePrimaryCtxRetain")?, sym(&driver, "cuCtxSetCurrent")?, sym(&driver, "cuDeviceGetAttribute")?)),
                Backend::Hip => None,
            },
            hip_set_device: match backend {
                Backend::Hip => Some(sym(&driver, "hipSetDevice")?),
                Backend::Cuda => None,
            },
        };
        let check = |what: &str, r: Res| if r == 0 { Ok(()) } else { Err(format!("{what} failed with error {r}")) };
        // Each call below follows the vendor API: out-parameters point at live locals of the C type.
        // SAFETY: `cuInit(0)` / `hipInit(0)`: flags must be 0.
        check("init", unsafe { (fns.init)(0) })?;
        let mut count = 0;
        // SAFETY: an out-parameter (a live `int`).
        check("device count", unsafe { (fns.device_count)(&mut count) })?;
        if count < 1 {
            return Err("no device".into());
        }
        let mut device = 0;
        // SAFETY: an out-parameter; ordinal 0 exists (count >= 1).
        check("device", unsafe { (fns.device_get)(&mut device, 0) })?;
        let mut arch = None;
        if let Some((retain, set, attribute)) = fns.cuda_ctx {
            let mut ctx = std::ptr::null_mut();
            // SAFETY: an out-parameter and the device just obtained.
            check("primary context", unsafe { retain(&mut ctx, device) })?;
            // SAFETY: the context `cuDevicePrimaryCtxRetain` just returned.
            check("set context", unsafe { set(ctx) })?;
            let (mut major, mut minor) = (0, 0);
            // CU_DEVICE_ATTRIBUTE_COMPUTE_CAPABILITY_MAJOR / _MINOR.
            // SAFETY: an out-parameter, a valid attribute number and the device.
            check("compute capability", unsafe { attribute(&mut major, 75, device) })?;
            // SAFETY: as above.
            check("compute capability", unsafe { attribute(&mut minor, 76, device) })?;
            arch = Some((major, minor));
        }
        if let Some(set) = fns.hip_set_device {
            // SAFETY: device 0 exists (count >= 1).
            check("set device", unsafe { set(0) })?;
        }
        let mut name = [0 as c_char; 256];
        // SAFETY: the API writes at most `len` bytes (NUL included) into the buffer, whose length it is given.
        check("device name", unsafe { (fns.device_name)(name.as_mut_ptr(), name.len() as c_int, device) })?;
        // Even a driver that filled the whole buffer leaves a terminator for `CStr`.
        name[255] = 0;
        let mut memory = 0usize;
        // SAFETY: an out-parameter (a live `size_t`) and the device.
        check("device memory", unsafe { (fns.device_memory)(&mut memory, device) })?;
        let name = CStr::from_bytes_until_nul(&name_bytes(&name)).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Gpu { backend, fns, name, memory, arch, _driver: driver, _rtc: rtc })
    }

    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// The device's name and memory (bytes).
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn memory(&self) -> usize {
        self.memory
    }

    fn check(&self, what: &str, r: Res) -> Result<(), String> {
        if r == 0 {
            Ok(())
        } else {
            Err(format!("{} {what} failed with error {r}", self.backend))
        }
    }

    /// Compiles `body` (CUDA dialect, see [`source`]) for this device and loads it.
    pub fn compile(&self, body: &str, name: &str) -> Result<Module<'_>, String> {
        let src = CString::new(source(self.backend, body)).map_err(|e| e.to_string())?;
        let cname = CString::new(name).map_err(|e| e.to_string())?;
        let mut opts: Vec<CString> = vec![CString::new("-default-device").unwrap()];
        if self.backend == Backend::Hip {
            opts.clear();
        }
        if let Some((major, minor)) = self.arch {
            opts.push(CString::new(format!("--gpu-architecture=compute_{major}{minor}")).unwrap());
        }
        let opt_ptrs: Vec<*const c_char> = opts.iter().map(|o| o.as_ptr()).collect();
        let f = &self.fns;
        // The program handle lives from `rtc_create` until `rtc_destroy`; buffers are sized by the compiler's own
        // size calls.
        let mut prog = std::ptr::null_mut();
        // SAFETY: an out-parameter; `src` and `cname` are NUL-terminated and live; no headers (0, null, null).
        self.check("program", unsafe { (f.rtc_create)(&mut prog, src.as_ptr(), cname.as_ptr(), 0, std::ptr::null(), std::ptr::null()) })?;
        // SAFETY: the program just created; `opt_ptrs` holds `len` pointers to live NUL-terminated options.
        let compiled = unsafe { (f.rtc_compile)(prog, opt_ptrs.len() as c_int, opt_ptrs.as_ptr()) };
        if compiled != 0 {
            let mut size = 0usize;
            // SAFETY: the live program and an out-parameter.
            let log = if unsafe { (f.rtc_log_size)(prog, &mut size) } == 0 && size > 1 {
                let mut buf = vec![0u8; size];
                // SAFETY: the buffer holds `size` bytes, what the log-size call asked for (NUL included).
                unsafe { (f.rtc_log)(prog, buf.as_mut_ptr() as *mut c_char) };
                CStr::from_bytes_until_nul(&buf).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default()
            } else {
                String::new()
            };
            // SAFETY: destroys the live program once; it is not used after.
            unsafe { (f.rtc_destroy)(&mut prog) };
            return Err(format!("{} could not compile {name} (error {compiled}): {log}", self.backend));
        }
        let mut size = 0usize;
        // SAFETY: the live program and an out-parameter.
        self.check("code size", unsafe { (f.rtc_code_size)(prog, &mut size) })?;
        let mut code = vec![0 as c_char; size.max(1)];
        // SAFETY: the buffer holds `size` bytes (at least 1), what the code-size call asked for.
        self.check("code", unsafe { (f.rtc_code)(prog, code.as_mut_ptr()) })?;
        // SAFETY: destroys the live program once; `code` is our own copy.
        unsafe { (f.rtc_destroy)(&mut prog) };
        let mut module = std::ptr::null_mut();
        // SAFETY: an out-parameter and the compiled image (PTX / code object) in a live buffer.
        self.check("module load", unsafe { (f.module_load)(&mut module, code.as_ptr() as *const c_void) })?;
        Ok(Module { gpu: self, raw: module })
    }

    /// A device buffer of `len` elements (contents undefined).
    pub fn alloc<T: Plain>(&self, len: usize) -> Result<Buffer<'_, T>, String> {
        let mut ptr: Ptr = 0;
        // SAFETY: an out-parameter.
        self.check("alloc", unsafe { (self.fns.alloc)(&mut ptr, (len * std::mem::size_of::<T>()).max(1)) })?;
        Ok(Buffer { gpu: self, ptr, len, _t: PhantomData })
    }

    /// A device buffer holding `data`.
    pub fn upload<T: Plain>(&self, data: &[T]) -> Result<Buffer<'_, T>, String> {
        let b = self.alloc(data.len())?;
        b.write(data)?;
        Ok(b)
    }

    /// Waits for every launch to finish.
    pub fn synchronize(&self) -> Result<(), String> {
        // SAFETY: no arguments.
        self.check("synchronize", unsafe { (self.fns.synchronize)() })
    }
}

/// Element types a buffer may hold: plain numbers, no padding, any bit pattern valid.
pub trait Plain: Copy + Default + 'static {}
impl Plain for f32 {}
impl Plain for f64 {}
impl Plain for u8 {}
impl Plain for u16 {}
impl Plain for u32 {}
impl Plain for i32 {}
impl Plain for u64 {}

/// Device memory, freed on drop.
pub struct Buffer<'g, T: Plain> {
    gpu: &'g Gpu,
    ptr: Ptr,
    len: usize,
    _t: PhantomData<T>,
}

impl<T: Plain> Buffer<'_, T> {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Copies `data` (exactly `len` elements) to the device.
    pub fn write(&self, data: &[T]) -> Result<(), String> {
        if data.len() != self.len {
            return Err(format!("{} elements for a buffer of {}", data.len(), self.len));
        }
        // SAFETY: both sides hold `len` elements of `T`.
        self.gpu.check("copy to device", unsafe { (self.gpu.fns.to_device)(self.ptr, data.as_ptr() as *const c_void, std::mem::size_of_val(data)) })
    }

    /// Copies the buffer back.
    pub fn read(&self) -> Result<Vec<T>, String> {
        let mut out = vec![T::default(); self.len];
        // SAFETY: both sides hold `len` elements of `T`.
        self.gpu.check("copy to host", unsafe { (self.gpu.fns.to_host)(out.as_mut_ptr() as *mut c_void, self.ptr, std::mem::size_of_val(&out[..])) })?;
        Ok(out)
    }

    /// This buffer as a kernel argument.
    pub fn arg(&self) -> Arg {
        Arg::Ptr(self.ptr)
    }
}

impl<T: Plain> Drop for Buffer<'_, T> {
    fn drop(&mut self) {
        // SAFETY: allocated by `alloc` and freed once.
        unsafe { (self.gpu.fns.free)(self.ptr) };
    }
}

/// A loaded module; its kernels come from [`Module::kernel`].
pub struct Module<'g> {
    gpu: &'g Gpu,
    raw: *mut c_void,
}

impl Module<'_> {
    pub fn kernel(&self, name: &str) -> Result<Kernel<'_>, String> {
        let cname = CString::new(name).map_err(|e| e.to_string())?;
        let mut f = std::ptr::null_mut();
        // SAFETY: an out-parameter and a module that is loaded.
        self.gpu.check(&format!("kernel {name}"), unsafe { (self.gpu.fns.module_function)(&mut f, self.raw, cname.as_ptr()) })?;
        Ok(Kernel { gpu: self.gpu, raw: f, _m: PhantomData })
    }
}

impl Drop for Module<'_> {
    fn drop(&mut self) {
        // SAFETY: loaded by `compile`, unloaded once; its kernels borrow it.
        unsafe { (self.gpu.fns.module_unload)(self.raw) };
    }
}

/// A kernel argument, passed by value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arg {
    Ptr(u64),
    U32(u32),
    I32(i32),
    F32(f32),
    F64(f64),
    U64(u64),
}

impl Arg {
    /// The argument's bytes as the kernel reads them (little-endian, its own size).
    pub fn bytes(&self) -> Vec<u8> {
        match *self {
            Arg::Ptr(x) | Arg::U64(x) => x.to_le_bytes().to_vec(),
            Arg::U32(x) => x.to_le_bytes().to_vec(),
            Arg::I32(x) => x.to_le_bytes().to_vec(),
            Arg::F32(x) => x.to_le_bytes().to_vec(),
            Arg::F64(x) => x.to_le_bytes().to_vec(),
        }
    }
}

pub struct Kernel<'m> {
    gpu: &'m Gpu,
    raw: *mut c_void,
    _m: PhantomData<&'m Module<'m>>,
}

impl Kernel<'_> {
    /// Launches on `grid` blocks of `block` threads (x, y, z) with `args`; returns at once
    /// (`Gpu::synchronize` waits).
    pub fn launch(&self, grid: [u32; 3], block: [u32; 3], args: &[Arg]) -> Result<(), String> {
        // Each argument in its own 8-byte-aligned slot; the API takes a pointer to each.
        let mut slots: Vec<u64> = args
            .iter()
            .map(|a| {
                let mut b = [0u8; 8];
                let v = a.bytes();
                b[..v.len()].copy_from_slice(&v);
                u64::from_le_bytes(b)
            })
            .collect();
        let mut ptrs: Vec<*mut c_void> = slots.iter_mut().map(|s| s as *mut u64 as *mut c_void).collect();
        // SAFETY: `ptrs` points at `slots`, alive for the call; the launch copies the values.
        self.gpu.check("launch", unsafe {
            (self.gpu.fns.launch)(self.raw, grid[0], grid[1], grid[2], block[0], block[1], block[2], 0, std::ptr::null_mut(), ptrs.as_mut_ptr(), std::ptr::null_mut())
        })
    }
}

/// The smoke test's kernels: `y = a * x + y` and a per-block f64 sum.
pub const SMOKE: &str = r#"
extern "C" __global__ void saxpy(unsigned int n, float a, const float *x, float *y) {
    unsigned int i = blockIdx.x * blockDim.x + threadIdx.x;
    if (i < n) y[i] = a * x[i] + y[i];
}
extern "C" __global__ void block_sums(unsigned int n, const double *x, double *out) {
    __shared__ double part[256];
    unsigned int t = threadIdx.x, i = blockIdx.x * 256 + t;
    part[t] = i < n ? x[i] : 0.0;
    __syncthreads();
    for (unsigned int s = 128; s > 0; s >>= 1) {
        if (t < s) part[t] += part[t + s];
        __syncthreads();
    }
    if (t == 0) out[blockIdx.x] = part[0];
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_preference_parses_names() {
        assert_eq!(preference(Some("CUDA")), Some(Backend::Cuda));
        assert_eq!(preference(Some(" nvidia ")), Some(Backend::Cuda));
        assert_eq!(preference(Some("rocm")), Some(Backend::Hip));
        assert_eq!(preference(Some("amd")), Some(Backend::Hip));
        assert_eq!(preference(Some("auto")), None);
        assert_eq!(preference(Some("")), None);
        assert_eq!(preference(None), None);
    }

    #[test]
    fn library_names_per_platform() {
        assert_eq!(library_names(Backend::Cuda, "linux").0[0], "libcuda.so.1");
        assert_eq!(library_names(Backend::Cuda, "windows").0, vec!["nvcuda.dll"]);
        assert!(library_names(Backend::Hip, "linux").1.contains(&"libhiprtc.so"));
        assert!(library_names(Backend::Hip, "windows").0.contains(&"amdhip64_6.dll"));
        // Both vendors' symbol tables have the same length and shape.
        let (c, h) = (symbols(Backend::Cuda), symbols(Backend::Hip));
        assert_eq!((c.0.len(), c.1.len()), (h.0.len(), h.1.len()));
    }

    #[test]
    fn source_marks_the_backend() {
        assert!(source(Backend::Cuda, SMOKE).starts_with("#define THETA_GPU_CUDA 1\n"));
        assert!(source(Backend::Hip, SMOKE).starts_with("#define THETA_GPU_HIP 1\n"));
    }

    #[test]
    fn arguments_keep_their_bytes() {
        assert_eq!(Arg::F32(1.5).bytes(), 1.5f32.to_le_bytes());
        assert_eq!(Arg::U32(7).bytes().len(), 4);
        assert_eq!(Arg::Ptr(0x1234_5678_9abc).bytes(), 0x1234_5678_9abcu64.to_le_bytes());
        assert_eq!(Arg::F64(-2.25).bytes(), (-2.25f64).to_le_bytes());
    }

    /// Without a driver (this Mac), opening fails with the libraries it tried, never panics.
    #[test]
    #[cfg_attr(miri, ignore = "loads the CUDA / HIP libraries (dlopen), which Miri cannot run")]
    fn open_without_a_driver_says_what_it_tried() {
        if let Err(e) = Gpu::open(Some(Backend::Hip)) {
            assert!(e.contains("HIP"), "{e}");
        }
        if let Err(e) = Gpu::open(None) {
            assert!(e.starts_with("no GPU runtime"), "{e}");
        }
    }

    /// Two kernels against the CPU on whatever GPU is found; skipped without one unless
    /// `THETA_GPU_TEST=1`.
    #[test]
    #[cfg_attr(miri, ignore = "loads the CUDA / HIP libraries (dlopen), which Miri cannot run")]
    fn smoke_kernels_match_the_cpu() {
        let gpu = match Gpu::open(None) {
            Ok(g) => g,
            Err(e) => {
                assert!(std::env::var("THETA_GPU_TEST").is_err(), "THETA_GPU_TEST is set but {e}");
                eprintln!("skipped: {e}");
                return;
            }
        };
        eprintln!("{} {} ({} MB)", gpu.backend(), gpu.name(), gpu.memory() >> 20);
        let module = gpu.compile(SMOKE, "smoke.cu").unwrap();
        let n = 100_000u32;
        let x: Vec<f32> = (0..n).map(|i| (i % 97) as f32 * 0.25).collect();
        let y0: Vec<f32> = (0..n).map(|i| (i % 13) as f32).collect();
        let (bx, by) = (gpu.upload(&x).unwrap(), gpu.upload(&y0).unwrap());
        module.kernel("saxpy").unwrap().launch([n.div_ceil(256), 1, 1], [256, 1, 1], &[Arg::U32(n), Arg::F32(3.0), bx.arg(), by.arg()]).unwrap();
        gpu.synchronize().unwrap();
        let y = by.read().unwrap();
        for i in 0..n as usize {
            assert_eq!(y[i], 3.0 * x[i] + y0[i]);
        }
        let v: Vec<f64> = (0..n).map(|i| 1.0 / (1.0 + i as f64)).collect();
        let blocks = n.div_ceil(256);
        let (bv, out) = (gpu.upload(&v).unwrap(), gpu.alloc::<f64>(blocks as usize).unwrap());
        module.kernel("block_sums").unwrap().launch([blocks, 1, 1], [256, 1, 1], &[Arg::U32(n), bv.arg(), out.arg()]).unwrap();
        gpu.synchronize().unwrap();
        let total: f64 = out.read().unwrap().iter().sum();
        let cpu: f64 = v.iter().sum();
        assert!((total - cpu).abs() < 1e-9 * cpu, "{total} vs {cpu}");
    }
}
