//! 3-player postflop DCFR on Metal (feature `gpu`, macOS): the host plan of `gpu_multiway_plan` uploaded into shared
//! buffers and the kernels of `gpu_multiway.metal` dispatched in the plan's pass order (`gpu_multiway_plan::iterate`,
//! `values`). Chip EV (side pots, rake), any menu, suit isomorphism, f32 and 16-bit games (16-bit rows are decoded in
//! and re-encoded on `write_back`; the GPU keeps f32), DCFR with sums or the low-memory last iterate. The rest
//! (ICM, bounties, FGS, locks, bunching, predictive CFR, 2 or 4 players) solves on the CPU, with the reason
//! (`gpu_multiway_plan::unsupported`). Design: docs/design/gpu_multiway_2026-12-21.md; measurements:
//! results/gpu_3way_2026-12-21/README.md.
//!
//! f32 throughout (Metal has no f64): the terminal sums the CPU keeps in f64 are compensated f32 sums here, so results
//! agree with the CPU to float noise (tests: every terminal against `Terminal::eval`, solves against the CPU's), and a
//! run gives the same bits every time (no atomics on floats; every sum in a fixed order).
//!
//! Unsafe gate (safety/unsafe_sites.toml): the Metal encoder calls objc2-metal marks `unsafe` and the views of shared
//! buffers (`gpu::slice`), one per block with a `SAFETY` note. The safe reference is the CPU engine
//! (`multiway::Game::iterate`, `exploitability`), which the differential tests compare with.
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLCommandBuffer, MTLCommandEncoder, MTLCommandQueue, MTLCompileOptions, MTLComputeCommandEncoder,
    MTLCreateSystemDefaultDevice, MTLDevice, MTLLibrary, MTLSize,
};

use crate::gpu::{buffer, slice, zeros, Buffer, Pipeline};
use crate::gpu_multiway_plan::{self as plan, Dispatch, Params, PassState, Plan3};
use crate::multiway::solver::Game;

const SHADER: &str = include_str!("gpu_multiway.metal");
/// The double-float header, prepended to `SHADER`.
pub(crate) const DF_HEADER: &str = include_str!("gpu_df.metal");

/// Terminal tables in flight are capped at this many bytes (`slots`).
const SCRATCH_BYTES: usize = 256 << 20;

struct Bufs {
    kind: Buffer,
    player: Buffer,
    par: Buffer,
    edge: Buffer,
    fc: Buffer,
    nch: Buffer,
    soff: Buffer,
    rr: Buffer,
    nz: Buffer,
    nzi: Buffer,
    vs: Buffer,
    cf: Buffer,
    ioff: Buffer,
    iso: Buffer,
    perm: Buffer,
    list: Buffer,
    tpay: Buffer,
    tctx: Buffer,
    utab: Buffer,
    ctxs: Buffer,
    gstr: Buffer,
    hg: Buffer,
    seg: Buffer,
    sego: Buffer,
    cstr: Buffer,
    hcombo: Buffer,
    cidx: Buffer,
    cc: Buffer,
    tab: Buffer,
    atab: Buffer,
    rank: Buffer,
    rofs: Buffer,
    reach: Buffer,
    val: Buffer,
    regrets: Buffer,
    ssum: Buffer,
    strat: Buffer,
}

/// A 3-player game on the GPU.
pub struct GpuMultiway {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    rm: Pipeline,
    avg: Pipeline,
    down: Pipeline,
    term: Pipeline,
    term3: Pipeline,
    up: Pipeline,
    b: Bufs,
    plan: Plan3,
    state: PassState,
    slots: u32,
    /// Threads per threadgroup: terminals, reach rows, the per-hand passes.
    tg_term: usize,
    tg_down: usize,
    tg_hand: usize,
    profile: Option<Profile>,
}

/// GPU seconds per kernel while profiling (`set_profile`): each kernel kind in a command buffer of its own.
#[derive(Clone, Copy, Debug, Default)]
pub struct Profile {
    pub rm: f64,
    pub down: f64,
    pub term: f64,
    pub up: f64,
    pub dispatches: u64,
}

