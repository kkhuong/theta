//! HRC's estimate of the memory a tree needs (`mp`).
//!
//! The tree page of HRC's hand setup shows "Total Nodes" and "Total Tree
//! Size" while the betting rules are edited, with a tooltip that splits them
//! by street and adds the "Equity Caches" (the end nodes). The numbers are a
//! formula over the tree, not a measurement: per decision a fixed overhead
//! plus the size of its store, per end node the size of its equity table,
//! all in bytes of a JVM with 24-byte array headers. The page walks the tree
//! description without creating any node (`ml.a(mp, rD, mi, mm, ld)`,
//! [`McSolver::tree_size`] here); "Duplicate Hand" applies the same formula
//! to the nodes of an existing tree ([`McSolver::size`]).
//!
//! That is HRC's number, kept exactly. What this program holds for a tree is
//! something else, and it is counted here too: [`McSolver::own_size`] and
//! [`McSolver::allocated_bytes`] measure a tree that was built,
//! [`McSolver::tree_sizes`] predicts the same bytes on the walk that makes
//! HRC's estimate, without building a node. The tree builder allocates every
//! vector at its exact length, so the prediction equals the measurement.
//! Neither contains the lookup tables a run loads besides: [`tables`].

use super::{Buckets, McSolver, NodeKind, StoreKind};
use crate::betting::{Action, ActionKind, HandSetup, Position};
use crate::hands::NUM_CLASSES;
use crate::nash::{children, settle, EquityModel};
use crate::tree::{CheckRules, PostflopRules, TreeRules};
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};

/// Bytes HRC counts for an array header (`mp.a`).
const HEADER: i32 = 24;
/// Bytes HRC counts for each of ten objects around a decision (`mp.b`).
const OBJECT: i32 = 36;

/// Decisions and estimated bytes of a tree, as HRC's tree page adds them up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TreeSize {
    /// Decisions before the flop, on the flop, the turn and the river.
    pub decisions: [u64; 4],
    /// Estimated bytes of those decisions.
    pub decision_bytes: [i64; 4],
    /// End nodes.
    pub ends: u64,
    /// Estimated bytes of the end nodes ("Equity Caches").
    pub end_bytes: i64,
}

impl TreeSize {
    /// HRC's "Total Nodes": the decisions.
    pub fn total_decisions(&self) -> u64 {
        self.decisions.iter().sum()
    }

    /// HRC's "Total Tree Size" in bytes: decisions and end nodes.
    pub fn total_bytes(&self) -> i64 {
        self.decision_bytes.iter().sum::<i64>() + self.end_bytes
    }

    fn add_decision(&mut self, street: usize, actions: usize, acted: u32, buckets: usize, kind: StoreKind) {
        self.decisions[street] += 1;
        self.decision_bytes[street] += decision_bytes(actions, acted, buckets, kind);
    }

    fn add_end(&mut self, players: usize, unfolded: usize, acted: u32) {
        self.ends += 1;
        self.end_bytes += end_bytes(players, unfolded, acted);
    }
}

/// Bytes this program holds for a tree: the nodes with their actions, the
/// stores, the locks and the equity tables. Capacities of the vectors, not
/// what the allocator rounds them up to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OwnSize {
    /// Bytes of the decisions before the flop, on the flop, the turn and the river.
    pub decision_bytes: [u64; 4],
    /// Bytes of the end nodes.
    pub end_bytes: u64,
    /// Room the node vector has beyond its nodes: none in a tree as it was
    /// built, some after nodes were added to it.
    pub spare_bytes: u64,
    /// Of all the above, the bytes of the nodes' `path` vectors (the actions
    /// from the start of the hand, which could be found by walking up).
    pub path_bytes: u64,
}

impl OwnSize {
    pub fn total_bytes(&self) -> u64 {
        self.decision_bytes.iter().sum::<u64>() + self.end_bytes + self.spare_bytes
    }
}

