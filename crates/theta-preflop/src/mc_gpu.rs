//! **One of two kernels, and a reference.** `mc_gpu/mc.metal` (native Metal) and `mc_gpu/cubecl_backend.rs` (CubeCL): a change to one is made in the
//! other and in `mc_gpu/reference.rs` too, or refused there with the reason; what all share goes into this file or `bounds.rs`. The tests hold
//! each kernel's log to the reference's, bit for bit, and the reference to the CPU engine (`mc.rs`).
//!
//! The preflop Monte Carlo engine's deals on the GPU (class `preflop.mc`; GPU everywhere plan item 9, 2026-12-23).
//! Design and measurements: results/preflop_mc_gpu_2026-12-23/README.md.
//!
//! **What moves.** A batch of deals: each one is dealt (hole cards, board, extra runouts), evaluated and walked down the
//! tree against a frozen snapshot of the regrets, on the device, one thread per deal. The device returns the per-seat EV
//! of every deal and a *log*: one entry per regret update (`node`, `deal`, class and kind, the sampled strategy's
//! weights, the value of each action). No float atomics: the entries are sorted by `(node, deal)` on the host and applied
//! with the CPU engine's own [`Store::update`](crate::mc) in f64, nodes in parallel, so a seed's result is the same on
//! every backend and every run ([`crate::mc::McSolver::run_gpu`]).
//!
//! **One host plan.** [`Plan`] (the tree and the tables, flat `u32` / `f32` words, built once), [`Snapshot`] (per batch),
//! [`Launch`] and [`BatchOut`] are shared; a [`Backend`] only moves them and runs the kernel. [`reference`] is the kernel
//! written again in safe Rust, operation for operation: it runs on any machine and in CI, and every device backend's log
//! must equal it exactly (`canonical` order; the tests). `bounds` proves on the host, before every launch on every runtime, that
//! no index leaves its buffer ([`Plan::check`] is its part about the tables): no device checks one.
//!
//! **Arithmetic.** The kernel decides with integer operations, f32 additions, comparisons, `max` and multiplications by a
//! power of two or by one f32 only (no division, square root or fused multiply-add on any path that picks a card or an
//! action), so the twin, Metal and CubeCL agree bit for bit. Weights and action values travel as f32 and are turned into
//! f64 probabilities and payoffs by the host; the CPU engine's regrets stay f64.
//!
//! **Nodelocks** (2026-12-25, results/nodelock_gpu_2026-12-25). A decision with locked actions or a frequency target
//! ([`FLAG_GIVEN`]) brings the strategy itself in place of its regrets, worked out by the host with the CPU engine's own function
//! for every batch, and per class how often it is explored. The kernels play a given row as they play regrets (its values are
//! weights already); that they did is proven by the log before anything of it is applied ([`check_out`]).
//!
//! **Refusals**: HRC's compatibility mode (it promises HRC's own bits), trees with decisions after the flop, postflop
//! (subtree) calculations, equity realization, abstractions other than the 169 hand classes, more than [`MAX_RUNOUTS`] runouts, a tree past the kernel's limits, no device, a build without a kernel; of a
//! call: a CPU generator's state (`rng_state`), the deals of a `solve_branch`. The hand is checked before every sampling,
//! not once ([`crate::mc::McSolver::sample_deals`]).
//!
//! **A launch is a result only after it proved that it ran** ([`check_out`]); otherwise the CPU deals the rest (an error
//! under gpu_only).

use theta_runtime::device::{Class, Context, Decision, Refusals};
use theta_runtime::gpu_fault;

pub mod accuracy;
mod bounds;
#[cfg(feature = "gpu-cubecl")]
pub mod cubecl_backend;
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub mod metal;
#[cfg(test)]
mod path_tests;
pub mod reference;
#[cfg(test)]
pub(crate) mod tests;

