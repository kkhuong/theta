//! **One of two kernels.** The 3-way kernels in native Metal (`gpu_multiway.metal`); their twin is `gpu_multiway_cubecl.rs`. A change to one is made in the other too, or refused
//! there with the reason; a rule both need goes into `gpu_multiway_plan.rs`, which both use, wherever it can. The reference is the CPU engine
//! (`multiway`; for suit twins `ActionNode::tie`). `gpu_multiway_check` runs the same spots on both.
//!
//! 3-player postflop DCFR on Metal (feature `gpu`, macOS): the host plan of `gpu_multiway_plan` uploaded into shared
//! buffers and the kernels of `gpu_multiway.metal` dispatched in the plan's pass order (`gpu_multiway_plan::iterate`,
//! `values`). Any payoff: chip EV (side pots, rake), ICM, bounties, FGS (`pairs`; results/3way_icm_gpu_2026-12-24). Any
//! menu, suit isomorphism, f32 and 16-bit games (16-bit rows are decoded in
//! and re-encoded on `write_back`; the GPU keeps f32), nodelocks (`gpu_multiway_plan::locks`), DCFR with sums or the
//! low-memory last iterate. The rest
//! (predictive CFR, 2 or 4 players) solves on the CPU, with the reason
//! (`gpu_multiway_plan::unsupported`). Design: docs/design/gpu_multiway_2026-12-21.md; measurements:
//! results/gpu_3way_2026-12-21/README.md.
//!
//! f32 throughout (Metal has no f64): the terminal sums the CPU keeps in f64 are compensated f32 sums here, so results
//! agree with the CPU to float noise (tests: every terminal against `Terminal::eval`, solves against the CPU's), and a
//! run gives the same bits every time (no atomics on floats; every sum in a fixed order).
//!
//! No `unsafe` here: buffers and command passes are `gpu`'s safe layer (`Shared`, `Pass`), which borrows a buffer for as
//! long as the GPU may use it. The reference is the CPU engine (`multiway::Game::iterate`, `exploitability`), which the
//! differential tests compare with.
#![forbid(unsafe_code)]

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{MTLCommandQueue, MTLCompileOptions, MTLCreateSystemDefaultDevice, MTLDevice, MTLLibrary};

use crate::gpu::{Bind, Pass, Pipeline, Shared};
use crate::gpu_multiway_plan::{self as plan, Dispatch, Params, PassState, Plan3};
use crate::multiway::solver::Game;

const SHADER: &str = include_str!("gpu_multiway.metal");
/// The double-float header, prepended to `SHADER`.
pub(crate) const DF_HEADER: &str = include_str!("gpu_df.metal");

/// Terminal tables in flight are capped at this many bytes (`slots`).
const SCRATCH_BYTES: usize = 256 << 20;

struct Bufs {
    kind: Shared<u32>,
    player: Shared<u32>,
    par: Shared<u32>,
    edge: Shared<u32>,
    fc: Shared<u32>,
    nch: Shared<u32>,
    soff: Shared<u32>,
    rr: Shared<u32>,
    nz: Shared<u32>,
    nzi: Shared<u32>,
    vs: Shared<u32>,
    cf: Shared<f32>,
    ioff: Shared<u32>,
    iso: Shared<u32>,
    perm: Shared<u32>,
    list: Shared<u32>,
    tpay: Shared<u32>,
    tctx: Shared<u32>,
    utab: Shared<f32>,
    /// The pair weights (`Plan3::ptab`).
    ptab: Shared<f32>,
    ctxs: Shared<u32>,
    gstr: Shared<u16>,
    hg: Shared<u16>,
    seg: Shared<u32>,
    sego: Shared<u32>,
    cstr: Shared<u16>,
    hcombo: Shared<u16>,
    cidx: Shared<u16>,
    cc: Shared<u16>,
    tab: Shared<f32>,
    atab: Shared<f32>,
    rank: Shared<u16>,
    rofs: Shared<u32>,
    /// Bunching: each terminal's block and the blocks (`Plan3::tbd`, `mq`; one unread element without it).
    tbd: Shared<u32>,
    mq: Shared<f32>,
    /// The nodelocks' entries (one unread element without) and `held`'s counter.
    locks: Shared<f32>,
    proof: Shared<u32>,
    reach: Shared<f32>,
    val: Shared<f32>,
    regrets: Shared<f32>,
    ssum: Shared<f32>,
    strat: Shared<f32>,
}