/// What is to be done to a decision before the sampling starts, as far as it
/// changes the node's size ([`McSolver::tree_sizes`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlannedLocks {
    /// Actions that will be locked to a range ([`super::Decision::lock`]).
    pub locked_actions: usize,
    /// The node gets a frequency lock ([`super::Decision::set_targets`]).
    /// Locking an action to a range removes it again, so this counts only
    /// with no locked action.
    pub frequency_lock: bool,
}

/// Tells [`McSolver::tree_sizes`] the locks of a decision: its number among
/// the decisions in pre-order and the actions that lead to it.
pub type LockPlan<'a> = &'a dyn Fn(usize, &[Action]) -> PlannedLocks;

/// Bytes of a node without what its kind adds: the node itself and the
/// actions of its edge and its path.
fn own_node_bytes(edge: usize, path: usize) -> u64 {
    (size_of::<super::Node>() + (edge + path) * size_of::<Action>()) as u64
}

/// Bytes of a store of this kind (`Store::new`, and `Target::new` for a frequency lock).
pub fn own_store_bytes(kind: StoreKind, actions: usize, buckets: usize) -> u64 {
    let cell = size_of::<super::Cell>();
    let written = if kind.sums_apart() { actions } else { 0 };
    let target = if kind == StoreKind::Target { actions * size_of::<f64>() + 2 * actions * cell } else { 0 };
    ((kind.header(actions) + kind.row(actions) * buckets + written) * cell + target) as u64
}

/// Bytes of a decision with `actions` choices: its children, its store and
/// its locks, `locked` of them set.
fn own_decision_bytes(edge: usize, path: usize, actions: usize, buckets: usize, kind: StoreKind, locked: usize) -> u64 {
    own_node_bytes(edge, path)
        + own_store_bytes(kind, actions, buckets)
        + (actions * (size_of::<usize>() + size_of::<Option<Vec<f64>>>()) + locked * buckets * size_of::<f64>()) as u64
}

/// Bytes of an end node: who is in, in which order, and one equity per seat
/// for each of the `3^(unfolded - 1)` showdown results.
fn own_end_bytes(edge: usize, path: usize, seats: usize, unfolded: usize) -> u64 {
    let outcomes = 3usize.pow(unfolded.saturating_sub(1) as u32);
    own_node_bytes(edge, path) + (2 * unfolded * size_of::<usize>() + outcomes * seats * size_of::<f64>()) as u64
}

/// A size in binary units with three significant digits or so: "812 B",
/// "1.84 MB", "23.4 GB". HRC's own figures keep HRC's form ([`size_text`]).
pub fn own_size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1023.5 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    match unit {
        0 => format!("{bytes} B"),
        _ if value < 9.995 => format!("{value:.2} {}", UNITS[unit]),
        _ if value < 99.95 => format!("{value:.1} {}", UNITS[unit]),
        _ => format!("{value:.0} {}", UNITS[unit]),
    }
}

/// One of the lookup tables a run works with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// What it is, for a reader.
    pub name: &'static str,
    pub bytes: u64,
}

/// The lookup tables a Monte Carlo run with this equity model and this
/// abstraction works with, and the bytes each holds: the sizes of the loaded
/// structures (capacities of their vectors), not a formula. They are the
/// fixed part of a run's memory, the same for every tree, and neither HRC's
/// estimate nor [`OwnSize`] contains them. Several runs in one process share
/// them.
///
/// The abstraction is the one the run was or would be built with, so its
/// tables are loaded; Future Game Simulation's tables are loaded here if
/// they are not yet (those of mode `compat`, the hand's), as building the tree would.
pub fn tables(model: &EquityModel, abstraction: &dyn Buckets, compat: crate::betting::Compat) -> Result<Vec<Table>, String> {
    let mut tables = vec![
        Table { name: "hand evaluator", bytes: crate::eval::table_bytes() as u64 },
        Table { name: "hand combinations", bytes: crate::hands::combos_bytes() as u64 },
    ];
    let streets = abstraction.table_bytes();
    for (street, name) in ["", "flop abstraction", "turn abstraction", "river abstraction"].into_iter().enumerate() {
        if streets[street] > 0 {
            tables.push(Table { name, bytes: streets[street] });
        }
    }
    if streets.iter().any(|&bytes| bytes > 0) {
        tables.push(Table { name: "canonical boards", bytes: crate::abstraction::iso::loaded_bytes() as u64 });
    }
    if matches!(model, EquityModel::Fgs { .. }) {
        let ranges = crate::fgs::tables_bytes(Some(compat))?;
        tables.push(Table { name: "two-way equities (2wh)", bytes: crate::preflop::loaded_bytes() as u64 });
        tables.push(Table { name: "three-way equities (3wh)", bytes: crate::preflop3::loaded_bytes() as u64 });
        tables.push(Table { name: "FGS range tables", bytes: ranges as u64 });
    }
    Ok(tables)
}