/// Words per node in [`Plan::nodes`].
pub const NODE_STRIDE: usize = 4;
/// Node kinds (word 0 of a node, low byte).
pub const DECISION: u32 = 0;
pub const END: u32 = 1;
/// Flags of a decision (word 0, bits 8 and up).
pub const FLAG_CHECK_CONTINUES: u32 = 1 << 8;
pub const FLAG_FOLD_DESPITE_CHECK: u32 = 1 << 9;
/// The decision's rows are its strategy, not regrets (a nodelock or a frequency target), each one float longer
/// ([`row_width`]): the probability that the class is explored, in place of the node's [`Snapshot::pexp`].
pub const FLAG_GIVEN: u32 = 1 << 10;
/// The flags a decision can have.
const FLAGS: u32 = FLAG_CHECK_CONTINUES | FLAG_FOLD_DESPITE_CHECK | FLAG_GIVEN;
/// Hand classes (the buckets of a preflop decision).
pub const CLASSES: usize = crate::hands::NUM_CLASSES;
/// Hole-card combinations.
pub const COMBOS: usize = crate::hands::NUM_COMBOS;
/// Seats the kernel's arrays hold.
pub const MAX_SEATS: usize = 10;
/// Runouts per showdown the kernel's arrays hold.
pub const MAX_RUNOUTS: u32 = 16;
/// Actions per decision the kernel's arrays hold.
pub const MAX_ACTIONS: usize = 16;
/// Stack frames per deal (the longest path of decisions + 1) the kernel's arrays hold.
pub const MAX_DEPTH: usize = 64;
/// Floats of one class's row in [`Snapshot::regrets`], of a decision with node word 0 `flags` and `actions`.
pub fn row_width(flags: u32, actions: usize) -> usize {
    actions + usize::from(flags & FLAG_GIVEN != 0)
}

/// Draws a deal tries for a free card before it takes the first free one and flags the deal (never seen: a free card
/// is drawn with probability above 1/52).
pub const DEAL_TRIES: u32 = 1024;
/// "No value" in the kernel's `u32` tables.
pub const NONE: u32 = u32::MAX;

/// Sampling modes of [`Plan::sampling`] (`mc::Sampling`).
pub const PLAIN: u32 = 0;
pub const EXPLORE: u32 = 1;
pub const PRUNED: u32 = 2;

/// Fault bits of [`BatchOut::fault`].
pub const FAULT_STACK: u32 = 1;
pub const FAULT_DEAL: u32 = 2;
pub const FAULT_LOG: u32 = 4;

/// The tree and the tables a kernel reads, flat. Built from a solver by [`crate::mc::McSolver::gpu_plan`], uploaded once.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Which tables these are: a backend keeps the tables it uploaded for a serial and uploads again for another.
    pub serial: u64,
    pub seats: usize,
    /// Most actions of a decision.
    pub amax: usize,
    /// Stack frames per deal: the longest root-to-end path of nodes.
    pub dmax: usize,
    /// Boards a showdown is valued over (1: the dealt board only).
    pub runouts: u32,
    /// `1 / runouts` as an f32 (a multiplication, never a division, in the kernel).
    pub inv_runouts: f32,
    /// [`PLAIN`], [`EXPLORE`] or [`PRUNED`].
    pub sampling: u32,
    /// [`NODE_STRIDE`] words per node: `[kind | flags, actions | actor << 8 (decision) or players (end), kids (decision)
    /// or end_off, reg_off (decision, in floats) or eq_off (end, in floats)]`.
    pub nodes: Vec<u32>,
    /// The children of every decision, in order.
    pub kids: Vec<u32>,
    /// Per end at `end_off`: the players still in (`k` seats), then the positions in that list from the largest
    /// investment to the smallest (`k` indexes).
    pub ends: Vec<u32>,
    /// Per end at `eq_off`: `3^(k-1)` outcomes of `seats` values.
    pub eq: Vec<f32>,
    /// Per combo: its two cards (0..52, `rank * 4 + suit`) and its hand class.
    pub combos: Vec<u32>,
    /// The seven-card evaluator's table (262,144 `u16`s in 131,072 words) and its 64 hash offsets.
    pub evtab: Vec<u32>,
    pub hashoff: Vec<u32>,
    /// Floats of a [`Snapshot`]'s regrets.
    pub reg_len: usize,
}

impl Plan {
    /// A serial no other plan of this process has.
    pub fn next_serial() -> u64 {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len() / NODE_STRIDE
    }