impl GpuMultiway {
    /// Whether this machine has a Metal device.
    pub fn available() -> bool {
        MTLCreateSystemDefaultDevice().is_some()
    }

    /// Flatten `game` onto the GPU from its current regrets, strategy sums and iteration count.
    pub fn new(game: &Game) -> Result<GpuMultiway, String> {
        let df = std::env::var("THETA_GPU3_DF").map_or(1, |v| v.parse().unwrap_or(1));
        Self::with_options(game, df)
    }

    /// `new` with the terminal kernel's sums in double-float (`df`, the default; `THETA_GPU3_DF=0` turns it off in
    /// `new`) or in compensated f32.
    pub fn with_options(game: &Game, df: u32) -> Result<GpuMultiway, String> {
        let mut p = plan::build(game)?;
        p.df = df > 0;
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let lib = compile_df(&dev, df, SHADER, "3-way")?;
        let pipe = |name: &str| -> Result<Pipeline, String> {
            let f = lib.newFunctionWithName(&NSString::from_str(name)).ok_or(format!("no kernel {name}"))?;
            dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline {name}: {}", e.localizedDescription()))
        };
        let per_slot = ((p.term_table_floats() + p.total_floats()) * 4).max(1);
        let terms = p.term.iter().map(|&(a, b)| b - a).max().unwrap_or(1).max(1) as usize;
        let slots = (SCRATCH_BYTES / per_slot).clamp(1, terms.max(1)).min(65535) as u32;
        let need = p.bytes(slots as usize);
        let limit = dev.recommendedMaxWorkingSetSize() as u64;
        if need > limit / 2 {
            return Err(format!(
                "the 3-way GPU solve needs {} MB of GPU memory, over half the GPU's working set ({} MB)",
                need >> 20,
                limit >> 20
            ));
        }
        let mut regrets = zeros(&dev, p.state_len as usize * 4)?;
        let mut ssum = zeros(&dev, if p.sums { p.state_len as usize * 4 } else { 4 })?;
        {
            // SAFETY: new buffers of ours of `state_len` floats (the sums: `state_len` with sums, else one), used by no
            // command yet; these two views are the only references to them until the block ends.
            let r: &mut [f32] = unsafe { slice(&mut regrets, p.state_len as usize) };
            let sl = if p.sums { p.state_len as usize } else { 0 };
            // SAFETY: as above.
            let s: &mut [f32] = unsafe { slice(&mut ssum, sl) };
            plan::gather_state(game, &p, r, s);
        }
        let mut reach = zeros(&dev, p.reach_len as usize * 4)?;
        let mut nz = zeros(&dev, p.nodes as usize * 3 * 4)?;
        {
            // SAFETY: new buffers of ours (`reach_len` floats, `nodes * 3` u32), used by no command yet; the only views.
            let r: &mut [f32] = unsafe { slice(&mut reach, p.reach_len as usize) };
            for q in 0..3 {
                let o = p.rr[q] as usize;
                r[o..o + p.init[q].len()].copy_from_slice(&p.init[q]);
            }
            // SAFETY: as above.
            let z: &mut [u32] = unsafe { slice(&mut nz, p.nodes as usize * 3) };
            z[..3].copy_from_slice(&p.root_nz());
        }
        let ctx_words: Vec<u32> = p.ctxs.iter().flat_map(|c| [c.goff, c.ng, c.hgoff, c.segoff]).collect();
        let b = Bufs {
            kind: buffer(&dev, &p.kind)?,
            player: buffer(&dev, &p.player)?,
            par: buffer(&dev, &p.par)?,
            edge: buffer(&dev, &p.edge)?,
            fc: buffer(&dev, &p.fc)?,
            nch: buffer(&dev, &p.nch)?,
            soff: buffer(&dev, &p.soff)?,
            rr: buffer(&dev, &p.rr)?,
            nz,
            nzi: buffer(&dev, &p.nzi)?,
            vs: buffer(&dev, &p.vs)?,
            cf: buffer(&dev, &p.cf)?,
            ioff: buffer(&dev, &p.ioff)?,
            iso: buffer(&dev, &p.iso)?,
            perm: buffer(&dev, &p.perm)?,
            list: buffer(&dev, &p.list)?,
            tpay: buffer(&dev, &p.tpay)?,
            tctx: buffer(&dev, &p.tctx)?,
            utab: buffer(&dev, &p.utab)?,
            ctxs: buffer(&dev, &ctx_words)?,
            gstr: buffer(&dev, &p.gstr)?,
            hg: buffer(&dev, &p.hg)?,
            seg: buffer(&dev, &p.seg)?,
            sego: buffer(&dev, &p.sego)?,
            rank: buffer(&dev, &p.rank)?,
            rofs: buffer(&dev, &p.rofs)?,
            cstr: buffer(&dev, &p.cstr)?,
            hcombo: buffer(&dev, &p.hcombo)?,
            cidx: buffer(&dev, &p.cidx)?,
            cc: buffer(&dev, &p.cc)?,
            tab: zeros(&dev, (slots as usize * p.term_table_floats() * 4).max(4))?,
            atab: zeros(&dev, (slots as usize * p.total_floats() * 4).max(4))?,
            reach,
            val: zeros(&dev, p.value_len as usize * 4)?,
            regrets,
            ssum,
            strat: zeros(&dev, p.state_len as usize * 4)?,
        };
        Ok(GpuMultiway {
            queue: dev.newCommandQueue().ok_or("no Metal command queue")?,
            rm: pipe("rm")?,
            avg: pipe("avg")?,
            down: pipe("down")?,
            term: pipe("term")?,
            term3: pipe("term3")?,
            up: pipe("up")?,
            b,
            state: PassState::new(game.iterations),
            plan: p,
            slots,
            tg_term: 64,
            tg_down: 128,
            tg_hand: 64,
            profile: None,
        })
    }

