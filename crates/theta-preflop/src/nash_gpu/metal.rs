//! The Metal backend of the enumerated engine's three-way updates (`nash_gpu`; feature `gpu`, macOS).
//!
//! Shared-storage buffers (unified memory): the double-float three-way table (92 MB, filled once per thread that solves
//! on the GPU; Metal has no f64, so the GPU cannot read the CPU's f64 table in place) and four per-batch buffers that
//! grow to the largest batch. Each batch: the host's checked arrays are copied in, the result slots are marked
//! unwritten (`gpu_fault::UNWRITTEN`), one command buffer runs `nash3` over (169 classes) x (tasks), and the results are
//! copied out after `metal_submit` waited for it and checked its status. The batch's indices were checked on the host
//! before (`Batch::check`).
//!
//! Unsafe gate (safety/unsafe_sites.toml): the views of shared buffers (`view`, length-checked, `&mut` to the handle,
//! used only while no command runs) and the encoder's buffer bindings.
#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use theta_runtime::err;
use theta_runtime::error::Error;
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicUsize, Ordering};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompileOptions,
    MTLComputeCommandEncoder, MTLComputePipelineState, MTLCreateSystemDefaultDevice, MTLDevice,
    MTLLibrary, MTLResourceOptions, MTLSize,
};
use theta_runtime::metal_submit::{command_buffer, commit};

use super::{Backend, Batch, Df, Head, OUT, ROWS};

type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

const SHADER: &str = include_str!("nash3.metal");

/// Whether this machine has a Metal device.
pub fn ready() -> Result<(), Error> {
    MTLCreateSystemDefaultDevice()
        .map(|_| ())
        .ok_or_else(|| err!("no Metal device on this machine"))
}

/// A new shared buffer of `bytes` (at least 16), zeroed by Metal.
fn new_buffer(dev: &ProtocolObject<dyn MTLDevice>, bytes: usize) -> Result<Buffer, Error> {
    if bytes > dev.maxBufferLength() {
        return Err(err!(
            "Metal: a buffer of {bytes} bytes is past this GPU's largest ({})",
            dev.maxBufferLength()
        ));
    }
    dev.newBufferWithLength_options(bytes.max(16), MTLResourceOptions::StorageModeShared)
        .ok_or_else(|| err!("Metal: buffer allocation failed"))
}

/// The first `len` `T`s of a shared buffer, writable.
///
/// # Safety
/// No command buffer that uses `b` is running, and no other view of its contents is alive (`&mut Buffer` rules out a
/// second view through this handle; the buffers are this module's own, never shared elsewhere). `T` is a plain number
/// type or `repr(C)` of them (any bit pattern valid). The length is checked here.
unsafe fn view<T: Copy>(b: &mut Buffer, len: usize) -> &mut [T] {
    assert!(
        len.checked_mul(std::mem::size_of::<T>())
            .is_some_and(|n| n <= b.length()),
        "view past the Metal buffer"
    );
    // SAFETY: `len` `T`s fit in the buffer (asserted); its contents are CPU-visible shared memory, aligned for any `T`
    // here (Metal buffers are page-aligned); the caller guarantees exclusive access while no command runs.
    unsafe { std::slice::from_raw_parts_mut(b.contents().as_ptr() as *mut T, len) }
}

/// A buffer that grows to the largest batch.
struct Growing {
    buf: Option<Buffer>,
}

impl Growing {
    /// At least `bytes` bytes (a new buffer, 1.5x the need, when it is too small).
    fn at_least(
        &mut self,
        dev: &ProtocolObject<dyn MTLDevice>,
        bytes: usize,
    ) -> Result<&mut Buffer, Error> {
        if self.buf.as_ref().is_none_or(|b| b.length() < bytes) {
            self.buf = Some(new_buffer(dev, bytes + bytes / 2)?);
        }
        Ok(self.buf.as_mut().expect("set above"))
    }
}

/// One thread's Metal state: the device, the kernel, the table, the batch buffers.
struct Context {
    dev: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    pipe: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
    results: Buffer,
    freq: Buffer,
    heads: Growing,
    idx: Growing,
    hands: Growing,
    out: Growing,
    _slot: Slot,
}

thread_local! {
    /// Built on a thread's first GPU batch and kept for its later solves (the table is 92 MB; Metal buffers are not
    /// `Send`, so each thread that solves on the GPU has its own, at most [`MAX_CONTEXTS`] at once).
    static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
}

/// Contexts alive at once (each holds the 92 MB table): a thread past the cap solves on the CPU (`gpu`) or fails
/// (`gpu_only`) with the reason, never a third copy. Solves run one per thread; two allow a tune or a second solve beside
/// one.
pub const MAX_CONTEXTS: usize = 2;

static LIVE: AtomicUsize = AtomicUsize::new(0);

/// A claim on one of the [`MAX_CONTEXTS`], given back when its context is dropped (the thread ends, or a failure).
struct Slot;