    /// Whether `other` has the same tables and shape (everything but the serial): the tables on a device serve both.
    pub fn same_tables(&self, other: &Plan) -> bool {
        let bits = |v: &[f32], w: &[f32]| {
            v.len() == w.len() && v.iter().zip(w).all(|(a, b)| a.to_bits() == b.to_bits())
        };
        (
            self.seats,
            self.amax,
            self.dmax,
            self.runouts,
            self.inv_runouts.to_bits(),
            self.sampling,
            self.reg_len,
        ) == (
            other.seats,
            other.amax,
            other.dmax,
            other.runouts,
            other.inv_runouts.to_bits(),
            other.sampling,
            other.reg_len,
        ) && self.nodes == other.nodes
            && self.kids == other.kids
            && self.ends == other.ends
            && self.combos == other.combos
            && self.evtab == other.evtab
            && self.hashoff == other.hashoff
            && bits(&self.eq, &other.eq)
    }

    /// Words of one log entry: `node, deal, class | kind << 16`, then `amax` weights and `amax` action values.
    pub fn stride(&self) -> usize {
        3 + 2 * self.amax
    }

    /// Decisions in the tree.
    pub fn decisions(&self) -> usize {
        (0..self.node_count())
            .filter(|&i| self.nodes[i * NODE_STRIDE] & 0xFF == DECISION)
            .count()
    }

    /// Whether some decision has a nodelock or a frequency target ([`FLAG_GIVEN`]).
    pub fn has_given(&self) -> bool {
        self.nodes
            .chunks(NODE_STRIDE)
            .any(|w| w[0] & 0xFF == DECISION && w[0] & FLAG_GIVEN != 0)
    }

    /// Every index the kernel will read, checked (before any launch): sizes, children, offsets, end tables.
    pub fn check(&self) -> Result<(), String> {
        let bad = |what: String| Err(format!("preflop mc gpu plan: {what}"));
        let n = self.node_count();
        if !(2..=MAX_SEATS).contains(&self.seats) {
            return bad(format!("{} seats", self.seats));
        }
        if !(1..=MAX_ACTIONS).contains(&self.amax) {
            return bad(format!("{} actions at most", self.amax));
        }
        if !(2..=MAX_DEPTH).contains(&self.dmax) {
            return bad(format!("stack depth {}", self.dmax));
        }
        if !(1..=MAX_RUNOUTS).contains(&self.runouts) || self.sampling > PRUNED {
            return bad(format!(
                "{} runouts, sampling {}",
                self.runouts, self.sampling
            ));
        }
        if self.nodes.len() != n * NODE_STRIDE || n == 0 || n >= (1 << 28) {
            return bad(format!("{} node words", self.nodes.len()));
        }
        if self.combos.len() != 3 * COMBOS
            || self.evtab.len() != 131_072
            || self.hashoff.len() != 64
        {
            return bad("the combo or evaluator tables have the wrong size".into());
        }
        // `sig ^ hashoff[sig >> 18]` then has 18 bits, so half of it is inside the evaluator's table for any hand.
        if let Some(k) = (0..64).find(|&k| self.hashoff[k] >> 18 != k as u32) {
            return bad(format!("hash offset {k} leaves the evaluator's table"));
        }
        // The offsets in the nodes are 32-bit words.
        let longest = self.kids.len().max(self.ends.len()).max(self.eq.len());
        if longest.max(self.reg_len) > u32::MAX as usize {
            return bad("a table past 32-bit offsets".into());
        }
        for c in 0..COMBOS {
            let (a, b, k) = (
                self.combos[3 * c],
                self.combos[3 * c + 1],
                self.combos[3 * c + 2],
            );
            if a >= 52 || b >= 52 || a == b || k as usize >= CLASSES {
                return bad(format!("combo {c}"));
            }
        }
        let (mut regs, mut decisions) = (0usize, 0usize);
        if self.nodes[0] & 0xFF != DECISION {
            return bad("the root is not a decision".into());
        }
        for i in 0..n {
            let w = &self.nodes[i * NODE_STRIDE..(i + 1) * NODE_STRIDE];
            match w[0] & 0xFF {
                DECISION => {
                    let (actions, actor) = ((w[1] & 0xFF) as usize, (w[1] >> 8) as usize);
                    if !(2..=self.amax).contains(&actions) || actor >= self.seats {
                        return bad(format!("decision {i}: {actions} actions, actor {actor}"));
                    }
                    // (Regret matching's rule about a fold is no rule for a strategy that is given.)
                    let both = FLAG_GIVEN | FLAG_FOLD_DESPITE_CHECK;
                    if w[0] & !(0xFF | FLAGS) != 0 || w[0] & both == both {
                        return bad(format!("decision {i}: flags {:#x}", w[0]));
                    }
                    let (kids, reg) = (w[2] as usize, w[3] as usize);
                    if kids
                        .checked_add(actions)
                        .is_none_or(|e| e > self.kids.len())
                    {
                        return bad(format!(
                            "decision {i}: children {kids}+{actions} of {}",
                            self.kids.len()
                        ));
                    }
                    if reg != regs {
                        return bad(format!("decision {i}: regrets at {reg}, expected {regs}"));
                    }
                    for a in 0..actions {
                        let kid = self.kids[kids + a] as usize;
                        // Pre-order: a child comes after its parent, so the walk ends.
                        if kid >= n || kid <= i {
                            return bad(format!("decision {i}: child {kid}"));
                        }
                    }
                    regs += CLASSES * row_width(w[0], actions);
                    decisions += 1;
                }
                END => {
                    let (k, off, eq) = (w[1] as usize, w[2] as usize, w[3] as usize);
                    if !(1..=self.seats).contains(&k)
                        || off.checked_add(2 * k).is_none_or(|e| e > self.ends.len())
                    {
                        return bad(format!("end {i}: {k} players at {off}"));
                    }
                    let outcomes = 3usize.pow(k as u32 - 1);
                    if eq
                        .checked_add(outcomes * self.seats)
                        .is_none_or(|e| e > self.eq.len())
                    {
                        return bad(format!("end {i}: equities at {eq}"));
                    }
                    let (players, order) =
                        (&self.ends[off..off + k], &self.ends[off + k..off + 2 * k]);
                    if players.iter().any(|&p| p as usize >= self.seats)
                        || order.iter().any(|&o| o as usize >= k)
                    {
                        return bad(format!("end {i}: players or order out of range"));
                    }
                    let mut seen = vec![false; k];
                    for &o in order {
                        if std::mem::replace(&mut seen[o as usize], true) {
                            return bad(format!("end {i}: order repeats a position"));
                        }
                    }
                }
                other => return bad(format!("node {i}: kind {other}")),
            }
        }
        if regs != self.reg_len || decisions == 0 {
            return bad(format!("regrets {regs} of {}", self.reg_len));
        }
        // The stack depth: the longest path of nodes (the pre-order makes one pass enough).
        let mut depth = vec![0usize; n];
        depth[0] = 1;
        let mut longest = 1;
        for i in 0..n {
            let w = &self.nodes[i * NODE_STRIDE..(i + 1) * NODE_STRIDE];
            if w[0] & 0xFF == DECISION {
                for a in 0..(w[1] & 0xFF) as usize {
                    let kid = self.kids[w[2] as usize + a] as usize;
                    depth[kid] = depth[kid].max(depth[i] + 1);
                    longest = longest.max(depth[kid]);
                }
            }
        }
        if longest > self.dmax {
            return bad(format!(
                "the tree is {longest} nodes deep, the stack holds {}",
                self.dmax
            ));
        }
        Ok(())
    }
}