    /// The host plan (tables and lists).
    pub fn plan(&self) -> &Plan3 {
        &self.plan
    }

    /// Bytes of GPU buffers (shared memory).
    pub fn bytes(&self) -> u64 {
        self.plan.bytes(self.slots as usize)
    }

    /// Terminal tables in flight (terminals per dispatch at most).
    pub fn slots(&self) -> u32 {
        self.slots
    }

    pub fn iteration(&self) -> u32 {
        self.state.iteration
    }

    /// Threads per threadgroup of the terminal, reach and per-hand kernels (tuning; 128, 128, 64).
    pub fn set_threadgroups(&mut self, term: usize, down: usize, hand: usize) {
        self.tg_term = term.clamp(32, 1024);
        self.tg_down = down.clamp(32, 1024);
        self.tg_hand = hand.clamp(1, 1024);
    }

    /// Time each kernel kind on the GPU (slower: a command buffer per dispatch); `profile` reads the sums.
    pub fn set_profile(&mut self, on: bool) {
        self.profile = on.then(Profile::default);
    }

    pub fn profile(&self) -> Option<Profile> {
        self.profile
    }

    fn run(&mut self, f: impl FnOnce(&Plan3, &mut dyn Dispatch, &mut PassState)) {
        let cb = self.queue.commandBuffer().expect("Metal command buffer");
        let enc = cb.computeCommandEncoder().expect("Metal encoder");
        let mut e = Enc {
            b: &self.b,
            queue: &self.queue,
            cb,
            enc,
            slots: self.slots,
            pipes: [&self.rm, &self.avg, &self.down, &self.term, &self.up, &self.term3],
            tg: [self.tg_term, self.tg_down, self.tg_hand],
            profile: self.profile.as_mut(),
        };
        f(&self.plan, &mut e, &mut self.state);
        e.finish();
    }

    /// `count` iterations (each: three traverser passes, as the CPU's `Game::iterate`).
    pub fn iterate(&mut self, count: u32) {
        for _ in 0..count {
            self.run(|p, d, s| plan::iterate(p, d, s));
        }
    }