impl Slot {
    fn claim() -> Result<Slot, Error> {
        let mut n = LIVE.load(Ordering::Acquire);
        loop {
            if n >= MAX_CONTEXTS {
                return Err(err!(
                    "Metal: {n} preflop GPU contexts already in use (92 MB each, at most {MAX_CONTEXTS})"
                ));
            }
            match LIVE.compare_exchange_weak(n, n + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Ok(Slot),
                Err(now) => n = now,
            }
        }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Contexts alive now (tests).
#[cfg(test)]
pub fn live_contexts() -> usize {
    LIVE.load(Ordering::Acquire)
}

impl Context {
    fn new() -> Result<Context, Error> {
        let slot = Slot::claim()?;
        let dev = MTLCreateSystemDefaultDevice().ok_or_else(|| err!("no Metal device on this machine"))?;
        let queue = dev.newCommandQueue().ok_or_else(|| err!("Metal: no command queue"))?;
        let opts = MTLCompileOptions::new();
        // The two-sums need IEEE rounding, no reassociation.
        #[allow(deprecated)]
        opts.setFastMathEnabled(false);
        let lib = dev
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), Some(&opts))
            .map_err(|e| err!("Metal shader nash3: {}", e.localizedDescription()))?;
        let f = lib
            .newFunctionWithName(&NSString::from_str("nash3"))
            .ok_or_else(|| err!("Metal: no kernel nash3"))?;
        let pipe = dev
            .newComputePipelineStateWithFunction_error(&f)
            .map_err(|e| err!("Metal pipeline nash3: {}", e.localizedDescription()))?;
        let table = crate::preflop3::table()?;
        let mut results = new_buffer(&dev, ROWS * OUT * size_of::<Df>())?;
        let mut freq = new_buffer(&dev, ROWS * size_of::<Df>())?;
        {
            // SAFETY: new buffers of ours, used by no command yet; each viewed once, at most its length (checked).
            let r: &mut [Df] = unsafe { view(&mut results, ROWS * OUT) };
            // SAFETY: as above, the other buffer.
            let q: &mut [Df] = unsafe { view(&mut freq, ROWS) };
            super::fill_tables(table, r, q);
        }
        let none = || Growing { buf: None };
        Ok(Context {
            dev,
            queue,
            pipe,
            results,
            freq,
            heads: none(),
            idx: none(),
            hands: none(),
            out: none(),
            _slot: slot,
        })
    }

    fn run(&mut self, batch: &Batch) -> Result<Vec<Df>, Error> {
        batch.check()?;
        let tasks = batch.heads.len();
        if tasks == 0 {
            return Ok(Vec::new());
        }
        let dev = self.dev.clone();
        let fill = |g: &mut Growing, bytes: &[u8]| -> Result<(), Error> {
            let b = g.at_least(&dev, bytes.len())?;
            // SAFETY: our own buffer, no command running (the previous batch was waited for); length checked.
            unsafe { view::<u8>(b, bytes.len()) }.copy_from_slice(bytes);
            Ok(())
        };
        fill(&mut self.heads, as_bytes(&batch.heads))?;
        fill(&mut self.idx, as_bytes(&batch.idx))?;
        fill(&mut self.hands, as_bytes(&batch.hands))?;
        let out_len = batch.out_len;
        {
            let b = self.out.at_least(&dev, out_len * size_of::<Df>())?;
            // SAFETY: as above; every result slot marked so a skipped command is seen.
            unsafe { view::<Df>(b, out_len) }.fill([theta_runtime::gpu_fault::UNWRITTEN; 2]);
        }
        let cb = command_buffer(&self.queue)?;
        let enc = cb
            .computeCommandEncoder()
            .ok_or_else(|| err!("Metal: no command encoder"))?;
        enc.setComputePipelineState(&self.pipe);
        let bufs: [&Buffer; 6] = [
            self.heads.buf.as_ref().expect("filled"),
            self.idx.buf.as_ref().expect("filled"),
            self.hands.buf.as_ref().expect("filled"),
            &self.results,
            &self.freq,
            self.out.buf.as_ref().expect("filled"),
        ];
        for (i, b) in bufs.iter().enumerate() {
            // SAFETY: binds a live buffer of ours at offset 0 to slot `i`; the kernel reads within the lengths
            // `Batch::check` proved (lists, hands, results) and the table rows below `ROWS` by construction.
            unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, i) };
        }
        let n_tasks = tasks as u32;
        // SAFETY: copies 4 bytes from a live u32 into the command at once (`constant uint &tasks`).
        unsafe { enc.setBytes_length_atIndex(NonNull::from(&n_tasks).cast::<c_void>(), 4, 6) };
        let width = self.pipe.threadExecutionWidth().max(1);
        enc.dispatchThreads_threadsPerThreadgroup(
            MTLSize {
                width: super::N,
                height: tasks,
                depth: 1,
            },
            MTLSize {
                width: (2 * width).min(super::N),
                height: 1,
                depth: 1,
            },
        );
        enc.endEncoding();
        commit(cb).wait()?;
        let b = self.out.buf.as_mut().expect("filled");
        // SAFETY: the command that wrote it was waited for (and succeeded); our own buffer, length checked.
        Ok(unsafe { view::<Df>(b, out_len) }.to_vec())
    }
}

/// The bytes of a slice of plain numbers (or `repr(C)` structs of them without padding: `Head` is eight u32).
fn as_bytes<T: Plain>(v: &[T]) -> &[u8] {
    // SAFETY: `T: Plain` is a number type or a `repr(C)` struct of u32 without padding, so every byte is initialised;
    // the slice covers exactly the memory of `v`.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

/// Types whose every byte is initialised data.
trait Plain: Copy {}
impl Plain for u32 {}
impl Plain for [f32; 2] {}
impl Plain for Head {}
const _: () = assert!(size_of::<Head>() == 8 * 4);

/// The Metal backend: the calling thread's context (made on its first batch).
pub(crate) struct MetalBackend;

impl MetalBackend {
    pub(crate) fn new() -> Result<MetalBackend, Error> {
        ready()?;
        Ok(MetalBackend)
    }
}

impl Backend for MetalBackend {
    fn run(&mut self, batch: &Batch) -> Result<Vec<Df>, Error> {
        CONTEXT.with(|c| {
            let mut c = c.borrow_mut();
            if c.is_none() {
                *c = Some(Context::new()?);
            }
            let r = c.as_mut().expect("made above").run(batch);
            if r.is_err() {
                // A failed device or command: a fresh context next time.
                *c = None;
            }
            r
        })
    }
}