/// What changes between batches: the regrets of every decision (f32; `regrets[reg_off + class * actions + a]`), or its given
/// strategy ([`FLAG_GIVEN`]; rows of `actions + 1`), and the exploration probability of every node (0 for an end, for plain
/// sampling and where the rows have their own).
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub regrets: Vec<f32>,
    pub pexp: Vec<f32>,
}

impl Snapshot {
    pub fn check(&self, plan: &Plan) -> Result<(), String> {
        if self.regrets.len() != plan.reg_len || self.pexp.len() != plan.node_count() {
            return Err(format!(
                "preflop mc gpu snapshot: {} regrets of {}, {} probabilities of {}",
                self.regrets.len(),
                plan.reg_len,
                self.pexp.len(),
                plan.node_count()
            ));
        }
        if self.regrets.iter().any(|r| r.is_nan())
            || self.pexp.iter().any(|p| !(0.0..=1.0).contains(p))
        {
            return Err(
                "preflop mc gpu snapshot: a NaN regret or a probability outside [0, 1]".into(),
            );
        }
        for w in plan.nodes.chunks(NODE_STRIDE) {
            if w[0] & 0xFF != DECISION || w[0] & FLAG_GIVEN == 0 {
                continue;
            }
            let n = (w[1] & 0xFF) as usize;
            let rows = &self.regrets[w[3] as usize..][..CLASSES * (n + 1)];
            // (No -0 either: the kernels' `max` may change its sign, and the log is compared to the bit.)
            let is_strategy = |row: &[f32]| {
                row.iter()
                    .all(|p| (0.0..=1.0).contains(p) && p.is_sign_positive())
                    && row[..n].iter().sum::<f32>() > 0.0
            };
            if !rows.chunks(n + 1).all(is_strategy) {
                return Err("preflop mc gpu snapshot: a nodelock's row is no strategy".into());
            }
        }
        Ok(())
    }