/// Bytes of an array of `len` doubles with its owner (`mx.a(int, int)`).
/// HRC computes in 32-bit integers, and so does this.
fn array_bytes(len: i32) -> i64 {
    i64::from(2i32.wrapping_mul(HEADER).wrapping_add(len.wrapping_shl(3)).wrapping_add(8))
}

/// Bytes of a decision's store (`NodeStrategyStore.a(int, int, int, int)`).
pub fn store_bytes(kind: StoreKind, actions: usize, buckets: usize) -> i64 {
    let (a, b) = (actions as i32, buckets as i32);
    let twice = a.wrapping_shl(1).wrapping_add(1);
    match kind {
        StoreKind::BucketSums => array_bytes(1i32.wrapping_add(twice.wrapping_mul(b))) + i64::from(HEADER + 32),
        StoreKind::NodeSums => array_bytes(1i32.wrapping_add(b.wrapping_add(1).wrapping_mul(a))),
        StoreKind::NodeAndBucketSums => {
            array_bytes(a.wrapping_add(1).wrapping_add(b.wrapping_mul(a).wrapping_shl(1))) + i64::from(HEADER + 32)
        }
        StoreKind::Full | StoreKind::Target => {
            let full = array_bytes(a.wrapping_add(1).wrapping_add(b.wrapping_mul(twice)))
                + i64::from((HEADER + 32).wrapping_mul(a.wrapping_add(1)).wrapping_add(HEADER));
            full + if kind == StoreKind::Target { 512 } else { 0 }
        }
    }
}

/// Bytes of a decision with `actions` choices (`mp.b(lC, int, int, int)`).
/// `acted` is the number of players who have checked, called or raised on
/// the way to it.
pub fn decision_bytes(actions: usize, acted: u32, buckets: usize, kind: StoreKind) -> i64 {
    let a = actions as i32;
    let fixed = (a.wrapping_add(3))
        .wrapping_mul(HEADER)
        .wrapping_add(10 * OBJECT)
        .wrapping_add(a.wrapping_add(1).wrapping_add(acted as i32).wrapping_shl(2));
    i64::from(fixed) + store_bytes(kind, actions, buckets)
}

/// Bytes of an end node (`mp.a(lC)`): a table of one equity per player for
/// each of the `3^(unfolded - 1)` showdown results.
pub fn end_bytes(players: usize, unfolded: usize, acted: u32) -> i64 {
    let n = players as i32;
    let outcomes = 3i32.wrapping_pow(unfolded.saturating_sub(1) as u32);
    let table = outcomes.wrapping_mul(n).wrapping_shl(3);
    i64::from(
        (HEADER * 6)
            .wrapping_add((acted as i32 + 2).wrapping_mul(12))
            .wrapping_add(n.wrapping_mul(6).wrapping_shl(3))
            .wrapping_add(table),
    )
}

/// Players who have checked, called or raised among `actions` (the bits of
/// `lC.b`; a fold does not count, and nothing is forgotten between streets).
fn acted(actions: &[Action]) -> u32 {
    let mut mask = 0u32;
    for action in actions {
        if action.kind != ActionKind::Fold {
            mask |= 1 << action.player;
        }
    }
    mask.count_ones()
}

