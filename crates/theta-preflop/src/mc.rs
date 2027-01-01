//! Monte Carlo solver: counterfactual regret minimisation on sampled deals.
//!
//! Ported from HRC classes `mn` (the sampling loop), `mf` / `mh` (decision
//! and end nodes), `mg` (the root of a calculation with ranges), `ml` (tree
//! builder), `mE`, `mA`, `mB`, `mD` (the regret stores), `mv` (regret
//! matching), `lV` (one sampled deal), `lu` (dealer), `lw` (range sampler)
//! and `me` (showdown outcomes), with the xoshiro256** generator of Apache
//! Commons RNG that HRC deals with.
//!
//! Where the enumerated solver ([`crate::nash`]) works with exact all-in
//! equities between hand classes and is limited to three players per pot,
//! this one deals actual cards: every iteration deals hole cards and a
//! board, walks the tree once and updates the regrets of the hand classes
//! that were dealt. Any number of players can reach a showdown.
//!
//! After the flop a player's hand is not identified by its class but by a
//! "bucket" that a card abstraction assigns to hole cards on a board
//! ([`Buckets`]); regrets are kept per bucket.
//!
//! A calculation can also start on the flop, turn or river ("postflop
//! calculation", [`McSolver::with_subtree`]): the tree begins after given
//! actions, the board cards so far are fixed and each player's hand is
//! drawn from a range ([`Subtree`]).
//!
//! Iterations are weighted linearly (iteration `t` counts `t` times), and
//! the strategy reported for a node is the weighted average of the
//! strategies played there.

use crate::betting::{end_state, format_path, Action, ActionKind, Compat, HandSetup, Position};
use crate::eval::evaluate;
use crate::hands::{combos, NUM_CLASSES};
use crate::nash::{children, settle, EndSet, EquityModel, Valuation};
use crate::tree::{CheckRules, PostflopRules, TreeRules};
use std::sync::atomic::{AtomicU64, Ordering};

mod accuracy;
pub mod boardlock;
mod gpu;
pub use gpu::{GpuPath, GpuRun};
mod branch;
/// The "Bunching" tab of HRC's node dialog: theta-cards' panel over this engine's actions and generator.
pub mod bunching {
    use super::{McSolver, Rng};
    use crate::betting::Action;
    use crate::hands::NUM_CLASSES;
    use theta_cards::bunching::panel;
    pub use theta_cards::bunching::panel::{baseline_density, baseline_remaining};

    /// One action of the line with its counters.
    pub type Step = panel::Step<Action>;
    /// The panel's state for one node.
    pub type Bunching = panel::Panel<Action>;

    impl panel::Seat for Action {
        fn seat(&self) -> u8 {
            self.player
        }
    }

    impl panel::Draw for Rng {
        fn below(&mut self, n: u32) -> u32 {
            Rng::below(self, n)
        }
        fn next_double(&mut self) -> f64 {
            Rng::next_double(self)
        }
    }

    /// The line that leads to `node` (`BunchingPanel`'s constructor). The
    /// node must be below a decision before the flop, as in HRC's dialog.
    pub fn new(solver: &McSolver, node: usize) -> Result<Bunching, String> {
        if node >= solver.nodes.len() {
            return Err(format!("there is no node {node}"));
        }
        let line = solver.line_to(node);
        let Some(&(parent, _)) = line.last() else {
            return Err("select a node below the root: the panel shows the line of actions that leads to it".into());
        };
        if solver.nodes[parent].decision().expect("a parent is a decision").street != 0 {
            return Err("bunching is shown for an action of a decision before the flop".into());
        }
        let mut steps = Vec::with_capacity(line.len());
        for (i, &(decision, action)) in line.iter().enumerate() {
            let d = solver.nodes[decision].decision().expect("a parent is a decision");
            if d.buckets() != NUM_CLASSES {
                return Err("a preflop decision without hand classes".into());
            }
            let child = line.get(i + 1).map_or(node, |&(next, _)| next);
            steps.push((solver.nodes[child].edge[0], solver.action_strategy(decision, action), solver.reach_classes(child, d.actor)));
        }
        Ok(Bunching::from_line(solver.setup.players(), steps, solver.setup.compat))
    }
}
mod convergence;
pub mod memory;
pub mod progress;
pub mod linestats;
pub mod live;
mod lookahead;
mod moved;
pub mod settled;
pub mod playout;
mod prune;
pub mod realization;
mod ranges;
mod runouts;
mod saved;
mod view;

pub use branch::{remove_known_board, saved_prefix, saved_strategy, Branch};
pub use accuracy::{Accuracy, Gain};
pub use moved::{Learnt, Moved, COMMON};
pub use convergence::Convergence;
pub use memory::{LockPlan, OwnSize, PlannedLocks, TreeSize};
pub use progress::{Progress, RunControl, TimeLeft};

pub use ranges::{mask_range, sample_weighted, Subtree};
pub use view::{mean_of_the_solved, or_nothing, saved_updated, NOT_SOLVED};
use ranges::RangeDealer;

/// Maps hole cards on a board to a bucket index, per street (HRC `oj`).
/// Preflop the buckets are always the 169 hand classes.
pub trait Buckets: Send + Sync {
    /// Number of buckets on a street (1 = flop, 2 = turn, 3 = river).
    fn count(&self, street: usize) -> usize;
    /// Number of buckets of one player on a street, where the players are
    /// numbered separately (`oj.a(int, int)`); a decision keeps this many
    /// strategies.
    fn count_for(&self, street: usize, _player: usize) -> usize {
        self.count(street)
    }
    /// The bucket of each player, given every player's combo index and the
    /// boards after flop, turn and river (`boards[0]` is empty).
    fn of(&self, street: usize, hands: &[usize], boards: &[u64; 4]) -> Vec<usize>;
    /// Whether a bucket after the flop is simply the preflop hand class.
    fn by_class(&self) -> bool {
        false
    }
    /// Bytes of the tables behind the buckets of each street, measured
    /// (`[0]` is preflop: none).
    fn table_bytes(&self) -> [u64; 4] {
        [0; 4]
    }
}

/// HRC's own abstractions: one precomputed table per street for a whole
/// hand, or those built for the board and ranges of a subtree. A player who
/// is dealt a hand outside the range the abstraction was built for has no
/// bucket (-1, here `usize::MAX`); such a player has no decision.
impl Buckets for crate::abstraction::AbstractionSet {
    fn count(&self, street: usize) -> usize {
        self.num_buckets(street).max(0) as usize
    }

    fn count_for(&self, street: usize, player: usize) -> usize {
        self.player_buckets(street, player)
    }

    fn table_bytes(&self) -> [u64; 4] {
        std::array::from_fn(|street| self.street(street).map_or(0, |a| a.heap_bytes() as u64))
    }

    fn of(&self, street: usize, hands: &[usize], boards: &[u64; 4]) -> Vec<usize> {
        let hands: Vec<i32> = hands.iter().map(|&h| h as i32).collect();
        let mut out = vec![0; hands.len()];
        let found = self.fill_hand_buckets(street, boards, &hands, &mut out);
        assert!(matches!(found, Ok(true)), "no buckets on street {street}: {found:?}");
        out.into_iter().map(|bucket| bucket as usize).collect()
    }
}

/// The simplest abstraction: the bucket is the hand class on every street,
/// whatever the board. Not one of HRC's; it ignores how a hand connects with
/// the board, so the postflop strategies it yields are crude.
pub struct ClassBuckets;

impl Buckets for ClassBuckets {
    fn by_class(&self) -> bool {
        true
    }

    fn count(&self, _street: usize) -> usize {
        NUM_CLASSES
    }

    fn of(&self, _street: usize, hands: &[usize], _boards: &[u64; 4]) -> Vec<usize> {
        hands.iter().map(|&h| combos().class[h] as usize).collect()
    }
}

/// What a count mixed into a seed counts ([`McSolver::run_seed`], [`McSolver::branch_seed`]): equal counts of two kinds give two seeds.
#[derive(Clone, Copy)]
#[repr(u64)]
enum SeedOf {
    /// The updates of all decisions.
    Run = u64::MAX,
    /// The deals before a reset.
    Reset = u64::MAX - 1,
    /// The updates of the decision a branch solve starts at.
    Branch = u64::MAX - 2,
    /// The updates of all decisions, for the deals that measure them.
    Measure = u64::MAX - 3,
}

/// xoshiro256**, with the derived methods of Commons RNG 1.6 (`XoShiRo256StarStar`, `LongProvider`).
#[derive(Debug, Clone)]
pub struct Rng {
    state: [u64; 4],
    /// The unused upper half of the last 64-bit output, served by the next `next_int`.
    spare_int: Option<u32>,
}

impl Rng {
    pub fn new(state: [u64; 4]) -> Self {
        Rng { state, spare_int: None }
    }

    /// A generator for worker `index`, derived from `seed` with SplitMix64.
    pub fn for_worker(seed: u64, index: u64) -> Self {
        let mut x = seed ^ index.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next = || {
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        Rng::new([next(), next(), next(), next()])
    }

    pub(crate) fn next_long(&mut self) -> u64 {
        let [s0, s1, s2, s3] = &mut self.state;
        let result = s1.wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = *s1 << 17;
        *s2 ^= *s0;
        *s3 ^= *s1;
        *s1 ^= *s2;
        *s0 ^= *s3;
        *s2 ^= t;
        *s3 = s3.rotate_left(45);
        result
    }

    fn next_int(&mut self) -> u32 {
        match self.spare_int.take() {
            Some(high) => high,
            None => {
                let bits = self.next_long();
                self.spare_int = Some((bits >> 32) as u32);
                bits as u32
            }
        }
    }

    /// Uniform in `0..n` (`UniformRandomProviderSupport.nextInt`, Lemire's method).
    fn below(&mut self, n: u32) -> u32 {
        let mut m = self.next_int() as u64 * n as u64;
        let mut low = m & 0xFFFF_FFFF;
        if low < n as u64 {
            let threshold = (1u64 << 32) % n as u64;
            while low < threshold {
                m = self.next_int() as u64 * n as u64;
                low = m & 0xFFFF_FFFF;
            }
        }
        (m >> 32) as u32
    }

    /// Uniform in `[0, 1)`.
    fn next_double(&mut self) -> f64 {
        (self.next_long() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }
}

/// How a traversal chooses which actions to follow (`lW`, `lX`, `lY`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sampling {
    /// Follow the current strategy.
    Plain,
    /// Also take a random action now and then, less often as a node is visited more.
    Explore,
    /// As `Explore`, and at the updating player's own decisions sometimes
    /// follow a single action instead of trying all. HRC's default.
    #[default]
    Pruned,
}

/// One `f64` that several threads may add to (HRC uses a `VarHandle` on a `double[]`).
struct Cell(AtomicU64);

impl Cell {
    fn new() -> Self {
        Cell(AtomicU64::new(0f64.to_bits()))
    }

    fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }

    fn set(&self, value: f64) {
        self.0.store(value.to_bits(), Ordering::Relaxed);
    }

    /// `add` for a cell no other thread writes meanwhile ([`Worker::shared`] false): a plain
    /// load and store, the bits the first `compare_exchange` of [`Self::add`] would store.
    #[inline(always)]
    fn add_owned(&self, delta: f64) {
        self.set(self.get() + delta);
    }

    /// `add`, or [`Self::add_owned`] when `shared` is false.
    #[inline(always)]
    fn add_in(&self, delta: f64, shared: bool) {
        if shared {
            self.add(delta)
        } else {
            self.add_owned(delta)
        }
    }

    fn add(&self, delta: f64) {
        let mut current = self.0.load(Ordering::Relaxed);
        loop {
            let next = (f64::from_bits(current) + delta).to_bits();
            match self.0.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => return,
                Err(seen) => current = seen,
            }
        }
    }
}

/// How a decision node keeps what it learns (HRC's `NodeStrategyStore`s).
/// All start with the update counter and keep `actions` regrets per bucket;
/// they differ in which strategy sums they add.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreKind {
    /// `mE`, type 23, preflop: per bucket the regrets, the sum of the
    /// weights they were updated with, and the strategy sums.
    BucketSums,
    /// `mA`, type 25, after the flop in a whole hand: strategy sums for the
    /// node only, then the regrets of each bucket. The strategy of a bucket
    /// is read from its regrets.
    NodeSums,
    /// `mB`, type 27, in a subtree on a street with a precomputed
    /// abstraction: strategy sums for the node, then per bucket the regrets
    /// and the strategy sums.
    NodeAndBucketSums,
    /// `mD`, type 31, in a subtree on the other streets: strategy sums for
    /// the node, then per bucket the regrets, the weight and the strategy sums.
    Full,
    /// `mz`, type 63, a node with a "frequency lock": laid out as
    /// [`StoreKind::Full`], but what it keeps in place of regrets are sums
    /// of action values, and it plays the best action after adding an
    /// "edge" to each that is steered towards target frequencies
    /// ([`Decision::set_targets`]).
    Target,
}

impl StoreKind {
    /// HRC's code for the layout (`NodeStrategyStore.c()`), as save files have it.
    pub fn code(self) -> u32 {
        match self {
            StoreKind::BucketSums => 23,
            StoreKind::NodeSums => 25,
            StoreKind::NodeAndBucketSums => 27,
            StoreKind::Full => 31,
            StoreKind::Target => 63,
        }
    }

    pub fn from_code(code: u32) -> Option<Self> {
        [StoreKind::BucketSums, StoreKind::NodeSums, StoreKind::NodeAndBucketSums, StoreKind::Full, StoreKind::Target]
            .into_iter()
            .find(|kind| kind.code() == code)
    }

    /// Values a saved node has before the counter: for [`StoreKind::Target`]
    /// the targets, the lowest and highest action value seen, the edges and
    /// the code of the kind the node had before.
    fn prefix(self, actions: usize) -> usize {
        if self == StoreKind::Target {
            2 * actions + 3
        } else {
            0
        }
    }

    /// Whether the node as a whole has strategy sums, in cells `1..=actions`.
    fn node_sums(self) -> bool {
        self != StoreKind::BucketSums
    }

    /// Whether a bucket has the sum of its update weights after its regrets.
    fn weight(self) -> bool {
        matches!(self, StoreKind::BucketSums | StoreKind::Full | StoreKind::Target)
    }

    /// Whether the node sums are added up outside HRC's array (see `Store::written`).
    fn sums_apart(self) -> bool {
        matches!(self, StoreKind::Full | StoreKind::Target)
    }