    /// Each player's EV under the average strategies and best-response gain against the others' (the CPU's
    /// `exploitability`, from the GPU's f32 values; `norm[p]` = `Game::norm(p)`).
    pub fn exploitability(&mut self, game: &Game, norm: &[Vec<f64>]) -> (Vec<f64>, Vec<f64>) {
        let ev = self.mode_values(1);
        let br = self.mode_values(2);
        let ev: Vec<f64> = (0..3).map(|p| plan::per_deal(game, &norm[p], p, &ev[p])).collect();
        let br: Vec<f64> = (0..3).map(|p| plan::per_deal(game, &norm[p], p, &br[p])).collect();
        let gain = br.iter().zip(&ev).map(|(b, e)| b - e).collect();
        (ev, gain)
    }

    /// The root value rows of every traverser under `mode` (1 average strategy, 2 best response).
    fn mode_values(&mut self, mode: u32) -> [Vec<f32>; 3] {
        let mut out: [Vec<f32>; 3] = Default::default();
        let vs0 = self.plan.vs[0] as usize;
        // The average strategy, then each traverser's pass in its own command buffer (the root row read after it).
        for trav in 0..3u32 {
            self.run(|p, d, s| plan::values_one(p, d, s, mode, trav));
            let n = self.plan.n[trav as usize] as usize;
            // SAFETY: the command buffer that wrote the value buffer completed (`run` waits); this view of our own
            // buffer is the only one and ends here; `vs[0] + n <= value_len` by the plan's layout.
            let v: &mut [f32] = unsafe { slice(&mut self.b.val, vs0 + n) };
            out[trav as usize] = v[vs0..vs0 + n].to_vec();
        }
        out
    }

    /// One terminal's values for traverser `trav` under the given reaches (tests and kernel timing): the terminal at
    /// `list[at]` (an entry of a `term` range of the plan) gets the three rows, then the terminal kernel runs on it
    /// alone. Overwrites the reach rows the terminal shares with its ancestors (call `iterate` only on a new solver).
    pub fn eval_terminal(&mut self, at: u32, trav: u32, reach: [&[f32]; 3]) -> Vec<f32> {
        let v = self.plan.list[at as usize] as usize;
        assert!(self.plan.kind[v] == plan::TERM, "list entry {at} is not a terminal");
        {
            let len = self.plan.reach_len as usize;
            // SAFETY: no command buffer of ours runs (each `run` waits); this view of our own reach buffer (`reach_len`
            // floats) is the only one and ends with the block; rows `rr + n[q] <= reach_len` by the plan's layout.
            let r: &mut [f32] = unsafe { slice(&mut self.b.reach, len) };
            for q in 0..3 {
                let o = self.plan.rr[v * 3 + q] as usize;
                r[o..o + reach[q].len()].copy_from_slice(reach[q]);
            }
            let nodes = self.plan.nodes as usize * 3;
            // SAFETY: as above, our own `nz` buffer of `nodes * 3` u32.
            let z: &mut [u32] = unsafe { slice(&mut self.b.nz, nodes) };
            for q in 0..3 {
                z[self.plan.nzi[v * 3 + q] as usize] = reach[q].iter().any(|&x| x != 0.0) as u32;
            }
        }
        let base = Params { lo: at, count: 1, ..self.plan.params(trav) };
        let full = self.plan.term.iter().zip(&self.plan.term3).any(|(r, &m)| m <= at && at < r.1);
        self.run(|_, d, _| if full { d.term3(&base) } else { d.term(&base) });
        let n = self.plan.n[trav as usize] as usize;
        let o = self.plan.vs[v] as usize;
        // SAFETY: the command buffer completed (`run` waits); the only view of our own value buffer, ending here;
        // `vs[v] + n <= value_len` by the plan's layout.
        let val: &mut [f32] = unsafe { slice(&mut self.b.val, o + n) };
        val[o..o + n].to_vec()
    }