/// A size as HRC's tree page writes it (`gN.a(long)`): gigabytes with two
/// decimals below one, with one above. HRC divides in single precision.
pub fn size_text(bytes: i64) -> String {
    let gigabytes = f64::from(bytes as f32 / 1.073_741_8E9_f32);
    java_fixed(gigabytes, if bytes < 1 << 30 { 2 } else { 1 }) + "GB"
}

/// Java's `String.format("%.nf", x)` for a finite number: the shortest
/// decimal that reads back as `x`, rounded half up to `decimals` places.
pub(super) fn java_fixed(x: f64, decimals: usize) -> String {
    let text = format!("{}", x.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> =
        whole.bytes().chain(fraction.bytes().chain(std::iter::repeat(b'0')).take(decimals)).map(|b| b - b'0').collect();
    if fraction.as_bytes().get(decimals).is_some_and(|&d| d >= b'5') {
        let mut at = digits.len();
        loop {
            if at == 0 {
                digits.insert(0, 1);
                break;
            }
            at -= 1;
            if digits[at] == 9 {
                digits[at] = 0;
            } else {
                digits[at] += 1;
                break;
            }
        }
    }
    let text: String = digits.iter().map(|d| (d + b'0') as char).collect();
    let (whole, fraction) = text.split_at(text.len() - decimals);
    let sign = if x.is_sign_negative() && digits.iter().any(|&d| d != 0) { "-" } else { "" };
    if decimals == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction}")
    }
}

/// What [`McSolver::tree_size`] walks with.
struct Walk<'a> {
    max_active: usize,
    rules: &'a TreeRules,
    postflop: &'a PostflopRules,
    check: CheckRules,
    abstraction: &'a dyn Buckets,
    stores: [StoreKind; 4],
    /// Nodes after which the walk gives up; 0 for never.
    limit: u64,
    seen: u64,
    cancel: Option<&'a AtomicBool>,
    locks: Option<LockPlan<'a>>,
    /// Decisions met so far.
    decisions: usize,
    own: OwnSize,
}

/// `parent_actions` is the length of the path of the node above, where the
/// edge to this one starts (as in the tree builder).
fn walk(
    mut pos: Position,
    parent_actions: usize,
    mut fold_when_checking: bool,
    with: &mut Walk,
    size: &mut TreeSize,
) -> Result<(), String> {
    with.seen += 1;
    if with.limit > 0 && with.seen > with.limit {
        return Err(format!("the tree has more than {} nodes; use fewer bet sizes", with.limit));
    }
    if with.seen % 4096 == 0 && with.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("cancelled".into());
    }
    let mut kids = children(&pos, with.max_active, fold_when_checking, with.rules, with.postflop, &with.check);
    while kids.len() == 1 {
        (pos, fold_when_checking) = kids.pop().unwrap();
        kids = children(&pos, with.max_active, fold_when_checking, with.rules, with.postflop, &with.check);
    }
    let acted = acted(&pos.actions);
    let (path, edge) = (pos.actions.len(), pos.actions.len() - parent_actions);
    with.own.path_bytes += (path * size_of::<Action>()) as u64;
    if kids.is_empty() {
        let (seats, unfolded) = (pos.setup.players(), pos.state.unfolded_players().len());
        size.add_end(seats, unfolded, acted);
        with.own.end_bytes += own_end_bytes(edge, path, seats, unfolded);
        return Ok(());
    }
    let actor = pos.actor.ok_or("a node with continuations has nobody to act")?;
    let street = pos.state.street as usize;
    let buckets = if street == 0 { NUM_CLASSES } else { with.abstraction.count_for(street, actor) };
    if buckets == 0 {
        // The tree could not be built either (`decision_node`).
        return Err(format!("the abstraction has no buckets for player {actor} on street {street}"));
    }
    let kind = with.stores[street];
    size.add_decision(street, kids.len(), acted, buckets, kind);
    let planned = with.locks.map_or_else(PlannedLocks::default, |locks| locks(with.decisions, &pos.actions));
    with.decisions += 1;
    let locked = planned.locked_actions.min(kids.len());
    let own_kind = if planned.frequency_lock && locked == 0 { StoreKind::Target } else { kind };
    with.own.decision_bytes[street] += own_decision_bytes(edge, path, kids.len(), buckets, own_kind, locked);
    for (kid, flag) in kids {
        walk(kid, path, flag, with, size)?;
    }
    Ok(())
}