    /// The strategy given for `class` at `node`; `None` where the decision plays its regrets.
    pub fn given<'a>(&'a self, plan: &Plan, node: usize, class: usize) -> Option<&'a [f32]> {
        let w = &plan.nodes[node * NODE_STRIDE..(node + 1) * NODE_STRIDE];
        let n = (w[1] & 0xFF) as usize;
        (w[0] & FLAG_GIVEN != 0).then(|| &self.regrets[w[3] as usize + class * (n + 1)..][..n])
    }
}

/// One launch: the deals `0..deals` of a batch, whose streams derive from `key`, and room for `capacity` log entries.
#[derive(Clone, Copy, Debug)]
pub struct Launch {
    pub key: [u32; 2],
    pub deals: u32,
    pub capacity: u32,
}

/// What a launch returns.
#[derive(Clone, Debug, Default)]
pub struct BatchOut {
    /// `deals * seats` EVs, deal-major.
    pub ev: Vec<f32>,
    /// Entries the kernel tried to write (more than `capacity` means the log overflowed: [`FAULT_LOG`]).
    pub count: u32,
    /// The entries written, `min(count, capacity) * stride` words, in the device's order (see [`canonical`]).
    pub entries: Vec<u32>,
    pub fault: u32,
}

/// A device that runs the kernel: it only moves the arrays and runs it.
pub trait Backend {
    /// What it runs on ("safe reference twin", "CubeCL cuda: NVIDIA ...", "Metal: Apple M3 Pro").
    fn name(&self) -> String;
    /// Uploads the plan (once per solver).
    fn prepare(&mut self, plan: &Plan) -> Result<(), String>;
    /// One batch against a snapshot.
    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, String>;
    /// After a sampling: device memory that no buffer is in goes back, but for the little that may stay (`failed`: the device is dropped next).
    fn give_back(&mut self, _failed: bool) {}
}

/// The log's entries in the order the host applies them: by `(node, deal)`, which is a total order (a node is updated at
/// most once per deal). Returns the entries' start offsets in that order.
pub fn canonical(plan: &Plan, out: &BatchOut) -> Vec<usize> {
    use rayon::prelude::*;
    let stride = plan.stride();
    // Keys and offsets together, so the sort reads contiguous memory (a sort by a key looked up in the entries was the
    // largest part of the apply step on 6 million entries).
    let mut keyed: Vec<(u64, usize)> = (0..out.entries.len() / stride)
        .into_par_iter()
        .map(|e| {
            let at = e * stride;
            (
                (u64::from(out.entries[at]) << 32) | u64::from(out.entries[at + 1]),
                at,
            )
        })
        .collect();
    keyed.par_sort_unstable();
    keyed.into_iter().map(|(_, at)| at).collect()
}

