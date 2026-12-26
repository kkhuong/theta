//! Tournament ICM computed to near double precision, for any field size ("DE-ICM").
//!
//! After W. Inariba, "Near-Exact Computation of Independent Chip Model Placement Probabilities
//! for Thousands of Players", arXiv:2610.06028 (2026). HRC's own method ([`crate::mtt`]) is
//! exact up to 99 players at other tables and switches to a skewed normal approximation from
//! 100; this one is accurate to about 1e-13 of the equity at any size. It does not reproduce
//! HRC's numbers to the last digit. By default ([`MttMethod::Auto`]) it is used with more than
//! [`DE_ICM_ABOVE`] players left in the tournament, HRC's exact integral up to that; in HRC mode
//! ([`crate::compat`]) HRC's computation is used throughout.
//!
//! ICM is the Plackett-Luce model with the stacks as weights. Give player `j` an exponential
//! clock with rate `s_j`; players finish in the reverse order of their clocks, and conditional
//! on player `i`'s clock being `t`, each other player is ahead of `i` independently with
//! probability `1 - q_j(t)`, `q_j(t) = exp(-s_j t)`. So
//!
//! `P(i finishes in place r + 1) = integral over t of s_i q_i(t) C_r^(i)(t) dt`,
//!
//! where `C_r^(i)(t)` is the coefficient of `z^r` in `prod over j != i of (q_j + (1 - q_j) z)`.
//! The integral is taken with the trapezoidal rule after the substitution
//! `t = exp(x - exp(-x))`, with the paper's step sizes (its Appendix C). The paper's window,
//! `x` in `[-3.75, 27.5)`, is made for stacks that differ by up to a factor of 1e9; the window's
//! right end is cut where the table's own smallest stack makes the rest negligible
//! ([`window_nodes`]: below 1e-19 of the prize pool), which on real stacks is about half the
//! nodes. `THETA_DEICM_WINDOW=paper` keeps the paper's whole window (for comparisons).
//!
//! The players at the other tables are the same in every hand of a calculation, so their part
//! of the product is worked out once per calculation ([`Field`]). With the prizes folded in,
//! it becomes, at each node, `W[a] = sum over b of prize(a + b + 1) * O_b` for the few `a` a
//! table can need; one table's equities then cost a product of at most ten short polynomials
//! per node. No deconvolution is needed: every product has non-negative terms.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// How tournament ICM is computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MttMethod {
    /// [`Self::De`] with more than [`DE_ICM_ABOVE`] players left in all (this table and the others),
    /// [`Self::Hrc`] otherwise; [`Self::Hrc`] throughout in HRC mode ([`crate::Compat`]).
    #[default]
    Auto,
    /// HRC's: exact integral up to 99 other players, skewed normal approximation from 100.
    Hrc,
    /// Near double precision at any size (Inariba 2026).
    De,
    /// [`Self::Auto`] as it was decided for a hand ([`Self::resolve`]): HRC's, or DE-ICM. A solve and its file keep it; a hand whose
    /// stacks, players or other tables change is a new one and starts from [`Self::Auto`]. A method chosen by hand stays, whatever the field.
    AutoHrc,
    AutoDe,
}

/// From this many players at other tables HRC approximates ([`crate::mtt::equities`]).
pub const HRC_APPROXIMATES_FROM: usize = 100;

/// With more players left than this, at this table and the others together, [`MttMethod::Auto`] is DE-ICM (the owner,
/// 2026-12-26): it is the faster one (50 left, a hand before the flop: 4.6 against 61.9 CPU seconds) for the same values,
/// of which HRC's integral is at most 0.03 % of the pot's worth off (uneven stacks; usual ones: millionths).
pub const DE_ICM_ABOVE: usize = 20;

impl MttMethod {
    /// The method used for a hand that starts with `at_table` players with chips and `elsewhere` more at the other tables,
    /// in mode `compat`. Asked once per hand, of its start: a player who busts in it does not change the method.
    pub fn resolve(self, at_table: usize, elsewhere: usize, compat: crate::Compat) -> MttMethod {
        match self {
            MttMethod::Auto if at_table + elsewhere > DE_ICM_ABOVE && !compat.is_hrc() => MttMethod::AutoDe,
            MttMethod::Auto => MttMethod::AutoHrc,
            decided => decided,
        }
    }

    pub fn is_de(self) -> bool {
        matches!(self, MttMethod::De | MttMethod::AutoDe)
    }

    pub fn is_automatic(self) -> bool {
        !matches!(self, MttMethod::De | MttMethod::Hrc)
    }

    /// A file's `method` and `method_chosen`: what is computed ("auto": not decided yet), and whether "auto" gave it or somebody did ("by_hand").
    pub fn names(self) -> (&'static str, &'static str) {
        let method = match self {
            MttMethod::Auto => "auto",
            MttMethod::Hrc | MttMethod::AutoHrc => "hrc",
            MttMethod::De | MttMethod::AutoDe => "de",
        };
        (method, if self.is_automatic() { "auto" } else { "by_hand" })
    }

    /// [`Self::names`] read back.
    pub fn named(method: &str, chosen: &str) -> Result<MttMethod, String> {
        let all = [MttMethod::Auto, MttMethod::Hrc, MttMethod::De, MttMethod::AutoHrc, MttMethod::AutoDe];
        all.into_iter().find(|m| m.names() == (method, chosen)).ok_or_else(|| format!("no method of tournament ICM: method {method}, method_chosen {chosen}"))
    }
}

/// Stacks are divided by `C * scale`, so that every normalised stack is at most 1/20 (the
/// paper's `c = 20`).
const C: f64 = 20.0;
/// The quadrature window in `x`, the paper's `[-3.75, 27.5)`.
const X_LEFT: f64 = -3.75;
const X_RIGHT: f64 = 27.5;
/// Stack ratios the window is made for (the paper's `rho`).
const MAX_RATIO: f64 = 1e9;
/// Most players at one table.
const MAX_TABLE: usize = 10;
/// So many times all smaller stacks together, a stack counts as finishing above them ([`whole_field`], beyond [`MAX_RATIO`] only).
const CLEAR_GAP: f64 = 1e6;

/// `s * t` (a clock's rate times the time) from which the rest of a table player's integral is
/// negligible. Conditional on its clock, the integrand of player `i` summed over the places is
/// `s_i exp(-s_i t)` times a probability, so all that lies beyond `t` is at most `exp(-s_i t)` of the
/// largest prize. 44 is where the paper's window ends for its largest stack ratio (`s = 1 / (20 *
/// 1e9)`, `t = exp(27.5)`); `exp(-44) < 1e-19`.
const TAIL: f64 = 44.0;

/// The paper's whole window for every table (`THETA_DEICM_WINDOW=paper`), else the window cut at
/// [`TAIL`] for the table's smallest stack.
fn paper_window() -> bool {
    static PAPER: OnceLock<bool> = OnceLock::new();
    *PAPER.get_or_init(|| std::env::var("THETA_DEICM_WINDOW").is_ok_and(|v| v == "paper"))
}

/// Nodes of the paper's window for step `h`.
fn full_count(h: f64) -> usize {
    ((X_RIGHT - X_LEFT) / h).round() as usize
}

/// How many of the window's nodes (from the left) a table whose smallest normalised stack is
/// `smallest` needs: up to and including the first node with `smallest * t >= TAIL`, at most the
/// whole window. A function of `h` and `smallest` only, so a table's equities do not depend on
/// which other tables were valued before it.
fn window_nodes(h: f64, smallest: f64) -> usize {
    let full = full_count(h);
    if paper_window() || !(smallest > 0.0) {
        return full;
    }
    // x - exp(-x) = ln(TAIL / smallest) (>= ln 880, as smallest <= 1/20), by Newton's method: the
    // left side is increasing and concave, so the steps close in from the left after the first.
    let c = (TAIL / smallest).ln();
    let mut x = c.max(0.0) + 1.0;
    for _ in 0..50 {
        let e = (-x).exp();
        let next = x - (x - e - c) / (1.0 + e);
        if (next - x).abs() < 1e-12 {
            x = next;
            break;
        }
        x = next;
    }
    if !x.is_finite() {
        return full;
    }
    // The first node at or past `x`, included; a node of slack for the rounding of the solve.
    let first = ((x - X_LEFT) / h).ceil().max(0.0) as usize;
    (first + 2).min(full)
}

