//! The native Metal backend of the preflop Monte Carlo kernel (`mc_gpu`; feature `gpu`, macOS): `mc.metal`, the twin's
//! operations in MSL, one thread per deal, on shared-storage buffers (unified memory).
//!
//! The backend only moves arrays: the plan's tables once per plan ([`Backend::prepare`]), a batch's snapshot per launch;
//! one command buffer runs `mcwalk` over the deals and is waited for (`metal_submit`: the status is checked), then the
//! EVs, the entry count with its fault bits and the entries written are read. Metal checks no index: a launch needs the proof of
//! `bounds`, on the tables uploaded and the buffers made; guard words behind what the kernel writes are a second barrier.
//!
//! Written on a Linux box without Metal; first run on 2026-12-24 (Apple M3 Pro): the tests below pass. The source is also
//! checked against the twin as C++ on any machine (`mc_gpu::tests::the_metal_source_run_as_cpp_is_the_twin`).
//! results/preflop_mc_gpu_2026-12-23/README.md has the command.
//!
//! Unsafe gate (safety/unsafe_sites.toml): the views of shared buffers (`view`, length-checked, `&mut` to the handle, used
//! only while no command runs), the byte view of plain slices, and the encoder's buffer bindings.
#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use theta_runtime::err;
use theta_runtime::error::Error;
use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLBuffer, MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompileOptions,
    MTLComputeCommandEncoder, MTLComputePipelineState, MTLCreateSystemDefaultDevice, MTLDevice,
    MTLLibrary, MTLResourceOptions, MTLSize,
};
use theta_runtime::gpu_fault::{guard_holds, GUARD, GUARD_WORD};
use theta_runtime::metal_submit::{command_buffer, commit};

use super::{bounds, Backend, BatchOut, Launch, Plan, Snapshot, FAULT_LOG};

type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;

const SHADER: &str = include_str!("mc.metal");

/// `Params` of the shader (nine 32-bit words).
#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    key0: u32,
    key1: u32,
    deals: u32,
    capacity: u32,
    seats: u32,
    runouts: u32,
    sampling: u32,
    stride: u32,
    inv: f32,
}
const _: () = assert!(size_of::<Params>() == 9 * 4);

/// Whether this machine has a Metal device.
pub fn ready() -> Result<(), Error> {
    MTLCreateSystemDefaultDevice()
        .map(|_| ())
        .ok_or_else(|| err!("no Metal device on this machine"))
}

/// A new shared buffer of `bytes` (at least 16).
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
/// second view through this handle; the buffers are this module's own). `T` is a plain number type (any bit pattern
/// valid). The length is checked here.
unsafe fn view<T: Copy>(b: &mut Buffer, len: usize) -> &mut [T] {
    assert!(
        len.checked_mul(size_of::<T>())
            .is_some_and(|n| n <= b.length()),
        "view past the Metal buffer"
    );
    // SAFETY: `len` `T`s fit in the buffer (asserted); its contents are CPU-visible shared memory, page-aligned, so
    // aligned for any `T` here; the caller guarantees exclusive access while no command runs.
    unsafe { std::slice::from_raw_parts_mut(b.contents().as_ptr() as *mut T, len) }
}

/// A buffer holding `words` (u32 or f32 bits).
fn upload(dev: &ProtocolObject<dyn MTLDevice>, words: &[u32]) -> Result<Buffer, Error> {
    let mut b = new_buffer(dev, words.len() * 4)?;
    // SAFETY: a new buffer of ours, used by no command yet; the length is checked by `view`.
    unsafe { view::<u32>(&mut b, words.len()) }.copy_from_slice(words);
    Ok(b)
}

/// A buffer of `words` words the kernel writes, with the guard words behind them.
fn guarded(dev: &ProtocolObject<dyn MTLDevice>, words: usize) -> Result<Buffer, Error> {
    let mut b = new_buffer(dev, (words + GUARD) * 4)?;
    // SAFETY: a new buffer of ours, used by no command yet; the length is checked by `view`.
    let all = unsafe { view::<u32>(&mut b, words + GUARD) };
    all[words..].fill(GUARD_WORD);
    Ok(b)
}