    /// Copy the GPU's regrets, strategy sums and iteration count back into `game` (the game it was built from).
    pub fn write_back(&mut self, game: &mut Game) {
        let len = self.plan.state_len as usize;
        let sl = if self.plan.sums { len } else { 0 };
        // SAFETY: every command buffer of ours completed (`run` waits); these views of our own two buffers are the only
        // ones and end with this function; lengths within the buffers (`state_len` floats each, sums: 0 without).
        let r: &mut [f32] = unsafe { slice(&mut self.b.regrets, len) };
        // SAFETY: as above.
        let s: &mut [f32] = unsafe { slice(&mut self.b.ssum, sl) };
        plan::scatter_state(game, &self.plan, r, s);
        game.iterations = self.state.iteration;
    }
}

/// One command buffer's encoder, dispatching the plan's passes.
struct Enc<'a> {
    b: &'a Bufs,
    queue: &'a Retained<ProtocolObject<dyn MTLCommandQueue>>,
    cb: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
    enc: Retained<ProtocolObject<dyn MTLComputeCommandEncoder>>,
    slots: u32,
    pipes: [&'a Pipeline; 6],
    tg: [usize; 3],
    profile: Option<&'a mut Profile>,
}

impl Enc<'_> {
    fn bind(&self, pipe: usize, p: &Params, bufs: &[&Buffer]) {
        self.enc.setComputePipelineState(self.pipes[pipe]);
        // SAFETY: copies `size_of::<Params>()` bytes of the live `p` into the command (setBytes copies at once);
        // `Params` is `repr(C)` plain 32-bit numbers, as the shader's `P` declares them.
        unsafe { self.enc.setBytes_length_atIndex(NonNull::from(p).cast::<c_void>(), std::mem::size_of::<Params>(), 0) };
        for (i, b) in bufs.iter().enumerate() {
            // SAFETY: binds a live buffer of ours at offset 0 to slot i + 1, as the kernel declares its arguments; the
            // kernels read and write within the lengths the plan gave the buffers.
            unsafe { self.enc.setBuffer_offset_atIndex(Some(*b), 0, i + 1) };
        }
    }

    /// The profiled kind's command buffer ends here (profiling only).
    fn cut(&mut self, kind: usize) {
        let Some(prof) = self.profile.as_deref_mut() else { return };
        self.enc.endEncoding();
        self.cb.commit();
        self.cb.waitUntilCompleted();
        // SAFETY: `GPUStartTime` / `GPUEndTime` are `CFTimeInterval` (f64) properties without arguments of a live command
        // buffer of ours, read after it completed (objc2-metal declares them only behind a feature).
        let a: f64 = unsafe { objc2::msg_send![&*self.cb, GPUStartTime] };
        // SAFETY: as above.
        let z: f64 = unsafe { objc2::msg_send![&*self.cb, GPUEndTime] };
        let t = z - a;
        match kind {
            0 => prof.rm += t,
            1 => prof.down += t,
            2 => prof.term += t,
            _ => prof.up += t,
        }
        prof.dispatches += 1;
        self.cb = self.queue.commandBuffer().expect("Metal command buffer");
        self.enc = self.cb.computeCommandEncoder().expect("Metal encoder");
    }

    fn grid(&self, x: u32, y: u32, tgx: usize) {
        self.enc.dispatchThreads_threadsPerThreadgroup(
            MTLSize { width: x as usize, height: y as usize, depth: 1 },
            MTLSize { width: tgx.min(x as usize).max(1), height: 1, depth: 1 },
        );
    }

    fn groups(&self, count: u32, tg: usize) {
        self.enc.dispatchThreadgroups_threadsPerThreadgroup(
            MTLSize { width: count as usize, height: 1, depth: 1 },
            MTLSize { width: tg, height: 1, depth: 1 },
        );
    }

    fn terminals(&mut self, pipe: usize, p: &Params) {
        let b = self.b;
        self.bind(
            pipe,
            p,
            &[
                &b.list, &b.tpay, &b.tctx, &b.rr, &b.nz, &b.reach, &b.val, &b.vs, &b.utab, &b.ctxs, &b.gstr, &b.hg, &b.seg, &b.sego,
                &b.cstr, &b.hcombo, &b.cidx, &b.cc, &b.tab, &b.atab, &b.nzi, &b.rank, &b.rofs,
            ],
        );
        self.groups(p.count, self.tg[0]);
        self.cut(2);
    }

    fn finish(self) {
        self.enc.endEncoding();
        self.cb.commit();
        self.cb.waitUntilCompleted();
    }
}