/// The step for a field of `n` players (Appendix C): halves as the field grows.
fn step(n: usize) -> f64 {
    match n {
        0..=50 => 1.0 / 8.0,
        51..=200 => 1.0 / 16.0,
        201..=1000 => 1.0 / 32.0,
        _ => 1.0 / 64.0,
    }
}

/// The quadrature grid: nodes `x = left + l step` for `l < full`. Everything a [`Field`]'s nodes depend on, so a
/// field is made from a grid, never from a number of players, and [`FieldKey`] holds the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Grid {
    step: f64,
    left: f64,
    full: usize,
}

impl Grid {
    /// The grid for a field of `n` players, those at the table included: a bust at the table can change it.
    fn of(n: usize) -> Grid {
        let step = step(n);
        Grid { step, left: X_LEFT, full: full_count(step) }
    }

    /// Nodes `from..to` with their weights.
    fn nodes(self, from: usize, to: usize) -> Vec<(f64, f64)> {
        nodes_range(self.step, self.left, from, to)
    }
}

/// The nodes and weights of the quadrature for step `h`: `t = exp(x - e^-x)` and
/// `w = h (1 + e^-x) t` on `x = X_LEFT + l h`.
#[cfg(test)]
fn nodes(h: f64) -> Vec<(f64, f64)> {
    nodes_on(h, X_LEFT, X_RIGHT)
}

#[cfg(test)]
fn nodes_on(h: f64, left: f64, right: f64) -> Vec<(f64, f64)> {
    nodes_range(h, left, 0, ((right - left) / h).round() as usize)
}

/// Nodes `from..to` of the grid `x = left + l h` (each node a function of `l` alone).
fn nodes_range(h: f64, left: f64, from: usize, to: usize) -> Vec<(f64, f64)> {
    (from..to)
        .map(|l| {
            let x = left + l as f64 * h;
            let e = (-x).exp();
            let t = (x - e).exp();
            (t, h * (1.0 + e) * t)
        })
        .collect()
}

/// The part of the calculation that only depends on the players at the other tables, the
/// prizes and the scale: for each node, `t`, `w` and `W[a]` for `a < MAX_TABLE`. Worked out for
/// the first nodes of the window that the tables valued so far need, and extended when a table
/// needs more ([`field`]); every node is worked out on its own, so the extended field has the
/// same numbers for the nodes it had.
struct Field {
    scale: f64,
    nodes: Vec<(f64, f64)>,
    /// `w[node * MAX_TABLE + a]`.
    w: Vec<f64>,
}

impl Field {
    /// The field on the first `count` nodes of `grid`.
    fn new(payouts: &[f64], others: &[f64], scale: f64, grid: Grid, count: usize) -> Field {
        Self::on(payouts, others, scale, grid.nodes(0, count))
    }

    /// This field (made on `grid`) with its nodes up to `count`.
    fn extended(&self, payouts: &[f64], others: &[f64], grid: Grid, count: usize) -> Field {
        let have = self.nodes.len();
        let more = Self::on(payouts, others, self.scale, grid.nodes(have, count));
        let mut nodes = self.nodes.clone();
        nodes.extend_from_slice(&more.nodes);
        let mut w = self.w.clone();
        w.extend_from_slice(&more.w);
        Field { scale: self.scale, nodes, w }
    }

    fn on(payouts: &[f64], others: &[f64], scale: f64, nodes: Vec<(f64, f64)>) -> Field {
        Self::on_with(payouts, others, scale, nodes, crate::equity::classic_icm())
    }

    /// `classic`: one node at a time (`THETA_ICM=classic`), else [`FIELD_LANES`] side by side;
    /// the same numbers to the last bit.
    fn on_with(payouts: &[f64], others: &[f64], scale: f64, nodes: Vec<(f64, f64)>, classic: bool) -> Field {
        let prize = |place0: usize| payouts.get(place0).copied().unwrap_or(0.0);
        let norm: Vec<f64> = others.iter().map(|&s| s / (C * scale)).collect();
        let one = |&(t, _): &(f64, f64)| -> [f64; MAX_TABLE] {
            // O(z) = prod over the others of (q + (1 - q) z): coefficient b is the
            // probability that exactly b of them are ahead.
            let mut o = vec![0.0; norm.len() + 1];
            o[0] = 1.0;
            for (len, &s) in norm.iter().enumerate() {
                let q = (-s * t).exp();
                let p = -(-s * t).exp_m1();
                for r in (1..=len + 1).rev() {
                    o[r] = o[r] * q + o[r - 1] * p;
                }
                o[0] *= q;
            }
            let mut w = [0.0; MAX_TABLE];
            for (a, wa) in w.iter_mut().enumerate() {
                // Place a + b + 1, 0-based a + b.
                *wa = o.iter().enumerate().map(|(b, ob)| prize(a + b) * ob).sum();
            }
            w
        };
        // The same for several nodes side by side (`field_lanes`): each lane does the operations
        // of `one` in the same order (the exponentials are the same scalar function), so the
        // results are the same to the last bit, but every step of the product is one vector
        // operation. Knob `deicm.lanes` (crate::tuning): 2, 4 or 8.
        let width = lanes_knob();
        let lanes = |part: &[(f64, f64)], out: &mut [f64]| match width {
            2 => field_lanes::<2>(&norm, payouts, part, out),
            8 => field_lanes::<8>(&norm, payouts, part, out),
            _ => field_lanes::<FIELD_LANES>(&norm, payouts, part, out),
        };
        // The nodes are independent: worked out on every thread allowed, each by the same code.
        // Batches from a shared counter, so fast cores (Apple's P cores) do more of them.
        const BATCH: usize = 16;
        let mut w = vec![0.0; nodes.len() * MAX_TABLE];
        let parts: Vec<Mutex<(&[(f64, f64)], &mut [f64])>> =
            nodes.chunks(BATCH).zip(w.chunks_mut(BATCH * MAX_TABLE)).map(Mutex::new).collect();
        let threads = crate::resources::threads_for(crate::tuning::Workload::Icm).min(parts.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        let work = || {
            while let Some(part) = parts.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                let (part, out) = &mut *part.lock().unwrap();
                if classic {
                    for (node, slot) in part.iter().zip(out.chunks_mut(MAX_TABLE)) {
                        slot.copy_from_slice(&one(node));
                    }
                } else {
                    for (group, slots) in part.chunks(width).zip(out.chunks_mut(width * MAX_TABLE)) {
                        lanes(group, slots);
                    }
                }
            }
        };
        if threads <= 1 {
            work();
        } else {
            std::thread::scope(|scope| {
                for _ in 0..threads {
                    scope.spawn(&work);
                }
            });
        }
        drop(parts);
        Field { scale, nodes, w }
    }
}

/// Nodes of a field worked out side by side ([`Field::on`]) by default.
const FIELD_LANES: usize = 4;

/// Knob `deicm.lanes`: 2, 4 (default) or 8 lanes, for the field's nodes and the tables.
fn lanes_knob() -> usize {
    match crate::tuning::number("deicm.lanes", None, LANES) {
        n @ (2 | 8) => n,
        _ => LANES,
    }
}

