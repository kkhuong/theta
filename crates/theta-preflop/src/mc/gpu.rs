//! The Monte Carlo engine's deals on the GPU (`crate::mc_gpu`): the solver's side. It builds the kernel's plan from the
//! tree ([`McSolver::gpu_plan`], with the refusals), snapshots the regrets of a batch, and applies the kernel's log with
//! the engine's own [`Store::update`] ([`McSolver::run_gpu`]).

use theta_runtime::err;
use theta_runtime::error::Error;
use super::*;
use crate::mc_gpu::{self as g, Backend, BatchOut, Launch, Plan, Snapshot};
use rayon::prelude::*;

/// Deals of a batch at most (`THETA_MC_GPU_BATCH`).
const MAX_BATCH: u64 = 16_384;
/// The largest batch `THETA_MC_GPU_BATCH` can ask for: the deals of one launch (65,535 groups of 64 threads).
const BATCH_LIMIT: u64 = 65_535 * 64;
/// Deals of the first batch: later ones grow with the deals already done (`done / 32`).
const MIN_BATCH: u64 = 1024;

/// The extra of a device class whose hands have nodelocks or frequency targets.
use super::super::mc_gpu::LOCKED;

/// The solver's GPU state ([`McSolver::use_gpu`]).
pub struct GpuPath {
    plan: std::sync::Arc<Plan>,
    strict: bool,
    /// `auto` chose the GPU for the hand without nodelocks: one that comes later is decided again.
    unlocked_only: bool,
    /// A GPU launch failed during the run and the rest ran on the CPU: why.
    failure: Option<String>,
    /// Some deals ran on the CPU because the hand was outside the kernel by then (a lock put on, a branch solve): the first
    /// reason. Not a failure: the next deals are checked again.
    refused: Option<String>,
    /// What ran, as the device named itself on the last launch.
    device: String,
    /// Deals the GPU ran.
    deals: u64,
}

impl GpuPath {
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// Why some of the deals ran on the CPU although nothing failed.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    pub fn device(&self) -> &str {
        &self.device
    }

    pub fn deals(&self) -> u64 {
        self.deals
    }

    /// The serial of the plan the last deals ran on ([`Plan::serial`]).
    pub fn plan_serial(&self) -> u64 {
        self.plan.serial
    }
}

/// Whether the kernel gets the strategy of `d` rather than its regrets ([`g::FLAG_GIVEN`]): locked actions, or a frequency target.
fn given(d: &Decision) -> bool {
    d.is_locked() || d.own.store.target.is_some()
}

const OUTSIDE: &str = "this hand is outside the kernel";

/// A refusal of [`McSolver::gpu_refusal`] or [`Plan::check`], as the answers say it.
fn outside(why: impl std::fmt::Display) -> String {
    format!("{OUTSIDE}: {why}")
}

/// The GPU's side of a [`Stretch`]: its random numbers, and the deals the hand has seen (a batch is a 32nd of them).
pub(super) struct Keys {
    numbers: Rng,
    seen: u64,
}

/// What a GPU run did.
#[derive(Clone, Debug, Default)]
pub struct GpuRun {
    pub deals: u64,
    pub batches: u64,
    /// Log entries applied.
    pub entries: u64,
    /// Batches rerun with a bigger log.
    pub regrown: u64,
    /// Seconds in the snapshot, on the device (launch, wait, read back) and in sorting and applying the log.
    pub snapshot_s: f64,
    pub device_s: f64,
    pub apply_s: f64,
    /// The part of `apply_s` that checks what the launch returned ([`crate::mc_gpu::check_out`], the sort included).
    pub check_s: f64,
}

pub fn max_batch() -> u64 {
    batch_of(theta_runtime::environment::MC_GPU_BATCH.get())
}

/// [`max_batch`] for the variable's `value`.
fn batch_of(value: Option<u64>) -> u64 {
    value
        .filter(|&b| b >= 64)
        .map_or(MAX_BATCH, |b| b.min(BATCH_LIMIT))
}

/// Entries a log of `batch` deals can need, at most what the kernels' 32-bit word index reaches.
fn log_limit(batch: u64, decisions: u64, stride: u64) -> u64 {
    (batch * decisions).min(u64::from(u32::MAX) / stride)
}