    /// Whether a bucket has strategy sums, after its regrets and weight.
    fn bucket_sums(self) -> bool {
        self != StoreKind::NodeSums
    }

    /// Cells before the first bucket.
    fn header(self, actions: usize) -> usize {
        1 + if self.node_sums() { actions } else { 0 }
    }

    /// Cells of one bucket.
    fn row(self, actions: usize) -> usize {
        actions + usize::from(self.weight()) + if self.bucket_sums() { actions } else { 0 }
    }
}

/// Regrets and strategy sums of one decision node, laid out as HRC saves
/// them: the update counter, the node's strategy sums if the kind has them,
/// then one row per bucket.
struct Store {
    actions: usize,
    kind: StoreKind,
    data: Vec<Cell>,
    /// Exact number of updates; except for [`StoreKind::NodeSums`],
    /// `data[0]` follows it with some delay.
    visits: AtomicU64,
    /// [`StoreKind::Full`] and [`StoreKind::Target`] only: the node's
    /// strategy sums as they were when the node was last written out or
    /// read in. HRC adds to these sums outside its array (`mD` has a
    /// `DoubleAdder` per action) and copies them in at those moments only;
    /// a reset starts again from the copy.
    written: Vec<Cell>,
    /// [`StoreKind::Target`] only.
    target: Option<Target>,
}

/// What a node with a frequency lock keeps besides (`mz`).
struct Target {
    /// The frequency wanted of each action; NaN for an action without one.
    wanted: Vec<f64>,
    /// The lowest and the highest action value seen in an update.
    low: Cell,
    high: Cell,
    /// The edge of each action, added to its value when the best action is
    /// chosen: it grows while the action is played less than wanted.
    edge: Vec<Cell>,
    /// The edges as the node plays by them: a copy of `edge` that is only
    /// brought up to date now and then.
    edge_played: Vec<Cell>,
    /// Code of the kind the node had before (0 for a node created as it is).
    origin: u32,
}

impl Target {
    fn new(wanted: &[f64], edge: &[f64], origin: u32) -> Self {
        let cells = |values: &[f64]| -> Vec<Cell> {
            values
                .iter()
                .map(|&v| {
                    let cell = Cell::new();
                    cell.set(v);
                    cell
                })
                .collect()
        };
        let (low, high) = (Cell::new(), Cell::new());
        low.set(f64::from(f32::MAX));
        // Java's Float.MIN_VALUE: the smallest positive float, not the most negative.
        high.set(f64::from(f32::from_bits(1)));
        Target { wanted: wanted.to_vec(), low, high, edge: cells(edge), edge_played: cells(edge), origin }
    }
}

impl Store {
    fn new(buckets: usize, actions: usize, kind: StoreKind) -> Self {
        let size = kind.header(actions) + kind.row(actions) * buckets;
        let written = if kind.sums_apart() { actions } else { 0 };
        let none = vec![f64::NAN; actions];
        Store {
            actions,
            kind,
            data: (0..size).map(|_| Cell::new()).collect(),
            visits: AtomicU64::new(0),
            written: (0..written).map(|_| Cell::new()).collect(),
            target: (kind == StoreKind::Target).then(|| Target::new(&none, &vec![0.0; actions], 0)),
        }
    }

    /// The counter, the node sums and the edges restart from what the array
    /// holds (`mD.b()`, `mz.b()`).
    fn read_in(&self) {
        self.visits.store(self.data[0].get().round() as u64, Ordering::Relaxed);
        for (a, cell) in self.written.iter().enumerate() {
            self.data[1 + a].set(cell.get());
        }
        if let Some(target) = &self.target {
            for (edge, played) in target.edge.iter().zip(&target.edge_played) {
                edge.set(played.get());
            }
        }
    }

    /// What HRC does before it saves a node or shows its overall strategy
    /// (`mE.a()`, `mB.a()`, `mD.a()`): the counter in the array catches up
    /// with the exact one, and so do the node sums of [`StoreKind::Full`].
    fn write_out(&self) {
        if self.kind != StoreKind::NodeSums {
            self.data[0].set(self.visits.load(Ordering::Relaxed) as f64);
        }
        for (a, cell) in self.written.iter().enumerate() {
            cell.set(self.data[1 + a].get());
        }
        if let Some(target) = &self.target {
            for (edge, played) in target.edge.iter().zip(&target.edge_played) {
                played.set(edge.get());
            }
        }
    }

    /// The strategy of a node with a frequency lock (`mz.a(int, boolean,
    /// double[], int)`): always the one action whose mean value so far plus
    /// its edge is highest; the first one while the bucket has no values.
    fn best_action(&self, target: &Target, bucket: usize, never_first: bool, out: &mut [f64]) {
        let n = self.actions;
        let base = self.regrets(bucket);
        let weight = self.data[base + n].get();
        let value = |a: usize| {
            let mean = if weight <= 0.0 { f64::NAN } else { (self.data[base + a].get() - self.data[base].get()) / weight };
            mean + target.edge_played[a].get()
        };
        let first = usize::from(never_first);
        let mut best = first;
        for a in first..n {
            if value(best) < value(a) {
                best = a;
            }
        }
        out[..n].fill(0.0);
        out[best] = 1.0;
    }

    /// One update of a node with a frequency lock (`mz.a(ma, double[], int,
    /// int, double, double)`). The action values are added up unweighted by
    /// time; the edge of each action with a target moves by the distance of
    /// the strategy played from the target, scaled by the spread of the
    /// values seen and shrinking as the node is visited more.
    fn update_target(&self, target: &Target, rng: &mut Rng, buffer: &[f64], at: usize, bucket: usize, weight: f64, reach: f64, shared: bool) {
        let n = self.actions;
        let (strategy, evs) = (&buffer[at..at + n], &buffer[at + n..at + 2 * n]);
        let mut ev = 0.0;
        for a in 0..n {
            if strategy[a] > 0.0 {
                ev += strategy[a] * evs[a];
            }
        }
        let base = self.regrets(bucket);
        let visits = self.count_visit(shared);
        let mut time = 1.0 + self.data[0].get();
        if rng.next_int() as i32 % (time.sqrt().floor() as i32) == 0 {
            time = visits as f64;
            self.data[0].set(time);
        }
        for a in 0..n {
            self.data[base + a].add_in(weight * (evs[a] - ev), shared);
            self.data[base + n + 1 + a].add_in(time * strategy[a], shared);
        }
        self.data[base + n].add_in(weight, shared);
        if reach > 0.0 {
            let copy = rng.next_int() as i32 % (time.sqrt().sqrt().floor() as i32) == 0;
            let step = reach / crate::jmath::pow(time, 1.0 / 2f64.sqrt());
            for &value in evs {
                if value < target.low.get() {
                    target.low.set(value);
                }
                if value > target.high.get() {
                    target.high.set(value);
                }
            }
            let spread = (target.high.get() - target.low.get()).max(0.0);
            for a in 0..n {
                if !target.wanted[a].is_nan() {
                    target.edge[a].add_in(spread * step * (target.wanted[a] - strategy[a]), shared);
                    if copy {
                        target.edge_played[a].set(target.edge[a].get());
                    }
                }
            }
            let reach = reach * time;
            for a in 0..n {
                self.data[1 + a].add_in(reach * strategy[a], shared);
            }
        }
    }

    /// Counts one update and returns the count: an atomic add, or with `shared` false (no other
    /// thread updates this store meanwhile) a plain load and store of the same value.
    #[inline(always)]
    fn count_visit(&self, shared: bool) -> u64 {
        if shared {
            self.visits.fetch_add(1, Ordering::Relaxed) + 1
        } else {
            let visits = self.visits.load(Ordering::Relaxed) + 1;
            self.visits.store(visits, Ordering::Relaxed);
            visits
        }
    }

    fn buckets(&self) -> usize {
        (self.data.len() - self.kind.header(self.actions)) / self.kind.row(self.actions)
    }

    /// Index of the first regret of a bucket.
    fn regrets(&self, bucket: usize) -> usize {
        self.kind.header(self.actions) + self.kind.row(self.actions) * bucket
    }

    /// Index of the first strategy sum of a bucket, for the kinds that have them.
    fn sums(&self, bucket: usize) -> Option<usize> {
        self.kind.bucket_sums().then(|| self.regrets(bucket) + self.actions + usize::from(self.kind.weight()))
    }

    /// Regret matching (`mv`): play each action in proportion to its
    /// positive regret. With `never_first` the first action is never played;
    /// HRC uses that where folding is offered although checking is free.
    fn current(&self, bucket: usize, never_first: bool, out: &mut [f64]) {
        if let Some(target) = &self.target {
            return self.best_action(target, bucket, never_first, out);
        }
        match_regrets(&self.data, self.regrets(bucket), self.actions, never_first, out);
    }

    /// One regret update (`a(ma, double[], int, int, double, double)` of
    /// `mE`, `mA`, `mB` and `mD`). `buffer[at..at + n]` is the strategy that
    /// was played and the next `n` values are the EV of each action.
    /// Regrets are weighted by `weight` and the node's strategy sums by
    /// `reach`, the updating player's probability of getting here; both
    /// also by the number of updates so far.
    fn update(&self, rng: &mut Rng, buffer: &[f64], at: usize, bucket: usize, weight: f64, reach: f64, shared: bool) {
        if weight <= 0.0 {
            return;
        }
        if let Some(target) = &self.target {
            return self.update_target(target, rng, buffer, at, bucket, weight, reach, shared);
        }
        let n = self.actions;
        let (strategy, evs) = (&buffer[at..at + n], &buffer[at + n..at + 2 * n]);
        let mut ev = 0.0;
        for a in 0..n {
            if strategy[a] > 0.0 {
                ev += strategy[a] * evs[a];
            }
        }
        let base = self.regrets(bucket);
        let visits = self.count_visit(shared);
        let mut time = 1.0 + self.data[0].get();
        if self.kind == StoreKind::NodeSums {
            self.data[0].add_in(1.0, shared);
        } else if rng.next_int() as i32 % (time.sqrt().floor() as i32) == 0 {
            // The counter is only read exactly now and then.
            time = visits as f64;
            self.data[0].set(time);
        }
        let weight = weight * time;
        for a in 0..n {
            self.data[base + a].add_in(weight * (evs[a] - ev), shared);
        }
        if self.kind.weight() {
            self.data[base + n].add_in(weight, shared);
        }
        if let Some(sums) = self.sums(bucket) {
            for a in 0..n {
                self.data[sums + a].add_in(time * strategy[a], shared);
            }
        }
        if self.kind.node_sums() && reach > 0.0 {
            let reach = reach * time;
            for a in 0..n {
                self.data[1 + a].add_in(reach * strategy[a], shared);
            }
        }
    }

    /// The strategy of a bucket (`NodeStrategyStore.a(int)`): its strategy
    /// sums, normalised (the average strategy), or for the kind without
    /// them its positive regrets, normalised.
    fn average(&self, bucket: usize) -> Vec<f64> {
        let n = self.actions;
        let base = self.sums(bucket).unwrap_or(self.regrets(bucket));
        let mut out: Vec<f64> = (0..n).map(|a| self.data[base + a].get().max(0.0)).collect();
        let sum: f64 = out.iter().sum();
        if sum > 0.0 {
            out.iter_mut().for_each(|v| *v /= sum);
        } else {
            out.fill(1.0 / n as f64);
        }
        out
    }
}

/// Makes the rows of a store ([`StoreKind`]: from its counter on) fit for single precision. Each reset scales what was learnt by 1e-20 ([`Decision::reset`]):
/// after two or three of them a row is below what an `f32` holds, and a file had zeros, read as every action equally often. Only the proportions of such a
/// row mean anything (one new deal outweighs it), so it is written larger, by a power of two that changes no digit: about where one reset leaves a row. A
/// row a reset did not take so far is written as it is, an empty one stays empty.
fn narrow(kind: StoreKind, actions: usize, data: &mut [f64]) {
    // (Its smaller numbers still have all their digits down to 2^-26 of the largest.)
    const LEAST: i32 = -100;
    let len = data.len();
    let mut row = |range: std::ops::Range<usize>| {
        let cells = &mut data[range];
        let most = cells.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        if most > 0.0 && most < 2f64.powi(LEAST) {
            // (In two steps: the factor itself may be more than a double holds.)
            let up = -66 - most.log2().floor() as i32;
            cells.iter_mut().for_each(|v| *v = *v * 2f64.powi(up / 2) * 2f64.powi(up - up / 2));
        }
    };
    if kind.node_sums() {
        row(1..1 + actions);
    }
    let (header, size) = (kind.header(actions), kind.row(actions));
    // The regrets go with their weight: a frequency lock reads the mean from the two.
    let regrets = actions + usize::from(kind.weight());
    for base in (header..len).step_by(size) {
        row(base..base + regrets);
        if kind.bucket_sums() {
            row(base + regrets..base + size);
        }
    }
}

/// What the sampling walk reads of one node, packed so that four fit in a 128-byte cache line
/// (`Node` is several lines and points elsewhere for its children, store and locks). Built
/// from the tree at the start of every sampling call ([`WalkIndex::new`]), so it is never out
/// of date: the tree cannot change while it is borrowed for the sampling.
#[derive(Clone, Copy)]
struct Hot<'a> {
    /// The decision's `store.data` (counter, sums, regrets); empty for an end.
    data: &'a [Cell],
    /// Where the decision's children start in [`WalkIndex::kids`].
    kids: u32,
    /// `store.regrets(bucket) == header + row * bucket`.
    header: u32,
    row: u32,
    actions: u8,
    actor: u8,
    street: u8,
    flags: u8,
}

const HOT_DECISION: u8 = 1;
const HOT_CHECK_CONTINUES: u8 = 2;
const HOT_FOLD_DESPITE_CHECK: u8 = 4;
/// Neither locked nor with a frequency target: its strategy is plain regret matching
/// ([`match_regrets`]), worked out from the index alone. Other decisions take the full path.
const HOT_PLAIN: u8 = 8;

/// The tree as the sampling walk sees it ([`Hot`]), with every decision's children in one
/// array. The walk through it does exactly what the walk through the nodes does: same values,
/// same order, same random draws; only where it reads them from differs.
struct WalkIndex<'a> {
    hot: Vec<Hot<'a>>,
    kids: Vec<u32>,
}