/// `L` nodes of a field side by side (see [`Field::on_with`]).
///
/// Only the coefficients `O_b` with a prize at some place `a + b + 1` (`a < MAX_TABLE`) are
/// worked out: `b` below the last paid place. Each step of the product makes coefficient `r` from
/// coefficients `r` and `r - 1` only, so the lower ones come out exactly as with the whole
/// polynomial, and the ones left out would only add `0 * O_b` (= +0) at the end of each `W[a]`'s
/// sum, which changes no sum. With 1000 players at other tables and 27 places paid that is
/// 27 coefficients per player instead of up to 1000: the same numbers to the last bit
/// (`field_lanes_match_one_node_at_a_time` compares with the whole polynomial).
fn field_lanes<const L: usize>(norm: &[f64], payouts: &[f64], part: &[(f64, f64)], out: &mut [f64]) {
    let prize = |place0: usize| payouts.get(place0).copied().unwrap_or(0.0);
    let t: [f64; L] = std::array::from_fn(|l| part.get(l).unwrap_or(&part[0]).0);
    // Coefficients up to the last paid place (0-based) are needed.
    let paid = payouts.iter().rposition(|&v| v != 0.0).map_or(1, |last| last + 1);
    let kept = (norm.len() + 1).min(paid);
    let mut o = vec![[0.0f64; L]; kept];
    o[0] = [1.0; L];
    for (len, &s) in norm.iter().enumerate() {
        let q: [f64; L] = std::array::from_fn(|l| (-s * t[l]).exp());
        let p: [f64; L] = std::array::from_fn(|l| -(-s * t[l]).exp_m1());
        for r in (1..=(len + 1).min(kept - 1)).rev() {
            let (lower, upper) = o.split_at_mut(r);
            let (down, cell) = (&lower[r - 1], &mut upper[0]);
            for l in 0..L {
                cell[l] = cell[l] * q[l] + down[l] * p[l];
            }
        }
        for l in 0..L {
            o[0][l] *= q[l];
        }
    }
    for (l, slot) in out.chunks_mut(MAX_TABLE).enumerate().take(part.len()) {
        for (a, wa) in slot.iter_mut().enumerate() {
            *wa = o.iter().enumerate().map(|(b, ob)| prize(a + b) * ob[l]).sum();
        }
    }
}

/// Fields already worked out, by everything their numbers depend on: the prizes, the other stacks, the scale and the
/// grid (its step, left end and node count), as bits. One per calculation in practice, two or three when busts at the
/// table take the field across a step size. The grid was missing until 2026-12-21: the other stacks and the scale stay
/// the same when a table player busts, so with 201 or 1001 players left (51 with the method "de") hands with a bust
/// and hands without one read whichever grid came first, and the equities were off by 2 to 40 % in the hands measured.
type FieldKey = (Vec<u64>, Vec<u64>, u64, (u64, u64, usize));

/// The field of these inputs with at least `count` nodes worked out. A field is extended by at least
/// a quarter of the window at a time, so that tables asking for a few more nodes each do not each
/// cost a pass; how many nodes it holds never changes a table's numbers (a table reads its own count).
fn field(payouts: &[f64], others: &[f64], scale: f64, grid: Grid, count: usize) -> Arc<Field> {
    static FIELDS: OnceLock<Mutex<HashMap<FieldKey, Arc<Field>>>> = OnceLock::new();
    let key: FieldKey = (
        payouts.iter().map(|v| v.to_bits()).collect(),
        others.iter().map(|v| v.to_bits()).collect(),
        scale.to_bits(),
        (grid.step.to_bits(), grid.left.to_bits(), grid.full),
    );
    let fields = FIELDS.get_or_init(Default::default);
    let have = fields.lock().unwrap().get(&key).cloned();
    if let Some(f) = &have {
        if f.nodes.len() >= count {
            return f.clone();
        }
    }
    let full = grid.full;
    let want = count.max(have.as_ref().map_or(0, |f| f.nodes.len() + full / 4)).min(full);
    // Worked out outside the lock; two threads asking at once compute the same numbers.
    let made = Arc::new(match &have {
        Some(f) => f.extended(payouts, others, grid, want),
        None => Field::new(payouts, others, scale, grid, want),
    });
    let mut fields = fields.lock().unwrap();
    if fields.len() > 16 {
        fields.clear();
    }
    let entry = fields.entry(key).or_insert_with(|| made.clone());
    if entry.nodes.len() < made.nodes.len() {
        *entry = made.clone();
    }
    if entry.nodes.len() >= count { entry.clone() } else { made }
}

/// What [`equities`] says to stacks it does not take ([`too_far_apart`]).
const TOO_FAR_APART: &str = "stacks differ by more than a factor of 1e9; DE-ICM is not made for that";

/// Whether the smallest stack is under a billionth of the largest (of the table's total, if that is more).
pub fn too_far_apart(table: &[f64], others: &[f64]) -> bool {
    let scale = others.iter().copied().fold(table.iter().sum(), f64::max);
    let smallest = table.iter().chain(others).copied().fold(f64::INFINITY, f64::min);
    scale / smallest > MAX_RATIO
}

/// The smallest of all `stacks` (its place), where it is under a billionth of the `largest` ones together, and what those have: no table of
/// a hand holds more, so that no stack of the hand's start is too small for [`equities`] if this finds none.
pub fn too_small(stacks: &[f64], largest: usize) -> Option<(usize, f64)> {
    let at = (0..stacks.len()).min_by(|&a, &b| stacks[a].total_cmp(&stacks[b]))?;
    let mut order = stacks.to_vec();
    order.sort_unstable_by(|a, b| b.total_cmp(a));
    let together: f64 = order.iter().take(largest).sum();
    (together / stacks[at] > MAX_RATIO).then_some((at, together))
}

/// Equity of each player at the table, as [`crate::mtt::equities`]: stacks in chips, prizes
/// from first place down.
pub fn equities(payouts: &[f64], table: &[f64], others: &[f64]) -> Result<Vec<f64>, String> {
    if payouts.is_empty() {
        return Err("at least one prize is required".into());
    }
    let k = table.len();
    if k > MAX_TABLE {
        return Err(format!("at most {MAX_TABLE} players at a table"));
    }
    if table.iter().chain(others).any(|&s| !(s > 0.0 && s.is_finite())) {
        return Err("stacks must be positive".into());
    }
    let n = k + others.len();
    // Chips at the table do not change during a hand, so this scale, and with it the
    // field's part, is the same for every hand of a calculation.
    let table_total: f64 = table.iter().sum();
    let scale = others.iter().copied().fold(table_total, f64::max);
    let smallest = table.iter().chain(others).copied().fold(f64::INFINITY, f64::min);
    if scale / smallest > MAX_RATIO {
        return Err(TOO_FAR_APART.into());
    }
    let grid = Grid::of(n);
    let count = window_nodes(grid.step, table.iter().copied().fold(f64::INFINITY, f64::min) / (C * scale));
    let field = field(payouts, others, scale, grid, count);
    on_field(&field, table, count)
}

/// [`equities`] of many tables against the same field (the different ends of a tree), the same
/// numbers to the last bit. Tables with the same number of players and the same field are worked
/// on side by side, one per lane of [`LANES`]: every step of the integration is then one vector
/// operation across the lanes, each lane doing the operations of [`equities`] in the same order
/// (the exponentials are the same scalar function, called per lane).
pub fn equities_many(payouts: &[f64], tables: &[Vec<f64>], others: &[f64]) -> Result<Vec<Vec<f64>>, String> {
    equities_many_on(payouts, tables, others, None)
}

