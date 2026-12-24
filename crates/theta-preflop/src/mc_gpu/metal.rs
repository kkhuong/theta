//! The native Metal backend of the preflop Monte Carlo kernel (`mc_gpu`; feature `gpu`, macOS): `mc.metal`, the twin's
//! operations in MSL, one thread per deal, on shared-storage buffers (unified memory).
//!
//! The backend only moves arrays: the plan's tables once per plan ([`Backend::prepare`]), a batch's snapshot per launch;
//! one command buffer runs `mcwalk` over the deals and is waited for (`metal_submit`: the status is checked), then the
//! EVs, the entry count with its fault bits and the entries written are read. The plan and the snapshot were checked on
//! the host before anything is copied (`Plan::check`, `Snapshot::check`); the kernel's indices are what those checks
//! cover.
//!
//! **Never run in the session that wrote it** (a Linux box without Metal): the source is checked against the twin as C++
//! (`mc_gpu::tests::the_metal_source_run_as_cpp_is_the_twin`), this host code is type-checked for macOS only, and the
//! tests below (`THETA_GPU_TEST=1` on a Mac) are the first run. results/preflop_mc_gpu_2026-12-23/README.md has the
//! command.
//!
//! Unsafe gate (safety/unsafe_sites.toml): the views of shared buffers (`view`, length-checked, `&mut` to the handle, used
//! only while no command runs), the byte view of plain slices, and the encoder's buffer bindings.
#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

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
use theta_runtime::metal_submit::{command_buffer, commit};

use super::{Backend, BatchOut, Launch, Plan, Snapshot, FAULT_LOG};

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
pub fn ready() -> Result<(), String> {
    MTLCreateSystemDefaultDevice()
        .map(|_| ())
        .ok_or_else(|| "no Metal device on this machine".to_string())
}

/// A new shared buffer of `bytes` (at least 16).
fn new_buffer(dev: &ProtocolObject<dyn MTLDevice>, bytes: usize) -> Result<Buffer, String> {
    if bytes > dev.maxBufferLength() {
        return Err(format!(
            "Metal: a buffer of {bytes} bytes is past this GPU's largest ({})",
            dev.maxBufferLength()
        ));
    }
    dev.newBufferWithLength_options(bytes.max(16), MTLResourceOptions::StorageModeShared)
        .ok_or_else(|| "Metal: buffer allocation failed".to_string())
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
fn upload(dev: &ProtocolObject<dyn MTLDevice>, words: &[u32]) -> Result<Buffer, String> {
    let mut b = new_buffer(dev, words.len() * 4)?;
    // SAFETY: a new buffer of ours, used by no command yet; the length is checked by `view`.
    unsafe { view::<u32>(&mut b, words.len()) }.copy_from_slice(words);
    Ok(b)
}

/// The plan's tables on the device, and the pipeline compiled for its shape.
struct Tables {
    serial: u64,
    shape: (usize, usize),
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
    pub fn new() -> Result<MetalBackend, String> {
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device on this machine")?;
        let queue = dev.newCommandQueue().ok_or("Metal: no command queue")?;
        Ok(MetalBackend {
            dev,
            queue,
            tables: None,
        })
    }

    fn pipeline(
        &self,
        plan: &Plan,
    ) -> Result<Retained<ProtocolObject<dyn MTLComputePipelineState>>, String> {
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
            .map_err(|e| format!("Metal shader mcwalk: {}", e.localizedDescription()))?;
        let f = lib
            .newFunctionWithName(&NSString::from_str("mcwalk"))
            .ok_or("Metal: no kernel mcwalk")?;
        self.dev
            .newComputePipelineStateWithFunction_error(&f)
            .map_err(|e| format!("Metal pipeline mcwalk: {}", e.localizedDescription()))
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

    fn prepare(&mut self, plan: &Plan) -> Result<(), String> {
        plan.check()?;
        let d = &*self.dev;
        let eq: Vec<u32> = plan.eq.iter().map(|x| x.to_bits()).collect();
        self.tables = Some(Tables {
            serial: plan.serial,
            shape: (plan.dmax, plan.amax),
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

    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, String> {
        snap.check(plan)?;
        if self
            .tables
            .as_ref()
            .is_none_or(|t| t.serial != plan.serial || t.shape != (plan.dmax, plan.amax))
        {
            self.prepare(plan)?;
        }
        let t = self.tables.as_ref().expect("prepared");
        let d = &*self.dev;
        let (deals, seats, stride) = (launch.deals as usize, plan.seats, plan.stride());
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
        let mut ev = new_buffer(d, deals * seats * 4)?;
        // SAFETY: the new buffer `ev` is ours and no command uses it yet; its length is checked by `view`. The mark shows
        // a deal that never ran (`check_out`).
        unsafe { view::<f32>(&mut ev, deals * seats) }.fill(theta_runtime::gpu_fault::UNWRITTEN);
        let mut log = new_buffer(d, launch.capacity as usize * stride * 4)?;
        let mut ctl = new_buffer(d, 8)?;
        // SAFETY: the new buffer `ctl` is ours and no command uses it yet; two words fit (checked by `view`).
        unsafe { view::<u32>(&mut ctl, 2) }.fill(0);
        let params = Params {
            key0: launch.key[0],
            key1: launch.key[1],
            deals: launch.deals,
            capacity: launch.capacity,
            seats: seats as u32,
            runouts: plan.runouts,
            sampling: plan.sampling,
            stride: stride as u32,
            inv: plan.inv_runouts,
        };
        let cb = command_buffer(&self.queue)?;
        let enc = cb
            .computeCommandEncoder()
            .ok_or("Metal: no command encoder")?;
        enc.setComputePipelineState(&t.pipe);
        let bufs: [&Buffer; 12] = [
            &t.nodes, &t.kids, &t.ends, &t.eq, &t.combos, &t.evtab, &t.hashoff, &regrets, &pexp,
            &ev, &log, &ctl,
        ];
        for (i, b) in bufs.iter().enumerate() {
            // SAFETY: binds a live buffer of ours at offset 0 to slot `i`; the kernel's reads stay within the arrays
            // `Plan::check` and `Snapshot::check` validated on the host, its writes within `ev` (deals * seats words),
            // `log` (entries below `capacity`) and `ctl` (two words).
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
                width: deals.max(1),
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
        // SAFETY: the command that wrote `ctl` was waited for (and succeeded); our own buffer, length checked.
        let head: Vec<u32> = unsafe { view::<u32>(&mut ctl, 2) }.to_vec();
        let (count, fault) = (
            head[0],
            head[1]
                | if head[0] > launch.capacity {
                    FAULT_LOG
                } else {
                    0
                },
        );
        // SAFETY: as above, the EV buffer.
        let ev: Vec<f32> = unsafe { view::<f32>(&mut ev, deals * seats) }.to_vec();
        let kept = count.min(launch.capacity) as usize * stride;
        // SAFETY: as above, the log buffer.
        let entries: Vec<u32> = unsafe { view::<u32>(&mut log, kept) }.to_vec();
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
