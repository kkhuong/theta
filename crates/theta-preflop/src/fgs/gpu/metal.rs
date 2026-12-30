//! FGS's threshold rounds on Metal (feature `gpu`, macOS): `fgs.metal`, the CubeCL kernels' three passes in double-float, on
//! shared-storage buffers (unified memory).
//!
//! One command buffer holds [`ROUNDS`] rounds, so that no single one keeps the GPU for long; each is waited for and its
//! status checked (`metal_submit`). Metal checks no index: a batch needs the proof of `bounds`, on what is uploaded and on the buffers
//! made; guard words behind what the kernels write are a second barrier.
//!
//! Written on a Linux box without Metal; first run on 2026-12-24 (Apple M3 Pro): the tests at the end pass (`THETA_GPU_TEST=1`). The
//! shader is also checked as C++ on any machine (`the_metal_source_run_as_cpp_matches_the_cpu`). Not timed yet:
//! results/fgs_gpu_2026-12-24/README.md has the commands.
//!
//! Unsafe gate (safety/unsafe_sites.toml): the views of shared buffers (length-checked, `&mut` to the handle, used only
//! while no command runs) and the encoder's bindings.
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
use theta_runtime::gpu_fault::{guard_holds, DeviceError, GUARD, GUARD_WORD};
use theta_runtime::metal_submit::{command_buffer, commit};

use super::{
    bounds, table_number, unwords, words, Backend, Batch, Precision, Round, Tables, LANES,
    TABLE_LEN,
};
use crate::betting::Compat;

type Buffer = Retained<ProtocolObject<dyn MTLBuffer>>;
type Pipeline = Retained<ProtocolObject<dyn MTLComputePipelineState>>;

const SHADER: &str = include_str!("fgs.metal");
/// Rounds per command buffer.
const ROUNDS: usize = 10;

/// The Metal device with one mode's tables on it.
pub struct MetalBackend {
    dev: Retained<ProtocolObject<dyn MTLDevice>>,
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    choose: Pipeline,
    search: Pipeline,
    settle: Pipeline,
    values: Pipeline,
    tab: Option<(Compat, Buffer)>,
    done: std::collections::VecDeque<Vec<f64>>,
}

// SAFETY: Metal's device, queue, pipeline states and buffers may be used from any thread; the backend is used by one
// thread at a time (`&mut self`, behind the process's lock).
unsafe impl Send for MetalBackend {}

/// The first `len` words of a shared buffer, writable.
///
/// # Safety
/// No command buffer that uses `b` is running (`&mut` rules out a second view through this handle; the buffers are this
/// module's own). The length is checked here.
unsafe fn view(b: &mut Buffer, len: usize) -> &mut [u32] {
    assert!(
        len.checked_mul(4).is_some_and(|n| n <= b.length()),
        "view past the Metal buffer"
    );
    // SAFETY: `len` words fit in the buffer (asserted); its contents are CPU-visible shared memory, page-aligned; the
    // caller guarantees exclusive access while no command runs.
    unsafe { std::slice::from_raw_parts_mut(b.contents().as_ptr() as *mut u32, len) }
}