/// [`equities_many`] with every table on one `scale` (at least the largest of the other stacks and of the tables' totals),
/// so on one field; None: each table's own, as [`equities`]. The scale places the quadrature's nodes: the equities differ
/// in their last digits only.
fn equities_many_on(payouts: &[f64], tables: &[Vec<f64>], others: &[f64], scale: Option<f64>) -> Result<Vec<Vec<f64>>, String> {
    if payouts.is_empty() {
        return Err("at least one prize is required".into());
    }
    let mut out: Vec<Option<Vec<f64>>> = vec![None; tables.len()];
    // Groups of tables sharing their number of players and their field.
    // (players, scale, members with the nodes each needs)
    let mut groups: Vec<(usize, f64, Vec<(usize, usize)>)> = Vec::new();
    for (index, table) in tables.iter().enumerate() {
        let k = table.len();
        if k > MAX_TABLE {
            return Err(format!("at most {MAX_TABLE} players at a table"));
        }
        if table.iter().chain(others).any(|&s| !(s > 0.0 && s.is_finite())) {
            return Err("stacks must be positive".into());
        }
        let table_total: f64 = table.iter().sum();
        let scale = scale.unwrap_or_else(|| others.iter().copied().fold(table_total, f64::max));
        let smallest = table.iter().chain(others).copied().fold(f64::INFINITY, f64::min);
        if scale / smallest > MAX_RATIO {
            return Err(TOO_FAR_APART.into());
        }
        let count = window_nodes(Grid::of(k + others.len()).step, table.iter().copied().fold(f64::INFINITY, f64::min) / (C * scale));
        match groups.iter_mut().find(|g| g.0 == k && g.1.to_bits() == scale.to_bits()) {
            Some(group) => group.2.push((index, count)),
            None => groups.push((k, scale, vec![(index, count)])),
        }
    }
    let width = lanes_knob();
    for (k, scale, members) in &mut groups {
        // Tables needing about as many nodes share lanes (a lane stops adding at its own count).
        members.sort_by_key(|&(index, count)| (std::cmp::Reverse(count), index));
        let field = field(payouts, others, *scale, Grid::of(*k + others.len()), members[0].1);
        for chunk in members.chunks(width) {
            let lanes: Vec<&[f64]> = chunk.iter().map(|&(i, _)| &tables[i][..]).collect();
            let counts: Vec<usize> = chunk.iter().map(|&(_, c)| c).collect();
            let valued = match width {
                2 => on_field_lanes::<2>(&field, &lanes, &counts),
                8 => on_field_lanes::<8>(&field, &lanes, &counts),
                _ => on_field_lanes::<LANES>(&field, &lanes, &counts),
            };
            for (&(i, _), equities) in chunk.iter().zip(valued) {
                out[i] = Some(equities?);
            }
        }
    }
    Ok(out.into_iter().map(|e| e.expect("every table was valued")).collect())
}

/// Tables worked on side by side by [`equities_many`].
pub const LANES: usize = 4;

/// [`on_field`] for up to [`LANES`] tables with the same number of players, each over its own
/// first `counts[l]` nodes (`counts[0]` the most).
fn on_field_lanes<const L: usize>(field: &Field, tables: &[&[f64]], counts: &[usize]) -> Vec<Result<Vec<f64>, String>> {
    let k = tables[0].len();
    // norm[j][l]; lanes beyond the tables repeat the first one.
    let norm: Vec<[f64; L]> = (0..k)
        .map(|j| std::array::from_fn(|l| tables.get(l).unwrap_or(&tables[0])[j] / (C * field.scale)))
        .collect();
    let mut out = vec![[0.0f64; L]; k];
    let mut q = vec![[0.0f64; L]; k];
    let mut p = vec![[0.0f64; L]; k];
    let w1 = k + 1;
    let mut prefix = vec![[0.0f64; L]; w1 * w1];
    let mut suffix = vec![[0.0f64; L]; w1 * w1];
    // `times` per lane: row `to` = row `from` * (q + p z).
    fn times_lanes<const L: usize>(rows: &mut [[f64; L]], w1: usize, from: usize, to: usize, q: &[f64; L], p: &[f64; L]) {
        for l in 0..L {
            rows[to * w1][l] = rows[from * w1][l] * q[l];
        }
        for r in 1..w1 {
            let (a, b) = (rows[from * w1 + r], rows[from * w1 + r - 1]);
            let t = &mut rows[to * w1 + r];
            for l in 0..L {
                t[l] = a[l] * q[l] + b[l] * p[l];
            }
        }
    }
    let count: [usize; L] = std::array::from_fn(|l| counts.get(l).copied().unwrap_or(0));
    let most = count.iter().copied().max().unwrap_or(0);
    for (node, &(t, w)) in field.nodes.iter().enumerate().take(most) {
        for j in 0..k {
            for l in 0..L {
                q[j][l] = (-norm[j][l] * t).exp();
                p[j][l] = -(-norm[j][l] * t).exp_m1();
            }
        }
        prefix[..w1].iter_mut().for_each(|c| *c = [0.0; L]);
        prefix[0] = [1.0; L];
        for i in 0..k {
            times_lanes(&mut prefix, w1, i, i + 1, &q[i], &p[i]);
        }
        suffix[k * w1..].iter_mut().for_each(|c| *c = [0.0; L]);
        suffix[k * w1] = [1.0; L];
        for i in (0..k).rev() {
            times_lanes(&mut suffix, w1, i + 1, i, &q[i], &p[i]);
        }
        let wn = &field.w[node * MAX_TABLE..(node + 1) * MAX_TABLE];
        for i in 0..k {
            let mut sum = [0.0f64; L];
            for (a, &wa) in wn.iter().enumerate().take(k) {
                let mut c = [0.0f64; L];
                for b in 0..=a {
                    let (x, y) = (prefix[i * w1 + b], suffix[(i + 1) * w1 + a - b]);
                    for l in 0..L {
                        c[l] += x[l] * y[l];
                    }
                }
                for l in 0..L {
                    sum[l] += c[l] * wa;
                }
            }
            for l in 0..L {
                if node < count[l] {
                    out[i][l] += w * norm[i][l] * q[i][l] * sum[l];
                }
            }
        }
    }
    (0..tables.len())
        .map(|l| {
            let e: Vec<f64> = out.iter().map(|o| o[l]).collect();
            if e.iter().any(|v| !v.is_finite()) {
                Err("DE-ICM equity is not a number; check the stacks".to_string())
            } else {
                Ok(e)
            }
        })
        .collect()
}

/// The equities of the table players on a field worked out beforehand, over its first `count` nodes.
fn on_field(field: &Field, table: &[f64], count: usize) -> Result<Vec<f64>, String> {
    let k = table.len();
    let norm: Vec<f64> = table.iter().map(|&s| s / (C * field.scale)).collect();
    let mut out = vec![0.0; k];
    // Per node: each table player's (q, 1 - q), then for every player the product over the
    // others at the table, via prefix and suffix products.
    let mut q = vec![0.0; k];
    let mut p = vec![0.0; k];
    let mut prefix = vec![vec![0.0; k + 1]; k + 1];
    let mut suffix = vec![vec![0.0; k + 1]; k + 1];
    for (node, &(t, w)) in field.nodes.iter().enumerate().take(count) {
        for j in 0..k {
            q[j] = (-norm[j] * t).exp();
            p[j] = -(-norm[j] * t).exp_m1();
        }
        // prefix[i] = prod over j < i, suffix[i] = prod over j >= i.
        prefix[0].iter_mut().for_each(|c| *c = 0.0);
        prefix[0][0] = 1.0;
        for i in 0..k {
            let (done, rest) = prefix.split_at_mut(i + 1);
            times(&done[i], q[i], p[i], &mut rest[0]);
        }
        suffix[k].iter_mut().for_each(|c| *c = 0.0);
        suffix[k][0] = 1.0;
        for i in (0..k).rev() {
            let (rest, done) = suffix.split_at_mut(i + 1);
            times(&done[0], q[i], p[i], &mut rest[i]);
        }
        let wn = &field.w[node * MAX_TABLE..(node + 1) * MAX_TABLE];
        for i in 0..k {
            // Coefficient a of prefix[i] * suffix[i + 1]: a of the other table players ahead.
            let mut sum = 0.0;
            for (a, &wa) in wn.iter().enumerate().take(k) {
                let mut c = 0.0;
                for b in 0..=a {
                    c += prefix[i][b] * suffix[i + 1][a - b];
                }
                sum += c * wa;
            }
            out[i] += w * norm[i] * q[i] * sum;
        }
    }
    if out.iter().any(|v| !v.is_finite()) {
        return Err("DE-ICM equity is not a number; check the stacks".into());
    }
    Ok(out)
}

/// `to = from * (q + p z)`.
fn times(from: &[f64], q: f64, p: f64, to: &mut [f64]) {
    to[0] = from[0] * q;
    for r in 1..to.len() {
        to[r] = from[r] * q + from[r - 1] * p;
    }
}