/// A 3-player game on the GPU.
pub struct GpuMultiway {
    queue: Retained<ProtocolObject<dyn MTLCommandQueue>>,
    rm: Pipeline,
    avg: Pipeline,
    down: Pipeline,
    term: Pipeline,
    term3: Pipeline,
    /// Compiled only for a game that has such payoffs.
    pairs: Option<Pipeline>,
    up: Pipeline,
    tie: Pipeline,
    hold: Pipeline,
    held: Pipeline,
    hold_best: Pipeline,
    b: Bufs,
    plan: Plan3,
    state: PassState,
    slots: u32,
    /// Tables of `pairs` in flight (they share `tab` with the terminals').
    pair_slots: u32,
    tab_floats: usize,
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
    /// `pairs` (0 for chip EV).
    pub pairs: f64,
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
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let p = plan::build_within(game, df > 0, SCRATCH_BYTES, dev.recommendedMaxWorkingSetSize() as u64)?;
        Self::from_plan(game, p)
    }

    /// `with_options` from a host plan already made (tests plant faults in it).
    pub(crate) fn from_plan(game: &Game, p: Plan3) -> Result<GpuMultiway, String> {
        let df = p.df as u32;
        let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let lib = compile_df(&dev, df, &format!("#define MARG {}\n{SHADER}", !p.mq.is_empty() as u32), "3-way")?;
        let pipe = |name: &str| -> Result<Pipeline, String> {
            let f = lib.newFunctionWithName(&NSString::from_str(name)).ok_or(format!("no kernel {name}"))?;
            dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline {name}: {}", e.localizedDescription()))
        };
        let plan::Room { slots, pair_slots, tab_floats, need } = p.room(SCRATCH_BYTES);
        let limit = dev.recommendedMaxWorkingSetSize() as u64;
        if need > limit / 2 {
            return Err(plan::too_large(need, limit));
        }
        plan::bounds::metal(&p, slots, pair_slots, tab_floats)?;
        let mut regrets = Shared::zeros(&dev, p.state_len as usize)?;
        // Without sums (the last iterate) the kernels still get a buffer to bind.
        let mut ssum = Shared::zeros(&dev, if p.sums { p.state_len as usize } else { 1 })?;
        plan::gather_state(game, &p, regrets.view(), if p.sums { ssum.view() } else { &mut [] });
        let mut reach = Shared::zeros(&dev, p.reach_len as usize)?;
        for q in 0..3 {
            let o = p.rr[q] as usize;
            reach.view()[o..o + p.init[q].len()].copy_from_slice(&p.init[q]);
        }
        let mut nz = Shared::zeros(&dev, p.nodes as usize * 3)?;
        nz.view()[..3].copy_from_slice(&p.root_nz());
        let ctx_words: Vec<u32> = p.ctxs.iter().flat_map(|c| [c.goff, c.ng, c.hgoff, c.segoff]).collect();
        let b = Bufs {
            kind: Shared::new(&dev, &p.kind)?,
            player: Shared::new(&dev, &p.player)?,
            par: Shared::new(&dev, &p.par)?,
            edge: Shared::new(&dev, &p.edge)?,
            fc: Shared::new(&dev, &p.fc)?,
            nch: Shared::new(&dev, &p.nch)?,
            soff: Shared::new(&dev, &p.soff)?,
            rr: Shared::new(&dev, &p.rr)?,
            nz,
            nzi: Shared::new(&dev, &p.nzi)?,
            vs: Shared::new(&dev, &p.vs)?,
            cf: Shared::new(&dev, &p.cf)?,
            ioff: Shared::new(&dev, &p.ioff)?,
            iso: Shared::new(&dev, &p.iso)?,
            perm: Shared::new(&dev, &p.perm)?,
            list: Shared::new(&dev, &p.list)?,
            tpay: Shared::new(&dev, &p.tpay)?,
            tctx: Shared::new(&dev, &p.tctx)?,
            utab: Shared::new(&dev, &p.utab)?,
            ptab: Shared::new(&dev, &p.ptab)?,
            ctxs: Shared::new(&dev, &ctx_words)?,
            gstr: Shared::new(&dev, &p.gstr)?,
            hg: Shared::new(&dev, &p.hg)?,
            seg: Shared::new(&dev, &p.seg)?,
            sego: Shared::new(&dev, &p.sego)?,
            rank: Shared::new(&dev, &p.rank)?,
            rofs: Shared::new(&dev, &p.rofs)?,
            tbd: Shared::new(&dev, if p.mq.is_empty() { &[0] } else { &p.tbd })?,
            mq: Shared::new(&dev, if p.mq.is_empty() { &[0.0] } else { &p.mq })?,
            locks: Shared::new(&dev, if p.locks.is_empty() { &[0.0] } else { &p.locks.table })?,
            proof: Shared::zeros(&dev, 1)?,
            cstr: Shared::new(&dev, &p.cstr)?,
            hcombo: Shared::new(&dev, &p.hcombo)?,
            cidx: Shared::new(&dev, &p.cidx)?,
            cc: Shared::new(&dev, &p.cc)?,
            tab: Shared::zeros(&dev, tab_floats)?,
            atab: Shared::zeros(&dev, (slots as usize * p.total_floats()).max(1))?,
            reach,
            val: Shared::zeros(&dev, p.value_len as usize)?,
            regrets,
            ssum,
            strat: Shared::zeros(&dev, p.state_len as usize)?,
        };
        Ok(GpuMultiway {
            queue: dev.newCommandQueue().ok_or("no Metal command queue")?,
            rm: pipe("rm")?,
            avg: pipe("avg")?,
            down: pipe("down")?,
            term: pipe("term")?,
            term3: pipe("term3")?,
            pairs: if pair_slots > 0 { Some(pipe("pairs")?) } else { None },
            up: pipe("up")?,
            tie: pipe("tie")?,
            hold: pipe("hold")?,
            held: pipe("held")?,
            hold_best: pipe("hold_best")?,
            b,
            state: PassState::new(game.iterations),
            plan: p,
            slots,
            pair_slots,
            tab_floats,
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
        let table = self.slots as usize * self.plan.term_table_floats();
        // (`pairs` shares the terminals' tables; what it needs past them.)
        self.plan.bytes(self.slots as usize) + 4 * self.tab_floats.saturating_sub(table) as u64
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

    /// One command buffer of passes (`f`), waited for. `last`: the traverser whose root values the passes end by
    /// writing (`None`: not checked). Those values are marked unwritten first and checked after (`gpu_fault`): a command
    /// that was skipped or broke is an error even when the device reports nothing, as are the device's own errors.
    fn run(&mut self, last: Option<u32>, f: impl FnOnce(&Plan3, &mut dyn Dispatch, &mut PassState)) -> Result<(), String> {
        let root = last.map(|t| {
            let at = self.plan.vs[0] as usize;
            at..at + self.plan.n[t as usize] as usize
        });
        if let Some(r) = root.clone() {
            self.b.val.view()[r].fill(crate::gpu_fault::UNWRITTEN);
        }
        self.b.proof.view()[0] = 0;
        let expected;
        {
            let mut e = Enc {
                b: &self.b,
                pass: Pass::new(&self.queue)?,
                failed: None,
                expected: 0,
                locks: &self.plan.locks,
                slots: self.slots,
                pair_slots: self.pair_slots,
                pipes: [&self.rm, &self.avg, &self.down, &self.term, &self.up, &self.term3, &self.tie, &self.hold, &self.held, &self.hold_best],
                pairs: self.pairs.as_ref(),
                tg: [self.tg_term, self.tg_down, self.tg_hand],
                profile: self.profile.as_mut(),
            };
            f(&self.plan, &mut e, &mut self.state);
            let Enc { pass, failed, expected: n, .. } = e;
            if let Some(why) = failed {
                return Err(why);
            }
            pass.finish()?;
            expected = n;
        }
        plan::locks::proven(expected, self.b.proof.view()[0])?;
        match root {
            Some(r) => crate::gpu_fault::written(&self.b.val.view()[r], "the root's values"),
            None => Ok(()),
        }
    }

    /// `count` iterations (each: three traverser passes, as the CPU's `Game::iterate`). After an error the state is
    /// not to be used (part of an iteration may have run).
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
        for _ in 0..count {
            // The passes end with the last traverser's `up` at the root.
            self.run(Some(2), |p, d, s| plan::iterate(p, d, s))?;
        }
        Ok(())
    }

    /// Each player's EV under the average strategies and best-response gain against the others' (the CPU's
    /// `exploitability`, from the GPU's f32 values; `norm[p]` = `Game::norm(p)`).
    pub fn exploitability(&mut self, game: &Game, norm: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String> {
        let ev = self.mode_values(1)?;
        let br = self.mode_values(2)?;
        let ev: Vec<f64> = (0..3).map(|p| plan::per_deal(game, &norm[p], p, &ev[p])).collect();
        let br: Vec<f64> = (0..3).map(|p| plan::per_deal(game, &norm[p], p, &br[p])).collect();
        let gain = br.iter().zip(&ev).map(|(b, e)| b - e).collect();
        Ok((game.reported(ev), gain))
    }

    /// The root value rows (net, `Ctx::add_back`) of every traverser under `mode` (1 average strategy, 2 best response).
    fn mode_values(&mut self, mode: u32) -> Result<[Vec<f32>; 3], String> {
        let mut out: [Vec<f32>; 3] = Default::default();
        let vs0 = self.plan.vs[0] as usize;
        // The average strategy, then each traverser's pass in its own command buffer (the root row read after it).
        for trav in 0..3u32 {
            self.run(Some(trav), |p, d, s| plan::values_one(p, d, s, mode, trav))?;
            let n = self.plan.n[trav as usize] as usize;
            out[trav as usize] = self.b.val.view()[vs0..vs0 + n].to_vec();
        }
        Ok(out)
    }

    /// One terminal's values for traverser `trav` under the given reaches (tests and kernel timing): the terminal at
    /// `list[at]` (an entry of a `term` range of the plan) gets the three rows, then the terminal kernel runs on it
    /// alone. Overwrites the reach rows the terminal shares with its ancestors (call `iterate` only on a new solver).
    pub fn eval_terminal(&mut self, at: u32, trav: u32, reach: [&[f32]; 3]) -> Vec<f32> {
        let v = self.plan.list[at as usize] as usize;
        assert!(self.plan.kind[v] == plan::TERM, "list entry {at} is not a terminal");
        for (q, row) in reach.iter().enumerate() {
            let o = self.plan.rr[v * 3 + q] as usize;
            self.b.reach.view()[o..o + row.len()].copy_from_slice(row);
            self.b.nz.view()[self.plan.nzi[v * 3 + q] as usize] = row.iter().any(|&x| x != 0.0) as u32;
        }
        let base = Params { lo: at, count: 1, ..self.plan.params(trav) };
        let full = self.plan.term.iter().zip(&self.plan.term3).any(|(r, &m)| m <= at && at < r.1);
        let pair = self.plan.pair_entry(v as u32, trav);
        self.run(None, |_, d, _| {
            if full { d.term3(&base) } else { d.term(&base) }
            if let Some(lo) = pair {
                d.pairs(&Params { lo, ..base });
            }
        })
        .expect("the terminal kernel");
        let n = self.plan.n[trav as usize] as usize;
        let o = self.plan.vs[v] as usize;
        self.b.val.view()[o..o + n].to_vec()
    }

    /// Take `game`'s nodelocks again (`plan::Solver3::relock`): the next iteration matches every decision.
    pub fn relock(&mut self, game: &Game) -> Result<(), String> {
        self.plan.locks = plan::locks_again(game, &self.plan)?;
        if !self.plan.locks.is_empty() {
            self.b.locks.view().copy_from_slice(&self.plan.locks.table);
        }
        self.state.changed = 3;
        Ok(())
    }

    /// Copy the GPU's regrets, strategy sums and iteration count back into `game` (the game it was built from).
    pub fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
        crate::gpu_fault::copy_back()?;
        let sums: &mut [f32] = if self.plan.sums { self.b.ssum.view() } else { &mut [] };
        plan::scatter_state(game, &self.plan, self.b.regrets.view(), sums);
        game.iterations = self.state.iteration;
        Ok(())
    }
}

/// One command buffer's encoder, dispatching the plan's passes.
struct Enc<'a> {
    b: &'a Bufs,
    pass: Pass<'a>,
    /// The first error (a profiled cut that failed): later dispatches are skipped and `run` returns it.
    failed: Option<String>,
    /// What the nodelocks' counter must read (`locks::expected`).
    expected: u32,
    locks: &'a plan::locks::Locks,
    slots: u32,
    pair_slots: u32,
    pipes: [&'a Pipeline; 10],
    pairs: Option<&'a Pipeline>,
    tg: [usize; 3],
    profile: Option<&'a mut Profile>,
}

impl<'a> Enc<'a> {
    /// Binds `pipe`; false after an error (nothing more is dispatched).
    fn bind(&mut self, pipe: usize, p: &Params, bufs: &[&'a dyn Bind]) -> bool {
        if self.failed.is_some() {
            return false;
        }
        self.pass.bind(self.pipes[pipe], &p.words(), bufs);
        true
    }

    /// The profiled kind's command buffer ends here (profiling only).
    fn cut(&mut self, kind: usize) {
        let Some(prof) = self.profile.as_deref_mut() else { return };
        let t = match self.pass.cut() {
            Ok(t) => t,
            Err(e) => {
                self.failed = Some(e);
                return;
            }
        };
        match kind {
            0 => prof.rm += t,
            1 => prof.down += t,
            2 => prof.term += t,
            4 => prof.pairs += t,
            _ => prof.up += t,
        }
        prof.dispatches += 1;
    }

    fn grid(&self, x: u32, y: u32, tgx: usize) {
        self.pass.threads(x as usize, y as usize, tgx);
    }

    fn groups(&self, count: u32, tg: usize) {
        self.pass.groups(count as usize, tg);
    }

    fn terminals(&mut self, pipe: usize, p: &Params) {
        let b = self.b;
        if !self.bind(
            pipe,
            p,
            &[
                &b.list, &b.tpay, &b.tctx, &b.rr, &b.nz, &b.reach, &b.val, &b.vs, &b.utab, &b.ctxs, &b.gstr, &b.hg, &b.seg, &b.sego,
                &b.cstr, &b.hcombo, &b.cidx, &b.cc, &b.tab, &b.atab, &b.nzi, &b.rank, &b.rofs, &b.tbd, &b.mq,
            ],
        ) {
            return;
        }
        self.groups(p.count, self.tg[0]);
        self.cut(2);
    }
}

impl Dispatch for Enc<'_> {
    fn slots(&self) -> u32 {
        self.slots
    }

    fn rm(&mut self, p: &Params) {
        let b = self.b;
        if !self.bind(0, p, &[&b.list, &b.player, &b.nch, &b.soff, &b.regrets, &b.strat]) {
            return;
        }
        self.grid(p.maxn, p.count, self.tg[2]);
        self.cut(0);
    }

    fn avg(&mut self, p: &Params) {
        let b = self.b;
        if !self.bind(1, p, &[&b.list, &b.player, &b.nch, &b.soff, &b.regrets, &b.strat, &b.ssum]) {
            return;
        }
        self.grid(p.maxn, p.count, self.tg[2]);
        self.cut(0);
    }

    fn tie(&mut self, p: &Params) {
        let b = self.b;
        if !self.bind(6, p, &[&b.list, &b.tpay, &b.player, &b.nch, &b.soff, &b.perm, &b.strat]) {
            return;
        }
        self.grid(p.maxn, p.count, self.tg[2]);
        self.cut(0);
    }

    fn hold(&mut self, p: &Params) {
        let b = self.b;
        if !self.bind(7, p, &[&b.list, &b.tpay, &b.player, &b.nch, &b.soff, &b.locks, &b.strat]) {
            return;
        }
        self.grid(p.maxn, p.count, self.tg[2]);
        self.cut(0);
    }

    fn hold_best(&mut self, p: &Params) {
        let b = self.b;
        if !self.bind(9, p, &[&b.list, &b.tpay, &b.fc, &b.nch, &b.vs, &b.locks, &b.val, &b.nz, &b.nzi, &b.proof]) {
            return;
        }
        self.grid(p.maxn, p.count, self.tg[2]);
        self.cut(3);
    }

    fn held(&mut self, p: &Params) {
        let b = self.b;
        if !self.bind(8, p, &[&b.list, &b.tpay, &b.player, &b.nch, &b.soff, &b.locks, &b.strat, &b.proof]) {
            return;
        }
        self.expected = self.expected.wrapping_add(self.locks.expected(p));
        self.grid(p.count, 1, self.tg[2]);
        self.cut(0);
    }

    fn down(&mut self, p: &Params) {
        let b = self.b;
        if !self.bind(2, p, &[&b.list, &b.kind, &b.par, &b.edge, &b.player, &b.soff, &b.rr, &b.nz, &b.strat, &b.reach, &b.hcombo, &b.cc]) {
            return;
        }
        self.groups(p.count, self.tg[1]);
        self.cut(1);
    }

    fn term(&mut self, p: &Params) {
        self.terminals(3, p);
    }

    fn term3(&mut self, p: &Params) {
        self.terminals(5, p);
    }

    fn pair_slots(&self) -> u32 {
        self.pair_slots
    }

    fn pairs(&mut self, p: &Params) {
        let b = self.b;
        let Some(pipe) = self.pairs else {
            self.failed.get_or_insert("the pairs kernel was not compiled for this game".into());
            return;
        };
        if self.failed.is_some() {
            return;
        }
        self.pass.bind(
            pipe,
            &p.words(),
            &[
                &b.list, &b.tpay, &b.tctx, &b.rr, &b.nz, &b.reach, &b.val, &b.vs, &b.ptab, &b.ctxs, &b.hg, &b.seg, &b.sego, &b.cstr,
                &b.hcombo, &b.cidx, &b.cc, &b.tab, &b.nzi, &b.rank, &b.rofs, &b.tbd, &b.mq,
            ],
        );
        self.groups(p.count, self.tg[0]);
        self.cut(4);
    }

    fn up(&mut self, p: &Params) {
        let b = self.b;
        if !self.bind(
            4,
            p,
            &[
                &b.list, &b.kind, &b.player, &b.fc, &b.nch, &b.soff, &b.rr, &b.nz, &b.strat, &b.regrets, &b.ssum, &b.reach, &b.val,
                &b.vs, &b.edge, &b.cf, &b.ioff, &b.iso, &b.perm, &b.hcombo, &b.cc, &b.nzi,
            ],
        ) {
            return;
        }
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
    let src = format!("kernel void canary(constant uint &n [[buffer(0)]], device const float *x [[buffer(1)]], device float *out [[buffer(2)]]) {{ {body} }}");
    let dev = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
    let lib = compile_df(&dev, 1, &src, "df canary")?;
    let f = lib.newFunctionWithName(&NSString::from_str("canary")).ok_or("no kernel canary")?;
    let pipe: Pipeline = dev.newComputePipelineStateWithFunction_error(&f).map_err(|e| format!("Metal pipeline: {}", e.localizedDescription()))?;
    let x = Shared::new(&dev, xs)?;
    let mut out = Shared::<f32>::zeros(&dev, outs)?;
    let queue = dev.newCommandQueue().ok_or("no Metal command queue")?;
    let mut pass = Pass::new(&queue)?;
    pass.bind(&pipe, &[xs.len() as u32], &[&x, &out]);
    pass.threads(1, 1, 1);
    pass.finish()?;
    Ok(out.view().to_vec())
}

impl plan::Solver3 for GpuMultiway {
    fn iteration(&self) -> u32 {
        GpuMultiway::iteration(self)
    }
    fn iterate(&mut self, count: u32) -> Result<(), String> {
        GpuMultiway::iterate(self, count)
    }
    fn exploitability(&mut self, game: &Game, norm: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String> {
        GpuMultiway::exploitability(self, game, norm)
    }
    fn relock(&mut self, game: &Game) -> Result<(), String> {
        GpuMultiway::relock(self, game)
    }
    fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
        GpuMultiway::write_back(self, game)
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
    let mut g = GpuMultiway::new(game)?;
    plan::run(&mut g, game, plan, cpu_final, on_check)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kernels' source compiles in each form a solve asks for. CI's macOS job runs this: no other job compiles it.
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_metal_source_compiles() {
        let Some(dev) = MTLCreateSystemDefaultDevice() else {
            assert!(std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and no Metal device");
            return;
        };
        for (df, marg) in [(1, 0), (1, 1), (0, 0), (0, 1)] {
            compile_df(&dev, df, &format!("#define MARG {marg}\n{SHADER}"), "3-way").unwrap_or_else(|e| panic!("DF {df}, MARG {marg}: {e}"));
            println!("3-way Metal kernels compiled on {}: DF {df}, MARG {marg}", dev.name());
        }
    }

    /// Profiling (a command buffer per dispatch) changes no bit and times every kernel kind.
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_profile_gives_the_same_bits() {
        if !GpuMultiway::available() {
            return;
        }
        let g = crate::gpu_multiway_check::river_growing().game(false);
        let run = |profile: bool| {
            let mut s = GpuMultiway::new(&g).unwrap();
            s.set_profile(profile);
            s.iterate(2).unwrap();
            (s.b.regrets.view().iter().map(|x| x.to_bits()).collect::<Vec<_>>(), s.profile())
        };
        let ((plain, none), (profiled, times)) = (run(false), run(true));
        assert!(none.is_none() && plain == profiled);
        let t = times.unwrap();
        assert!(t.dispatches > 0 && [t.rm, t.down, t.term, t.up].iter().all(|x| x.is_finite() && *x > 0.0), "{t:?}");
    }

    /// The device keeps suit twins equal itself (`check_device_twins`), read before the write-back ties them.
    #[test]
    fn gpu3_suit_twins_are_tied_on_the_device() {
        use crate::gpu_multiway_check as c;
        if !GpuMultiway::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let g = c::turn_iso().game(false);
        let mut s = GpuMultiway::new(&g).unwrap();
        s.iterate(12).unwrap();
        c::check_device_twins("turn_iso metal", &s.plan, s.b.ssum.view());
    }

    /// The GPU's largest gain against the CPU's of the same strategy (the state written back at the same iteration, so
    /// how far a last iterate moves does not enter): f32 evaluation and, for 16-bit games, the re-encoding. Where
    /// `gpu_multiway_plan::agree`'s bar comes from.
    #[test]
    #[ignore = "a measurement (minutes), not a check"]
    fn gpu3_gain_against_the_cpus_of_the_same_strategy() {
        use crate::gpu_multiway_check as c;
        let mut all: Vec<(f64, f64, f64, String)> = vec![];
        for (name, spot, seeds, iters) in [
            ("river_wide", c::river_wide as fn() -> c::Spot, 12u64, &[1u32, 5, 20, 60, 200][..]),
            ("river_growing", c::river_growing, 6, &[1, 5, 20, 60, 200]),
            ("river_stress", c::river_stress, 6, &[1, 5, 20, 60, 200]),
            ("turn_small", c::turn_small, 2, &[1, 5, 20, 60]),
            ("turn_iso", c::turn_iso, 2, &[1, 5, 20, 60]),
            ("flop_label_small", c::flop_label_small, 1, &[1, 5, 12]),
        ] {
            for (low, packed) in [(false, false), (true, false), (false, true), (true, true)] {
                let mut worst = (0f64, 0f64);
                for seed in 0..seeds {
                    let mut g = spot().game(packed);
                    if low {
                        g.set_last_iterate();
                    }
                    let mut rng = c::Rng(0x9e37_79b9_7f4a_7c15 ^ (seed << 32 | 1));
                    if seed != 0 {
                        for x in g.ctx.init.iter_mut().flat_map(|r| r.iter_mut()) {
                            *x *= 1.0 + 1e-6 * (rng.next() - 0.5);
                        }
                    }
                    let pot = g.ctx.cfg.pot as f64 / crate::multiway::tree::UNIT as f64;
                    let norm: Vec<Vec<f64>> = (0..3).map(|p| g.norm(p)).collect();
                    let mut s = GpuMultiway::new(&g).unwrap();
                    for &it in iters {
                        s.iterate(it - s.iteration()).unwrap();
                        let (ev, gain) = s.exploitability(&g, &norm).unwrap();
                        s.write_back(&mut g).unwrap();
                        let (cev, cgain) = g.exploitability();
                        let pct = |x: f64| 100.0 * x / pot;
                        let (a, b) = (pct(plan::largest_gain(&ev, &gain).unwrap()), pct(plan::largest_gain(&cev, &cgain).unwrap()));
                        worst = (worst.0.max(b - a), worst.1.max(a - b));
                        all.push((b - a, a, b, format!("{name} low {low} 16-bit {packed} seed {seed} iteration {it}")));
                    }
                }
                eprintln!("gain of the same strategy, {name} low {low} 16-bit {packed}: CPU over GPU at most {:.5}, GPU over CPU {:.5} % of the pot", worst.0, worst.1);
            }
        }
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (d, a, b, what) in all.iter().take(8) {
            eprintln!("gain of the same strategy, largest: {d:.5} (GPU {a:.4}, CPU {b:.4}) {what}");
        }
        eprintln!("gain of the same strategy: {} comparisons", all.len());
    }
}