impl<'a> WalkIndex<'a> {
    /// `None` for a tree whose sizes do not fit the packed fields; it is then walked as before.
    fn new(nodes: &'a [Node]) -> Option<Self> {
        #[cfg(test)]
        if tests::OLD_WALK.with(|f| f.get()) {
            return None;
        }
        let mut hot = Vec::with_capacity(nodes.len());
        let mut kids: Vec<u32> = Vec::new();
        for node in nodes {
            hot.push(match &node.kind {
                NodeKind::End(_) => Hot { data: &[], kids: 0, header: 0, row: 0, actions: 0, actor: 0, street: 0, flags: 0 },
                NodeKind::Decision(d) => {
                    let n = d.children.len();
                    let store = &d.store;
                    let plain = !d.is_locked() && store.target.is_none() && store.actions == n;
                    let mut flags = HOT_DECISION;
                    if d.check_continues {
                        flags |= HOT_CHECK_CONTINUES;
                    }
                    if d.fold_despite_check {
                        flags |= HOT_FOLD_DESPITE_CHECK;
                    }
                    if plain {
                        flags |= HOT_PLAIN;
                    }
                    let start = u32::try_from(kids.len()).ok()?;
                    for &child in &d.children {
                        kids.push(u32::try_from(child).ok()?);
                    }
                    Hot {
                        data: &store.data,
                        kids: start,
                        header: u32::try_from(store.kind.header(store.actions)).ok()?,
                        row: u32::try_from(store.kind.row(store.actions)).ok()?,
                        actions: u8::try_from(n).ok()?,
                        actor: u8::try_from(d.actor).ok()?,
                        street: u8::try_from(d.street).ok()?,
                        flags,
                    }
                }
            });
        }
        Some(WalkIndex { hot, kids })
    }
}

/// Regret matching on the `n` regrets at `data[base..]`: [`Store::current`] without a target.
/// The store and the sampling walk's fast path ([`WalkIndex`]) both call it, so both run the
/// same code.
fn match_regrets(data: &[Cell], base: usize, n: usize, never_first: bool, out: &mut [f64]) {
    let regret = |a: usize| data[base + a].get();
    let first = usize::from(never_first);
    if never_first {
        out[0] = 0.0;
    }
    let mut sum = 0.0;
    for a in first..n {
        out[a] = regret(a).max(0.0);
        sum += out[a];
    }
    if sum > 0.0 {
        for value in &mut out[first..n] {
            *value /= sum;
        }
    } else if !never_first {
        out[..n].fill(1.0 / n as f64);
    } else if n == 2 {
        out[1] = 1.0;
    } else if n == 3 && regret(1) == regret(2) {
        out[1] = 0.5;
        out[2] = 0.5;
    } else {
        // The least bad of the remaining actions.
        let mut best = 1;
        for a in 2..n {
            if regret(a) > regret(best) {
                best = a;
            }
        }
        out[best] = 1.0;
    }
}

pub struct Decision {
    pub actor: usize,
    /// 0 preflop, 1 flop, 2 turn, 3 river.
    pub street: usize,
    pub children: Vec<usize>,
    store: Store,
    /// The first action is a fold although the second is a check (see [`Store::current`]).
    fold_despite_check: bool,
    /// ... and the check does not end the hand.
    check_continues: bool,
    /// Actions fixed to a frequency per bucket (`my`); `None` for the rest.
    locks: Vec<Option<Vec<f64>>>,
    /// Updates that [`Self::visits`] leaves out: those of warm-up rounds ([`McSolver::count_from_here`]).
    /// 32 bits, in what was padding: a warm-up past 4 billion updates of one decision would show the rest.
    warm_up: u32,
    /// Each bucket's regrets and weight at the end of the warm-up: [`Self::action_values`] is what came after. Empty
    /// without a warm-up. Shown values only: never saved, and not subtracted from what [`Self::values`] saves.
    warm_values: Box<[f64]>,
}

/// The strategy of a node with locked actions (`NodeStrategyStore.a(double[],
/// int, boolean[], double[], double, int, boolean)`). `values` are the
/// regrets or strategy sums of the bucket, `fixed` the locked frequencies and
/// `total` their sum. What the locked actions leave is shared among the
/// others in proportion to their positive values; with `shift`, values are
/// first lowered by what the locked actions already account for.
fn locked_strategy(values: &[f64], locked: &[bool], fixed: &[f64], total: f64, shift: bool) -> Vec<f64> {
    let n = values.len();
    let count = locked.iter().filter(|&&l| l).count();
    if count == n {
        return fixed.to_vec();
    }
    let mut out: Vec<f64> = (0..n).map(|a| if locked[a] { fixed[a] } else { 0.0 }).collect();
    if total >= 1.0 {
        return out;
    }
    let rest = 1.0 - total;
    if count == n - 1 {
        let free = (0..n).find(|&a| !locked[a]).unwrap();
        out[free] = rest;
        return out;
    }
    let mut offset = 0.0;
    if shift && total > 0.0 && total < 1.0 {
        if (0..n).filter(|&a| locked[a] && fixed[a] > 0.0).count() > 1 {
            // The best of the free actions takes everything that is left.
            let mut best = None;
            for a in (0..n).filter(|&a| !locked[a]) {
                if best.is_none_or(|b: usize| values[b] < values[a]) {
                    best = Some(a);
                }
            }
            out[best.unwrap()] = rest;
            return out;
        }
        for a in (0..n).filter(|&a| locked[a] && fixed[a] < 1.0) {
            offset -= values[a] * fixed[a] / (1.0 - fixed[a]);
        }
    }
    let sum: f64 = (0..n).filter(|&a| !locked[a]).map(|a| (values[a] - offset).max(0.0)).sum();
    if sum == 0.0 {
        let free = (0..n).find(|&a| !locked[a]).unwrap();
        out[free] = rest;
        return out;
    }
    for a in (0..n).filter(|&a| !locked[a]) {
        out[a] = rest * (values[a] - offset).max(0.0) / sum;
    }
    out
}

pub struct End {
    /// Players who have not folded.
    pub players: Vec<usize>,
    /// Positions in `players`, from the largest investment to the smallest.
    order: Vec<usize>,
    /// `equity[outcome * seats + player]`.
    equity: Vec<f64>,
    seats: u32,
    /// The street the hand is on when it ends, those dealt without a decision counted. None: from a file of HRC's, which does not say.
    pub street: Option<u8>,
}

pub enum NodeKind {
    Decision(Decision),
    End(End),
}

pub struct Node {
    /// Actions leading here from the parent; forced actions are folded into the edge.
    pub edge: Vec<Action>,
    pub path: Vec<Action>,
    pub kind: NodeKind,
}

impl Node {
    pub fn path_string(&self) -> String {
        format_path(&self.path)
    }

    pub fn decision(&self) -> Option<&Decision> {
        match &self.kind {
            NodeKind::Decision(d) => Some(d),
            NodeKind::End(_) => None,
        }
    }
}

impl Decision {
    /// Strategy of a bucket (preflop: a hand class), one probability per
    /// action: the average strategy, except after the flop in a whole hand,
    /// where HRC keeps no average per bucket and this is the current strategy.
    pub fn average(&self, bucket: usize) -> Vec<f64> {
        if self.is_locked() {
            // HRC has this for nodes that keep strategy sums per bucket only (it fails on the
            // others); a node without them shares out what the locks leave by its regrets.
            let n = self.children.len();
            let base = self.store.sums(bucket).unwrap_or(self.store.regrets(bucket));
            let values: Vec<f64> = (0..n).map(|a| self.store.data[base + a].get()).collect();
            let (locked, fixed, total) = self.locked_at(bucket);
            return locked_strategy(&values, &locked, &fixed, total, false);
        }
        self.store.average(bucket)
    }

    fn is_locked(&self) -> bool {
        self.locks.iter().any(Option::is_some)
    }

    /// The first action is a fold although checking is free (it is never played then, unless it is locked).
    #[cfg(test)]
    pub(crate) fn folds_beside_a_check(&self) -> bool {
        self.fold_despite_check
    }

    /// Whether the locks fix all that a bucket's hands do here.
    fn holds(&self, bucket: usize) -> bool {
        self.is_locked() && {
            let total: f64 = self.locks.iter().flatten().map(|f| f[bucket]).sum();
            total >= 1.0 || self.locks.iter().all(Option::is_some)
        }
    }

    /// Which actions are locked, their frequencies for a bucket, and the sum of those.
    fn locked_at(&self, bucket: usize) -> (Vec<bool>, Vec<f64>, f64) {
        let locked: Vec<bool> = self.locks.iter().map(Option::is_some).collect();
        let fixed: Vec<f64> = self.locks.iter().map(|l| l.as_ref().map_or(f64::NAN, |f| f[bucket])).collect();
        let total = self.locks.iter().flatten().map(|f| f[bucket]).sum();
        (locked, fixed, total)
    }

    /// The strategy to play now for a bucket (`mf.a(lV, double[], int)`), in the hand's mode `compat`.
    fn current(&self, bucket: usize, out: &mut [f64], compat: Compat) {
        if !self.is_locked() {
            return self.store.current(bucket, self.fold_despite_check, out);
        }
        let n = self.children.len();
        let base = self.store.regrets(bucket);
        let regrets: Vec<f64> = (0..n).map(|a| self.store.data[base + a].get()).collect();
        let (locked, mut fixed, total) = self.locked_at(bucket);
        if self.fold_despite_check && compat.is_hrc() {
            // HRC drops a locked fold here unless that leaves nothing to choose
            // (in HRC mode only: otherwise a locked fold is played as locked).
            let count = locked.iter().filter(|&&l| l).count();
            fixed[0] = if count + 1 >= n { f64::NAN } else { 0.0 };
        }
        out[..n].copy_from_slice(&locked_strategy(&regrets, &locked, &fixed, total, true));
    }

    /// Fixes how often each bucket takes `action` (`my.a(int, double[])`):
    /// frequencies are clipped to 0..1, and where the locked actions of a
    /// bucket then add up to more than 1 the earlier locks are scaled down.
    pub fn lock(&mut self, action: usize, frequencies: &[f64]) -> Result<(), String> {
        if action >= self.children.len() {
            return Err(format!("the node has no action {action}"));
        }
        if frequencies.len() != self.buckets() {
            return Err(format!("{} frequencies for {} buckets", frequencies.len(), self.buckets()));
        }
        // A node without strategy sums per bucket (after the flop of a whole hand) is locked
        // too: HRC accepts it and fails only when it shows the node; here [`Self::average`]
        // shows the locked frequencies and the rest by the regrets.
        self.drop_targets();
        let new: Vec<f64> = frequencies.iter().map(|f| f.clamp(0.0, 1.0)).collect();
        for (bucket, &mine) in new.iter().enumerate() {
            let others: f64 =
                self.locks.iter().enumerate().filter(|&(a, _)| a != action).filter_map(|(_, l)| l.as_ref()).map(|f| f[bucket]).sum();
            let total = others + mine;
            if total > 1.0 {
                let scale = (1.0 - mine) / (total - mine);
                for (_, lock) in self.locks.iter_mut().enumerate().filter(|&(a, _)| a != action) {
                    if let Some(lock) = lock {
                        lock[bucket] *= scale;
                    }
                }
            }
        }
        self.locks[action] = Some(new);
        Ok(())
    }

    /// Locks `action` at the frequencies it has now (`my.a(int, boolean)`).
    pub fn lock_current(&mut self, action: usize) -> Result<(), String> {
        if self.locks.get(action).is_some_and(Option::is_some) {
            return Ok(());
        }
        if action >= self.children.len() {
            return Err(format!("the node has no action {action}"));
        }
        let now: Vec<f64> = (0..self.buckets()).map(|b| self.average(b)[action]).collect();
        self.drop_targets();
        self.locks[action] = Some(now);
        Ok(())
    }

    /// Gives the node a "frequency lock" (HRC's command of that name,
    /// `FrequencylockrangeHandler` and `mz`): over all its hands the player
    /// is to take each action with the frequency in `wanted` (`None`: no
    /// target for that action). `edge` is a fixed bonus for the value of an
    /// action without a target, in the equity model's unit; HRC shows the
    /// edges it finds for the others as "Edge". With no target and no edge
    /// the lock is removed.
    ///
    /// As in HRC, the node starts over: a preflop node keeps the shape of
    /// its strategy until new deals come in, others are cleared. Actions
    /// locked to ranges and a frequency lock exclude each other: setting
    /// one removes the other.
    /// `compat`: the hand's mode ([`HandSetup::compat`]), as for [`Self::reset`].
    pub fn set_targets(&mut self, wanted: &[Option<f64>], edge: &[f64], compat: Compat) -> Result<(), String> {
        let n = self.children.len();
        if wanted.len() != n || edge.len() != n {
            return Err(format!("the node has {n} actions"));
        }
        // HRC builds the new store from the node's plain one: locked ranges are gone.
        self.locks.iter_mut().for_each(|lock| *lock = None);
        let wanted: Vec<f64> = wanted.iter().map(|w| w.unwrap_or(f64::NAN)).collect();
        if wanted.iter().all(|w| w.is_nan()) && edge.iter().all(|&e| e == 0.0) {
            self.drop_targets();
            return Ok(());
        }
        if let Some(target) = &mut self.store.target {
            // `FrequencylockrangeHandler`, for a node that has a lock already.
            for a in 0..n {
                target.wanted[a] = wanted[a];
                let value = if wanted[a].is_nan() { edge[a] } else { 0.0 };
                target.edge[a].set(value);
                target.edge_played[a].set(value);
            }
            return Ok(());
        }
        // `mz.a(NodeStrategyStore, double[], double[])`.
        let origin = self.store.kind;
        let mut store = Store::new(self.buckets(), n, StoreKind::Target);
        if origin == StoreKind::BucketSums {
            // The rows carry over, then everything is scaled down as by a
            // full reset. HRC moves the node through its file form on the
            // way, which rounds all of it to single precision.
            let single = |v: &f64| f64::from(*v as f32);
            let old = self.values();
            for (cell, value) in store.data[1 + n..].iter().zip(&old[1..]) {
                cell.set(single(value));
            }
            let (wanted, edge): (Vec<f64>, Vec<f64>) = (wanted.iter().map(single).collect(), edge.iter().map(single).collect());
            store.target = Some(Target::new(&wanted, &edge, origin.code()));
            self.store = store;
            self.reset(true, compat);
        } else {
            store.target = Some(Target::new(&wanted, edge, origin.code()));
            self.store = store;
        }
        Ok(())
    }