/// Plain ICM of every player of a field of any size (`stacks`: everybody left, at whatever table), what [`crate::equity::icm`] gives where
/// its tables would take too much memory: ten players at a time are the table, the rest the field. Players without chips finish below all others and
/// share those places' prizes. DE-ICM takes no stack under a billionth of the ten largest together; where there is one, up to
/// [`crate::equity::TABLES_MOST`] players with chips take the exact tables. More are parted at the widest gap: a stack over a million times all
/// smaller ones together finishes above them (but for a millionth), so that the two sides are valued apart. Only where no such gap parts them
/// do the players under the billionth share the last places like busted ones. NaN for everyone where a stack or prize is not a number, or nobody has chips.
pub fn whole_field(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    let nan = || vec![f64::NAN; stacks.len()];
    if stacks.iter().any(|s| !s.is_finite()) || payouts.iter().any(|p| !p.is_finite()) {
        return nan();
    }
    if payouts.is_empty() {
        return vec![0.0; stacks.len()];
    }
    let mut largest: Vec<f64> = stacks.iter().copied().filter(|&s| s > 0.0).collect();
    largest.sort_unstable_by(|a, b| b.total_cmp(a));
    // One scale for every group, at least each group's total.
    let scale: f64 = largest.iter().take(MAX_TABLE).sum();
    let too_far = largest.last().is_some_and(|smallest| scale / smallest > MAX_RATIO);
    let tables = too_far && largest.len() <= crate::equity::TABLES_MOST;
    if too_far && !tables {
        // The stack that is the most times everything below it.
        let (mut below, mut widest, mut least) = (0.0, 0.0, 0.0);
        for &s in largest.iter().rev() {
            if below > 0.0 && s / below > widest {
                (widest, least) = (s / below, s);
            }
            below += s;
        }
        if widest > CLEAR_GAP {
            let (above, under): (Vec<usize>, Vec<usize>) = (0..stacks.len()).partition(|&i| stacks[i] >= least);
            let mut equities = vec![0.0; stacks.len()];
            for (side, prizes) in [(&above, payouts), (&under, payouts.get(above.len()..).unwrap_or(&[]))] {
                let valued = whole_field(&side.iter().map(|&i| stacks[i]).collect::<Vec<_>>(), prizes);
                side.iter().zip(valued).for_each(|(&i, e)| equities[i] = e);
            }
            return equities;
        }
    }
    let (live, out): (Vec<usize>, Vec<usize>) = (0..stacks.len()).partition(|&i| stacks[i] > 0.0 && (tables || scale / stacks[i] <= MAX_RATIO));
    if live.is_empty() {
        return nan();
    }
    let mut equities = vec![0.0; stacks.len()];
    let share = (live.len()..stacks.len()).map(|k| payouts.get(k).copied().unwrap_or(0.0)).sum::<f64>() / out.len().max(1) as f64;
    out.iter().for_each(|&i| equities[i] = share);
    if tables {
        let by_place = crate::equity::icm_by_place(&live.iter().map(|&i| stacks[i]).collect::<Vec<_>>(), payouts);
        live.iter().enumerate().for_each(|(k, &i)| equities[i] = by_place.iter().map(|row| row[k]).sum());
        return equities;
    }
    for group in live.chunks(MAX_TABLE) {
        let table: Vec<f64> = group.iter().map(|&i| stacks[i]).collect();
        let others: Vec<f64> = live.iter().filter(|i| !group.contains(i)).map(|&i| stacks[i]).collect();
        let Ok(valued) = equities_many_on(payouts, &[table], &others, Some(scale)) else { return nan() };
        group.iter().zip(&valued[0]).for_each(|(&i, &e)| equities[i] = e);
    }
    equities
}

/// Up to this many players left (busted ones counted) [`equities_with_busted`] uses plain ICM's subset recursion
/// ([`crate::equity::icm_with_busted`]), whose cost doubles with every player; above it, DE-ICM.
pub const SUBSETS_UP_TO: usize = 10;

/// ICM of many end states of one hand in a field of any size, where stacks may be zero (postflop's terminals: the two
/// players in the pot are the `tables`, everyone else at any table is `others`). Players with nothing left finish below
/// every live player and share those places' prizes equally, as in [`crate::equity::icm_with_busted`], whose numbers these
/// are, to the last bit, up to [`SUBSETS_UP_TO`] players. Above that a table player with less than a billionth of the
/// largest stack (or of the most chips one of the tables holds together) counts as busted: DE-ICM's window is made for stacks
/// up to that far apart ([`equities_many`] refuses the rest), and such a stack is chips left over by rounding.
pub fn equities_with_busted(payouts: &[f64], tables: &[Vec<f64>], others: &[f64]) -> Result<Vec<Vec<f64>>, String> {
    if payouts.is_empty() {
        return Err("at least one prize is required".into());
    }
    if tables.iter().flatten().chain(others).any(|s| !s.is_finite()) || payouts.iter().any(|p| !p.is_finite()) {
        return Err("stacks and prizes must be finite".into());
    }
    let small = |t: &Vec<f64>| t.len() + others.len() <= SUBSETS_UP_TO;
    // One scale for every table: rake takes different amounts at different ends, and where the two players hold the most
    // chips a scale per table worked the whole field out again for each total (33 s for 24 totals with 2000 players).
    let totals = tables.iter().filter(|t| !small(t)).map(|t| t.iter().sum::<f64>());
    let scale = totals.chain(others.iter().copied()).fold(0.0, f64::max);
    // The limit of `equities_many`, by the same division.
    let live = |s: f64| s > 0.0 && scale / s <= MAX_RATIO;
    // The live stacks of each table above the size limit.
    let asked: Vec<Vec<f64>> = tables.iter().filter(|t| !small(t)).map(|t| t.iter().copied().filter(|&s| live(s)).collect()).collect();
    if !asked.is_empty() && others.iter().any(|&s| s > 0.0 && !live(s)) {
        return Err("a player outside the pot has less than a billionth of the largest stack: check the stacks".into());
    }
    let field: Vec<f64> = others.iter().copied().filter(|&s| s > 0.0).collect();
    let mut solved = equities_many_on(payouts, &asked, &field, Some(scale))?.into_iter();
    Ok(tables
        .iter()
        .map(|t| {
            if small(t) {
                let mut e = crate::equity::icm_with_busted(&[t, others].concat(), payouts);
                e.truncate(t.len());
                return e;
            }
            let mut alive = solved.next().expect("one answer per table").into_iter();
            let (left, all) = (alive.len() + field.len(), t.len() + others.len());
            let share = (left..all).map(|k| payouts.get(k).copied().unwrap_or(0.0)).sum::<f64>() / (all - left).max(1) as f64;
            t.iter().map(|&s| if live(s) { alive.next().expect("one value per live player") } else { share }).collect()
        })
        .collect())
}

/// [`equities_with_busted`] less the prize `base` for everyone: the equities of the same tournament with every place
/// (unpaid ones too) paying `base` less. Every player finishes somewhere, so each equity is lower by exactly `base`, but it
/// is computed without cancellation: a player almost sure of a prize keeps every digit of the small difference from it
/// (a big stack in a satellite: `base` a seat, the value minus the chance of missing it).
pub fn equities_less(payouts: &[f64], tables: &[Vec<f64>], others: &[f64], base: f64) -> Result<Vec<Vec<f64>>, String> {
    if base == 0.0 || payouts.is_empty() {
        return equities_with_busted(payouts, tables, others);
    }
    if !base.is_finite() {
        return Err("stacks and prizes must be finite".into());
    }
    let places = tables.iter().map(|t| t.len()).max().unwrap_or(0) + others.len();
    let less: Vec<f64> = (0..places).map(|k| payouts.get(k).copied().unwrap_or(0.0) - base).collect();
    equities_with_busted(&less, tables, others)
}

/// What a pot is worth in prize money to one of the two players in it ([`pot_worth`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PotWorth {
    /// The prize `lose` is counted from: 0, or for a player whose equity hardly moves with the pot the prize it sits next
    /// to ([`equities_less`]).
    pub base: f64,
    /// The player's equity when the other one wins the pot, less `base`.
    pub lose: f64,
    /// Winning the pot over losing it.
    pub swing: f64,
}

/// Below this share of the player's equity a pot's worth is not read off plain equities: they are right to about 1e-14 of
/// the equity, so a millionth of it still leaves 8 digits of the pot's worth.
const PLAIN_SHARE: f64 = 1e-6;