impl Dispatch for Enc<'_> {
    fn slots(&self) -> u32 {
        self.slots
    }

    fn rm(&mut self, p: &Params) {
        let b = self.b;
        self.bind(0, p, &[&b.list, &b.player, &b.nch, &b.soff, &b.regrets, &b.strat]);
        self.grid(p.maxn, p.count, self.tg[2]);
        self.cut(0);
    }

    fn avg(&mut self, p: &Params) {
        let b = self.b;
        self.bind(1, p, &[&b.list, &b.player, &b.nch, &b.soff, &b.regrets, &b.strat, &b.ssum]);
        self.grid(p.maxn, p.count, self.tg[2]);
        self.cut(0);
    }

    fn down(&mut self, p: &Params) {
        let b = self.b;
        self.bind(2, p, &[&b.list, &b.kind, &b.par, &b.edge, &b.player, &b.soff, &b.rr, &b.nz, &b.strat, &b.reach, &b.hcombo, &b.cc]);
        self.groups(p.count, self.tg[1]);
        self.cut(1);
    }

    fn term(&mut self, p: &Params) {
        self.terminals(3, p);
    }

    fn term3(&mut self, p: &Params) {
        self.terminals(5, p);
    }

    fn up(&mut self, p: &Params) {
        let b = self.b;
        self.bind(
            4,
            p,
            &[
                &b.list, &b.kind, &b.player, &b.fc, &b.nch, &b.soff, &b.rr, &b.nz, &b.strat, &b.regrets, &b.ssum, &b.reach, &b.val,
                &b.vs, &b.edge, &b.cf, &b.ioff, &b.iso, &b.perm, &b.hcombo, &b.cc, &b.nzi,
            ],
        );
        let n = [p.n0, p.n1, p.n2][p.trav as usize];
        self.grid(n, p.count, self.tg[2]);
        self.cut(3);
    }
}

type Device = Retained<ProtocolObject<dyn MTLDevice>>;
type Library = Retained<ProtocolObject<dyn MTLLibrary>>;

/// Compile `src` with the double-float header in front (`#define DF {df}`), fast math off: math mode safe (IEEE
/// rounding, which the TwoSum / FMA error terms and the compensated sums need; the same as `MTLMathModeSafe`, without
/// its macOS 15 requirement).
fn compile_df(dev: &Device, df: u32, src: &str, what: &str) -> Result<Library, String> {
    let opts = MTLCompileOptions::new();
    #[allow(deprecated)]
    opts.setFastMathEnabled(false);
    dev.newLibraryWithSource_options_error(&NSString::from_str(&format!("#define DF {df}\n{DF_HEADER}\n{src}")), Some(&opts))
        .map_err(|e| format!("Metal shader ({what}): {}", e.localizedDescription()))
}

/// The double-float canary: sums `xs` in one GPU thread with the header's `Acc` (DF 1), returning (hi, lo).
#[cfg(test)]
pub(crate) fn df_canary(xs: &[f32]) -> Result<(f32, f32), String> {
    let r = df_kernel("Acc a = acc0(); for (uint i = 0; i < n; i++) add(a, x[i]); R r = sum(a); out[0] = r.hi; out[1] = r.lo;", xs, 2)?;
    Ok((r[0], r[1]))
}