    /// The frequency lock of the node: for each action the frequency wanted
    /// (`None` without a target) and its edge.
    pub fn targets(&self) -> Option<Vec<(Option<f64>, f64)>> {
        let target = self.store.target.as_ref()?;
        Some(target.wanted.iter().zip(&target.edge).map(|(&w, e)| ((!w.is_nan()).then_some(w), e.get())).collect())
    }

    /// Removes a frequency lock (`mz.d()`): the node gets a store of the
    /// kind it had before, with what it has learned where the layouts allow
    /// it (kinds 23 and 31) and empty otherwise.
    fn drop_targets(&mut self) {
        let Some(target) = &self.store.target else { return };
        let n = self.children.len();
        let origin = StoreKind::from_code(target.origin).unwrap_or(StoreKind::Full);
        let old = self.values();
        let data = &old[StoreKind::Target.prefix(n)..];
        let store = Store::new(self.buckets(), n, origin);
        // Through HRC's file form again: single precision.
        let single = |v: &f64| f64::from(*v as f32);
        let kept: Option<Vec<f64>> = match origin {
            StoreKind::Full => Some(data.iter().map(single).collect()),
            StoreKind::BucketSums => Some(std::iter::once(&data[0]).chain(&data[1 + n..]).map(single).collect()),
            _ => None,
        };
        if let Some(kept) = kept {
            for (cell, value) in store.data.iter().zip(kept) {
                cell.set(value);
            }
            for (a, cell) in store.written.iter().enumerate() {
                cell.set(store.data[1 + a].get());
            }
            store.visits.store(store.data[0].get().round() as u64, Ordering::Relaxed);
        }
        self.store = store;
        // `values` left the count out already; the action values shown from here include the warm-up's (as a
        // file read back does).
        self.warm_up = 0;
        self.warm_values = Box::default();
    }

    pub fn unlock(&mut self, action: usize) {
        if let Some(lock) = self.locks.get_mut(action) {
            *lock = None;
        }
    }

    /// The locked frequencies of an action, per bucket.
    pub fn locked(&self, action: usize) -> Option<&[f64]> {
        self.locks.get(action)?.as_deref()
    }

    /// Forgets what was learned (`NodeStrategyStore.a(boolean, boolean)`, HRC's
    /// "reset"): the strategy sums, and with `regrets` the regrets and the
    /// update count too. HRC scales them to almost nothing instead of
    /// clearing them, so the strategy shown stays the same until new deals come in.
    /// `compat`: the hand's mode ([`HandSetup::compat`]).
    pub fn reset(&mut self, regrets: bool, compat: Compat) {
        let (n, kind) = (self.children.len(), self.store.kind);
        const TINY: f64 = 1.0e-20;
        let shrink = |range: std::ops::Range<usize>| {
            for cell in &self.store.data[range] {
                cell.set(cell.get() * TINY);
            }
        };
        if let (Some(target), true) = (&self.store.target, regrets) {
            // `mz.a(boolean, boolean)`: the spread of values is forgotten and the edges of the targets.
            target.low.set(f64::from(f32::MAX));
            target.high.set(f64::from(f32::from_bits(1)));
            for (a, played) in target.edge_played.iter().enumerate() {
                if !target.wanted[a].is_nan() {
                    played.set(0.0);
                }
            }
        }
        if kind.sums_apart() && !compat.is_hrc() {
            // Outside HRC mode the store is first brought up to date, so that
            // the exact counter (and the edges of a frequency lock) carry on
            // from where they are rather than from the last write-out.
            self.store.write_out();
        }
        if kind.sums_apart() {
            // `mD.a(double)`, `mz.b(double)`: the sums restart from what was
            // last written out, and the exact counter from the one in the array.
            for cell in &self.store.written {
                cell.set(cell.get() * TINY);
            }
        } else if kind.node_sums() {
            shrink(1..1 + n);
        }
        for bucket in 0..self.buckets() {
            if let Some(sums) = self.store.sums(bucket) {
                shrink(sums..sums + n);
            }
            if regrets {
                // The weight next to the regrets goes with them.
                let base = self.store.regrets(bucket);
                shrink(base..base + n + usize::from(kind.weight()));
            }
        }
        if regrets {
            self.store.data[0].set(0.0);
            self.store.visits.store(0, Ordering::Relaxed);
            self.warm_up = 0;
            self.warm_values = Box::default();
        }
        if kind.sums_apart() {
            self.store.read_in();
        }
    }

    /// Number of buckets at this decision.
    pub fn buckets(&self) -> usize {
        self.store.buckets()
    }

    /// Number of regret updates at this node, without those of warm-up rounds ([`McSolver::count_from_here`]).
    pub fn visits(&self) -> u64 {
        self.store.visits.load(Ordering::Relaxed).saturating_sub(self.warm_up.into())
    }

    /// HRC's code for the layout of [`Self::values`] (`NodeStrategyStore.c()`).
    pub fn store_kind(&self) -> u32 {
        self.store.kind.code()
    }

    /// The node's own strategy sums, normalised (`NodeStrategyStore.b()`):
    /// how the player acts here over all hands. `None` preflop, where HRC
    /// keeps none.
    pub fn node_average(&self) -> Option<Vec<f64>> {
        if !self.store.kind.node_sums() {
            return None;
        }
        if self.store.kind.sums_apart() {
            self.store.write_out();
        }
        let n = self.children.len();
        let mut out: Vec<f64> = (1..=n).map(|i| self.store.data[i].get().max(0.0)).collect();
        let sum: f64 = out.iter().sum();
        if sum > 0.0 {
            out.iter_mut().for_each(|v| *v /= sum);
        } else {
            out.fill(1.0 / n as f64);
        }
        Some(out)
    }

    /// Everything this node has learned, as HRC keeps and saves it: the
    /// update counter, then regrets and strategy sums (see [`StoreKind`]).
    ///
    /// A node with a frequency lock has `2 * actions + 3` values before
    /// those: the targets (NaN for none), the lowest and highest action
    /// value seen, the edges, and the code of the kind it had before (an
    /// integer in HRC's file; here the float with the same bits).
    pub fn values(&self) -> Vec<f64> {
        self.store.write_out();
        let mut values = Vec::with_capacity(self.store.kind.prefix(self.children.len()) + self.store.data.len());
        if let Some(target) = &self.store.target {
            values.extend(&target.wanted);
            values.extend([target.low.get(), target.high.get()]);
            values.extend(target.edge.iter().map(Cell::get));
            values.push(f64::from(f32::from_bits(target.origin)));
        }
        values.extend(self.store.data.iter().map(Cell::get));
        // The count a file shows is that of the final sampling; a hand with warm-up rounds is not sampled on from it.
        let count = self.store.kind.prefix(self.children.len());
        values[count] = (values[count] - f64::from(self.warm_up)).max(0.0);
        // The regrets and weights stay whole (`warm_values` is for the action values shown only): a lock or a file
        // sampled on goes on from what the solve learned.
        values
    }

    /// [`Self::values`] in the single precision of a file, with no row lost ([`narrow`]).
    pub fn values_for_a_file(&self) -> Vec<f32> {
        let mut values = self.values();
        let kind = self.store.kind;
        narrow(kind, self.children.len(), &mut values[kind.prefix(self.children.len())..]);
        values.into_iter().map(|v| v as f32).collect()
    }

    /// Replaces what the node has learned by saved [`Self::values`] of the
    /// layout `kind`, which becomes the node's (HRC takes the layout of a
    /// node from the file).
    pub fn restore(&mut self, kind: u32, values: &[f64]) -> Result<(), String> {
        let kind = StoreKind::from_code(kind).ok_or_else(|| format!("the saved node has data of the unsupported type {kind}"))?;
        let n = self.children.len();
        let mut store = Store::new(self.buckets(), n, kind);
        let prefix = kind.prefix(n);
        if values.len() != prefix + store.data.len() {
            return Err(format!("the saved node has {} values, this one {}", values.len(), prefix + store.data.len()));
        }
        if kind == StoreKind::Target {
            let target = Target::new(&values[..n], &values[n + 2..2 * n + 2], (values[2 * n + 2] as f32).to_bits());
            target.low.set(values[n]);
            target.high.set(values[n + 1]);
            store.target = Some(target);
        }
        let values = &values[prefix..];
        for (cell, &value) in store.data.iter().zip(values) {
            cell.set(value);
        }
        // The exact counter restarts from the saved one (for the kind that keeps none it is the first value itself).
        store.visits.store(values[0].round() as u64, Ordering::Relaxed);
        for (a, cell) in store.written.iter().enumerate() {
            cell.set(values[1 + a]);
        }
        self.store = store;
        Ok(())
    }
}

/// Code of [`StoreKind::BucketSums`].
pub const STORE_BUCKET_SUMS: u32 = 23;
/// Code of [`StoreKind::NodeSums`].
pub const STORE_NODE_SUMS: u32 = 25;

/// The strategy of a bucket from saved values: the average strategy where
/// HRC keeps one per bucket, otherwise the current one (positive regrets).
/// `None` for a layout this port does not know.
pub fn average_of(kind: u32, actions: usize, values: &[f64], bucket: usize) -> Option<Vec<f64>> {
    let kind = StoreKind::from_code(kind)?;
    let regrets = kind.prefix(actions) + kind.header(actions) + kind.row(actions) * bucket;
    let base = if kind.bucket_sums() { regrets + actions + usize::from(kind.weight()) } else { regrets };
    let mut out: Vec<f64> = values.get(base..base + actions)?.iter().map(|v| v.max(0.0)).collect();
    let sum: f64 = out.iter().sum();
    if sum > 0.0 {
        out.iter_mut().for_each(|v| *v /= sum);
    } else {
        out.fill(1.0 / actions as f64);
    }
    Some(out)
}

/// Number of buckets in saved values, or `None` for an unknown layout.
pub fn buckets_of(kind: u32, actions: usize, len: usize) -> Option<usize> {
    let kind = StoreKind::from_code(kind)?;
    Some(len.checked_sub(kind.prefix(actions) + kind.header(actions))? / kind.row(actions))
}

impl End {
    /// Number of distinguishable showdown results: each player after the
    /// first is behind, level with, or ahead of the best of those before.
    fn outcomes(&self) -> usize {
        3usize.pow(self.players.len().saturating_sub(1) as u32)
    }

    /// Which outcome a deal produces (`me.a(int[], int[], int[])`).
    fn outcome(&self, strength: &[i16]) -> usize {
        let mut index = 0;
        let mut best = strength[self.players[self.order[0]]];
        for &position in &self.order[1..] {
            let mine = strength[self.players[position]];
            index = index * 3 + (1 + mine.cmp(&best) as i32) as usize;
            best = best.max(mine);
        }
        index
    }

    /// Hand ranks that reproduce an outcome (`me.a(int, int[])`): higher wins,
    /// equal ties, and 0 marks a player who cannot win any pot.
    fn ranks(&self, mut outcome: usize) -> Vec<i32> {
        let mut rank = 9;
        let mut ranks = vec![0; self.players.len()];
        for &position in self.order.iter().rev() {
            let relation = (outcome % 3) as i32 - 1;
            outcome /= 3;
            ranks[position] = if relation < 0 { 0 } else { rank };
            if relation > 0 {
                rank -= 1;
            }
        }
        ranks[self.order[0]] = rank;
        ranks
    }

    pub fn outcome_count(&self) -> usize {
        self.outcomes()
    }

    /// Equity of each seat for an outcome.
    pub fn equity(&self, outcome: usize) -> &[f64] {
        {
            let seats = self.seats as usize;
            &self.equity[outcome * seats..(outcome + 1) * seats]
        }
    }

    /// Replaces the equities by saved ones (`outcome_count()` rows of one value per seat).
    pub fn restore(&mut self, equity: &[f64]) -> Result<(), String> {
        if equity.len() != self.equity.len() {
            return Err(format!("the saved end node has {} equities, this one {}", equity.len(), self.equity.len()));
        }
        self.equity.copy_from_slice(equity);
        Ok(())
    }
}

/// A strength not evaluated yet ([`Deal::strength`]); real strengths are 1..=7462.
const STRENGTH_UNKNOWN: i16 = i16::MIN;

/// One sampled deal (`lV`).
struct Deal {
    hands: Vec<usize>,
    /// The board after the flop, turn and river (`boards[0]` is empty).
    boards: [u64; 4],
    /// Bucket of each player on each street, filled in when first needed;
    /// preflop it is the hand class.
    buckets: [Option<Vec<usize>>; 4],
    /// Seven-card strength of each player, computed when a showdown first needs that player's
    /// ([`STRENGTH_UNKNOWN`] until then; empty: none computed yet in this deal).
    strength: Vec<i16>,
    /// Extra boards for showdowns ([`McSolver::set_runouts`]); `None` plays the dealt board only.
    runouts: Option<Box<runouts::Runouts>>,
}

impl Deal {
    fn bucket(&mut self, abstraction: &dyn Buckets, street: usize, player: usize) -> usize {
        let (hands, boards) = (&self.hands, &self.boards);
        self.buckets[street].get_or_insert_with(|| abstraction.of(street, hands, boards))[player]
    }

    /// The outcome of the showdown at `end` on the dealt board (0 with one player left). Only the
    /// strengths of the players in the pot are evaluated, once per deal each.
    #[inline]
    fn outcome(&mut self, end: &End) -> usize {
        if end.players.len() < 2 {
            return 0;
        }
        if self.strength.is_empty() {
            self.strength.resize(self.hands.len(), STRENGTH_UNKNOWN);
        }
        let (cards, board) = (&combos().cards, self.boards[3]);
        for &p in &end.players {
            if self.strength[p] == STRENGTH_UNKNOWN {
                self.strength[p] = evaluate(board | cards[self.hands[p]]);
            }
        }
        end.outcome(&self.strength)
    }
}

/// Per-thread state: the generator and the scratch space of the traversal (`ma`).
struct Worker {
    rng: Rng,
    /// Other threads update the same stores meanwhile ([`McSolver::run_parallel`] with more than
    /// one thread): regret and counter updates are atomic. Off for a worker that has the tree to
    /// itself, whose updates are plain loads and stores of the same values (the same bits).
    shared: bool,
    buffer: Vec<f64>,
    hands: Vec<usize>,
    /// Kept between deals: the generator and scratch space of the extra runouts.
    runouts: Option<Box<runouts::Runouts>>,
    /// The last deal of [`McSolver::iterate`], whose vectors the next one reuses.
    spare: Option<Deal>,
}