/// The first `n` of the `words` words of a [`guarded`] buffer, once the command that wrote it is over; an error if it wrote past them.
fn read_guarded(b: &mut Buffer, words: usize, n: usize, what: &str) -> Result<Vec<u32>, Error> {
    // SAFETY: called after the command that wrote `b` was waited for and succeeded; our own buffer, length checked.
    let all = unsafe { view::<u32>(b, words + GUARD) };
    guard_holds(&all[words..], what)?;
    Ok(all[..n].to_vec())
}

/// The plan's tables on the device, and the pipeline compiled for its shape.
struct Tables {
    proven: bounds::Proven,
    nodes: Buffer,
    kids: Buffer,
    ends: Buffer,
    eq: Buffer,
    combos: Buffer,
    evtab: Buffer,
    hashoff: Buffer,
    pipe: Retained<ProtocolObject<dyn MTLComputePipelineState>>,
}

/// The Metal device as a [`Backend`].
pub struct MetalBackend {
    dev: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    tables: Option<Tables>,
}

impl MetalBackend {
    pub fn new() -> Result<MetalBackend, Error> {
        let dev = MTLCreateSystemDefaultDevice().ok_or_else(|| err!("no Metal device on this machine"))?;
        let queue = dev.newCommandQueue().ok_or_else(|| err!("Metal: no command queue"))?;
        Ok(MetalBackend {
            dev,
            queue,
            tables: None,
        })
    }

    fn pipeline(
        &self,
        plan: &Plan,
    ) -> Result<Retained<ProtocolObject<dyn MTLComputePipelineState>>, Error> {
        let opts = MTLCompileOptions::new();
        // No reassociation, no fused multiply-add on the paths that decide: the twin's bits.
        #[allow(deprecated)]
        opts.setFastMathEnabled(false);
        let source = format!(
            "#define DMAX {}\n#define AMAX {}\n{SHADER}",
            plan.dmax, plan.amax
        );
        let lib = self
            .dev
            .newLibraryWithSource_options_error(&NSString::from_str(&source), Some(&opts))
            .map_err(|e| err!("Metal shader mcwalk: {}", e.localizedDescription()))?;
        let f = lib
            .newFunctionWithName(&NSString::from_str("mcwalk"))
            .ok_or_else(|| err!("Metal: no kernel mcwalk"))?;
        self.dev
            .newComputePipelineStateWithFunction_error(&f)
            .map_err(|e| err!("Metal pipeline mcwalk: {}", e.localizedDescription()))
    }
}