/// What the pot is worth to each of the two players in it, with `behind` left behind and `others` everyone else still in
/// the tournament. The swing keeps its digits however safe a player is ([`equities_less`]; measured against the subset
/// recursion on satellites of 11 to 14 players down to swings of 1e-33 of a seat: within 3e-12 of the swing).
pub fn pot_worth(payouts: &[f64], behind: [f64; 2], pot: f64, others: &[f64]) -> Result<[PotWorth; 2], String> {
    let ends = [vec![behind[0] + pot, behind[1]], vec![behind[0], behind[1] + pot]];
    let at = |base: f64, p: usize| -> Result<PotWorth, String> {
        let e = equities_less(payouts, &ends, others, base)?;
        Ok(PotWorth { base, lose: e[1 - p][p], swing: e[p][p] - e[1 - p][p] })
    };
    let one = |p: usize| -> Result<PotWorth, String> {
        let plain = at(0.0, p)?;
        if plain.swing > PLAIN_SHARE * plain.lose.abs() {
            return Ok(plain);
        }
        let base = (0..2 + others.len())
            .map(|k| payouts.get(k).copied().unwrap_or(0.0))
            .min_by(|a, b| (a - plain.lose).abs().total_cmp(&(b - plain.lose).abs()))
            .expect("two places at least");
        at(base, p)
    };
    Ok([one(0)?, one(1)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The field worked out with nodes side by side is the one worked out a node at a time.
    #[test]
    fn field_lanes_match_one_node_at_a_time() {
        let others: Vec<f64> = (0..333).map(|i| 8_000.0 + 613.0 * (i % 37) as f64).collect();
        let nodes = nodes(step(342));
        // Paid places: fewer than the field (the lanes then keep only the paid coefficients),
        // with zeros after and between them, and more places than players.
        let few: Vec<f64> = (0..342).map(|i| if i < 27 { 2_000.0 / (1.0 + 0.3 * i as f64) } else { 0.0 }).collect();
        let gap: Vec<f64> = vec![100.0, 50.0, 0.0, 20.0, 0.0, 0.0];
        let many: Vec<f64> = (0..400).map(|i| 1000.0 / (1.0 + i as f64)).collect();
        for payouts in [(0..60).map(|i| 1000.0 / (1.0 + i as f64)).collect::<Vec<f64>>(), few, gap, many, vec![0.0; 3]] {
            let b = Field::on_with(&payouts, &others, 40_000.0, nodes.clone(), true);
            // Every lane width and thread count of the tuning knobs (deicm.lanes, threads.icm).
            for (knob, value) in [("deicm.lanes", 4), ("deicm.lanes", 2), ("deicm.lanes", 8), ("threads.icm", 1), ("threads.icm", 3)] {
                let a = crate::tuning::with_override(knob, serde_json::json!(value), || {
                    Field::on_with(&payouts, &others, 40_000.0, nodes.clone(), false)
                });
                assert!(a.w.iter().zip(&b.w).all(|(x, y)| x.to_bits() == y.to_bits()), "{knob} {value}, {} places", payouts.len());
            }
        }
    }

    /// The table alone: a field of its own, nothing kept from other calls.
    fn alone(payouts: &[f64], table: &[f64], others: &[f64]) -> Vec<u64> {
        let scale = others.iter().copied().fold(table.iter().sum(), f64::max);
        let grid = Grid::of(table.len() + others.len());
        let count = window_nodes(grid.step, table.iter().copied().fold(f64::INFINITY, f64::min) / (C * scale));
        bits(on_field(&Field::new(payouts, others, scale, grid, count), table, count).unwrap())
    }

    fn bits(v: Vec<f64>) -> Vec<u64> {
        v.iter().map(|x| x.to_bits()).collect()
    }

    /// Prizes and stacks elsewhere nobody else in the tests uses, by `seed`: a field no earlier call worked out.
    fn elsewhere(count: usize, seed: usize) -> (Vec<f64>, Vec<f64>) {
        let others = (0..count).map(|j| 1500.0 + ((j * 7919 + seed * 31) % 4001) as f64 + seed as f64 / 64.0).collect();
        let payouts = (0..(count + 10) / 6).map(|i| 1000.0 / (1.0 + 0.4 * i as f64)).collect();
        (payouts, others)
    }

    /// 12000 chips at a table of six; then one, two, three and four busts.
    const BUSTS: [&[f64]; 5] = [
        &[1000.0, 2000.0, 3000.0, 3500.0, 2100.0, 400.0],
        &[1000.0, 2000.0, 3000.0, 3500.0, 2500.0],
        &[1400.0, 2000.0, 4000.0, 4600.0],
        &[7000.0, 3000.0, 2000.0],
        &[11000.0, 1000.0],
    ];

    /// Busts at the table take the field across a step size (50, 200, 1000 players) with the same players elsewhere and
    /// the same chips at the table: every table's equities are its own, whichever was valued before. (Until
    /// 2026-12-21 the first table's grid was read for the others.)
    #[test]
    fn busts_across_a_step_size_keep_each_tables_equities() {
        let mut seed = 0;
        for count in [45, 46, 47, 48, 195, 196, 197, 198, 995, 996, 997, 998] {
            for order in [[0, 1, 2, 3, 4], [4, 3, 2, 1, 0], [1, 0, 4, 2, 3]] {
                seed += 1;
                let (payouts, others) = elsewhere(count, seed);
                for i in order {
                    let got = bits(equities(&payouts, BUSTS[i], &others).unwrap());
                    assert_eq!(got, alone(&payouts, BUSTS[i], &others), "{count} elsewhere, order {order:?}, table {i}");
                }
                // All ends of a hand together, on a field nobody has asked for.
                let (payouts, others) = elsewhere(count, seed + 1000);
                let ends: Vec<Vec<f64>> = order.iter().map(|&i| BUSTS[i].to_vec()).collect();
                for (table, got) in ends.iter().zip(equities_many(&payouts, &ends, &others).unwrap()) {
                    assert_eq!(bits(got), alone(&payouts, table, &others), "{count} elsewhere, many at once, order {order:?}");
                }
            }
        }
    }

    /// Threads valuing the tables of both sides of a step at once, over and over on new fields.
    #[test]
    fn threads_on_both_sides_of_a_step_do_not_mix() {
        for round in 0..40 {
            let (payouts, others) = elsewhere([45, 195][round % 2], 5000 + round);
            let start = std::sync::Barrier::new(4);
            std::thread::scope(|scope| {
                for t in 0..4 {
                    let (payouts, others, start) = (&payouts, &others, &start);
                    scope.spawn(move || {
                        start.wait();
                        for _ in 0..3 {
                            assert_eq!(bits(equities(payouts, BUSTS[t % 2], others).unwrap()), alone(payouts, BUSTS[t % 2], others), "round {round}, thread {t}");
                        }
                    });
                }
            });
        }
    }

    /// Random calls one after another on a few fields (so most find a stored one, some extend it, some throw all away):
    /// every value is the one the table has alone, to the last bit.
    #[test]
    fn values_do_not_depend_on_the_calls_before() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut random = move |below: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below as u64) as usize
        };
        let fields: Vec<(Vec<f64>, Vec<f64>)> = (0..24).map(|i| elsewhere([0, 3, 42, 46, 49, 194, 197, 199][i % 8], 9000 + i)).collect();
        for call in 0..600 {
            let pick = random(if call < 300 { 8 } else { fields.len() });
            let (payouts, others) = &fields[pick];
            // The same chips at every table of a field, so that they share its scale; a short stack now and then.
            let k = 2 + random(8);
            let mut table: Vec<f64> = (0..k).map(|_| (1 + random(3000)) as f64).collect();
            if random(4) == 0 {
                table[1] = 1.0 + random(10) as f64;
            }
            table[0] = 40_000.0 - table[1..].iter().sum::<f64>();
            let got = if random(2) == 0 {
                equities(payouts, &table, others).unwrap()
            } else {
                equities_many(payouts, &[vec![39_500.0, 500.0], table.clone()], others).unwrap().swap_remove(1)
            };
            assert_eq!(bits(got), alone(payouts, &table, others), "call {call}: {} elsewhere, {table:?}", others.len());
        }
    }

    /// The step sizes themselves: on both sides of 50, 200 and 1000 players the table's grid against one four times as
    /// fine and wider at both ends. The change of step is no jump: both sides are within 1e-12 of the pool.
    #[test]
    fn both_sides_of_a_step_size_are_converged() {
        for count in [45, 195, 995] {
            let (payouts, others) = elsewhere(count, 7);
            let pool: f64 = payouts.iter().sum();
            for table in &BUSTS[..2] {
                let de = equities(&payouts, table, &others).unwrap();
                let scale = others.iter().copied().fold(table.iter().sum(), f64::max);
                let h = step(count + table.len());
                let fine_field = Field::on(&payouts, &others, scale, nodes_on(h / 4.0, -5.0, 40.0));
                let fine = on_field(&fine_field, table, fine_field.nodes.len()).unwrap();
                let worst = de.iter().zip(&fine).map(|(a, b)| (a - b).abs() / pool).fold(0.0, f64::max);
                eprintln!("{} players, step 1/{}: {worst:.1e} of the pool from the fine grid", count + table.len(), 1.0 / h);
                assert!(worst <= 1e-12, "{count} elsewhere, {} at the table: {worst:e}", table.len());
            }
        }
    }

    /// The other parts of the key: the same players elsewhere with two prize lists, and with two chip totals at the table
    /// (another scale), valued in turn. Every value is the one the table has alone.
    #[test]
    fn two_prize_lists_and_two_table_totals_do_not_mix() {
        for (seed, count) in [(7001, 44), (7002, 120), (7003, 196)] {
            let (prizes, others) = elsewhere(count, seed);
            let flat: Vec<f64> = (0..prizes.len()).map(|i| if i < 3 { 700.0 } else { 90.0 }).collect();
            // Totals of 12000 and 15000 chips, both above every stack elsewhere, so each is its table's scale.
            let tables: [&[f64]; 3] = [BUSTS[0], &[4000.0, 2000.0, 3000.0, 3500.0, 2100.0, 400.0], BUSTS[2]];
            for turn in 0..3 {
                for payouts in [&prizes, &flat] {
                    for table in tables {
                        let got = bits(equities(payouts, table, &others).unwrap());
                        assert_eq!(got, alone(payouts, table, &others), "{count} elsewhere, turn {turn}, {table:?}");
                    }
                    let ends: Vec<Vec<f64>> = tables.iter().map(|t| t.to_vec()).collect();
                    for (table, got) in ends.iter().zip(equities_many(payouts, &ends, &others).unwrap()) {
                        assert_eq!(bits(got), alone(payouts, table, &others), "{count} elsewhere, turn {turn}, many at once");
                    }
                }
            }
        }
    }

    /// Where HRC changes method (its exact integral with 99 players elsewhere, its approximation with 100): the two methods on the same fields on both sides of the change.
    #[test]
    fn the_two_methods_where_hrc_begins_to_approximate() {
        let mut worst = [0.0f64; 2];
        for (side, count) in [99, 100].into_iter().enumerate() {
            for (seed, paid) in [(1, 12), (2, 60), (3, 100)] {
                let (_, others) = elsewhere(count, seed);
                let payouts: Vec<f64> = (0..paid).map(|i| 1000.0 / (1.0 + 0.4 * i as f64)).collect();
                for table in &BUSTS[..3] {
                    let de = equities(&payouts, table, &others).unwrap();
                    let hrc = crate::mtt::equities(&payouts, table, &others).unwrap();
                    for (a, b) in de.iter().zip(&hrc) {
                        worst[side] = worst[side].max((a - b).abs() / a);
                    }
                }
            }
        }
        eprintln!("largest difference of a player's equity: 99 elsewhere {:.1e}, 100 elsewhere {:.1e}", worst[0], worst[1]);
        assert!(worst[0] < 1e-8, "99 elsewhere, HRC's exact integral: {:e}", worst[0]);
        assert!(worst[1] < 5e-4, "100 elsewhere, HRC's approximation: {:e}", worst[1]);
    }

    /// Many tables at once give each table's own numbers to the last bit.
    #[test]
    fn many_tables_match_one_at_a_time() {
        let others: Vec<f64> = (0..150).map(|i| 8_000.0 + 613.0 * (i % 37) as f64).collect();
        let payouts: Vec<f64> = (0..30).map(|i| 1000.0 / (1.0 + i as f64)).collect();
        let tables: Vec<Vec<f64>> = (0..23)
            .map(|t| (0..2 + t % 9).map(|i| 5_000.0 + 1_700.0 * i as f64 + 31.0 * ((t * (i + 5)) % 53) as f64).collect())
            .collect();
        for lanes in [4, 2, 8] {
            let many = crate::tuning::with_override("deicm.lanes", serde_json::json!(lanes), || equities_many(&payouts, &tables, &others).unwrap());
            for (table, m) in tables.iter().zip(&many) {
                let one = equities(&payouts, table, &others).unwrap();
                assert_eq!(one.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), m.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), "{lanes} lanes");
            }
        }
    }

    /// ICM by Malmuth-Harville over every subset: exact up to rounding, for small fields.
    fn harville(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
        let n = stacks.len();
        let mut memo: HashMap<usize, Vec<f64>> = HashMap::new();
        fn go(mask: usize, stacks: &[f64], payouts: &[f64], memo: &mut HashMap<usize, Vec<f64>>) -> Vec<f64> {
            let n = stacks.len();
            if let Some(v) = memo.get(&mask) {
                return v.clone();
            }
            let mut out = vec![0.0; n];
            let left = mask.count_ones() as usize;
            if left > 0 {
                let place = n - left;
                let total: f64 = (0..n).filter(|&j| mask >> j & 1 == 1).map(|j| stacks[j]).sum();
                for j in (0..n).filter(|&j| mask >> j & 1 == 1) {
                    let pj = stacks[j] / total;
                    let rest = go(mask & !(1 << j), stacks, payouts, memo);
                    out[j] += pj * payouts.get(place).copied().unwrap_or(0.0);
                    for i in 0..n {
                        out[i] += pj * rest[i];
                    }
                }
            }
            memo.insert(mask, out.clone());
            out
        }
        go((1 << n) - 1, stacks, payouts, &mut memo)
    }

    #[test]
    fn agrees_with_malmuth_harville() {
        let cases: Vec<(Vec<f64>, Vec<f64>, Vec<f64>)> = vec![
            (vec![5000.0, 3000.0, 2000.0, 1200.0], vec![], vec![50.0, 30.0, 15.0, 5.0]),
            (vec![9000.0, 150.0, 2500.0], vec![4000.0, 4000.0, 700.0, 12000.0, 3300.0], vec![40.0, 25.0, 15.0, 10.0, 6.0, 4.0]),
            (vec![45.0, 45.0, 12.0, 45.0, 45.0, 45.0], vec![28.447; 6], vec![176.8, 94.9, 65.9, 51.0, 41.7, 35.5, 30.9, 27.4, 24.7]),
            (vec![90.0, 3.0, 45.0, 20.0, 12.0, 60.0, 8.0, 30.0, 25.0], vec![1.0, 400.0, 33.0], vec![100.0, 60.0, 40.0, 30.0, 20.0, 15.0, 10.0, 10.0, 10.0, 10.0, 5.0, 5.0]),
            // Ratios of 1e5 within the field.
            (vec![1e5, 1.0, 37.0], vec![2.0, 5e4, 300.0, 1.0], vec![70.0, 20.0, 10.0]),
        ];
        for (table, others, payouts) in cases {
            let all: Vec<f64> = table.iter().chain(&others).copied().collect();
            let exact = harville(&all, &payouts);
            let de = equities(&payouts, &table, &others).unwrap();
            let total: f64 = payouts.iter().take(all.len()).sum();
            for i in 0..table.len() {
                assert!(
                    (de[i] - exact[i]).abs() <= 1e-12 * total,
                    "{table:?} {others:?}: seat {i} {} vs {} ({:e})",
                    de[i],
                    exact[i],
                    (de[i] - exact[i]) / total
                );
            }
        }
    }

    /// A large field (826 players, as in a big tournament's money): halving the step twice and
    /// widening the window changes no equity by more than 1e-12 of the prize pool, so the
    /// quadrature has converged. HRC's own exact path differs by up to 0.02% for a 3bb stack.
    #[test]
    fn converged_on_a_large_field() {
        let payouts: Vec<f64> = (0..826).map(|i| 200.0 / (1.0 + i as f64).powf(0.9) + 1.0).collect();
        let others: Vec<f64> = (0..817).map(|j| 2.0 + 118.0 * ((j * 7919) % 817) as f64 / 817.0).collect();
        let table = [90.0, 3.0, 45.0, 20.0, 12.0, 60.0, 8.0, 30.0, 25.0];
        let pool: f64 = payouts.iter().sum();
        let de = equities(&payouts, &table, &others).unwrap();
        let scale = others.iter().copied().fold(table.iter().sum(), f64::max);
        let fine_field = Field::on(&payouts, &others, scale, nodes_on(step(826) / 4.0, -5.0, 40.0));
        let fine = on_field(&fine_field, &table, fine_field.nodes.len()).unwrap();
        for i in 0..table.len() {
            assert!((de[i] - fine[i]).abs() <= 1e-12 * pool, "{}: {} vs {}", table[i], de[i], fine[i]);
        }
        // Each table player's equity is between the last prize and the first.
        assert!(de.iter().all(|&v| v > payouts[825] && v < payouts[0]));
    }

    /// The window cut at each table's smallest stack against the paper's whole window, over field
    /// sizes (each step size of Appendix C) and stack ratios from 2 to 1e8: every equity within
    /// 1e-12 of the prize pool (the accuracy contract; measured: below 1e-16), and the window
    /// never longer than the paper's.
    #[test]
    fn window_from_the_stacks_matches_the_whole_window() {
        let mut worst: f64 = 0.0;
        // `tiny`: a tenth of the field holds 1 chip (the field's own small stacks do not set the window).
        for (others_n, tiny) in [(100usize, false), (150, false), (150, true), (333, false), (1000, false), (1000, true), (2500, false)] {
            let n = others_n + 9;
            for ratio in [2.0, 10.0, 100.0, 1e3, 1e4, 1e6, 1e8] {
                let payouts: Vec<f64> = (0..n).map(|i| if i < n / 8 { 1000.0 / (1.0 + 0.3 * i as f64) } else { 0.0 }).collect();
                let pool: f64 = payouts.iter().sum();
                // A field of stacks between 1 and 3 (times 1000), a table whose smallest stack is `ratio`
                // below the scale (the table's total).
                let others: Vec<f64> = (0..others_n)
                    .map(|j| if tiny && j % 10 == 0 { 1.0 } else { 1000.0 * (1.0 + 2.0 * ((j * 7919) % others_n) as f64 / others_n as f64) })
                    .collect();
                let mut table: Vec<f64> = (0..9).map(|i| 3000.0 + 1500.0 * i as f64).collect();
                let total_wo: f64 = table[1..].iter().sum();
                table[0] = total_wo / (ratio - 1.0);
                let scale = others.iter().copied().fold(table.iter().sum(), f64::max);
                let h = step(n);
                let count = window_nodes(h, table[0] / (C * scale));
                let full = full_count(h);
                assert!(count <= full && count > 0);
                let whole = Field::new(&payouts, &others, scale, Grid::of(n), full);
                let reference = on_field(&whole, &table, full).unwrap();
                let cut = equities(&payouts, &table, &others).unwrap();
                for (a, b) in cut.iter().zip(&reference) {
                    let e = (a - b).abs() / pool;
                    worst = worst.max(e);
                    assert!(e <= 1e-12, "{others_n} others, ratio {ratio:e}: {a} vs {b} ({e:e} of the pool), {count} of {full} nodes");
                }
                // Many tables at once read the same window per table.
                let many = equities_many(&payouts, &[table.clone(), table[..5].to_vec()], &others).unwrap();
                assert_eq!(many[0].iter().map(|x| x.to_bits()).collect::<Vec<_>>(), cut.iter().map(|x| x.to_bits()).collect::<Vec<_>>());
                eprintln!("{others_n} others{}, ratio {ratio:e}: {count} of {full} nodes", if tiny { " (tiny)" } else { "" });
            }
        }
        eprintln!("largest difference: {worst:e} of the prize pool");
    }

    #[test]
    fn auto_uses_de_above_20_players_left() {
        use crate::Compat::{Fixed, Hrc};
        // HRC mode: Auto keeps HRC's computation.
        for elsewhere in [12, 90, 100, 500] {
            assert_eq!(MttMethod::Auto.resolve(9, elsewhere, Hrc), MttMethod::AutoHrc);
            assert_eq!(MttMethod::Auto.resolve(9, elsewhere, Fixed), MttMethod::AutoDe);
        }
        for at_table in 2..=10 {
            assert_eq!(MttMethod::Auto.resolve(at_table, 20 - at_table, Fixed), MttMethod::AutoHrc);
            assert_eq!(MttMethod::Auto.resolve(at_table, 21 - at_table, Fixed), MttMethod::AutoDe);
        }
        for compat in [Fixed, Hrc] {
            assert_eq!(MttMethod::Hrc.resolve(9, 500, compat), MttMethod::Hrc);
            assert_eq!(MttMethod::De.resolve(2, 3, compat), MttMethod::De);
        }
    }

    /// From 21 to 60 players left the default was HRC's integral until 2026-12-26: how far a player's equity is from it, as a
    /// part of what the pot is worth to that player (having 10 % of the table's chips more). (Measured on other uneven tables: up to 0.03 %.)
    #[test]
    fn the_two_methods_from_21_to_60_left() {
        // Usual stacks, and a table with 3 to 90 big blinds.
        let uneven: &[f64] = &[9000.0, 300.0, 4500.0, 2000.0, 1200.0, 6000.0, 800.0, 3000.0, 2500.0];
        let mut worst = [(0.0f64, 0, 0); 2];
        for left in [21usize, 22, 25, 30, 40, 50, 60] {
            for (seed, paid) in [(1, 5), (2, 12), (3, 20)] {
                for table in BUSTS[..3].iter().chain([&uneven]) {
                    let worst = &mut worst[usize::from(*table == uneven)];
                    let (_, others) = elsewhere(left - table.len(), seed);
                    let payouts: Vec<f64> = (0..paid).map(|i| 1000.0 / (1.0 + 0.4 * i as f64)).collect();
                    let de = equities(&payouts, table, &others).unwrap();
                    let hrc = crate::mtt::equities(&payouts, table, &others).unwrap();
                    let pot = table.iter().sum::<f64>() / 10.0;
                    for i in 0..table.len() {
                        let mut won = table.to_vec();
                        won[i] += pot;
                        let worth = equities(&payouts, &won, &others).unwrap()[i] - de[i];
                        let off = (de[i] - hrc[i]).abs() / worth;
                        if off > worst.0 {
                            *worst = (off, left, i);
                        }
                    }
                }
            }
        }
        eprintln!("largest difference, in parts of the pot's worth (players left, seat): usual stacks {:?}, uneven ones {:?}", worst[0], worst[1]);
        assert!(worst[0].0 < 5e-6 && worst[1].0 < 1e-3, "{worst:?}");
    }

    #[test]
    fn equal_stacks_share_the_prizes() {
        let payouts: Vec<f64> = (0..300).map(|i| 1000.0 / (1.0 + i as f64)).collect();
        let n = 9 + 800;
        let fair: f64 = payouts.iter().sum::<f64>() / n as f64;
        let de = equities(&payouts, &[28.0; 9], &[28.0; 800]).unwrap();
        for v in de {
            assert!((v - fair).abs() <= 1e-12 * fair * n as f64, "{v} vs {fair}");
        }
    }

    #[test]
    fn the_prize_pool_is_conserved_for_a_whole_table() {
        // With nobody elsewhere, the table's equities add up to the prizes.
        let payouts = [50.0, 30.0, 20.0, 10.0];
        let de = equities(&payouts, &[9.0, 1.0, 22.0, 4.0, 13.0, 7.0], &[]).unwrap();
        assert!((de.iter().sum::<f64>() - 110.0).abs() < 1e-11, "{de:?}");
    }
}