impl McSolver {
    /// The size of the tree that [`McSolver::with_postflop`] or
    /// [`McSolver::with_subtree`] would build from the same arguments,
    /// without building it: no store and no equity is allocated, so this
    /// works for trees that would not fit (HRC's tree page, `ml.a(mp, ..)`).
    /// `start` are the actions before a postflop calculation, `stores` the
    /// kind of store per street ([`McSolver::whole_hand_stores`],
    /// [`McSolver::subtree_stores`]); the walk gives up after `limit` nodes
    /// (never with 0), or when `cancel` is set. It fails where the build
    /// would: a size setting that cannot be read, an abstraction without
    /// buckets for a player who has a decision.
    #[allow(clippy::too_many_arguments)]
    pub fn tree_size(
        setup: &HandSetup,
        max_active: usize,
        rules: &TreeRules,
        postflop: &PostflopRules,
        check: CheckRules,
        abstraction: &dyn Buckets,
        start: &[Action],
        stores: [StoreKind; 4],
        limit: u64,
        cancel: Option<&AtomicBool>,
    ) -> Result<TreeSize, String> {
        Self::tree_sizes(setup, max_active, rules, postflop, check, abstraction, start, stores, limit, cancel, None).map(|s| s.0)
    }

    /// [`Self::tree_size`], and from the same walk the bytes this program
    /// will hold for the tree once it is built: what [`Self::own_size`]
    /// measures then, to the byte. `locks` names the decisions that get
    /// locks before the sampling starts; they change this program's bytes
    /// only (HRC's page knows no locks).
    #[allow(clippy::too_many_arguments)]
    pub fn tree_sizes(
        setup: &HandSetup,
        max_active: usize,
        rules: &TreeRules,
        postflop: &PostflopRules,
        check: CheckRules,
        abstraction: &dyn Buckets,
        start: &[Action],
        stores: [StoreKind; 4],
        limit: u64,
        cancel: Option<&AtomicBool>,
        locks: Option<LockPlan>,
    ) -> Result<(TreeSize, OwnSize), String> {
        let n = setup.players();
        if !(2..=10).contains(&n) {
            return Err(theta_runtime::fault::said::players().text("between 2 and 10 players are supported"));
        }
        if max_active < 2 {
            return Err("max_active must be at least 2".into());
        }
        if setup.stacks.iter().any(|&s| s <= 0) || setup.big_blind <= 0 || setup.small_blind < 0 || setup.ante < 0 {
            return Err(crate::faults::stacks_or_blinds(setup).text("stacks and blinds must be positive"));
        }
        let mut root = Position::new(setup);
        for &action in start {
            root = root.replay(action)?;
        }
        let root = settle(root, postflop);
        let own = OwnSize::default();
        let mut with =
            Walk { max_active, rules, postflop, check, abstraction, stores, limit, seen: 0, cancel, locks, decisions: 0, own };
        let mut size = TreeSize::default();
        walk(root, 0, true, &mut with, &mut size)?;
        Ok((size, with.own))
    }

    /// The stores of a whole hand, per street.
    pub fn whole_hand_stores() -> [StoreKind; 4] {
        super::WHOLE_HAND
    }

    /// HRC's estimate for the tree as it is (`mp.a(HandContext, mf)` and
    /// `mp.a(lC)` over all nodes, as "Duplicate Hand" adds them up): each
    /// decision counts with the store it has now.
    pub fn size(&self) -> TreeSize {
        let mut size = TreeSize::default();
        for node in &self.nodes {
            let acted = acted(&node.path);
            match &node.kind {
                NodeKind::Decision(d) => {
                    size.add_decision(d.street, d.children.len(), acted, d.buckets(), d.store.kind);
                }
                NodeKind::End(end) => size.add_end(self.setup.players(), end.players.len(), acted),
            }
        }
        size
    }