/// The bytes of a plain slice.
fn as_bytes<T: Copy>(v: &[T]) -> &[u8] {
    // SAFETY: only called with `u32`, `f32` and `Params` (nine 32-bit words, no padding: asserted above), whose every
    // byte is initialised; the slice covers exactly the memory of `v`.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

impl Backend for MetalBackend {
    fn name(&self) -> String {
        format!("Metal: {}", self.dev.name())
    }

    fn prepare(&mut self, plan: &Plan) -> Result<(), Error> {
        let proven = bounds::Proven::of(plan)?;
        let d = &*self.dev;
        self.tables = None;
        let eq: Vec<u32> = plan.eq.iter().map(|x| x.to_bits()).collect();
        self.tables = Some(Tables {
            proven,
            nodes: upload(d, &plan.nodes)?,
            kids: upload(d, &plan.kids)?,
            ends: upload(d, &plan.ends)?,
            eq: upload(d, &eq)?,
            combos: upload(d, &plan.combos)?,
            evtab: upload(d, &plan.evtab)?,
            hashoff: upload(d, &plan.hashoff)?,
            pipe: self.pipeline(plan)?,
        });
        Ok(())
    }

    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, Error> {
        if self.tables.as_ref().is_none_or(|t| !t.proven.is_of(plan)) {
            self.prepare(plan)?;
        }
        let t = self.tables.as_ref().expect("prepared");
        let d = &*self.dev;
        let admitted = t.proven.admit(plan, snap, launch)?;
        let need = admitted.need;
        let regrets = upload(
            d,
            &snap
                .regrets
                .iter()
                .map(|x| x.to_bits())
                .collect::<Vec<u32>>(),
        )?;
        let pexp = upload(
            d,
            &snap.pexp.iter().map(|x| x.to_bits()).collect::<Vec<u32>>(),
        )?;
        let mut ev = guarded(d, need.ev)?;
        // SAFETY: the new buffer `ev` is ours and no command uses it yet; its length is checked by `view`. The mark shows
        // a deal that never ran (`check_out`).
        unsafe { view::<f32>(&mut ev, need.ev) }.fill(theta_runtime::gpu_fault::UNWRITTEN);
        let mut log = guarded(d, need.log)?;
        let mut ctl = guarded(d, need.ctl)?;
        // SAFETY: the new buffer `ctl` is ours and no command uses it yet; two words fit (checked by `view`).
        unsafe { view::<u32>(&mut ctl, 2) }.fill(0);
        let words = |b: &Buffer| b.length() / 4;
        let go = admitted.fits(&bounds::Buffers {
            nodes: words(&t.nodes),
            kids: words(&t.kids),
            ends: words(&t.ends),
            eq: words(&t.eq),
            combos: words(&t.combos),
            evtab: words(&t.evtab),
            hashoff: words(&t.hashoff),
            regrets: words(&regrets),
            pexp: words(&pexp),
            ev: words(&ev) - GUARD,
            log: words(&log) - GUARD,
            ctl: words(&ctl) - GUARD,
        })?;
        let params = Params {
            key0: go.key[0],
            key1: go.key[1],
            deals: go.deals,
            capacity: go.capacity,
            seats: go.sizes.seats as u32,
            runouts: go.sizes.runouts,
            sampling: go.sizes.sampling,
            stride: go.stride,
            inv: f32::from_bits(go.sizes.inv),
        };
        let cb = command_buffer(&self.queue)?;
        let enc = cb
            .computeCommandEncoder()
            .ok_or_else(|| err!("Metal: no command encoder"))?;
        enc.setComputePipelineState(&t.pipe);
        let bufs: [&Buffer; 12] = [
            &t.nodes, &t.kids, &t.ends, &t.eq, &t.combos, &t.evtab, &t.hashoff, &regrets, &pexp,
            &ev, &log, &ctl,
        ];
        for (i, b) in bufs.iter().enumerate() {
            // SAFETY: binds a live buffer of ours at offset 0 to slot `i`; `go` is the proof that every index the kernel
            // forms from these tables and `params` is inside these buffers (`bounds`).
            unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, i) };
        }
        // SAFETY: copies the 36 bytes of a live `Params` into the command at once (`constant Params &p`).
        unsafe {
            enc.setBytes_length_atIndex(
                NonNull::from(as_bytes(std::slice::from_ref(&params))).cast::<c_void>(),
                size_of::<Params>(),
                12,
            )
        };
        let width = (t.pipe.threadExecutionWidth().max(1))
            .min(t.pipe.maxTotalThreadsPerThreadgroup().max(1));
        enc.dispatchThreads_threadsPerThreadgroup(
            MTLSize {
                width: go.deals as usize,
                height: 1,
                depth: 1,
            },
            MTLSize {
                width,
                height: 1,
                depth: 1,
            },
        );
        enc.endEncoding();
        commit(cb).wait()?;
        let head = read_guarded(&mut ctl, need.ctl, 2, "ctl")?;
        let (count, fault) = (
            head[0],
            head[1]
                | if head[0] > launch.capacity {
                    FAULT_LOG
                } else {
                    0
                },
        );
        let ev = read_guarded(&mut ev, need.ev, need.ev, "ev")?;
        let ev = ev.into_iter().map(f32::from_bits).collect();
        let kept = count.min(launch.capacity) as usize * go.stride as usize;
        let entries = read_guarded(&mut log, need.log, kept, "log")?;
        Ok(BatchOut {
            ev,
            count,
            entries,
            fault,
        })
    }
}

#[cfg(test)]
mod tests;