impl MetalBackend {
    pub fn new() -> Result<MetalBackend, String> {
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device on this machine")?;
        let queue = dev.newCommandQueue().ok_or("Metal: no command queue")?;
        let opts = MTLCompileOptions::new();
        // The two-sums need IEEE rounding in program order.
        #[allow(deprecated)]
        opts.setFastMathEnabled(false);
        let lib = dev
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), Some(&opts))
            .map_err(|e| format!("Metal shader fgs: {}", e.localizedDescription()))?;
        let pipeline = |name: &str| -> Result<Pipeline, String> {
            let f = lib
                .newFunctionWithName(&NSString::from_str(name))
                .ok_or_else(|| format!("Metal: no kernel {name}"))?;
            dev.newComputePipelineStateWithFunction_error(&f)
                .map_err(|e| format!("Metal pipeline {name}: {}", e.localizedDescription()))
        };
        let (choose, search) = (pipeline("fgs_choose")?, pipeline("fgs_search")?);
        let (settle, values) = (pipeline("fgs_settle")?, pipeline("fgs_values")?);
        Ok(MetalBackend {
            dev,
            queue,
            choose,
            search,
            settle,
            values,
            tab: None,
            done: Default::default(),
        })
    }

    /// A new shared buffer of `len` words.
    fn buffer(&self, len: usize) -> Result<Buffer, String> {
        let bytes = (len * 4).max(16);
        if bytes > self.dev.maxBufferLength() {
            return Err(format!(
                "Metal: a buffer of {bytes} bytes is past this GPU's largest ({})",
                self.dev.maxBufferLength()
            ));
        }
        self.dev
            .newBufferWithLength_options(bytes, MTLResourceOptions::StorageModeShared)
            .ok_or_else(|| "Metal: buffer allocation failed".to_string())
    }

    /// A buffer of the words `f(0) .. f(len - 1)`.
    fn fill(&self, len: usize, f: impl Fn(usize) -> u32 + Sync) -> Result<Buffer, String> {
        use rayon::prelude::*;
        let mut b = self.buffer(len)?;
        // SAFETY: a new buffer of ours that no command uses yet.
        let v = unsafe { view(&mut b, len) };
        v.par_iter_mut()
            .enumerate()
            .with_min_len(1 << 16)
            .for_each(|(i, w)| *w = f(i));
        Ok(b)
    }

    /// [`Self::fill`] for a buffer a kernel writes: guard words behind it.
    fn guarded(&self, len: usize, f: impl Fn(usize) -> u32 + Sync) -> Result<Buffer, String> {
        self.fill(len + GUARD, |i| if i < len { f(i) } else { GUARD_WORD })
    }

    /// A buffer of numbers in double-float.
    fn numbers(&self, len: usize, f: impl Fn(usize) -> f64 + Sync) -> Result<Buffer, String> {
        self.fill(len * 2, |i| words(f(i / 2), Precision::DoubleFloat)[i % 2])
    }
}

/// Binds `x` (plain 32-bit words) as the constant at `slot`.
fn set_words(enc: &ProtocolObject<dyn MTLComputeCommandEncoder>, x: &[u32], slot: usize) {
    let p = NonNull::from(x).cast::<c_void>();
    // SAFETY: copies the bytes of a live slice of words into the command at once.
    unsafe { enc.setBytes_length_atIndex(p, size_of_val(x), slot) };
}

/// Runs `pipe` over `elements` threads.
fn dispatch(enc: &ProtocolObject<dyn MTLComputeCommandEncoder>, pipe: &Pipeline, elements: usize) {
    enc.setComputePipelineState(pipe);
    let width = pipe
        .threadExecutionWidth()
        .max(1)
        .min(pipe.maxTotalThreadsPerThreadgroup().max(1));
    enc.dispatchThreads_threadsPerThreadgroup(
        MTLSize {
            width: elements,
            height: 1,
            depth: 1,
        },
        MTLSize {
            width,
            height: 1,
            depth: 1,
        },
    );
}

/// The `len` words of a [`MetalBackend::guarded`] buffer once the commands that wrote it are over; an error if one wrote past them.
fn read_guarded<'b>(b: &'b mut Buffer, len: usize, what: &str) -> Result<&'b [u32], DeviceError> {
    // SAFETY: called after every command that writes `b` was waited for and succeeded; no other command uses it.
    let (words, guard) = unsafe { view(b, len + GUARD) }.split_at(len);
    guard_holds(guard, what)?;
    Ok(words)
}

/// Binds a buffer at `slot`.
fn bind(enc: &ProtocolObject<dyn MTLComputeCommandEncoder>, b: &Buffer, slot: usize) {
    // SAFETY: a live buffer of ours at offset 0. `start` binds one only after `bounds` has proven that every index the kernels
    // form from this batch is inside these buffers.
    unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, slot) };
}

impl Backend for MetalBackend {
    fn name(&self) -> String {
        format!("Metal: {} (DoubleFloat)", self.dev.name())
    }