/// The header's products (DF 1) of each (a.hi, a.lo, b.hi, b.lo) of `xs`: (hi, lo) of `a * b`, then of `mulf(a, b.hi)`.
#[cfg(test)]
pub(crate) fn df_products(xs: &[f32]) -> Result<Vec<f32>, String> {
    let body = "for (uint i = 0; i < n; i += 4) { R a = R{x[i], x[i + 1]}, b = R{x[i + 2], x[i + 3]}; R p = a * b, m = mulf(a, b.hi); \
        out[i] = p.hi; out[i + 1] = p.lo; out[i + 2] = m.hi; out[i + 3] = m.lo; }";
    df_kernel(body, xs, xs.len())
}

/// `body` (reads `x[0 .. n]`, writes `out[0 .. outs]`) in one GPU thread over the double-float header.
#[cfg(test)]
fn df_kernel(body: &str, xs: &[f32], outs: usize) -> Result<Vec<f32>, String> {
    let src = format!("kernel void canary(device const float *x [[buffer(0)]], device float *out [[buffer(1)]], constant uint &n [[buffer(2)]]) {{ {body} }}");
    let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
    let lib = compile_df(&dev, 1, &src, "df canary")?;
    let f = lib.newFunctionWithName(&NSString::from_str("canary")).ok_or("no kernel canary")?;
    let pipe: Pipeline = dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline: {}", e.localizedDescription()))?;
    let x = buffer(&dev, xs)?;
    let mut out = zeros(&dev, outs * 4)?;
    let n = buffer(&dev, &[xs.len() as u32])?;
    let queue = dev.newCommandQueue().ok_or("no Metal command queue")?;
    let cb = queue.commandBuffer().ok_or("no Metal command buffer")?;
    let enc = cb.computeCommandEncoder().ok_or("no Metal encoder")?;
    enc.setComputePipelineState(&pipe);
    // SAFETY: three live buffers of ours bound at the indices the kernel declares; it reads `n` floats of `x` (its
    // length) and writes `outs` of `out` (its length).
    unsafe {
        enc.setBuffer_offset_atIndex(Some(&x), 0, 0);
    }
    // SAFETY: as above.
    unsafe {
        enc.setBuffer_offset_atIndex(Some(&out), 0, 1);
    }
    // SAFETY: as above.
    unsafe {
        enc.setBuffer_offset_atIndex(Some(&n), 0, 2);
    }
    enc.dispatchThreads_threadsPerThreadgroup(MTLSize { width: 1, height: 1, depth: 1 }, MTLSize { width: 1, height: 1, depth: 1 });
    enc.endEncoding();
    cb.commit();
    cb.waitUntilCompleted();
    // SAFETY: the command buffer completed; the only view of our own buffer of `outs` floats, ending here.
    let r: &mut [f32] = unsafe { slice(&mut out, outs) };
    Ok(r.to_vec())
}

impl plan::Solver3 for GpuMultiway {
    fn iteration(&self) -> u32 {
        GpuMultiway::iteration(self)
    }
    fn iterate(&mut self, count: u32) -> Result<(), String> {
        GpuMultiway::iterate(self, count);
        Ok(())
    }
    fn exploitability(&mut self, game: &Game, norm: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String> {
        Ok(GpuMultiway::exploitability(self, game, norm))
    }
    fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
        GpuMultiway::write_back(self, game);
        Ok(())
    }
}

/// [`plan::solve_to`] on Metal: refused games return the reason.
pub fn solve_to(game: &mut Game, iterations: u32) -> Result<(), String> {
    let mut g = GpuMultiway::new(game)?;
    plan::solve_to(&mut g, game, iterations)
}

/// [`plan::run`] on Metal.
pub fn run(
    game: &mut Game,
    plan: &crate::multiway::run::Plan,
    cpu_final: bool,
    on_check: &mut dyn FnMut(&crate::multiway::run::Check),
) -> Result<crate::multiway::run::Outcome, String> {
    if !plan.unlock_at.is_empty() {
        return Err("timed unlocks run on the CPU".into());
    }
    let mut g = GpuMultiway::new(game)?;
    plan::run(&mut g, game, plan, cpu_final, on_check)
}