pub struct McSolver {
    /// Of the call that made the hand; its file has it, and a later call that names none deals with it ([`Self::run_seed`]).
    pub seed: u64,
    /// Why the players' EVs are not those of the strategies as they are now ([`Self::changed_without_deals`]); None once the whole tree is dealt again.
    /// Its file has it.
    pub stale: Option<String>,
    /// The last pass over the rare spots; None: there was none, or the hand was reset since. Its file has it.
    pub rare_pass: Option<crate::rare::RarePass>,
    /// What was measured of the strategies as they are ([`Self::measure`]); None: nothing since they changed. Its file has it.
    pub accuracy: Option<Accuracy>,
    /// The strategies as they were on the way ([`Self::learnt`]).
    halves: std::sync::Mutex<moved::Halves>,
    /// What [`Self::updates`] is short of on a hand out of a file ([`Self::set_drawn`]).
    updates_unseen: u64,
    pub setup: HandSetup,
    pub valuation: Valuation,
    /// The tree in pre-order; node 0 is the root.
    pub nodes: Vec<Node>,
    abstraction: Box<dyn Buckets>,
    sampling: Sampling,
    /// Sum over all deals of each player's sampled EV.
    ev_sum: Vec<f64>,
    pub iterations: u64,
    /// Deals before [`Self::count_from_here`]: `iterations` leaves them out, but the boards of the showdowns go on from
    /// them (a run's boards are drawn from the count of deals before it).
    warm_up: u64,
    rng: Rng,
    /// Set for a calculation that starts after the flop: hands come from
    /// ranges and part of the board is given.
    dealer: Option<RangeDealer>,
    /// Equity realization at the flop (`crate::realize`; `None`: check-down). See [`realization`].
    realization: Option<std::sync::Arc<realization::Realization>>,
    /// Boards a showdown is valued over ([`Self::set_runouts`]); 1 is HRC's sampler.
    runouts: u32,
    /// Street of the last decision before each end, while more than one runout is played.
    end_street: Vec<u8>,
    /// The deals on the GPU ([`McSolver::use_gpu`]; `None`: the CPU).
    gpu: Option<Box<gpu::GpuPath>>,
    /// What the device decision was, for the answer's `run` block (set by the caller that decided).
    pub run_device: Option<theta_runtime::device::RunDevice>,
    /// What a file says of the hand beside the game: read by the writers and by what shows a file, never by a run.
    pub notes: theta_runtime::file_notes::Notes,
}

/// The stores of a whole hand: [`StoreKind::BucketSums`] preflop,
/// [`StoreKind::NodeSums`] after the flop.
const WHOLE_HAND: [StoreKind; 4] = [StoreKind::BucketSums, StoreKind::NodeSums, StoreKind::NodeSums, StoreKind::NodeSums];

/// Deals a thread of [`McSolver::run_parallel`] takes from the shared counter at a time: a few
/// milliseconds of work, so the counter costs nothing and the threads finish together. The
/// default of knob `mc.deal_batch` ([`crate::tuning`]: `THETA_MC_DEAL_BATCH`, the tuning file).
const DEAL_BATCH: u64 = 1024;

/// The deal batch in force ([`DEAL_BATCH`] unless tuned or set).
pub fn deal_batch() -> u64 {
    crate::tuning::number("mc.deal_batch", None, DEAL_BATCH as usize) as u64
}

impl McSolver {
    /// Builds the tree. `max_active` is the number of players allowed in a
    /// pot; with fewer than the table, the others must fold once it is full.
    pub fn new(
        setup: HandSetup,
        model: EquityModel,
        max_active: usize,
        rules: &TreeRules,
        sampling: Sampling,
        rng: Rng,
    ) -> Result<Self, String> {
        let check = CheckRules::app(model.has_bounty());
        let off = PostflopRules::Off;
        Self::with_postflop(setup, model, max_active, rules, &off, check, Box::new(ClassBuckets), sampling, rng)
    }

    /// A solver for an explicit tree, such as one read from a save file.
    /// `tree[0]` is the root; the nodes of the solver are in pre-order, and
    /// the second value says where each node of `tree` went.
    pub fn from_tree(
        setup: HandSetup,
        model: EquityModel,
        tree: &[TreeNode],
        abstraction: Box<dyn Buckets>,
        sampling: Sampling,
        rng: Rng,
    ) -> Result<(Self, Vec<Option<usize>>), String> {
        let n = setup.players();
        if !(2..=10).contains(&n) {
            return Err(theta_runtime::fault::said::players().text("between 2 and 10 players are supported"));
        }
        if setup.stacks.iter().any(|&s| s <= 0) || setup.big_blind <= 0 || setup.small_blind < 0 || setup.ante < 0 {
            return Err(crate::faults::stacks_or_blinds(&setup).text("stacks and blinds must be positive"));
        }
        let valuation = Valuation::new(model, &setup)?;
        crate::interrupt::phase("tree")?;
        let mut nodes = Vec::new();
        let mut map = vec![None; tree.len()];
        build_given(&mut nodes, &Position::new(&setup), 0, tree, &mut map, &setup, &valuation, &*abstraction)?;
        nodes.shrink_to_fit();
        if nodes[0].decision().is_none() {
            return Err(theta_runtime::fault::said::no_decision().text("nobody has a decision in this hand"));
        }
        let solver =
            McSolver { ev_sum: vec![0.0; n], seed: 1, stale: None, rare_pass: None, halves: Default::default(), accuracy: None, updates_unseen: 0, setup, valuation, nodes, abstraction, sampling, iterations: 0, warm_up: 0, rng, dealer: None, realization: None, runouts: 1, end_street: Vec::new(), gpu: None, run_device: None, notes: Default::default() };
        Ok((solver, map))
    }

    /// Makes this a calculation on a given board with given ranges: from
    /// now on every deal draws the hands from the ranges and keeps the
    /// board cards of `subtree` (`mn` created by `mn.b(..)`, with the
    /// ranges of the root node `mg`). The tree must start on the street the
    /// boards end with.
    pub fn set_subtree(&mut self, subtree: Subtree) -> Result<(), String> {
        let dealer = RangeDealer::new(subtree, self.setup.players(), self.setup.compat)?;
        let street = self.nodes[0].decision().map(|d| d.street);
        if street != Some(dealer.subtree.street()) {
            return Err(format!(
                "the board is that of street {}, but the first decision of the tree is on street {}",
                dealer.subtree.street(),
                street.unwrap_or(0)
            ));
        }
        self.dealer = Some(dealer);
        Ok(())
    }

    /// The board and ranges of a calculation that starts after the flop.
    pub fn subtree(&self) -> Option<&Subtree> {
        self.dealer.as_ref().map(|d| &d.subtree)
    }

    /// Whether the buckets of a node on `street` are the 169 hand classes.
    pub fn buckets_are_classes(&self, street: usize) -> bool {
        street == 0 || self.abstraction.by_class()
    }

    /// In how many of the deals that come to the decision `node` its player holds a hand of `bucket`, before anybody has folded.
    fn share_of_deals(&self, node: usize, bucket: usize) -> f64 {
        let decision = self.nodes[node].decision().expect("a decision");
        if self.buckets_are_classes(decision.street) {
            crate::hands::class_weight(bucket) as f64 / combos().cards.len() as f64
        } else {
            1.0 / decision.buckets() as f64
        }
    }

    /// The tree in the explicit form [`Self::from_tree`] takes.
    pub fn tree(&self) -> Vec<TreeNode> {
        self.nodes
            .iter()
            .map(|node| TreeNode {
                actions: node.edge.clone(),
                ends_on: match &node.kind {
                    NodeKind::End(e) => e.street,
                    NodeKind::Decision(_) => None,
                },
                children: node.decision().map_or_else(Vec::new, |d| d.children.clone()),
            })
            .collect()
    }

    /// As [`Self::new`], with betting after the flop. `abstraction` decides
    /// which hands share a strategy on each street.
    #[allow(clippy::too_many_arguments)]
    pub fn with_postflop(
        setup: HandSetup,
        model: EquityModel,
        max_active: usize,
        rules: &TreeRules,
        postflop: &PostflopRules,
        check: CheckRules,
        abstraction: Box<dyn Buckets>,
        sampling: Sampling,
        rng: Rng,
    ) -> Result<Self, String> {
        Self::build_from(setup, model, max_active, rules, postflop, check, abstraction, sampling, rng, &[], WHOLE_HAND)
    }

    /// HRC's "postflop calculation" (`kq`): the hand `setup` after the
    /// actions `start`, which end the betting before the street of
    /// `subtree`, on its board and with its ranges. `abstraction` is the
    /// one built for that board and those ranges
    /// ([`crate::abstraction::build_subtree`]); `stores` says how the nodes
    /// of each street keep what they learn ([`Self::subtree_stores`]).
    #[allow(clippy::too_many_arguments)]
    pub fn with_subtree(
        setup: HandSetup,
        model: EquityModel,
        max_active: usize,
        rules: &TreeRules,
        postflop: &PostflopRules,
        check: CheckRules,
        abstraction: Box<dyn Buckets>,
        sampling: Sampling,
        rng: Rng,
        start: &[Action],
        subtree: Subtree,
        stores: [StoreKind; 4],
    ) -> Result<Self, String> {
        let mut solver =
            Self::build_from(setup, model, max_active, rules, postflop, check, abstraction, sampling, rng, start, stores)?;
        solver.set_subtree(subtree)?;
        Ok(solver)
    }

    /// The stores HRC gives a postflop calculation (`kq`): type 27 on a
    /// street whose abstraction has one numbering for all players (a
    /// precomputed one, `buckets` above 0), type 31 otherwise.
    /// `buckets[street]` is [`crate::abstraction::AbstractionSet::num_buckets`].
    pub fn subtree_stores(buckets: [i32; 4]) -> [StoreKind; 4] {
        let of = |street: usize| if buckets[street] > 0 { StoreKind::NodeAndBucketSums } else { StoreKind::Full };
        [StoreKind::BucketSums, of(1), of(2), of(3)]
    }

    #[allow(clippy::too_many_arguments)]
    fn build_from(
        setup: HandSetup,
        model: EquityModel,
        max_active: usize,
        rules: &TreeRules,
        postflop: &PostflopRules,
        check: CheckRules,
        abstraction: Box<dyn Buckets>,
        sampling: Sampling,
        rng: Rng,
        start: &[Action],
        stores: [StoreKind; 4],
    ) -> Result<Self, String> {
        let n = setup.players();
        if !(2..=10).contains(&n) {
            return Err(theta_runtime::fault::said::players().text("between 2 and 10 players are supported"));
        }
        if max_active < 2 {
            return Err("max_active must be at least 2".into());
        }
        if setup.stacks.iter().any(|&s| s <= 0) || setup.big_blind <= 0 || setup.small_blind < 0 || setup.ante < 0 {
            return Err(crate::faults::stacks_or_blinds(&setup).text("stacks and blinds must be positive"));
        }
        let valuation = Valuation::new(model, &setup)?;
        crate::interrupt::phase("tree")?;
        let mut nodes = Vec::new();
        {
            // The actions before the tree stay on the edge to its root (`lB.b(HandContext, List)`).
            let mut root = Position::new(&setup);
            for &action in start {
                root = root.replay(action)?;
            }
            let root = settle(root, postflop);
            let tree = Tree {
                setup: &setup,
                valuation: &valuation,
                max_active,
                rules,
                postflop,
                check,
                abstraction: &*abstraction,
                stores,
                queue: EndQueue::wanted(&valuation).then(Default::default),
            };
            build(&mut nodes, root, 0, true, &tree)?;
            if let Some(queue) = tree.queue {
                queue.into_inner().fill(&mut nodes, &setup, &valuation)?;
            }
        }
        // No room beyond the nodes: what the tree holds is what `tree_sizes` predicts.
        nodes.shrink_to_fit();
        if nodes[0].decision().is_none() {
            return Err(theta_runtime::fault::said::no_decision().text("nobody has a decision in this hand"));
        }
        Ok(McSolver { ev_sum: vec![0.0; n], seed: 1, stale: None, rare_pass: None, halves: Default::default(), accuracy: None, updates_unseen: 0, setup, valuation, nodes, abstraction, sampling, iterations: 0, warm_up: 0, rng, dealer: None, realization: None, runouts: 1, end_street: Vec::new(), gpu: None, run_device: None, notes: Default::default() })
    }

    /// The deals of this solver, a warm-up's too.
    pub fn dealt(&self) -> u64 {
        self.warm_up + self.iterations
    }

    /// The sampling by its name in a file.
    pub fn sampling_in_words(&self) -> String {
        format!("{:?}", self.sampling).to_lowercase()
    }

    /// How the hand is solved, in words, for the files.
    pub fn method(&self) -> serde_json::Value {
        serde_json::json!({
            "algorithm": "Monte Carlo counterfactual regret minimisation, every action of one player on sampled cards",
            "averaging": "linear: the t-th update of a decision counts t times",
            "sampling": self.sampling_in_words(),
            "boards_per_showdown": self.runouts(),
            "flop_values": if self.realization.is_some() { "realization (settings.engine.flopvalues)" } else { "as the tree plays them" },
        })
    }

    /// Runs `iterations` sampled deals on the calling thread. With the same
    /// generator state this reproduces HRC's sampling loop exactly.
    pub fn run(&mut self, iterations: u64) {
        let n = self.setup.players();
        self.remember_the_start();
        self.prepare_runouts();
        let mut worker = Worker { rng: self.rng.clone(), shared: false, buffer: vec![0.0; 1024], hands: vec![0; n], runouts: None, spare: None };
        worker.runouts = self.runouts_for(&worker.rng);
        let mut sums = vec![0.0; n];
        {
            let (index, before) = (WalkIndex::new(&self.nodes), self.learnt_from());
            for i in before..before + iterations {
                self.iterate(index.as_ref(), &mut worker, &mut sums);
                if moved::Halves::due(i, i + 1) {
                    self.remember(i + 1);
                }
            }
        }
        for (total, s) in self.ev_sum.iter_mut().zip(&sums) {
            *total += s;
        }
        self.rng = worker.rng;
        self.iterations += iterations;
        self.now_dealt(iterations);
    }