    /// Bytes this program has allocated for the tree: the nodes, their
    /// paths, the stores and the equity tables. Not HRC's number and not
    /// comparable with it; allocator overhead is not included.
    pub fn allocated_bytes(&self) -> u64 {
        self.own_size().total_bytes()
    }

    /// The lookup tables this calculation works with ([`tables`]).
    pub fn tables(&self) -> Result<Vec<Table>, String> {
        tables(&self.valuation.model, &*self.abstraction, self.setup.compat)
    }

    /// [`Self::allocated_bytes`] by street, measured: the capacity of every
    /// vector of every node.
    pub fn own_size(&self) -> OwnSize {
        let action = size_of::<Action>();
        let cell = size_of::<super::Cell>();
        let node_bytes = size_of::<super::Node>();
        let mut own = OwnSize { spare_bytes: ((self.nodes.capacity() - self.nodes.len()) * node_bytes) as u64, ..OwnSize::default() };
        for node in &self.nodes {
            let mut bytes = node_bytes + (node.edge.capacity() + node.path.capacity()) * action;
            own.path_bytes += (node.path.capacity() * action) as u64;
            match &node.kind {
                NodeKind::Decision(d) => {
                    bytes += d.children.capacity() * size_of::<usize>();
                    bytes += (d.store.data.capacity() + d.store.written.capacity()) * cell;
                    bytes += d.locks.capacity() * size_of::<Option<Vec<f64>>>();
                    bytes += d.locks.iter().flatten().map(|l| l.capacity() * size_of::<f64>()).sum::<usize>();
                    if let Some(target) = &d.store.target {
                        bytes += target.wanted.capacity() * size_of::<f64>();
                        bytes += (target.edge.capacity() + target.edge_played.capacity()) * cell;
                    }
                    own.decision_bytes[d.street] += bytes as u64;
                }
                NodeKind::End(end) => {
                    bytes += (end.players.capacity() + end.order.capacity()) * size_of::<usize>();
                    bytes += end.equity.capacity() * size_of::<f64>();
                    own.end_bytes += bytes as u64;
                }
            }
        }
        own
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_as_hrc_writes_them() {
        assert_eq!(size_text(0), "0.00GB");
        assert_eq!(size_text(123_456_789), "0.11GB");
        assert_eq!(size_text((1 << 30) - 1), "1.00GB");
        assert_eq!(size_text(1 << 30), "1.0GB");
        assert_eq!(size_text(5_000_000_000), "4.7GB");
    }

    #[test]
    fn store_formulas() {
        // 2 actions, 169 classes: 1 + 5 * 169 doubles.
        assert_eq!(store_bytes(StoreKind::BucketSums, 2, 169), 48 + 846 * 8 + 8 + 56);
        assert_eq!(store_bytes(StoreKind::NodeSums, 3, 256), 48 + (1 + 257 * 3) * 8 + 8);
        assert_eq!(store_bytes(StoreKind::NodeAndBucketSums, 3, 100), 48 + (4 + 600) * 8 + 8 + 56);
        assert_eq!(store_bytes(StoreKind::Full, 3, 100), 48 + (4 + 700) * 8 + 8 + 56 * 4 + 24);
        assert_eq!(store_bytes(StoreKind::Target, 3, 100), store_bytes(StoreKind::Full, 3, 100) + 512);
        assert_eq!(end_bytes(3, 2, 2), 144 + 48 + 144 + 3 * 3 * 8);
    }

    /// An abstraction that has no buckets on the turn.
    struct NoTurn;

    impl Buckets for NoTurn {
        fn count(&self, street: usize) -> usize {
            if street == 2 {
                0
            } else {
                NUM_CLASSES
            }
        }

        fn of(&self, _street: usize, hands: &[usize], _boards: &[u64; 4]) -> Vec<usize> {
            vec![0; hands.len()]
        }
    }

    fn walk_of(abstraction: &dyn Buckets, postflop: &PostflopRules, limit: u64, cancel: Option<&AtomicBool>) -> Result<TreeSize, String> {
        let setup = HandSetup::new(vec![2000, 2000], 100, 50, 0).with_compat(crate::betting::Compat::Hrc);
        let rules = TreeRules::Simple(crate::tree::SimpleRules { flats: vec![1, 1, 0, 0, 0], sb_complete: true, ..Default::default() });
        let stores = McSolver::whole_hand_stores();
        McSolver::tree_size(&setup, 2, &rules, postflop, CheckRules::default(), abstraction, &[], stores, limit, cancel)
    }

    #[test]
    fn the_walk_fails_where_the_build_fails() {
        use crate::mc::{ClassBuckets, Rng, Sampling};
        let postflop = PostflopRules::Basic(Default::default());
        // A player with a decision on a street without buckets: no tree, and no size of one.
        let setup = HandSetup::new(vec![2000, 2000], 100, 50, 0).with_compat(crate::betting::Compat::Hrc);
        let rules = TreeRules::Simple(crate::tree::SimpleRules { flats: vec![1, 1, 0, 0, 0], sb_complete: true, ..Default::default() });
        let model = crate::nash::EquityModel::ChipEv { rake: None };
        let built = McSolver::with_postflop(setup, model, 2, &rules, &postflop, CheckRules::default(), Box::new(NoTurn), Sampling::default(), Rng::new([1, 2, 3, 4]));
        let refused = built.err().expect("no tree without buckets");
        assert!(refused.starts_with("the abstraction has no buckets for player ") && refused.ends_with(" on street 2"), "{refused}");
        assert_eq!(walk_of(&NoTurn, &postflop, 0, None).unwrap_err(), refused);
        // Without betting after the flop nobody decides on the turn.
        assert!(walk_of(&NoTurn, &PostflopRules::Off, 0, None).is_ok());

        // The limit: none with 0, else the error names it.
        let whole = walk_of(&ClassBuckets, &postflop, 0, None).unwrap();
        let nodes = whole.total_decisions() + whole.ends;
        assert!(nodes > 100);
        assert_eq!(walk_of(&ClassBuckets, &postflop, nodes, None).unwrap(), whole);
        let over = walk_of(&ClassBuckets, &postflop, nodes - 1, None).unwrap_err();
        assert_eq!(over, format!("the tree has more than {} nodes; use fewer bet sizes", nodes - 1));
        // Without a limit the walk still ends when it is cancelled (the flag is looked at every 4096 nodes).
        let deep = |cancel: Option<&AtomicBool>| {
            let setup = HandSetup::new(vec![40000, 40000, 40000], 100, 50, 0).with_compat(crate::betting::Compat::Hrc);
            McSolver::tree_size(&setup, 3, &rules, &postflop, CheckRules::default(), &ClassBuckets, &[], McSolver::whole_hand_stores(), 0, cancel)
        };
        let whole = deep(None).unwrap();
        assert!(whole.total_decisions() + whole.ends > 4096, "{} nodes", whole.total_decisions() + whole.ends);
        assert_eq!(deep(Some(&AtomicBool::new(true))).unwrap_err(), "cancelled");
    }

    #[test]
    fn an_action_takes_sixteen_bytes() {
        // What a node's path costs per action, as the README says.
        assert_eq!(size_of::<Action>(), 16);
    }

    #[test]
    fn own_sizes_in_binary_units() {
        assert_eq!(own_size_text(0), "0 B");
        assert_eq!(own_size_text(1023), "1023 B");
        assert_eq!(own_size_text(1024), "1.00 KB");
        assert_eq!(own_size_text(1_930_000), "1.84 MB");
        assert_eq!(own_size_text(25 << 20), "25.0 MB");
        assert_eq!(own_size_text(374 << 20), "374 MB");
        assert_eq!(own_size_text(1023 << 20), "1023 MB");
        assert_eq!(own_size_text((1 << 30) - 1), "1.00 GB");
        assert_eq!(own_size_text(5_000_000_000), "4.66 GB");
    }
}