impl McSolver {
    /// Why this solver's deals cannot run on the GPU (`None`: they can, as far as the plan's own limits).
    pub fn gpu_refusal(&self) -> Option<String> {
        if self.dealer.is_some() {
            return Some(
                "a calculation that starts after the flop (ranges and a given board)".into(),
            );
        }
        if self.realization.is_some() {
            return Some("equity realization at the flop".into());
        }
        if !self.abstraction.by_class() {
            return Some("a card abstraction other than the hand classes".into());
        }
        if self.runouts() > g::MAX_RUNOUTS {
            return Some(format!(
                "{} runouts (at most {})",
                self.runouts(),
                g::MAX_RUNOUTS
            ));
        }
        if self.setup.players() > g::MAX_SEATS {
            return Some(format!("{} seats", self.setup.players()));
        }
        for (i, node) in self.nodes.iter().enumerate() {
            if let NodeKind::Decision(d) = &node.kind {
                if d.street != 0 {
                    return Some("betting after the flop".into());
                }
                if !matches!(d.own.store.kind, StoreKind::BucketSums | StoreKind::Target)
                    || d.own.store.actions != d.children.len()
                    || d.own.store.buckets() != g::CLASSES
                {
                    return Some(format!("decision {i}: not a plain preflop store"));
                }
                if d.children.len() > g::MAX_ACTIONS {
                    return Some(format!("decision {i}: {} actions", d.children.len()));
                }
            }
        }
        None
    }

    /// The device class of this hand (`preflop.mc/<players>/preflop/<size>/<payoff>/none/f32[+locked]+tree=<pushfold|raise>`):
    /// the size from the tree's memory, `tree` pushfold when every decision has two actions, `locked` with a nodelock or a
    /// frequency target (an unlocked hand's measurement says nothing of it: `auto` keeps the CPU until one is there).
    pub fn gpu_class(&self) -> theta_runtime::device::Class {
        let tournament = !matches!(
            self.valuation.model,
            crate::nash::EquityModel::ChipEv { .. }
        );
        let push = self
            .nodes
            .iter()
            .filter_map(Node::decision)
            .all(|d| d.children.len() <= 2);
        let locked = self.nodes.iter().filter_map(Node::decision).any(given);
        g::class(self.setup.players(), self.allocated_bytes(), tournament, push, locked)
    }

    /// The device of this hand's sampling (class [`Self::gpu_class`]): the shared decision with this engine's refusals
    /// (`requested` as `theta_runtime::device::requested` gives it), [`Self::use_gpu`] when it chose the GPU. `call`: what
    /// the caller knows of the coming deals that keeps them on the CPU (nodelocks to come, a CPU generator's state). A
    /// chosen GPU that cannot start (no device, a plan past the kernel's limits) is one more refusal and is decided
    /// again: the CPU with the reason, an error only under gpu_only. Kept on [`Self::run_device`] for the answer's `run`
    /// block, which is written when the device was asked for, the GPU takes part, or the decision has a note or a warning.
    pub fn choose_device(&mut self, requested: theta_runtime::device::Wanted, call: Option<String>) -> Result<(), Error> {
        self.choose_device_with_locks(requested, call, false)
    }