    /// Runs `iterations` deals spread over `threads` threads that update the
    /// same regrets, as HRC does. Fast, but the result depends on how the
    /// threads interleave.
    ///
    /// The deals are handed out in batches of [`deal_batch`] from a shared
    /// counter, so fast cores (Apple silicon's performance cores) take more
    /// of them than slow ones instead of waiting for them. Each thread keeps
    /// its own generator (`Rng::for_worker(seed, t)`), so one thread deals
    /// exactly the sequence it dealt before the batches.
    /// The seed [`Self::run_parallel`] starts its threads' generators from: `seed` itself on a hand that has dealt nothing,
    /// else `seed` mixed with what the hand has learnt, so a later run deals new hands: the updates of all its decisions, which
    /// its file has too, so a hand read back goes on as the one in memory. (Not the deals: a call on one thread, a branch
    /// solve and a run on several threads must not reach one number at different times. Until 2026-12-24 it was the first
    /// decision's count and the solver's own added up, the same deals twice.) After a reset the decisions count nothing while
    /// the solver's own count stays: that one is mixed in apart from the updates, which start again. A test can check it directly:
    /// with several threads the hands a run deals depend on how the threads share the batches, so its sums are no
    /// test of the seed.
    pub fn run_seed(&self, seed: u64) -> u64 {
        let updates = self.updates_for_a_file();
        match (updates, self.warm_up + self.iterations) {
            (0, 0) => seed,
            (0, deals) => Self::seed_after(seed, deals, SeedOf::Reset),
            _ => Self::seed_after(seed, updates, SeedOf::Run),
        }
    }

    /// The updates of all decisions, as they count them.
    fn updates(&self) -> u64 {
        self.nodes.iter().filter_map(Node::decision).map(|d| d.store.visits.load(Ordering::Relaxed)).sum()
    }

    /// The updates a file names beside the hand ([`Self::run_seed`]): a decision's own count is in single precision there, short of some above 16.7 million.
    pub fn updates_for_a_file(&self) -> u64 {
        match self.updates() {
            0 => 0,
            n => n.wrapping_add(self.updates_unseen),
        }
    }

    /// The strategies are about to change and nobody deals: a hand's EVs are what its deals gave, so they stay those from before. (A hand that was never
    /// dealt has none.)
    pub fn changed_without_deals(&mut self, why: &str) {
        self.evs_are_from_before(why);
        self.halves.get_mut().expect("no panic while it is held").clear();
    }

    /// A part of the hand is about to be dealt on its own: its strategies change, the players' EVs stay those from before.
    pub fn evs_are_from_before(&mut self, why: &str) {
        self.accuracy = None;
        if self.dealt() > 0 || self.updates() > 0 {
            self.stale = Some(why.into());
        }
    }

    pub(crate) fn now_dealt(&mut self, deals: u64) {
        if deals > 0 {
            self.stale = None;
            self.accuracy = None;
        }
    }

    /// The seed and the updates its file names, for a hand whose decisions are in it: it goes on with the deals it would have had without being closed.
    pub fn set_drawn(&mut self, seed: u64, updates: u64) {
        self.seed = seed;
        self.updates_unseen = updates.wrapping_sub(self.updates());
    }

    /// `seed` for sampling that comes after `count`: another one for every count and every kind of it.
    fn seed_after(seed: u64, count: u64, of: SeedOf) -> u64 {
        seed ^ Rng::for_worker(count, of as u64).next_long()
    }

    /// The generator of a call that samples this hand further on one thread ([`Self::run`], [`Self::run_branch`]) from
    /// `seed`, for a hand that brings no generator of its own (read from its file, or a live session's between two runs):
    /// `Rng::for_worker(seed, 0)` on a hand that has learnt nothing, else other hands than its earlier calls dealt.
    pub fn call_rng(&self, seed: u64) -> Rng {
        Rng::for_worker(self.run_seed(seed), 0)
    }

    pub fn run_parallel(&mut self, iterations: u64, threads: usize, seed: u64) {
        let n = self.setup.players();
        self.remember_the_start();
        // A later run on the same hand (after locks, a branch, a step) draws new numbers: the deals so far are mixed
        // into the seed. Until 2026-12-22 every call started the threads' generators from the same seed again, so the
        // second phase dealt the first one's hands again (exactly so where the strategies were pure). A first run
        // keeps its seed.
        let seed = self.run_seed(seed);
        self.prepare_runouts();
        let batch = deal_batch();
        let threads = (threads.max(1) as u64).min(iterations.div_ceil(batch).max(1));
        let this = &*self;
        let index = WalkIndex::new(&this.nodes);
        let index = index.as_ref();
        let next = AtomicU64::new(0);
        let (next, before) = (&next, this.learnt_from());
        let shared = threads > 1;
        let sums: Vec<Vec<f64>> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..threads)
                .map(|t| {
                    scope.spawn(move || {
                        let rng = Rng::for_worker(seed, t);
                        let runouts = this.runouts_for(&rng);
                        let mut worker = Worker { rng, shared, buffer: vec![0.0; 1024], hands: vec![0; n], runouts, spare: None };
                        let mut sums = vec![0.0; n];
                        loop {
                            let start = next.fetch_add(batch, Ordering::Relaxed);
                            if start >= iterations {
                                break;
                            }
                            let end = (start + batch).min(iterations);
                            for _ in start..end {
                                this.iterate(index, &mut worker, &mut sums);
                            }
                            if moved::Halves::due(before + start, before + end) {
                                this.remember(before + end);
                            }
                        }
                        sums
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("worker panicked")).collect()
        });
        for thread in sums {
            for (total, s) in self.ev_sum.iter_mut().zip(&thread) {
                *total += s;
            }
        }
        self.iterations += iterations;
        self.now_dealt(iterations);
    }

    /// Deals one hand and walks the tree (`mn`, mode 0; with a subtree, mode 1).
    fn iterate(&self, index: Option<&WalkIndex>, worker: &mut Worker, sums: &mut [f64]) {
        let table = combos();
        let boards = match &self.dealer {
            Some(dealer) => dealer.deal(&mut worker.rng, &mut worker.hands),
            None => Self::deal(worker),
        };
        let mut runouts = worker.runouts.take();
        if let Some(r) = runouts.as_deref_mut() {
            r.clear();
        }
        // The last deal's vectors, refilled: no allocation per deal.
        let mut deal = worker.spare.take().unwrap_or_else(|| Deal {
            buckets: [Some(Vec::new()), None, None, None],
            hands: Vec::new(),
            boards,
            strength: Vec::new(),
            runouts: None,
        });
        deal.hands.clone_from(&worker.hands);
        let classes = deal.buckets[0].get_or_insert_with(Vec::new);
        classes.clear();
        classes.extend(worker.hands.iter().map(|&h| table.class[h] as usize));
        deal.buckets[1] = None;
        deal.buckets[2] = None;
        deal.buckets[3] = None;
        deal.boards = boards;
        deal.strength.clear();
        deal.runouts = runouts;
        let reached = match index {
            Some(ix) => self.walk_all_ix(ix, worker, &mut deal, 0, 0),
            None => self.walk_all(worker, &mut deal, 0, 0),
        };
        for (player, sum) in sums.iter_mut().enumerate() {
            *sum += self.equity_at(reached, player, &mut deal);
        }
        worker.runouts = deal.runouts.take();
        worker.spare = Some(deal);
    }

    // ---- equity realization hook (`crate::realize`, `mc::realization`) ----

    /// What postflop play adds to `player`'s value at end `index` on this deal (0 without a
    /// [`realization::Realization`]).
    #[inline]
    fn realized(&self, index: usize, player: usize, deal: &Deal) -> f64 {
        match (&self.realization, &deal.buckets[0]) {
            (Some(r), Some(classes)) => r.adjust(index, player, classes),
            _ => 0.0,
        }
    }

    /// Sets (or with `None` removes) the equity realization of the ends that see a flop.
    pub fn set_realization(&mut self, realization: Option<std::sync::Arc<realization::Realization>>) {
        self.realization = realization;
    }

    pub fn realization(&self) -> Option<&realization::Realization> {
        self.realization.as_deref()
    }

    // ---- end of the realization hook ----

    /// Hole cards for every player, then flop, turn and river (`lu`).
    fn deal(worker: &mut Worker) -> [u64; 4] {
        let table = combos();
        let mut used = 0u64;
        for seat in 0..worker.hands.len() {
            let combo = loop {
                let c = worker.rng.below(1326) as usize;
                if table.cards[c] & used == 0 {
                    break c;
                }
            };
            worker.hands[seat] = combo;
            used |= table.cards[combo];
        }
        let mut boards = [0u64; 4];
        let mut board = 0u64;
        for (street, cards) in [(1, 3), (2, 1), (3, 1)] {
            for _ in 0..cards {
                let card = loop {
                    let c = 1u64 << worker.rng.below(52);
                    if c & used == 0 {
                        break c;
                    }
                };
                used |= card;
                board |= card;
            }
            boards[street] = board;
        }
        boards
    }

    /// Chooses an action from a strategy (`lV.a(double[], int, int, double)`).
    fn sample(&self, worker: &mut Worker, at: usize, actions: usize, visits: f64) -> usize {
        if self.sampling != Sampling::Plain && worker.rng.next_double() < 1.0 / (visits + 10000.0).sqrt() {
            return worker.rng.below(actions as u32) as usize;
        }
        if let Some(sure) = (0..actions).find(|&a| worker.buffer[at + a] >= 1.0) {
            return sure;
        }
        let mut r = worker.rng.next_double();
        for a in 0..actions {
            r -= worker.buffer[at + a];
            if r <= 0.0 {
                return a;
            }
        }
        0
    }

    /// Writes the node's current strategy for the dealt hand to the buffer and samples an action.
    fn prepare(&self, worker: &mut Worker, d: &Decision, bucket: usize, at: usize) -> usize {
        let n = d.children.len();
        if worker.buffer.len() <= at + 2 * n {
            worker.buffer.resize(((at + 2 * n) << 1).next_power_of_two(), 0.0);
        }
        d.current(bucket, &mut worker.buffer[at..at + n], self.setup.compat);
        // A hand whose every action is locked learns nothing here, so it is not explored: it plays its lock (until
        // 2026-12-22 it took a random action now and then, 0.6 % of deals at 20,000 visits, and the others learnt
        // against that). HRC explores it.
        if !self.setup.compat.is_hrc() && d.holds(bucket) {
            return self.sample(worker, at, n, f64::INFINITY);
        }
        self.sample(worker, at, n, d.store.data[0].get())
    }

    /// Walks one sampled line to the end, updating the regrets of every
    /// decision on it; the other actions of each decision are valued by
    /// [`Self::walk_one`] (`mf.a(lV, int)`). Returns the end node reached
    /// and its outcome.
    fn walk_all(&self, worker: &mut Worker, deal: &mut Deal, index: usize, at: usize) -> (usize, usize) {
        let d = match &self.nodes[index].kind {
            NodeKind::End(end) => {
                let outcome = deal.outcome(end);
                return (index, outcome);
            }
            NodeKind::Decision(d) => d,
        };
        let n = d.children.len();
        let below = at + 2 * n;
        let bucket = deal.bucket(&*self.abstraction, d.street, d.actor);
        let sampled = self.prepare(worker, d, bucket, at);
        let mut reached = (0, 0);
        for a in 0..n {
            let value = if a == sampled {
                reached = self.walk_all(worker, deal, d.children[a], below);
                self.equity_at(reached, d.actor, deal)
            } else if a == 0 && d.check_continues && worker.rng.next_double() < 0.01 {
                let other = self.walk_all(worker, deal, d.children[a], below);
                self.equity_at(other, d.actor, deal)
            } else {
                self.walk_one(worker, deal, d.children[a], d.actor, 0, 0.0, below)
            };
            worker.buffer[at + n + a] = value;
        }
        d.store.update(&mut worker.rng, &worker.buffer, at, bucket, 1.0, 1.0, worker.shared);
        reached
    }

    fn equity_at(&self, (index, outcome): (usize, usize), player: usize, deal: &mut Deal) -> f64 {
        let NodeKind::End(end) = &self.nodes[index].kind else { unreachable!() };
        self.showdown(index, end, outcome, player, deal) + self.realized(index, player, deal)
    }

    /// EV of `player` below a node, with the others following their
    /// strategies and `player` trying every action at their own decisions
    /// (`mf.a(lV, int, int, double, int)`). `own_decisions` counts those
    /// already passed on this line.
    #[allow(clippy::too_many_arguments)]
    fn walk_one(
        &self,
        worker: &mut Worker,
        deal: &mut Deal,
        index: usize,
        player: usize,
        own_decisions: u32,
        reach: f64,
        at: usize,
    ) -> f64 {
        let d = match &self.nodes[index].kind {
            NodeKind::End(end) => {
                let outcome = deal.outcome(end);
                return self.showdown(index, end, outcome, player, deal) + self.realized(index, player, deal);
            }
            NodeKind::Decision(d) => d,
        };
        let n = d.children.len();
        let below = at + 2 * n;
        let bucket = deal.bucket(&*self.abstraction, d.street, d.actor);
        let sampled = self.prepare(worker, d, bucket, at);
        if d.actor == player {
            // Pruned sampling follows a single action with probability 1 / (2 + own decisions so far).
            let prune = self.sampling == Sampling::Pruned && worker.rng.below(2 + own_decisions) == 0;
            if !prune {
                for a in 0..n {
                    let reach = if a == sampled { reach } else { 0.0 };
                    worker.buffer[at + n + a] = self.walk_one(worker, deal, d.children[a], player, own_decisions, reach, below);
                }
                d.store.update(&mut worker.rng, &worker.buffer, at, bucket, 1.0, reach, worker.shared);
                return worker.buffer[at + n + sampled];
            }
        }
        let own_decisions = own_decisions + u32::from(d.actor == player);
        self.walk_one(worker, deal, d.children[sampled], player, own_decisions, reach, below)
    }

    /// The decision at node `index`.
    fn decision_at(&self, index: usize) -> &Decision {
        match &self.nodes[index].kind {
            NodeKind::Decision(d) => d,
            NodeKind::End(_) => unreachable!("node {index} is a decision"),
        }
    }

    /// [`Self::prepare`] for a node of the index.
    fn prepare_ix(&self, worker: &mut Worker, h: &Hot, index: usize, bucket: usize, at: usize) -> usize {
        let n = h.actions as usize;
        if worker.buffer.len() <= at + 2 * n {
            worker.buffer.resize(((at + 2 * n) << 1).next_power_of_two(), 0.0);
        }
        if h.flags & HOT_PLAIN != 0 {
            let base = h.header as usize + h.row as usize * bucket;
            match_regrets(h.data, base, n, h.flags & HOT_FOLD_DESPITE_CHECK != 0, &mut worker.buffer[at..at + n]);
            self.sample(worker, at, n, h.data[0].get())
        } else {
            self.prepare(worker, self.decision_at(index), bucket, at)
        }
    }