    /// Solves the batch at once: with unified memory there is no upload to hide behind the work.
    fn start(
        &mut self,
        tables: &Tables,
        batch: &Batch,
        rounds: &[Round],
    ) -> Result<(), DeviceError> {
        let admitted = bounds::admit(tables, batch, rounds)?;
        let need = admitted.need;
        if self.tab.as_ref().is_none_or(|t| t.0 != tables.compat) {
            self.tab = Some((
                tables.compat,
                self.numbers(TABLE_LEN, |i| table_number(tables, i))?,
            ));
        }
        let tab = &self.tab.as_ref().expect("made above").1;
        let (shape, hands) = (batch.shape, batch.hands());
        let elements = need.thr;
        let group = shape.size * LANES as usize;
        let ix = self.fill(shape.ix.len(), |i| shape.ix[i])?;
        let eq = self.numbers(batch.groups.len() * group, |i| {
            batch.groups[i / group].eq[i % group]
        })?;
        let first = |i: usize| batch.threshold(i / hands, i % hands);
        let mut thr = self.guarded(elements, first)?;
        let mut avg = self.guarded(elements, |i| ((first(i) & 255) as f32).to_bits())?;
        let mut answer = self.guarded(elements, |i| first(i) & 255)?;
        let mut list = self.guarded(elements, |_| 0)?;
        let mut count = self.guarded(need.count, |_| 0)?;
        let mut out = self.guarded(need.out, |_| f32::NAN.to_bits())?;
        let words = |b: &Buffer| b.length() / 4;
        let go = admitted.fits(&bounds::Buffers {
            ix: words(&ix),
            tab: words(tab),
            eq: words(&eq),
            thr: words(&thr) - GUARD,
            avg: words(&avg) - GUARD,
            answer: words(&answer) - GUARD,
            list: words(&list) - GUARD,
            count: words(&count) - GUARD,
            out: words(&out) - GUARD,
        })?;
        let params = [go.n, go.pairs, go.size, go.hands, go.searches];
        for (part, some) in rounds.chunks(ROUNDS).enumerate() {
            let cb = command_buffer(&self.queue)?;
            // One serial encoder: each dispatch sees what the one before wrote.
            let enc = cb
                .computeCommandEncoder()
                .ok_or("Metal: no command encoder")?;
            for (b, slot) in [
                (&ix, 0),
                (tab, 1),
                (&eq, 2),
                (&thr, 3),
                (&count, 5),
                (&answer, 6),
            ] {
                bind(&enc, b, slot);
            }
            set_words(&enc, &params, 8);
            for (k, r) in some.iter().enumerate() {
                let at = ((part * ROUNDS + k) * shape.searches) as u32;
                set_words(
                    &enc,
                    &[r.windows, at, r.step.to_bits(), r.keep.to_bits()],
                    9,
                );
                bind(&enc, &list, 4);
                dispatch(&enc, &self.choose, elements);
                dispatch(&enc, &self.search, elements);
                bind(&enc, &avg, 4);
                dispatch(&enc, &self.settle, elements);
            }
            enc.endEncoding();
            commit(cb).wait()?;
        }
        let cb = command_buffer(&self.queue)?;
        let enc = cb
            .computeCommandEncoder()
            .ok_or("Metal: no command encoder")?;
        for (b, slot) in [(&ix, 0), (tab, 1), (&eq, 2), (&thr, 3), (&out, 7)] {
            bind(&enc, b, slot);
        }
        set_words(&enc, &params, 8);
        dispatch(&enc, &self.values, hands * shape.n);
        enc.endEncoding();
        commit(cb).wait()?;
        for (b, len, what) in [
            (&mut thr, elements, "thr"),
            (&mut avg, elements, "avg"),
            (&mut answer, elements, "answer"),
            (&mut list, elements, "list"),
            (&mut count, need.count, "count"),
        ] {
            read_guarded(b, len, what)?;
        }
        let w = read_guarded(&mut out, need.out, "out")?;
        self.done.push_back(
            w.as_chunks::<2>()
                .0
                .iter()
                .map(|&v| unwords(v, Precision::DoubleFloat))
                .collect(),
        );
        Ok(())
    }

    fn finish(&mut self) -> Result<Vec<f64>, DeviceError> {
        self.done
            .pop_front()
            .ok_or_else(|| "no FGS batch was started".into())
    }

    fn clear(&mut self) {
        self.done.clear();
        // A kernel that wrote past its buffer may have changed the tables: they are made again.
        self.tab = None;
    }

    fn largest(&self) -> usize {
        self.dev.maxBufferLength()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metal_matches_the_cpu() {
        match MetalBackend::new() {
            Ok(mut b) => {
                super::super::tests::device_matches_the_cpu(&mut b, Precision::DoubleFloat, false)
            }
            Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => {
                panic!("THETA_GPU_TEST=1: {e}")
            }
            Err(e) => eprintln!("no Metal device ({e}); skipping"),
        }
    }

    #[test]
    fn metal_whole_trees_match_the_cpu() {
        if MetalBackend::new().is_ok() {
            super::super::tests::trees_match_the_cpu(
                || Box::new(MetalBackend::new().unwrap()),
                false,
            );
        }
    }
}