/// What a launch of `deals` returned, checked before anything of it is applied, as proof that it ran: every EV written
/// (the backends mark them with [`gpu_fault::UNWRITTEN`] first) and finite, the log as long as its count says, every entry
/// of a decision, a deal and a hand class that exist with weights and values that are numbers, no update twice, an
/// update of the first decision by every deal (each deal walks through it, so a deal that did not run is missed), and every
/// update of a nodelocked decision made with the strategy given in `snap`, to the bit. Returns the [`canonical`] order.
pub fn check_out(
    plan: &Plan,
    snap: &Snapshot,
    deals: u32,
    out: &BatchOut,
) -> Result<Vec<usize>, String> {
    use rayon::prelude::*;
    let bad = |what: String| {
        Err(format!(
            "the preflop Monte Carlo kernel's result is broken: {what}"
        ))
    };
    if out.ev.len() != deals as usize * plan.seats {
        return bad(format!(
            "{} EVs of {}",
            out.ev.len(),
            deals as usize * plan.seats
        ));
    }
    gpu_fault::written(&out.ev, "the preflop Monte Carlo deals' EVs")?;
    let stride = plan.stride();
    if out.count < deals {
        return bad(format!("{} updates by {deals} deals", out.count));
    }
    if out.entries.len() != out.count as usize * stride {
        return bad(format!(
            "{} log words for {} entries",
            out.entries.len(),
            out.count
        ));
    }
    let wrong = out.entries.par_chunks(stride).position_any(|e| {
        let (node, class, kind) = (e[0] as usize, (e[2] & 0xFFFF) as usize, e[2] >> 16);
        if node >= plan.node_count() || e[1] >= deals || class >= CLASSES || kind > 1 {
            return true;
        }
        let w = &plan.nodes[node * NODE_STRIDE..(node + 1) * NODE_STRIDE];
        if w[0] & 0xFF != DECISION {
            return true;
        }
        let n = (w[1] & 0xFF) as usize;
        let mut total = 0f64;
        for a in 0..n {
            let (weight, value) = (
                f32::from_bits(e[3 + a]),
                f32::from_bits(e[3 + plan.amax + a]),
            );
            if !(weight.is_finite() && weight >= 0.0 && value.is_finite()) {
                return true;
            }
            total += weight as f64;
        }
        total <= 0.0
    });
    if let Some(at) = wrong {
        return bad(format!("log entry {at} is not an update of this tree"));
    }
    if plan.has_given() {
        let ignored = out.entries.par_chunks(stride).position_any(|e| {
            let given = snap.given(plan, e[0] as usize, (e[2] & 0xFFFF) as usize);
            given.is_some_and(|row| row.iter().zip(&e[3..]).any(|(p, &w)| p.to_bits() != w))
        });
        if let Some(at) = ignored {
            return bad(format!(
                "log entry {at} does not play the nodelock of decision {}",
                out.entries[at * stride]
            ));
        }
    }
    let order = canonical(plan, out);
    let key = |at: usize| (out.entries[at], out.entries[at + 1]);
    if order.par_windows(2).any(|p| key(p[0]) == key(p[1])) {
        return bad("a decision updated twice by one deal".into());
    }
    // In canonical order the first decision's updates come first, one per deal.
    if (0..deals).any(|deal| key(order[deal as usize]) != (0, deal)) {
        return bad("a deal without an update of the first decision".into());
    }
    Ok(order)
}

/// The kernel's name in the answer's `run` block, from what the device called itself ([`Backend::name`]).
pub fn kernel_name(device: &str) -> &'static str {
    if device.starts_with("Metal") {
        "metal-mc"
    } else {
        "cubecl-mc"
    }
}

/// Why a solver of this build cannot run its deals on the GPU, apart from what the solver itself refuses.
pub fn refusal(compat: theta_runtime::compat::Compat) -> Option<String> {
    if compat.is_hrc() {
        return Some("HRC's compatibility mode promises HRC's own bits (its sampler, its order); the GPU path is not that".into());
    }
    if !gpu_built() {
        return Some("this build has no preflop Monte Carlo GPU kernel (Metal: feature gpu, macOS; CubeCL: feature gpu-cubecl)".into());
    }
    None
}

/// Whether this build has a kernel (or a test put a backend in its place, [`inject_backend`]).
fn gpu_built() -> bool {
    cfg!(any(
        feature = "gpu-cubecl",
        all(feature = "gpu", target_os = "macos")
    )) || INJECTED.with(|i| i.borrow().is_some())
}

/// Makes a backend for [`inject_backend`].
pub type MakeBackend = std::rc::Rc<dyn Fn() -> Result<Box<dyn Backend>, String>>;

/// Tests: on this thread `make` stands in for the build's own device from now on (an error: a machine without one), so the
/// whole path from the device decision to the answer can be run, and made to fail, on any machine (the safe twin is a
/// backend). `None`: the build's own device again.
#[doc(hidden)]
pub fn inject_backend(make: Option<MakeBackend>) {
    INJECTED.with(|i| *i.borrow_mut() = make);
    BACKEND.with(|b| *b.borrow_mut() = None);
}