    /// [`Self::walk_all`] through the index: the same steps, read from [`WalkIndex`].
    fn walk_all_ix(&self, ix: &WalkIndex, worker: &mut Worker, deal: &mut Deal, index: usize, at: usize) -> (usize, usize) {
        let h = ix.hot[index];
        if h.flags & HOT_DECISION == 0 {
            let NodeKind::End(end) = &self.nodes[index].kind else { unreachable!() };
            let outcome = deal.outcome(end);
            return (index, outcome);
        }
        let (n, actor) = (h.actions as usize, h.actor as usize);
        let below = at + 2 * n;
        let bucket = deal.bucket(&*self.abstraction, h.street as usize, actor);
        let sampled = self.prepare_ix(worker, &h, index, bucket, at);
        let mut reached = (0, 0);
        for a in 0..n {
            let child = ix.kids[h.kids as usize + a] as usize;
            let value = if a == sampled {
                reached = self.walk_all_ix(ix, worker, deal, child, below);
                self.equity_at(reached, actor, deal)
            } else if a == 0 && h.flags & HOT_CHECK_CONTINUES != 0 && worker.rng.next_double() < 0.01 {
                let other = self.walk_all_ix(ix, worker, deal, child, below);
                self.equity_at(other, actor, deal)
            } else {
                self.walk_one_ix(ix, worker, deal, child, actor, 0, 0.0, below)
            };
            worker.buffer[at + n + a] = value;
        }
        self.decision_at(index).store.update(&mut worker.rng, &worker.buffer, at, bucket, 1.0, 1.0, worker.shared);
        reached
    }

    /// [`Self::walk_one`] through the index.
    #[allow(clippy::too_many_arguments)]
    fn walk_one_ix(
        &self,
        ix: &WalkIndex,
        worker: &mut Worker,
        deal: &mut Deal,
        index: usize,
        player: usize,
        own_decisions: u32,
        reach: f64,
        at: usize,
    ) -> f64 {
        let h = ix.hot[index];
        if h.flags & HOT_DECISION == 0 {
            let NodeKind::End(end) = &self.nodes[index].kind else { unreachable!() };
            let outcome = deal.outcome(end);
            return self.showdown(index, end, outcome, player, deal) + self.realized(index, player, deal);
        }
        let (n, actor) = (h.actions as usize, h.actor as usize);
        let below = at + 2 * n;
        let bucket = deal.bucket(&*self.abstraction, h.street as usize, actor);
        let sampled = self.prepare_ix(worker, &h, index, bucket, at);
        let kids = &ix.kids[h.kids as usize..h.kids as usize + n];
        if actor == player {
            // Pruned sampling follows a single action with probability 1 / (2 + own decisions so far).
            let prune = self.sampling == Sampling::Pruned && worker.rng.below(2 + own_decisions) == 0;
            if !prune {
                for a in 0..n {
                    let reach = if a == sampled { reach } else { 0.0 };
                    worker.buffer[at + n + a] =
                        self.walk_one_ix(ix, worker, deal, kids[a] as usize, player, own_decisions, reach, below);
                }
                self.decision_at(index).store.update(&mut worker.rng, &worker.buffer, at, bucket, 1.0, reach, worker.shared);
                return worker.buffer[at + n + sampled];
            }
        }
        let own_decisions = own_decisions + u32::from(actor == player);
        self.walk_one_ix(ix, worker, deal, kids[sampled] as usize, player, own_decisions, reach, below)
    }

    /// Average sampled equity of each player.
    pub fn ev(&self) -> Vec<f64> {
        self.ev_sum.iter().map(|s| s / self.iterations.max(1) as f64).collect()
    }

    pub fn ev_sum(&self) -> &[f64] {
        &self.ev_sum
    }

    pub fn start_equity(&self) -> Result<Vec<f64>, String> {
        self.valuation.start(&self.setup)
    }

    /// For a hand kept in memory between calls (theta_api's live sessions): the generator and the
    /// sampling the next call starts with, as one that read the hand from its file would.
    pub fn set_rng(&mut self, rng: Rng) {
        self.rng = rng;
    }

    pub fn set_sampling(&mut self, sampling: Sampling) {
        self.sampling = sampling;
    }

    /// Forgets the deals counted and the EVs they summed up, as a solver read from a file starts.
    pub fn restart_count(&mut self) {
        self.iterations = 0;
        self.ev_sum.iter_mut().for_each(|s| *s = 0.0);
    }

    /// The seats' EVs and the deal count start again here (the deals so far were played in another game: before the
    /// nodelocks of a call); what the nodes learnt and their update counts stay, and the generators of later runs go
    /// on from the deals so far ([`Self::run_parallel`], the extra runouts).
    pub fn count_evs_from_here(&mut self) {
        self.warm_up += self.iterations;
        self.restart_count();
    }

    /// The deals so far were a warm-up, played at other values than the hand's (the rounds of the realization): the
    /// EVs, the deals and each decision's updates count from here on. What was learnt, and how it is weighted, stays.
    pub fn count_from_here(&mut self) {
        self.warm_up += self.iterations;
        self.restart_count();
        for node in &mut self.nodes {
            if let NodeKind::Decision(d) = &mut node.kind {
                d.warm_up = u32::try_from(d.store.visits.load(Ordering::Relaxed)).unwrap_or(u32::MAX);
                d.warm_values = if d.store.kind.weight() {
                    let n = d.store.actions + 1;
                    (0..d.buckets()).flat_map(|b| (0..n).map(move |a| (b, a))).map(|(b, a)| d.store.data[d.store.regrets(b) + a].get()).collect()
                } else {
                    Box::default()
                };
            }
        }
    }

    /// What the tree's builder says of each decision's actions, as a tree read from a file has
    /// it (a pruned tree may keep what the decision had before).
    pub fn relink(&mut self) {
        for index in 0..self.nodes.len() {
            if let Some(children) = self.nodes[index].decision().map(|d| d.children.clone()) {
                link(&mut self.nodes, index, children);
            }
        }
    }

    /// What writing the hand to a save file and reading it back does to what every node has
    /// learned (`Save::of_solver`, then `Save::solver`: [`Decision::values`] in single precision,
    /// [`Decision::restore`], the locks put back in their order, the end equities in single
    /// precision), done in place.
    pub fn round_as_saved(&mut self) -> Result<(), String> {
        let single = |v: f64| f64::from(v as f32);
        for node in &mut self.nodes {
            match &mut node.kind {
                NodeKind::Decision(d) => {
                    let store = &mut d.store;
                    store.write_out();
                    if let Some(target) = &mut store.target {
                        target.wanted.iter_mut().for_each(|w| *w = single(*w));
                        target.low.set(single(target.low.get()));
                        target.high.set(single(target.high.get()));
                        for (edge, played) in target.edge.iter().zip(&target.edge_played) {
                            let value = single(edge.get());
                            edge.set(value);
                            played.set(value);
                        }
                    }
                    let mut data: Vec<f64> = store.data.iter().map(Cell::get).collect();
                    narrow(store.kind, store.actions, &mut data);
                    for (cell, value) in store.data.iter().zip(data) {
                        cell.set(single(value));
                    }
                    store.visits.store(store.data[0].get().round() as u64, Ordering::Relaxed);
                    for (a, cell) in store.written.iter().enumerate() {
                        cell.set(store.data[1 + a].get());
                    }
                    let locks: Vec<(usize, Vec<f64>)> = d
                        .locks
                        .iter()
                        .enumerate()
                        .filter_map(|(a, lock)| lock.as_ref().map(|f| (a, f.iter().map(|&v| single(v)).collect())))
                        .collect();
                    if !locks.is_empty() {
                        d.locks.iter_mut().for_each(|lock| *lock = None);
                        for (a, frequencies) in &locks {
                            d.lock(*a, frequencies)?;
                        }
                    }
                }
                NodeKind::End(end) => end.equity.iter_mut().for_each(|v| *v = single(*v)),
            }
        }
        Ok(())
    }

    /// What saving the hand does to every decision besides reading it ([`Decision::values`]).
    pub fn write_out_all(&self) {
        for node in &self.nodes {
            if let NodeKind::Decision(d) = &node.kind {
                d.store.write_out();
            }
        }
    }

    /// What showing or saving the hand changes besides (the counters a node writes out,
    /// [`Decision::values`]), so that a look at the hand in the middle of a run can be undone
    /// with [`Self::put_counters`] and leaves the run as it would have gone without it.
    pub fn counters(&self) -> Counters {
        let mut kept = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            if let NodeKind::Decision(d) = &node.kind {
                let store = &d.store;
                let played = store.target.as_ref().map_or_else(Vec::new, |t| t.edge_played.iter().map(Cell::get).collect());
                kept.push((index, store.data[0].get(), store.written.iter().map(Cell::get).collect(), played));
            }
        }
        Counters(kept)
    }

    pub fn put_counters(&self, counters: &Counters) {
        for (index, first, written, played) in &counters.0 {
            let NodeKind::Decision(d) = &self.nodes[*index].kind else { continue };
            let store = &d.store;
            store.data[0].set(*first);
            for (cell, &value) in store.written.iter().zip(written) {
                cell.set(value);
            }
            if let Some(target) = &store.target {
                for (cell, &value) in target.edge_played.iter().zip(played) {
                    cell.set(value);
                }
            }
        }
    }
}

/// See [`McSolver::counters`].
pub struct Counters(Vec<(usize, f64, Vec<f64>, Vec<f64>)>);

/// What the tree builder needs to know.
struct Tree<'a> {
    setup: &'a HandSetup,
    valuation: &'a Valuation,
    max_active: usize,
    rules: &'a TreeRules,
    postflop: &'a PostflopRules,
    check: CheckRules,
    abstraction: &'a dyn Buckets,
    /// The kind of store of the decisions of each street.
    stores: [StoreKind; 4],
    /// Ends whose equities are worked out after the build, on every core (see [`EndQueue`]).
    queue: Option<std::cell::RefCell<EndQueue>>,
}

/// The ends of a tree whose equities are worked out once it is built, on every core: each
/// end's outcomes, by their number among the tree's different results ([`EndSet`]).
#[derive(Default)]
struct EndQueue {
    set: EndSet,
    /// For each end built: its node and the result of each outcome.
    ends: Vec<(usize, Vec<u32>)>,
}

impl EndQueue {
    fn wanted(valuation: &Valuation) -> bool {
        EndSet::wanted(valuation)
    }

    fn push(&mut self, index: usize, states: Vec<crate::betting::EndState>) -> Result<(), String> {
        let ids = states.iter().map(|state| self.set.id(state)).collect::<Result<Vec<u32>, String>>()?;
        self.ends.push((index, ids));
        Ok(())
    }

    /// Values every different result and gives each end its equities, outcome by outcome
    /// as [`end_node`] does.
    fn fill(self, nodes: &mut [Node], setup: &HandSetup, valuation: &Valuation) -> Result<(), String> {
        let values = self.set.values(setup, valuation)?;
        for (index, ids) in self.ends {
            let NodeKind::End(end) = &mut nodes[index].kind else { unreachable!("a queued node is an end") };
            end.equity.reserve_exact(ids.len() * end.seats as usize);
            for id in ids {
                end.equity.extend_from_slice(&values[id as usize]);
            }
            end.equity.shrink_to_fit();
        }
        Ok(())
    }
}

/// Adds the node for `pos` and everything below it (`ml`). A position with
/// a single continuation is not a node; its action joins the edge.
fn build(
    nodes: &mut Vec<Node>,
    mut pos: Position,
    parent_actions: usize,
    mut fold_when_checking: bool,
    tree: &Tree,
) -> Result<usize, String> {
    if nodes.len() > 2_000_000 {
        return Err("the tree has more than two million nodes; use fewer bet sizes".into());
    }
    if nodes.len() % 256 == 0 {
        crate::interrupt::check()?;
    }
    let mut kids = children(&pos, tree.max_active, fold_when_checking, tree.rules, tree.postflop, &tree.check);
    while kids.len() == 1 {
        (pos, fold_when_checking) = kids.pop().unwrap();
        kids = children(&pos, tree.max_active, fold_when_checking, tree.rules, tree.postflop, &tree.check);
    }
    let edge = pos.actions[parent_actions..].to_vec();
    let path = pos.actions.clone();
    let index = nodes.len();
    if kids.is_empty() {
        let end = match &tree.queue {
            Some(queue) => {
                let (end, states) = end_shape(&pos, tree.setup, tree.valuation);
                queue.borrow_mut().push(index, states)?;
                end
            }
            None => end_node(&pos, tree.setup, tree.valuation)?,
        };
        nodes.push(Node { edge, path, kind: NodeKind::End(end) });
        return Ok(index);
    }
    let decision = decision_node(&pos, kids.len(), tree.abstraction, tree.stores)?;
    nodes.push(Node { edge, path, kind: NodeKind::Decision(decision) });
    let depth = pos.actions.len();
    let mut child_indices = Vec::with_capacity(kids.len());
    for (kid, flag) in kids {
        child_indices.push(build(nodes, kid, depth, flag, tree)?);
    }
    link(nodes, index, child_indices);
    Ok(index)
}

/// The end of a hand at `pos`, with the equities of every showdown result.
fn end_node(pos: &Position, setup: &HandSetup, valuation: &Valuation) -> Result<End, String> {
    // (Only a tree given from outside, a damaged file's, can have it.)
    if pos.state.unfolded_players().is_empty() {
        return Err(format!("nobody is left in the hand after [{}]", format_path(&pos.actions)));
    }
    let (mut end, states) = end_shape(pos, setup, valuation);
    end.equity.reserve_exact(end.outcomes() * end.seats as usize);
    for result in &states {
        end.equity.extend(valuation.end(setup, result)?);
    }
    end.equity.shrink_to_fit();
    Ok(end)
}

/// The end of a hand at `pos` without its equities, and the result of each of its outcomes.
fn end_shape(pos: &Position, setup: &HandSetup, valuation: &Valuation) -> (End, Vec<crate::betting::EndState>) {
    let state = &pos.state;
    let mut players = state.unfolded_players();
    // Every vector of a node is as long as its content (see `mc::memory`).
    players.shrink_to_fit();
    // By investment, largest first; equal investments in seat order.
    let invested: Vec<i64> = players.iter().map(|&p| state.committed[p] + state.bets[p]).collect();
    let mut order: Vec<usize> = (0..players.len()).collect();
    order.sort_by(|&a, &b| invested[b].cmp(&invested[a]).then(a.cmp(&b)));
    let end = End { players, order, equity: Vec::new(), seats: setup.players() as u32, street: Some(state.street) };
    let states = (0..end.outcomes())
        .map(|outcome| {
            let ranks = if end.players.len() == 1 { vec![1] } else { end.ranks(outcome) };
            end_state(state, &ranks, rake_of(valuation), &pos.actions)
        })
        .collect();
    (end, states)
}