    /// [`Self::choose_device`] for a call that puts nodelocks or frequency targets on the hand between its deals
    /// (`locks`): `auto` then wants them measured from the first deal on.
    pub fn choose_device_with_locks(
        &mut self,
        requested: theta_runtime::device::Wanted,
        call: Option<String>,
        locks: bool,
    ) -> Result<(), Error> {
        self.forget_device();
        let mut class = self.gpu_class();
        if locks {
            class = class.with_extra(LOCKED);
        }
        let why = self.gpu_refusal().map(outside).or(call);
        let mut d = g::decide(requested, &class, why)?;
        if d.choice.uses_gpu() {
            match self.start_gpu(d.strict) {
                Ok(()) => {
                    let path = self.gpu.as_mut().expect("started");
                    path.unlocked_only = d.auto && !class.extras.iter().any(|e| e == LOCKED);
                }
                Err(why) => d = g::decide(requested, &class, Some(why.to_string()))?,
            }
        }
        let run = theta_runtime::device::RunDevice::of(&d);
        if let Some(w) = &run.device_warning {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| eprintln!("theta: {w}"));
        }
        let shown = requested != theta_runtime::device::Wanted::Auto
            || d.choice.uses_gpu()
            || run.device_note.is_some()
            || run.device_warning.is_some();
        self.run_device = shown.then_some(run);
        Ok(())
    }

    /// No device chosen: the deals run on the CPU and the answer has no `run` block.
    pub fn forget_device(&mut self) {
        self.gpu = None;
        self.run_device = None;
    }

    /// The answer's `run` block: the decision and what became of it. The device is the GPU only when it ran every deal of
    /// the hand's samplings; a failure mid-run and deals the kernel refused say why the CPU ran the rest.
    pub fn run_block(&self) -> Option<theta_runtime::device::RunDevice> {
        let mut run = self.run_device.clone()?;
        if let Some(gpu) = self.gpu() {
            if gpu.deals > 0 {
                run.gpu_kernel = Some(g::kernel_name(&gpu.device).into());
            }
            if let Some(why) = gpu.failure() {
                run.gpu_failure = Some(why.into());
                run.device = "cpu".into();
            }
            if let Some(why) = gpu.refused() {
                let note = match gpu.deals {
                    0 => format!("solved on the CPU: {why}"),
                    n => format!("the GPU ran {n} deals, the CPU the others: {why}"),
                };
                run.device = "cpu".into();
                run.device_note = Some(match run.device_note.take() {
                    Some(first) => format!("{first}; {note}"),
                    None => note,
                });
            }
        }
        Some(run)
    }

    /// The deals of this hand from now on on the GPU (the decision is the caller's: `mc_gpu::decide`). `strict`
    /// (`gpu_only`): a GPU failure is then an error; otherwise the run goes on on the CPU from the failed batch
    /// ([`GpuPath::failure`] says why). Errors: the GPU refuses this hand (what [`Self::gpu_refusal`] says), no
    /// device, no kernel in this build.
    pub fn use_gpu(&mut self, strict: bool) -> Result<(), Error> {
        self.start_gpu(strict).map_err(|why| {
            theta_runtime::fault::said::gpu().error(format!(
                "{}gpu: {why}",
                theta_runtime::device::DEVICE_REFUSED
            ))
        })
    }

    /// [`Self::use_gpu`] with the bare reason as the error.
    fn start_gpu(&mut self, strict: bool) -> Result<(), Error> {
        if let Some(why) = g::refusal() {
            return Err(Error::new(why));
        }
        let plan = std::sync::Arc::new(self.gpu_plan().map_err(|why| why.context(OUTSIDE))?);
        g::ready()?;
        self.gpu = Some(Box::new(GpuPath {
            plan,
            strict,
            unlocked_only: false,
            failure: None,
            refused: None,
            device: String::new(),
            deals: 0,
        }));
        Ok(())
    }

    /// The GPU state (`None`: the deals run on the CPU).
    pub fn gpu(&self) -> Option<&GpuPath> {
        self.gpu.as_deref()
    }

    /// The next deals run on the CPU although the GPU was chosen, because of `why` (the caller runs them, or
    /// [`Self::sample_deals`] does): an error under gpu_only, else kept for the answer ([`GpuPath::refused`]). Nothing
    /// without a GPU in use.
    pub fn leave_gpu(&mut self, why: String) -> Result<(), Error> {
        let Some(path) = self.gpu.as_mut().filter(|g| g.failure.is_none()) else {
            return Ok(());
        };
        if path.strict {
            return Err(theta_runtime::fault::said::gpu().error(format!(
                "{}gpu_only: {why}",
                theta_runtime::device::DEVICE_REFUSED
            )));
        }
        path.refused.get_or_insert(why);
        Ok(())
    }

    /// The plan of the next deals, `None`: they run on the CPU. Between two samplings anything may have changed the hand
    /// (a nodelock, a frequency target, an added branch, a pruned action, other runouts), so the refusals and the plan are
    /// worked out again every time; the plan in use stays (with its upload) while its tables are the same.
    fn plan_of_next_deals(&mut self) -> Result<Option<std::sync::Arc<Plan>>, Error> {
        let Some(old) = self
            .gpu
            .as_ref()
            .filter(|g| g.failure.is_none())
            .map(|g| g.plan.clone())
        else {
            return Ok(None);
        };
        let unlocked_only = self.gpu.as_ref().is_some_and(|g| g.unlocked_only);
        match self.gpu_plan() {
            Ok(new) if unlocked_only && new.has_given() => {
                let class = self.gpu_class();
                let d = g::decide(theta_runtime::device::Wanted::Auto, &class, None)?;
                if !d.choice.uses_gpu() {
                    let why = format!("nodelocks came in: {}", d.note.unwrap_or_default());
                    return self.leave_gpu(why).map(|()| None);
                }
                let new = std::sync::Arc::new(new);
                self.gpu.as_mut().expect("in use").plan = new.clone();
                Ok(Some(new))
            }
            Ok(new) if new.same_tables(&old) => Ok(Some(old)),
            Ok(new) => {
                let new = std::sync::Arc::new(new);
                self.gpu.as_mut().expect("in use").plan = new.clone();
                Ok(Some(new))
            }
            Err(why) => self.leave_gpu(outside(why)).map(|()| None),
        }
    }

    /// Samples `deals` as the call's device says: on the GPU after [`Self::use_gpu`] (the thread's device), else as
    /// [`Self::run`] (`threads` `None`: the hand's own generator, one thread) or [`Self::run_parallel`]. The hand is checked
    /// against the kernel before every call ([`Self::leave_gpu`] when it is outside by now). A GPU failure: an error when
    /// strict; otherwise the deals the GPU did stay, the rest and every later call run on the CPU, and
    /// [`GpuPath::failure`] says why.
    pub fn sample_deals(
        &mut self,
        deals: u64,
        threads: Option<usize>,
        seed: u64,
    ) -> Result<(), Error> {
        self.deal_part(&mut Stretch::new(deals, threads, seed), deals).map(drop)
    }

    /// The next deals of `stretch`, as [`Self::sample_deals`]: `at_least` of them, or what is left of it, and on the GPU to the end of
    /// a batch (its size is the run's, not the part's). How many were dealt.
    pub fn deal_part(&mut self, stretch: &mut Stretch, at_least: u64) -> Result<u64, Error> {
        let before = stretch.left();
        let wanted = at_least.min(before);
        if wanted == 0 {
            return Ok(0);
        }
        if let Some(plan) = self.plan_of_next_deals()? {
            let mut ran = GpuRun::default();
            let mut name = String::new();
            let result = g::with_backend(|b| {
                name = b.name();
                let (run, result) = self.run_gpu_part(b, &plan, stretch, wanted);
                ran = run;
                result
            });
            let path = self.gpu.as_mut().expect("set above");
            path.deals += ran.deals;
            path.device = name;
            if let Err(e) = result {
                if path.strict {
                    return Err(e);
                }
                path.failure = Some(e.to_string());
            }
        }
        let dealt = before - stretch.left();
        if dealt < wanted {
            self.deal_on_cpu(stretch, wanted - dealt);
        }
        Ok(before - stretch.left())
    }

    /// The kernel's plan for this tree, checked ([`Plan::check`]); errors name what the GPU refuses.
    pub fn gpu_plan(&self) -> Result<Plan, Error> {
        if let Some(why) = self.gpu_refusal() {
            return Err(Error::new(why));
        }
        let seats = self.setup.players();
        let table = combos();
        let mut plan = Plan {
            serial: Plan::next_serial(),
            seats,
            runouts: self.runouts(),
            sampling: match self.sampling {
                Sampling::Plain => g::PLAIN,
                Sampling::Explore => g::EXPLORE,
                Sampling::Pruned => g::PRUNED,
            },
            ..Plan::default()
        };
        plan.inv_runouts = 1.0 / plan.runouts as f32;
        for c in 0..crate::hands::NUM_COMBOS {
            plan.combos.extend([
                table.high[c] as u32,
                table.low[c] as u32,
                table.class[c] as u32,
            ]);
        }
        plan.evtab = crate::eval::seven_card_table()
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        plan.hashoff = crate::eval::HASH_OFFSETS.to_vec();
        let mut depth = vec![0usize; self.nodes.len()];
        depth[0] = 1;
        for (i, node) in self.nodes.iter().enumerate() {
            match &node.kind {
                NodeKind::Decision(d) => {
                    let n = d.children.len();
                    plan.amax = plan.amax.max(n);
                    let mut flags = g::DECISION;
                    if d.own.check_continues {
                        flags |= g::FLAG_CHECK_CONTINUES;
                    }
                    if given(d) {
                        // Its strategy comes from the host ([`Decision::current`]), the rule about the fold in it.
                        flags |= g::FLAG_GIVEN;
                    } else if d.own.fold_despite_check {
                        flags |= g::FLAG_FOLD_DESPITE_CHECK;
                    }
                    plan.nodes.extend([
                        flags,
                        n as u32 | (d.actor as u32) << 8,
                        plan.kids.len() as u32,
                        plan.reg_len as u32,
                    ]);
                    for &child in &d.children {
                        plan.kids.push(child as u32);
                        depth[child] = depth[child].max(depth[i] + 1);
                    }
                    plan.reg_len += g::CLASSES * g::row_width(flags, n);
                }
                NodeKind::End(end) => {
                    let k = end.own.players.len();
                    plan.nodes.extend([
                        g::END,
                        k as u32,
                        plan.ends.len() as u32,
                        plan.eq.len() as u32,
                    ]);
                    plan.ends.extend(end.own.players.iter().map(|&p| p as u32));
                    plan.ends.extend(end.own.order.iter().map(|&o| o as u32));
                    plan.eq.extend(end.own.equity.iter().map(|&v| v as f32));
                }
            }
        }
        plan.dmax = depth.iter().copied().max().unwrap_or(1).max(2);
        plan.check()?;
        Ok(plan)
    }

    /// The strategy the kernel plays for `class` at a nodelocked decision (`out`: one weight per action), as the CPU engine
    /// plays it now ([`Decision::current`], [`Self::sample`]), and whether the class is explored.
    fn given_row(&self, d: &Decision, class: usize, out: &mut [f64]) -> bool {
        d.current(class, out);
        if d.own.locks.iter().all(Option::is_some) {
            // What the locks leave open is the first action's: the sampler ends there.
            out[0] += (1.0 - out.iter().sum::<f64>()).max(0.0);
        }
        !d.holds(class)
    }

    /// The regrets of every decision and each node's exploration probability, as the kernel reads them; of a nodelocked one
    /// its strategy, and the exploration probability with it.
    fn gpu_snapshot(&self, plan: &Plan) -> Snapshot {
        let mut snap = Snapshot {
            regrets: vec![0.0; plan.reg_len],
            pexp: vec![0.0; plan.nodes.len() / g::NODE_STRIDE],
        };
        let explore = self.sampling != Sampling::Plain;
        let mut rest = snap.regrets.as_mut_slice();
        let mut jobs: Vec<(&Decision, &mut [f32], &mut f32)> = Vec::new();
        for (node, p) in self.nodes.iter().zip(snap.pexp.iter_mut()) {
            if let NodeKind::Decision(d) = &node.kind {
                let width = d.children.len() + usize::from(given(d));
                let (mine, tail) = rest.split_at_mut(g::CLASSES * width);
                rest = tail;
                jobs.push((d, mine, p));
            }
        }
        jobs.into_par_iter().for_each(|(d, out, p)| {
            let n = d.children.len();
            // Values below f32's normal range are zero for the kernel: GPUs may flush denormals, the twin must not differ.
            let word = |v: f64| {
                let r = v as f32;
                if r.abs() < f32::MIN_POSITIVE { 0.0 } else { r }
            };
            let explored = if explore {
                (1.0 / (d.own.store.data[0].get() + 10000.0).sqrt()) as f32
            } else {
                0.0
            };
            if given(d) {
                let mut row = vec![0f64; n];
                for (class, out) in out.chunks_mut(n + 1).enumerate() {
                    let free = self.given_row(d, class, &mut row);
                    for (o, &v) in out.iter_mut().zip(&row) {
                        *o = word(v);
                    }
                    out[n] = if free { explored } else { 0.0 };
                }
                return;
            }
            for class in 0..g::CLASSES {
                let base = d.own.store.regrets(class);
                for a in 0..n {
                    out[class * n + a] = word(d.own.store.data[base + a].get());
                }
            }
            *p = explored;
        });
        snap
    }

    /// [`Self::gpu_snapshot`], for the tests of `mc_gpu`.
    #[cfg(test)]
    pub(crate) fn gpu_snapshot_for_tests(&self, plan: &Plan) -> Snapshot {
        self.gpu_snapshot(plan)
    }

    /// Applies one launch's log: entries in `(node, deal)` order, each node's by one thread, with [`Store::update`].
    ///
    /// A nodelocked decision's entries too: nothing of them changes what it plays, but the CPU engine keeps the action values
    /// it shows, its count of updates and what it plays once unlocked. Where the strategy does not hang on the deal (a class
    /// the locks fix, a frequency target) the update is made with the engine's own numbers, a target's as it stands at this
    /// entry: its edges answer to every update, not to a batch's worth of them with a batch's delay, which makes them swing.
    fn gpu_apply(&self, plan: &Plan, out: &BatchOut, order: &[usize], seed: u64) -> u64 {
        let stride = plan.stride();
        let amax = plan.amax;
        let node_of = |at: usize| out.entries[at] as usize;
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut start = 0;
        for i in 1..=order.len() {
            if i == order.len() || node_of(order[i]) != node_of(order[start]) {
                runs.push((start, i));
                start = i;
            }
        }
        debug_assert!(order.iter().all(|&at| at + stride <= out.entries.len()));
        runs.par_iter().for_each(|&(from, to)| {
            let node = node_of(order[from]);
            let d = self.decision_at(node);
            let (n, held) = (d.children.len(), given(d));
            let mut rng = Rng::for_worker(seed, node as u64);
            let mut buffer = vec![0f64; 2 * n];
            for &at in &order[from..to] {
                let e = &out.entries[at..at + stride];
                let total: f64 = (0..n).map(|a| f32::from_bits(e[3 + a]) as f64).sum();
                for a in 0..n {
                    buffer[a] = f32::from_bits(e[3 + a]) as f64 / total;
                    buffer[n + a] = f32::from_bits(e[3 + amax + a]) as f64;
                }
                let (class, kind) = ((e[2] & 0xFFFF) as usize, e[2] >> 16);
                if held && (d.own.store.target.is_some() || d.holds(class)) {
                    d.current(class, &mut buffer[..n]);
                }
                let reach = if kind == 0 { 1.0 } else { 0.0 };
                d.own.store
                    .update(&mut rng, &buffer, 0, class, 1.0, reach, false);
            }
        });
        order.len() as u64
    }

    /// Runs `deals` sampled deals on `backend` (one batch at a time against a snapshot; see [`crate::mc_gpu`]): the
    /// counterpart of [`Self::run_parallel`]. The result depends on `seed`, the deals and the batch sizes only, not on the
    /// device or its scheduling. An error leaves the solver as it was before the failed batch (the batches before it
    /// stay applied, and are counted).
    pub fn run_gpu(
        &mut self,
        backend: &mut dyn Backend,
        plan: &Plan,
        deals: u64,
        seed: u64,
    ) -> Result<GpuRun, Error> {
        let (run, result) = self.run_gpu_partial(backend, plan, deals, seed);
        result.map(|()| run)
    }

    /// [`Self::run_gpu`] that also says how far it got when it fails.
    pub fn run_gpu_partial(
        &mut self,
        backend: &mut dyn Backend,
        plan: &Plan,
        deals: u64,
        seed: u64,
    ) -> (GpuRun, Result<(), Error>) {
        self.run_gpu_part(backend, plan, &mut Stretch::new(deals, None, seed), deals)
    }

    /// Where the GPU's random numbers start for a stretch from `seed`.
    fn gpu_keys(&self, seed: u64) -> Keys {
        // The deals this hand has seen: the first decision counts every one, those of a hand read from its file too; the
        // solver's own count stays when a reset cleared the decisions'. The larger, not the sum: a deal counts in both.
        let first = self
            .nodes
            .iter()
            .find_map(Node::decision)
            .map_or(0, |d| d.own.store.visits.load(Ordering::Relaxed));
        // The seed as every later run of the hand has it; the index is one no CPU thread has.
        Keys { numbers: Rng::for_worker(self.run_seed(seed), 0x0067_7075), seen: first.max(self.warm_up + self.iterations) }
    }

    /// The next batches of `stretch`, until `at_least` deals are done.
    fn run_gpu_part(
        &mut self,
        backend: &mut dyn Backend,
        plan: &Plan,
        stretch: &mut Stretch,
        at_least: u64,
    ) -> (GpuRun, Result<(), Error>) {
        let mut keys = stretch.gpu.take().unwrap_or_else(|| self.gpu_keys(stretch.seed()));
        let (decisions, cap) = (plan.decisions() as u64, max_batch());
        self.remember_the_start();
        let learnt = self.learnt_from();
        let mut run = GpuRun::default();
        let mut result = Ok(());
        while run.deals < at_least {
            let batch = (keys.seen / 32)
                .clamp(MIN_BATCH.min(cap), cap)
                .min(stretch.left());
            let key = keys.numbers.next_long();
            let t0 = std::time::Instant::now();
            let snap = self.gpu_snapshot(plan);
            run.snapshot_s += t0.elapsed().as_secs_f64();
            let most = log_limit(batch, decisions, plan.stride() as u64);
            let mut capacity = (batch * 16).min(most).max(64);
            let out = loop {
                let launch = Launch {
                    key: [key as u32, (key >> 32) as u32],
                    deals: batch as u32,
                    capacity: capacity as u32,
                };
                let t1 = std::time::Instant::now();
                let out = match backend.run(plan, &snap, &launch) {
                    Ok(out) => {
                        run.device_s += t1.elapsed().as_secs_f64();
                        out
                    }
                    Err(e) => {
                        result = Err(e);
                        break None;
                    }
                };
                if out.fault & g::FAULT_LOG != 0
                    && out.fault & !g::FAULT_LOG == 0
                    && capacity < most
                {
                    capacity = (capacity * 2).min(most);
                    run.regrown += 1;
                    continue;
                }
                if out.fault != 0 {
                    result = Err(err!(
                        "the preflop Monte Carlo kernel faulted (flags {:#x}: 1 stack, 2 dealing, 4 log)",
                        out.fault
                    ));
                    break None;
                }
                break Some(out);
            };
            let Some(out) = out else { break };
            let t2 = std::time::Instant::now();
            // Nothing of a launch is applied before all of it is checked.
            let order = match g::check_out(plan, &snap, batch as u32, &out) {
                Ok(order) => order,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            };
            run.check_s += t2.elapsed().as_secs_f64();
            run.entries += self.gpu_apply(plan, &out, &order, key ^ 0x0061_7070_6c79);
            for deal in 0..batch as usize {
                for (seat, sum) in self.ev_sum.iter_mut().enumerate() {
                    *sum += out.ev[deal * plan.seats + seat] as f64;
                }
            }
            run.apply_s += t2.elapsed().as_secs_f64();
            if !self.times_to_remember(learnt + run.deals, learnt + run.deals + batch).is_empty() {
                self.remember(learnt + run.deals + batch);
            }
            run.deals += batch;
            keys.seen += batch;
            stretch.count(batch);
            run.batches += 1;
        }
        self.iterations += run.deals;
        self.now_dealt(run.deals);
        stretch.gpu = Some(keys);
        (run, result)
    }
}

#[cfg(test)]
mod estimator_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A batch and its log stay inside the kernels' 32-bit counts whatever the variable and the tree say. (Until
    /// 2026-12-24 a batch past 2^32 deals was cut to its low 32 bits, and a log past 2^32 words wrote over itself.)
    #[test]
    fn a_launch_fits_in_32_bits() {
        assert_eq!(
            (batch_of(None), batch_of(Some(63))),
            (MAX_BATCH, MAX_BATCH)
        );
        assert_eq!(batch_of(Some(4096)), 4096);
        let batch = batch_of(Some(10_000_000_000));
        assert_eq!(batch.div_ceil(64), 65_535, "one launch's groups");
        for (decisions, stride) in [(6, 7), (100_000, 35)] {
            let entries = log_limit(batch, decisions, stride);
            assert!(
                entries * stride <= u64::from(u32::MAX),
                "{decisions} decisions"
            );
        }
        assert_eq!(log_limit(1024, 6, 7), 6144);
    }
}