/// The device to run on: native Metal on a Mac (feature `gpu`; `THETA_GPU_KERNEL=cubecl` takes CubeCL there), else
/// CubeCL (CUDA, Vulkan). Errors: no device.
pub fn backend() -> Result<Box<dyn Backend>, String> {
    if let Some(make) = INJECTED.with(|i| i.borrow().clone()) {
        return make();
    }
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    {
        if std::env::var("THETA_GPU_KERNEL").map_or(true, |k| !k.eq_ignore_ascii_case("cubecl")) {
            return Ok(Box::new(metal::MetalBackend::new()?));
        }
    }
    #[cfg(feature = "gpu-cubecl")]
    {
        return Ok(Box::new(cubecl_backend::CubeclBackend::new()?));
    }
    #[allow(unreachable_code)]
    Err("this build has no preflop Monte Carlo GPU kernel (Metal: feature gpu, macOS; CubeCL: feature gpu-cubecl)".into())
}

thread_local! {
    /// The backend a test put in place of the device's ([`inject_backend`]).
    static INJECTED: std::cell::RefCell<Option<MakeBackend>> = const { std::cell::RefCell::new(None) };
    /// The calling thread's device, made on its first launch and kept (Metal's objects are not `Send`; CubeCL's client is
    /// the process's one). A failed launch drops it: a fresh one next time.
    static BACKEND: std::cell::RefCell<Option<Box<dyn Backend>>> = const { std::cell::RefCell::new(None) };
}

/// `f` on the calling thread's device ([`backend`], made on first use). The memory goes back here and not when the device is dropped: that is at
/// the thread's end, where waiting for CubeCL's own thread can hang (Windows) or find it gone, and a thread may live long after its last deal.
pub fn with_backend<R>(f: impl FnOnce(&mut dyn Backend) -> Result<R, String>) -> Result<R, String> {
    BACKEND.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(backend()?);
        }
        let device = slot.as_mut().expect("made above");
        let r = f(device.as_mut());
        device.give_back(r.is_err());
        if r.is_err() {
            *slot = None;
        }
        r
    })
}

/// Whether this build and machine have a device for the kernel.
pub fn ready() -> Result<(), String> {
    backend().map(|_| ())
}

/// Whether device warnings are on (`THETA_DEVICE_WARNINGS` not `off`: the test suite's setting).
fn warnings_on() -> bool {
    !std::env::var("THETA_DEVICE_WARNINGS").is_ok_and(|v| v.eq_ignore_ascii_case("off"))
}

/// The class of a Monte Carlo run, for the tuned device table:
/// `preflop.mc/<players>/preflop/<size>/<payoff>/none/f32[+locked]+tree=<pushfold|raise>`, the size from the tree's bytes, `payoff` chipev or icm
/// (every tournament model), `push`: every decision has two actions, `locked`: a nodelock or a frequency target is on the hand.
pub fn class(players: usize, tree_bytes: u64, tournament: bool, push: bool, locked: bool) -> Class {
    let class = Class::preflop(
        "preflop.mc",
        players.min(255) as u8,
        tree_bytes,
        if tournament { "icm" } else { "chipev" },
    )
    .with_extra(&format!("tree={}", if push { "pushfold" } else { "raise" }));
    if locked {
        class.with_extra(LOCKED)
    } else {
        class
    }
}

/// The extra of a hand with nodelocks or frequency targets.
pub const LOCKED: &str = "locked";

/// The device of a Monte Carlo run of `class` in mode `compat`: the shared decision (`requested` as
/// `theta_runtime::device::requested` gives it: auto takes the tuned file's measured pick for the exact class, an
/// unmeasured class or no file stays on the CPU) with this kernel's refusals; `why_not` is why these deals cannot run
/// there, as the answer says it (`None`: they can): what [`crate::mc::McSolver::gpu_refusal`] found, what the call asks
/// for, a missing device. No split form: device both is refused with the reason and auto decides.
pub fn decide(
    requested: theta_runtime::device::Wanted,
    class: &Class,
    compat: theta_runtime::compat::Compat,
    why_not: Option<String>,
) -> Result<Decision, String> {
    let why = refusal(compat).or(why_not);
    let cx = Context {
        gpu_worth_telling: warnings_on() && ready().is_ok(),
        gpu_built: gpu_built(),
        warn_on_refusal: !compat.is_hrc(),
        ..Context::default()
    };
    let refusals = Refusals { gpu: why, split: Some("the CPU+GPU split is not on the Monte Carlo engine (device gpu runs the deals on the GPU)".into()) };
    theta_runtime::device::decide(requested, class, &refusals, &cx)
}