/// A decision at `pos` with `actions` choices and nothing learned yet.
fn decision_node(pos: &Position, actions: usize, abstraction: &dyn Buckets, stores: [StoreKind; 4]) -> Result<Decision, String> {
    let actor = pos.actor.ok_or("a node with continuations has nobody to act")?;
    let street = pos.state.street as usize;
    let buckets = if street == 0 { NUM_CLASSES } else { abstraction.count_for(street, actor) };
    if buckets == 0 {
        return Err(format!("the abstraction has no buckets for player {actor} on street {street}"));
    }
    Ok(Decision {
        warm_up: 0,
        warm_values: Box::default(),
        actor,
        street,
        children: Vec::new(),
        store: Store::new(buckets, actions, stores[street]),
        fold_despite_check: false,
        check_continues: false,
        locks: vec![None; actions],
    })
}

/// Attaches a decision's children once they exist.
fn link(nodes: &mut [Node], index: usize, children: Vec<usize>) {
    let second = &nodes[children[1]];
    let checks = second.edge.first().is_some_and(|a| a.kind == ActionKind::Check);
    let continues = second.decision().is_some();
    let NodeKind::Decision(d) = &mut nodes[index].kind else { unreachable!() };
    d.fold_despite_check = checks;
    d.check_continues = checks && continues;
    d.children = children;
}

/// One node of a tree given explicitly, as HRC saves it: the actions that
/// lead to it from its parent and its children (none at the end of a hand).
#[derive(Debug, Clone, PartialEq)]
pub struct TreeNode {
    pub actions: Vec<Action>,
    pub children: Vec<usize>,
    /// Of an end: the street it is on, which the actions do not say where the last streets are dealt without a decision. None: not known.
    pub ends_on: Option<u8>,
}

/// Adds node `id` of an explicit tree and everything below it. Returns the
/// new index; `map[id]` records it too.
fn build_given(
    nodes: &mut Vec<Node>,
    parent: &Position,
    id: usize,
    given: &[TreeNode],
    map: &mut [Option<usize>],
    setup: &HandSetup,
    valuation: &Valuation,
    abstraction: &dyn Buckets,
) -> Result<usize, String> {
    let node = given.get(id).ok_or_else(|| format!("the tree has no node {id}"))?;
    if nodes.len() % 256 == 0 {
        crate::interrupt::check()?;
    }
    if map[id].is_some() {
        return Err(format!("node {id} of the tree is reached twice"));
    }
    let mut pos = crate::nash::follow(parent, node)?;
    let index = nodes.len();
    map[id] = Some(index);
    let edge = pos.actions[parent.actions.len()..].to_vec();
    let path = pos.actions.clone();
    if node.children.is_empty() {
        if pos.actor.is_some() {
            return Err(format!("the tree ends after [{}], where a player still has to act", format_path(&path)));
        }
        let mut end = end_node(&pos, setup, valuation)?;
        end.street = node.ends_on;
        nodes.push(Node { edge, path, kind: NodeKind::End(end) });
        return Ok(index);
    }
    if node.children.len() < 2 {
        return Err(format!("node {id} of the tree has a single continuation"));
    }
    while pos.actor.is_none() && pos.state.street < 3 {
        pos = pos.next_street();
    }
    let decision = decision_node(&pos, node.children.len(), abstraction, WHOLE_HAND)?;
    nodes.push(Node { edge, path, kind: NodeKind::Decision(decision) });
    let mut child_indices = Vec::with_capacity(node.children.len());
    for &child in &node.children {
        child_indices.push(build_given(nodes, &pos, child, given, map, setup, valuation, abstraction)?);
    }
    link(nodes, index, child_indices);
    Ok(index)
}

fn rake_of(valuation: &Valuation) -> Option<&crate::betting::Rake> {
    match &valuation.model {
        EquityModel::ChipEv { rake } => rake.as_ref(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::nash::INLINE_ENDS;

    thread_local! {
        /// Makes this thread's sampling walk the nodes, as before [`WalkIndex`].
        pub(super) static OLD_WALK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Every equity of every end, as bits.
    fn end_bits(solver: &McSolver) -> Vec<Vec<u64>> {
        solver
            .nodes
            .iter()
            .filter_map(|n| match &n.kind {
                NodeKind::End(end) => Some(end.equity.iter().map(|v| v.to_bits()).collect()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn queued_ends_have_the_same_equities_to_the_bit() {
        let others = |n: usize| (0..n).map(|i| 8.0 + (i * 37 % 50) as f64).collect::<Vec<f64>>();
        let payouts = |n: usize| (0..n).map(|i| 1000.0 / (1.0 + i as f64)).collect::<Vec<f64>>();
        let models = [
            // 100 or more players elsewhere: the approximate integral.
            EquityModel::MttIcm { payouts: payouts(80), other_stacks: others(150), bounty: None, other_bounty: 0.0, method: Default::default() },
            // Fewer: the exact one.
            EquityModel::MttIcm { payouts: payouts(20), other_stacks: others(30), bounty: None, other_bounty: 0.0, method: Default::default() },
            EquityModel::Icm { payouts: vec![50.0, 30.0, 20.0], bounty: None },
            // Future Game Simulation: the next hands are simulated, on the worker threads alone.
            EquityModel::Fgs { payouts: vec![50.0, 30.0, 20.0], bounty: None, depth: 1, depth_3way: 1, next_level: None },
        ];
        for model in models {
            let solve = |inline: bool| {
                INLINE_ENDS.with(|f| f.set(inline));
                let setup = HandSetup::new(vec![200_000, 140_000, 300_000, 90_000, 250_000, 180_000], 10_000, 5_000, 10_000).with_compat(crate::betting::Compat::Hrc);
                let rules = TreeRules::General(Default::default());
                let solver = McSolver::new(setup, model.clone(), 6, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4]));
                INLINE_ENDS.with(|f| f.set(false));
                solver.unwrap()
            };
            let (inline, queued) = (solve(true), solve(false));
            let bits = end_bits(&inline);
            assert!(bits.len() > 100, "a tree with many ends: {}", bits.len());
            assert_eq!(bits, end_bits(&queued));
        }
    }

    /// The walk through [`WalkIndex`] is the walk through the nodes: after the same deals, from
    /// the same generator, every regret, sum and counter is the same to the bit, with betting
    /// after the flop, folds offered where checking is free (both kinds), a locked decision and a
    /// decision with a frequency target among them.
    #[test]
    fn indexed_walk_is_the_same_walk() {
        use crate::tree::CheckNode;
        let solve = |old: bool| {
            OLD_WALK.with(|f| f.set(old));
            let setup = HandSetup::new(vec![200_000, 140_000, 300_000, 90_000], 10_000, 5_000, 10_000).with_compat(crate::betting::Compat::Hrc);
            let mut mc = McSolver::with_postflop(
                setup,
                EquityModel::ChipEv { rake: None },
                4,
                &TreeRules::General(Default::default()),
                &PostflopRules::Basic(Default::default()),
                CheckRules([CheckNode::CheckDown, CheckNode::Fold, CheckNode::Fold, CheckNode::Plain]),
                Box::new(ClassBuckets),
                Sampling::Pruned,
                Rng::new([1, 2, 3, 4]),
            )
            .unwrap();
            let plain = |d: &Decision| !d.fold_despite_check && !d.check_continues;
            let decisions: Vec<usize> =
                (0..mc.nodes.len()).filter(|&i| mc.nodes[i].decision().is_some_and(plain)).collect();
            let count = |f: fn(&Decision) -> bool| mc.nodes.iter().filter_map(Node::decision).filter(|d| f(d)).count();
            assert!(decisions.len() > 100, "a tree with betting after the flop: {}", decisions.len());
            assert!(count(|d| d.fold_despite_check) > 20 && count(|d| d.check_continues) > 20);
            {
                let NodeKind::Decision(d) = &mut mc.nodes[decisions[3]].kind else { unreachable!() };
                let buckets = d.buckets();
                d.lock(0, &vec![0.3; buckets]).unwrap();
            }
            {
                let NodeKind::Decision(d) = &mut mc.nodes[decisions[1]].kind else { unreachable!() };
                let n = d.children.len();
                let mut wanted = vec![None; n];
                wanted[0] = Some(0.4);
                d.set_targets(&wanted, &vec![0.0; n], Compat::Hrc).unwrap();
            }
            mc.run(15_000);
            mc.run(5_000);
            OLD_WALK.with(|f| f.set(false));
            mc
        };
        let bits = |mc: &McSolver| -> (Vec<Vec<u64>>, Vec<u64>, Vec<u64>) {
            let stores = mc
                .nodes
                .iter()
                .filter_map(|n| n.decision())
                .map(|d| d.store.data.iter().map(|c| c.get().to_bits()).chain([d.visits()]).collect())
                .collect();
            (stores, mc.ev_sum.iter().map(|v| v.to_bits()).collect(), mc.rng.state.to_vec())
        };
        let (old, new) = (bits(&solve(true)), bits(&solve(false)));
        assert!(old.0.iter().flatten().any(|&b| b != 0), "something was learned");
        assert_eq!(old, new);
    }

    #[test]
    fn exact_engine_ends_have_the_same_equities_to_the_bit() {
        use crate::nash::{AlgorithmKind, NodeKind as ExactKind, Solver};
        let bits = |solver: &Solver| -> Vec<Vec<Vec<u64>>> {
            solver
                .nodes
                .iter()
                .filter_map(|n| match &n.kind {
                    ExactKind::End(end) => Some(end.equity.iter().map(|p| p.iter().map(|v| v.to_bits()).collect()).collect()),
                    _ => None,
                })
                .collect()
        };
        let others = (0..150).map(|i| 8.0 + (i * 37 % 50) as f64).collect::<Vec<f64>>();
        let models = [
            EquityModel::MttIcm { payouts: (0..80).map(|i| 1000.0 / (1.0 + i as f64)).collect(), other_stacks: others, bounty: None, other_bounty: 0.0, method: Default::default() },
            EquityModel::Icm { payouts: vec![50.0, 30.0, 20.0], bounty: None },
            EquityModel::Fgs { payouts: vec![50.0, 30.0, 20.0], bounty: None, depth: 2, depth_3way: 1, next_level: None },
        ];
        for model in models {
            let solve = |inline: bool| {
                INLINE_ENDS.with(|f| f.set(inline));
                let setup = HandSetup::new(vec![200_000, 140_000, 300_000, 90_000, 250_000], 10_000, 5_000, 10_000).with_compat(crate::betting::Compat::Hrc);
                let rules = TreeRules::General(Default::default());
                let check = CheckRules::app(false);
                let solver = Solver::with_rules(setup, model.clone(), 3, AlgorithmKind::FictitiousPlay, &rules, check);
                INLINE_ENDS.with(|f| f.set(false));
                solver.unwrap()
            };
            let (inline, deferred) = (solve(true), solve(false));
            let inline = bits(&inline);
            assert!(inline.len() > 100, "a tree with many ends: {}", inline.len());
            assert_eq!(inline, bits(&deferred));
        }
    }

    #[test]
    fn generator_matches_commons_rng() {
        // First outputs of XoShiRo256StarStar(1, 2, 3, 4).
        let mut rng = Rng::new([1, 2, 3, 4]);
        assert_eq!(rng.next_long(), 11520);
        assert_eq!(rng.next_long(), 0);
        assert_eq!(rng.next_long(), 1509978240);
        // An int is the low half of a long, the next one its high half.
        let mut rng = Rng::new([1, 2, 3, 4]);
        assert_eq!((rng.next_int(), rng.next_int()), (11520, 0));
        let mut rng = Rng::new([5, 6, 7, 8]);
        let d = rng.next_double();
        assert!((0.0..1.0).contains(&d));
        for bound in [1u32, 2, 52, 1326] {
            assert!((0..1000).all(|_| rng.below(bound) < bound));
        }
    }

    #[test]
    fn showdown_outcomes_round_trip() {
        // Three players; the middle one invested most, then the first, then the last.
        let end = End { players: vec![0, 2, 3], order: vec![1, 0, 2], equity: Vec::new(), seats: 4, street: None };
        assert_eq!(end.outcomes(), 9);
        for outcome in 0..9 {
            let ranks = end.ranks(outcome);
            // Strengths by seat that realise those ranks give the outcome back.
            let mut strength = vec![0i16; 4];
            for (position, &seat) in end.players.iter().enumerate() {
                strength[seat] = ranks[position] as i16;
            }
            // A rank of 0 only says "behind", so skip outcomes where two such players would tie.
            if ranks.iter().filter(|&&r| r == 0).count() < 2 {
                assert_eq!(end.outcome(&strength), outcome, "{ranks:?}");
            }
        }
    }

    #[test]
    fn heads_up_agrees_with_the_enumerated_solver() {
        use crate::nash::{AlgorithmKind, Solver};
        let setup = || HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0).with_compat(crate::betting::Compat::Hrc);
        let model = || EquityModel::ChipEv { rake: None };
        let mut exact = Solver::new(setup(), model(), 3, AlgorithmKind::FictitiousPlay).unwrap();
        exact.iterate(300).unwrap();
        let mut mc =
            McSolver::new(setup(), model(), 2, &TreeRules::PushFold, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
        mc.run(400_000);
        // The small blind's shoving frequency and both equities are close.
        let share = |strategy: &dyn Fn(usize) -> f64| {
            (0..NUM_CLASSES).map(|c| strategy(c) * crate::hands::class_weight(c) as f64).sum::<f64>() / 1326.0
        };
        let exact_push = share(&|c| exact.nodes[0].decision().unwrap().strategy[1][c]);
        let sampled_push = share(&|c| mc.nodes[0].decision().unwrap().average(c)[1]);
        assert!((exact_push - sampled_push).abs() < 0.03, "{exact_push} vs {sampled_push}");
        assert!((mc.ev()[0] - exact.ev(0).unwrap()).abs() < 3.0, "{:?}", mc.ev());
        assert_eq!(mc.nodes[0].decision().unwrap().visits(), 400_000);
    }
}
