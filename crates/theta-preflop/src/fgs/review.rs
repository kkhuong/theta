//! Review of an imported hand against push/fold Nash ranges: HRC's "Quick
//! Analyze" (`C_bW_`, run per hand by `C_cr`/`C_ct`, shown through
//! `ImportedHandRow`).
//!
//! The hero's first preflop decision is treated as push or fold (or call or
//! fold facing a push, or overcall or fold). The hand is solved with the
//! threshold solver of Future Game Simulation ([`super::ThresholdSolver`],
//! plain ICM or ICM with knockout bounties at the end states), and the
//! result is the range for the hero's decision and, per hand class, the
//! equity of playing minus the equity of folding. "EQDiff" is that number
//! for the hero's hand, negated if he folded: what his play gained over the
//! alternative.
//!
//! HRC works in stages, and so does this port:
//!
//! 1. 50 iterations, then the result from the thresholds (`qG`: every
//!    range is the top of one ranking).
//! 2. If EQDiff is within 1.5 tolerances of the warning limit, 100 more.
//! 3. If it is still within one tolerance, 350 more, and then the ranges of
//!    the decision and of the decisions right behind it are replaced by the
//!    hands that gain from playing, with exact card removal (`qJ`/`qK`,
//!    [`Refined`]), and the result is read from that.
//!
//! Tolerances are 0.0015, 0.004 and 0.008 for a push, a call and an overcall.

use super::{round_half_up, ranking, Calculator, PairTable, ThresholdSolver, TripleTable, N};
use crate::betting::{ActionKind, Compat, HandSetup};
use crate::hands::class_weight;
use crate::nash::{icm_value, Bounty};
use crate::{preflop, preflop3};
use std::cmp::Ordering;
use std::sync::OnceLock;

/// What HRC's "Quick Analyze Settings" dialog (`C_t`) and its preferences supply.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Prizes from first place down.
    pub payouts: Vec<f64>,
    /// Knockout bounty on every player, in the unit of the prizes; 0 for none.
    pub bounty: f64,
    /// Hands whose effective stack is deeper than this many big blinds are skipped (HRC: 10).
    pub max_effective_bb: f64,
    /// HRC's "Strict all-in filter": skip hands in which anybody acted twice
    /// before the flop or anything happened after it (HRC: on).
    pub strict: bool,
    /// Express EQDiff as a fraction of the prizes in play, HRC's "Table
    /// Equity" display (its default); otherwise in the unit of the prizes.
    pub normalize: bool,
    /// EQDiff below this is a mistake (HRC: -0.2%, given here as -0.002).
    pub mistake: f64,
    /// EQDiff below this is a warning (HRC: +0.1%, 0.001).
    pub warning: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            payouts: vec![50.0, 30.0, 20.0],
            bounty: 0.0,
            max_effective_bb: 10.0,
            strict: true,
            normalize: true,
            mistake: -0.002,
            warning: 0.001,
        }
    }
}

/// How HRC colours a reviewed hand (`C_pm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Good,
    Warning,
    Mistake,
}

/// A decision's range and values (`qE`).
#[derive(Debug, Clone, PartialEq)]
pub struct RangeEv {
    /// Per hand class, how often the hand is played (pushed, called): 0 or 1.
    pub range: [f32; N],
    /// Per hand class, equity of playing minus equity of folding, in the unit of [`Review::eq_diff`].
    pub ev: [f32; N],
}

/// The review of one hand (`C_pl`).
#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    /// The seats of the decision: the players who put chips in before the
    /// hero and the hero, in action order. One seat: the hero decides
    /// whether to push; two: whether to call the first one's push; three:
    /// whether to overcall.
    pub seats: Vec<usize>,
    /// The hero's hand class.
    pub hero_class: usize,
    /// Whether the hero played (anything but a fold).
    pub played: bool,
    /// What the hero's play gained over the alternative. Infinite when the
    /// hero had no decision to get wrong (big blind, nobody in before him).
    pub eq_diff: f64,
    pub verdict: Verdict,
    /// The decision's range and values; `None` in the infinite case.
    pub result: Option<RangeEv>,
    /// Which stage produced the result: 1 to 3 (see the module text), 0 in the infinite case.
    pub stage: u8,
}

/// A hand's review, or HRC's reason for not reviewing it.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Reviewed(Review),
    Skipped(String),
}

/// `Arrays.stream(double[]).sum()`: the JDK adds with Kahan compensation.
fn java_stream_sum(values: &[f64]) -> f64 {
    let (mut sum, mut compensation, mut simple) = (0.0f64, 0.0f64, 0.0f64);
    for &v in values {
        simple += v;
        let tmp = v - compensation;
        let next = sum + tmp;
        compensation = (next - sum) - tmp;
        sum = next;
    }
    let total = sum - compensation;
    if total.is_nan() && simple.is_infinite() {
        simple
    } else {
        total
    }
}

/// `Float.compare`.
fn float_compare(a: f32, b: f32) -> Ordering {
    if a < b {
        Ordering::Less
    } else if a > b {
        Ordering::Greater
    } else {
        // Equal, zeros of different sign, or NaN: by canonical bit pattern.
        let bits = |x: f32| if x.is_nan() { 0x7fc0_0000i32 } else { x.to_bits() as i32 };
        bits(a).cmp(&bits(b))
    }
}

/// Position of each hand class in the ranking (`rF.b`).
fn rank_of() -> &'static [usize; N] {
    static R: OnceLock<[usize; N]> = OnceLock::new();
    R.get_or_init(|| {
        let mut rank = [0; N];
        for (position, &class) in ranking().iter().enumerate() {
            rank[class] = position;
        }
        rank
    })
}

/// `sum(outcomes * equity) / sum(outcomes)`, 0 for an impossible deal (`rG.a(double[], double[])`).
fn weighted<const K: usize>(outcomes: &[f64; K], equity: &[f64]) -> f64 {
    let (mut sum, mut total) = (0.0, 0.0);
    for k in 0..K {
        sum += outcomes[k] * equity[k];
        total += outcomes[k];
    }
    if total > 0.0 {
        sum / total
    } else {
        0.0
    }
}

/// `later - earlier`, or `later` alone for the first class of the ranking.
fn difference<const K: usize>(later: [f64; K], earlier: Option<[f64; K]>) -> [f64; K] {
    match earlier {
        None => later,
        Some(e) => std::array::from_fn(|k| later[k] - e[k]),
    }
}

// One hand class against ranges that are the top of the ranking: the
// class is the difference between two neighbouring prefixes (`rG`).
impl PairTable {
    /// Outcome weights `[tie, first wins, second wins]` of two top ranges (`rK.a(int,int)`).
    fn results(&self, a: i32, b: i32) -> [f64; 3] {
        let (a, b) = (a as usize, b as usize);
        let (i, map) = if a < b { (Self::index(b, a), [0, 2, 1]) } else { (Self::index(a, b), [0, 1, 2]) };
        std::array::from_fn(|k| self.data[i + map[k]])
    }

    /// Probability of `class` for the first player and a hand of the top range `b` for the second.
    fn class_first_frequency(&self, class: usize, b: i32) -> f64 {
        match rank_of()[class] as i32 {
            0 => self.frequency(0, b),
            r => self.frequency(r, b) - self.frequency(r - 1, b),
        }
    }

    fn class_second_frequency(&self, a: i32, class: usize) -> f64 {
        match rank_of()[class] as i32 {
            0 => self.frequency(a, 0),
            r => self.frequency(a, r) - self.frequency(a, r - 1),
        }
    }

    fn class_first_equity(&self, class: usize, b: i32, equity: &[f64]) -> f64 {
        let r = rank_of()[class] as i32;
        weighted(&difference(self.results(r, b), (r > 0).then(|| self.results(r - 1, b))), equity)
    }

    fn class_second_equity(&self, a: i32, class: usize, equity: &[f64]) -> f64 {
        let r = rank_of()[class] as i32;
        weighted(&difference(self.results(a, r), (r > 0).then(|| self.results(a, r - 1))), equity)
    }
}

// The same for three players (`rH`).
impl TripleTable {
    /// The 13 outcome weights of three top ranges (`rL.a(int,int,int)`).
    fn results(&self, a: i32, b: i32, c: i32) -> [f64; 13] {
        let ([x, y, z], map) = preflop3::sorted(a as usize, b as usize, c as usize);
        let i = Self::index(x, y, z);
        std::array::from_fn(|k| self.data[i + map[k]])
    }

    fn class_first_frequency(&self, class: usize, b: i32, c: i32) -> f64 {
        match rank_of()[class] as i32 {
            0 => self.frequency(0, b, c),
            r => self.frequency(r, b, c) - self.frequency(r - 1, b, c),
        }
    }

    fn class_second_frequency(&self, a: i32, class: usize, c: i32) -> f64 {
        match rank_of()[class] as i32 {
            0 => self.frequency(a, 0, c),
            r => self.frequency(a, r, c) - self.frequency(a, r - 1, c),
        }
    }

    fn class_first_equity(&self, class: usize, b: i32, c: i32, equity: &[f64]) -> f64 {
        let r = rank_of()[class] as i32;
        weighted(&difference(self.results(r, b, c), (r > 0).then(|| self.results(r - 1, b, c))), equity)
    }

    fn class_second_equity(&self, a: i32, class: usize, c: i32, equity: &[f64]) -> f64 {
        let r = rank_of()[class] as i32;
        weighted(&difference(self.results(a, r, c), (r > 0).then(|| self.results(a, r - 1, c))), equity)
    }

    fn class_third_equity(&self, a: i32, b: i32, class: usize, equity: &[f64]) -> f64 {
        let r = rank_of()[class] as i32;
        weighted(&difference(self.results(a, b, r), (r > 0).then(|| self.results(a, b, r - 1))), equity)
    }
}

/// Share of a hand class among all hands, computed in single precision as HRC does.
fn class_share(class: usize) -> f64 {
    (class_weight(class) / 1326.0f32) as f64
}

/// The value that separates the best `fraction` of all hands from the rest
/// (`qG.a(float[], float)`): halfway between the last class inside and the
/// first outside, 0 if the fraction is nothing or everything.
fn cutoff(ev: &[f32; N], fraction: f32) -> f64 {
    let wanted = round_half_up(fraction * 1326.0f32);
    let mut order: Vec<usize> = (0..N).collect();
    order.sort_by(|&a, &b| float_compare(ev[a], ev[b]));
    let mut combos = 0i32;
    let mut i = N as i32 - 1;
    while i >= 0 && combos < wanted {
        combos = (combos as f32 + class_weight(order[i as usize])) as i32;
        i -= 1;
    }
    if i >= 0 && i != N as i32 - 1 {
        ((ev[order[i as usize + 1]] + ev[order[i as usize]]) / 2.0f32) as f64
    } else {
        0.0
    }
}

/// The classes whose value reaches the cutoff for a range of the size of the top `threshold + 1` classes.
fn by_value(ev: [f32; N], threshold: i32) -> RangeEv {
    // Size of the top range (`lf.a(float[])`): combos added up in class order, in single precision.
    let rank = rank_of();
    let mut combos = 0.0f32;
    for class in 0..N {
        if rank[class] as i32 <= threshold {
            combos += class_weight(class);
        }
    }
    let limit = cutoff(&ev, combos / 1326.0f32) as f32;
    let mut range = [0.0f32; N];
    for class in 0..N {
        if ev[class] >= limit + 0.0f32 {
            range[class] = 1.0;
        }
    }
    RangeEv { range, ev }
}

// Values of single hand classes at a decision of the threshold solver (`qG`).
impl ThresholdSolver<'_> {
    /// EV of `player` when seat `i` pushes holding `class` and the seats
    /// before `i + skip + 1` folded (`qG.c(int,int,int,int)`).
    fn class_push(&self, player: usize, class: usize, i: usize, mut skip: usize) -> f64 {
        loop {
            let j = i + skip + 1;
            if j >= self.n {
                return self.uncontested(player, i);
            }
            let called = self.tables.pair.class_first_frequency(class, self.call[i][skip]) / class_share(class);
            if called > 0.0 {
                return called * self.class_push_called(player, class, i, j, 0)
                    + (1.0 - called) * self.class_push(player, class, i, skip + 1);
            }
            skip += 1;
        }
    }

    /// The same once seat `j` has called (`qG.a(int,int,int,int,int)`).
    fn class_push_called(&self, player: usize, class: usize, i: usize, j: usize, mut skip: usize) -> f64 {
        let jj = j - i - 1;
        let call = self.call[i][jj];
        loop {
            let k = j + skip + 1;
            if k >= self.n {
                return self.tables.pair.class_first_equity(class, call, self.end.two(i, jj).player(player));
            }
            let over = self.over[i][jj][skip];
            let both = self.tables.pair.class_first_frequency(class, call);
            let all = self.tables.triple.class_first_frequency(class, call, over);
            if all > 0.0 {
                let three_way =
                    self.tables.triple.class_first_equity(class, call, over, self.end.three(i, jj, skip).player(player));
                return all / both * three_way
                    + (1.0 - all / both) * self.class_push_called(player, class, i, j, skip + 1);
            }
            skip += 1;
        }
    }

    /// EV of `player` when seat `j` calls seat `i`'s push holding `class`
    /// and the seats before `j + skip + 1` folded (`qG.c(int,int,int,int,int)`).
    fn class_call(&self, player: usize, class: usize, i: usize, j: usize, mut skip: usize) -> f64 {
        let jj = j - i - 1;
        let push = self.push[i];
        loop {
            let k = j + skip + 1;
            if k >= self.n {
                return self.tables.pair.class_second_equity(push, class, self.end.two(i, jj).player(player));
            }
            let over = self.over[i][jj][skip];
            let both = self.tables.pair.class_second_frequency(push, class);
            let all = self.tables.triple.class_second_frequency(push, class, over);
            if all > 0.0 {
                let three_way =
                    self.tables.triple.class_second_equity(push, class, over, self.end.three(i, jj, skip).player(player));
                return all / both * three_way + (1.0 - all / both) * self.class_call(player, class, i, j, skip + 1);
            }
            skip += 1;
        }
    }

    /// EV of `player` when seat `k` overcalls holding `class` (`qG.d(int,int,int,int,int)`).
    fn class_overcall(&self, player: usize, class: usize, i: usize, j: usize, k: usize) -> f64 {
        let (jj, kk) = (j - i - 1, k - j - 1);
        self.tables.triple.class_third_equity(self.push[i], self.call[i][jj], class, self.end.three(i, jj, kk).player(player))
    }

    /// Seat `i`'s push decision (`qG.b(int)`).
    fn push_result(&self, i: usize) -> RangeEv {
        if i == self.n - 1 {
            return RangeEv { range: [1.0; N], ev: [f32::NAN; N] };
        }
        let fold = self.value(i, i + 1) as f32;
        let ev = std::array::from_fn(|class| self.class_push(i, class, i, 0) as f32 - fold);
        by_value(ev, self.push[i])
    }

    /// Seat `j`'s call of seat `i`'s push (`qG.b(int,int)`). HRC takes the
    /// value of folding from the wrong seat here: it skips `j` seats behind
    /// the pusher instead of `j - i`, so unless the pusher is first to act
    /// the fold is valued as if the next `i` players were not there. So it
    /// stays in HRC mode (the hand's [`HandSetup::compat`]); otherwise the fold is valued
    /// from the seat after `j`.
    fn call_result(&self, i: usize, j: usize) -> RangeEv {
        let skip = if self.tables.compat.is_hrc() { j } else { j - i };
        let fold = self.after_push(j, i, skip) as f32;
        let ev = std::array::from_fn(|class| self.class_call(j, class, i, j, 0) as f32 - fold);
        by_value(ev, self.call[i][j - i - 1])
    }

    /// Seat `k`'s overcall (`qG.b(int,int,int)`), with the same slip: `k`
    /// seats are skipped behind the caller instead of `k - j` (HRC mode only).
    fn overcall_result(&self, i: usize, j: usize, k: usize) -> RangeEv {
        let skip = if self.tables.compat.is_hrc() { k } else { k - j };
        let fold = self.after_call(k, i, j, skip) as f32;
        let ev = std::array::from_fn(|class| self.class_overcall(k, class, i, j, k) as f32 - fold);
        by_value(ev, self.over[i][j - i - 1][k - j - 1])
    }

    fn result(&self, seats: &[usize]) -> RangeEv {
        match seats[..] {
            [i] => self.push_result(i),
            [i, j] => self.call_result(i, j),
            [i, j, k] => self.overcall_result(i, j, k),
            _ => unreachable!("one to three seats"),
        }
    }
}

/// A decision with a free range (`qO`).
struct Node<'a> {
    /// How often each class takes the action.
    range: [f64; N],
    /// `[player][outcome]` equities of the all-in that follows if nobody else joins.
    end: super::EndBlock<'a>,
    /// Probability that play reaches the node and the action is taken.
    reach: f64,
    /// Outcome weights of the showdown; `None` for a push, which has none.
    outcomes: Option<Vec<f64>>,
}

impl Node<'_> {
    /// Equity of `player` at the node's showdown (`qO.a(int)`).
    fn value(&self, player: usize) -> f64 {
        match &self.outcomes {
            None => self.end.player(player)[0],
            Some(outcomes) => {
                let mut sum = 0.0;
                for (k, w) in outcomes.iter().enumerate() {
                    sum += w * self.end.player(player)[k];
                }
                sum / self.reach
            }
        }
    }

    /// The same for given outcome weights (`qO.a(int, double[])`).
    fn value_of(&self, player: usize, outcomes: &[f64]) -> f64 {
        let (mut sum, mut total) = (0.0, 0.0);
        for (k, w) in outcomes.iter().enumerate() {
            sum += w * self.end.player(player)[k];
            total += w;
        }
        sum / total
    }

    /// `qJ.a(qO, double[], double)`.
    fn shift(&mut self, outcomes: &[f64], delta: f64) {
        let own = self.outcomes.as_mut().expect("a showdown node");
        for (k, w) in outcomes.iter().enumerate() {
            own[k] += delta * w;
            self.reach += delta * w;
        }
    }
}

/// Outcome weights of one class against the nodes behind a decision, kept
/// while its value is computed so that the nodes can be updated (`qM`).
#[derive(Default)]
struct Trace {
    pair: Vec<Option<[f64; 3]>>,
    triple: Vec<Vec<Option<[f64; 13]>>>,
}

impl Trace {
    fn new(n: usize) -> Trace {
        Trace { pair: vec![None; n], triple: vec![vec![None; n]; n] }
    }
}

/// `class` against a range: `[tie, class wins, range wins]` (`rE.a(int, double[])`), from the two-way
/// table of mode `compat`.
fn class_vs_range(class: usize, range: &[f64; N], compat: Compat) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (other, &weight) in range.iter().enumerate() {
        if weight > 0.0 {
            let m = preflop::matchup(class, other, compat);
            out[0] += weight * m.tie;
            out[1] += weight * m.win;
            out[2] += weight * m.lose;
        }
    }
    out
}

/// `class` first against two ranges (`rE.a(int, double[], double[])`).
fn class_vs_ranges(table: &preflop3::Table, class: usize, second: &[f64; N], third: &[f64; N]) -> [f64; 13] {
    let mut out = [0.0; 13];
    let thirds: Vec<usize> = (0..N).filter(|&c| third[c] > 0.0).collect();
    for (b, &weight) in second.iter().enumerate() {
        if weight > 0.0 {
            for &c in &thirds {
                table.add_results(class, b, c, &mut out, weight * third[c]);
            }
        }
    }
    out
}

/// `EvalResultHandler.permutate`.
fn permute<const K: usize>(values: [f64; K], map: &[usize; K]) -> [f64; K] {
    std::array::from_fn(|k| values[map[k]])
}

/// The solved hand with the ranges of some decisions set freely and the
/// frequencies and showdown weights behind them kept up to date (`qJ`, `qK`).
struct Refined<'a> {
    n: usize,
    table: &'static preflop3::Table,
    /// The mode of the solver's tables.
    compat: Compat,
    push: Vec<Node<'a>>,
    call: Vec<Vec<Node<'a>>>,
    over: Vec<Vec<Vec<Node<'a>>>>,
}

impl<'a> Refined<'a> {
    fn new(solver: &'a ThresholdSolver<'a>) -> Result<Self, String> {
        let n = solver.n;
        let rank = rank_of();
        let top = |threshold: i32| -> [f64; N] {
            std::array::from_fn(|class| if rank[class] as i32 <= threshold { 1.0 } else { 0.0 })
        };
        let (pair, triple) = (&solver.tables.pair, &solver.tables.triple);
        let push = (0..n)
            .map(|i| Node {
                range: top(solver.push[i]),
                end: solver.end.one(i),
                reach: pair.cumulative[solver.push[i] as usize],
                outcomes: None,
            })
            .collect();
        let call = (0..n)
            .map(|i| {
                (0..n - i - 1)
                    .map(|jj| {
                        let (p, c) = (solver.push[i], solver.call[i][jj]);
                        Node {
                            range: top(c),
                            end: solver.end.two(i, jj),
                            reach: pair.frequency(p, c),
                            outcomes: Some(pair.results(p, c).to_vec()),
                        }
                    })
                    .collect()
            })
            .collect();
        let over = (0..n)
            .map(|i| {
                (0..n - i - 1)
                    .map(|jj| {
                        (0..n - i - jj - 2)
                            .map(|kk| {
                                let (p, c, o) = (solver.push[i], solver.call[i][jj], solver.over[i][jj][kk]);
                                Node {
                                    range: top(o),
                                    end: solver.end.three(i, jj, kk),
                                    reach: triple.frequency(p, c, o),
                                    outcomes: Some(triple.results(p, c, o).to_vec()),
                                }
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect();
        let compat = solver.tables.compat;
        Ok(Refined { n, table: preflop3::table(compat)?, compat, push, call, over })
    }

    /// EV of `player` when the action is on `seat` with nobody in (`qJ.a(int,int)`).
    fn value(&self, player: usize, seat: usize) -> f64 {
        if seat >= self.n - 1 {
            return self.push[self.n - 1].value(player);
        }
        let p = self.push[seat].reach;
        if p > 0.0 {
            self.after_push(player, seat, 0) * p + self.value(player, seat + 1) * (1.0 - p)
        } else {
            self.value(player, seat + 1) * (1.0 - p)
        }
    }

    /// `qJ.a(int,int,int)`.
    fn after_push(&self, player: usize, i: usize, skip: usize) -> f64 {
        let j = i + skip + 1;
        if j >= self.n {
            return self.push[i].value(player);
        }
        let q = self.call[i][skip].reach / self.push[i].reach;
        if q > 0.0 {
            self.after_call(player, i, j, 0) * q + self.after_push(player, i, skip + 1) * (1.0 - q)
        } else {
            self.after_push(player, i, skip + 1)
        }
    }

    /// `qJ.a(int,int,int,int)`.
    fn after_call(&self, player: usize, i: usize, j: usize, skip: usize) -> f64 {
        let jj = j - i - 1;
        if j + skip + 1 >= self.n {
            return self.call[i][jj].value(player);
        }
        let q = self.over[i][jj][skip].reach / self.call[i][jj].reach;
        if q > 0.0 {
            self.over[i][jj][skip].value(player) * q + self.after_call(player, i, j, skip + 1) * (1.0 - q)
        } else {
            self.after_call(player, i, j, skip + 1)
        }
    }

    /// EV of `player` when seat `i` pushes `class` (`qJ.a(int,int,int,int,qM)`).
    fn class_push(&self, player: usize, class: usize, i: usize, skip: usize, trace: &mut Trace) -> f64 {
        let j = i + skip + 1;
        if j >= self.n {
            return self.push[i].value(player);
        }
        let share = class_share(class);
        let outcomes = class_vs_range(class, &self.call[i][skip].range, self.compat);
        trace.pair[skip] = Some(outcomes);
        let called = outcomes[0] + outcomes[1] + outcomes[2];
        if called > 0.0 {
            let showdown = self.class_push_called(player, class, i, j, 0, &outcomes, called, trace);
            called / share * showdown + (1.0 - called / share) * self.class_push(player, class, i, skip + 1, trace)
        } else {
            self.class_push(player, class, i, skip + 1, trace)
        }
    }

    /// `qJ.a(int,int,int,int,int,double[],double,qM)`.
    #[allow(clippy::too_many_arguments)]
    fn class_push_called(
        &self,
        player: usize,
        class: usize,
        i: usize,
        j: usize,
        skip: usize,
        pair: &[f64; 3],
        called: f64,
        trace: &mut Trace,
    ) -> f64 {
        let jj = j - i - 1;
        if j + skip + 1 >= self.n {
            return self.call[i][jj].value_of(player, pair);
        }
        let outcomes = class_vs_ranges(self.table, class, &self.call[i][jj].range, &self.over[i][jj][skip].range);
        trace.triple[jj][skip] = Some(outcomes);
        let mut all = 0.0;
        for w in outcomes {
            all += w;
        }
        if all > 0.0 {
            all / called * self.over[i][jj][skip].value_of(player, &outcomes)
                + (1.0 - all / called) * self.class_push_called(player, class, i, j, skip + 1, pair, called, trace)
        } else {
            self.class_push_called(player, class, i, j, skip + 1, pair, called, trace)
        }
    }

    /// EV of `player` when seat `j` calls seat `i` with `class` (`qJ.b(int,int,int,int,qM)`).
    fn class_call(&self, player: usize, class: usize, i: usize, j: usize, trace: &mut Trace) -> f64 {
        let outcomes = permute(class_vs_range(class, &self.push[i].range, self.compat), &[0, 2, 1]);
        trace.pair[j - i - 1] = Some(outcomes);
        let mut both = 0.0;
        for w in outcomes {
            both += w;
        }
        self.class_call_from(player, class, i, j, 0, &outcomes, both, trace)
    }

    /// `qJ.b(int,int,int,int,int,double[],double,qM)`.
    #[allow(clippy::too_many_arguments)]
    fn class_call_from(
        &self,
        player: usize,
        class: usize,
        i: usize,
        j: usize,
        skip: usize,
        pair: &[f64; 3],
        both: f64,
        trace: &mut Trace,
    ) -> f64 {
        let jj = j - i - 1;
        if j + skip + 1 >= self.n {
            return self.call[i][jj].value_of(player, pair);
        }
        let outcomes = permute(
            class_vs_ranges(self.table, class, &self.push[i].range, &self.over[i][jj][skip].range),
            preflop3::Order::P213.map(),
        );
        trace.triple[jj][skip] = Some(outcomes);
        let mut all = 0.0;
        for w in outcomes {
            all += w;
        }
        if all > 0.0 {
            all / both * self.over[i][jj][skip].value_of(player, &outcomes)
                + (1.0 - all / both) * self.class_call_from(player, class, i, j, skip + 1, pair, both, trace)
        } else {
            self.class_call_from(player, class, i, j, skip + 1, pair, both, trace)
        }
    }

    /// EV of `player` when seat `k` overcalls with `class` (`qJ.a(int,int,int,int,int,qM)`).
    fn class_overcall(&self, player: usize, class: usize, i: usize, j: usize, k: usize, trace: &mut Trace) -> f64 {
        let (jj, kk) = (j - i - 1, k - j - 1);
        let outcomes = permute(
            class_vs_ranges(self.table, class, &self.push[i].range, &self.call[i][jj].range),
            preflop3::Order::P312.map(),
        );
        trace.triple[jj][kk] = Some(outcomes);
        self.over[i][jj][kk].value_of(player, &outcomes)
    }

    /// Sets seat `i`'s pushing range (`qJ.a(int, float[])`).
    fn set_push(&mut self, i: usize, range: &[f32; N]) {
        for class in 0..N {
            let delta = range[class].max(0.0).min(1.0) as f64 - self.push[i].range[class];
            let mut trace = Trace::new(self.n);
            self.class_push(i, class, i, 0, &mut trace);
            if delta != 0.0 {
                self.push[i].range[class] += delta;
                self.push[i].reach += class_weight(class) as f64 * delta / 1326.0;
                for jj in 0..self.call[i].len() {
                    let outcomes = trace.pair[jj].expect("every caller was visited");
                    self.call[i][jj].shift(&outcomes, delta);
                    for kk in 0..self.over[i][jj].len() {
                        if let Some(outcomes) = trace.triple[jj][kk] {
                            self.over[i][jj][kk].shift(&outcomes, delta);
                        }
                    }
                }
            }
        }
    }

    /// Sets seat `j`'s range for calling seat `i` (`qJ.a(int,int,float[])`).
    fn set_call(&mut self, i: usize, j: usize, range: &[f32; N]) {
        let jj = j - i - 1;
        for class in 0..N {
            let delta = range[class].max(0.0).min(1.0) as f64 - self.call[i][jj].range[class];
            let mut trace = Trace::new(self.n);
            self.class_call(j, class, i, j, &mut trace);
            if delta != 0.0 {
                self.call[i][jj].range[class] += delta;
                let outcomes = trace.pair[jj].expect("the call was visited");
                self.call[i][jj].shift(&outcomes, delta);
                for kk in 0..self.over[i][jj].len() {
                    let outcomes = trace.triple[jj][kk].expect("every overcaller was visited");
                    self.over[i][jj][kk].shift(&outcomes, delta);
                }
            }
        }
    }

    /// Sets seat `k`'s overcalling range (`qJ.a(int,int,int,float[])`).
    fn set_overcall(&mut self, i: usize, j: usize, k: usize, range: &[f32; N]) {
        let (jj, kk) = (j - i - 1, k - j - 1);
        for class in 0..N {
            let delta = range[class].max(0.0).min(1.0) as f64 - self.over[i][jj][kk].range[class];
            let mut trace = Trace::new(self.n);
            self.class_overcall(k, class, i, j, k, &mut trace);
            if delta != 0.0 {
                self.over[i][jj][kk].range[class] += delta;
                let outcomes = trace.triple[jj][kk].expect("the overcall was visited");
                self.over[i][jj][kk].shift(&outcomes, delta);
            }
        }
    }

    /// The decision's range and values (`qJ.a(int)`, `a(int,int)`, `a(int,int,int)`).
    fn result(&self, seats: &[usize]) -> RangeEv {
        let mut trace = Trace::new(self.n);
        let (node, ev): (&Node, [f32; N]) = match seats[..] {
            [i] => {
                let fold = self.value(i, i + 1);
                (&self.push[i], std::array::from_fn(|c| (self.class_push(i, c, i, 0, &mut trace) - fold) as f32))
            }
            [i, j] => {
                let fold = self.after_push(j, i, j - i);
                (&self.call[i][j - i - 1], std::array::from_fn(|c| (self.class_call(j, c, i, j, &mut trace) - fold) as f32))
            }
            [i, j, k] => {
                let fold = self.after_call(k, i, j, k - j);
                (
                    &self.over[i][j - i - 1][k - j - 1],
                    std::array::from_fn(|c| (self.class_overcall(k, c, i, j, k, &mut trace) - fold) as f32),
                )
            }
            _ => unreachable!("one to three seats"),
        };
        RangeEv { range: std::array::from_fn(|c| node.range[c] as f32), ev }
    }
}

/// Tolerance of the staged search by number of players in the pot (`C_bW_.b_doubleArr`).
const TOLERANCE: [f64; 3] = [0.0015, 0.004, 0.008];

fn verdict(eq_diff: f64, settings: &Settings) -> Verdict {
    if eq_diff < settings.mistake {
        Verdict::Mistake
    } else if eq_diff < settings.warning {
        Verdict::Warning
    } else {
        Verdict::Good
    }
}

/// What the review reads of an imported hand. theta-history parses the hand (`Hand`) and theta-study
/// builds this from it (`theta_study::review::review_hand`); the engine does not know hand histories
/// (refactor phase 4: was `review(&Hand, ..)`). Stacks and blinds are in hundredths of a chip.
#[derive(Debug, Clone)]
pub struct ReviewHand {
    /// The hero's seat, if found.
    pub hero: Option<usize>,
    /// The kinds of the hero's preflop actions, in order.
    pub hero_actions: Vec<ActionKind>,
    /// Big blind, small blind, ante.
    pub blinds: [i64; 3],
    /// The hero's effective stack (`Hand::effective_stack`).
    pub effective_stack: i64,
    /// The hero's hole cards (`Seat::cards`; 0 if unknown).
    pub hero_cards: u64,
    /// Their hand class (`Seat::hand_class`).
    pub hero_class: Option<usize>,
    /// `Hand::is_push_fold` with the settings' `strict`.
    pub push_fold: bool,
    /// Every preflop action: (player, kind), in order.
    pub preflop: Vec<(usize, ActionKind)>,
    /// Players dealt in.
    pub players: usize,
    /// The hand as its history has it (`Hand::setup`), button included. Its `compat` is the mode of the review.
    pub setup: HandSetup,
    /// Stacks in seat order (`Hand::stacks`).
    pub stacks: Vec<i64>,
    pub skip_sb: bool,
}

/// Reviews one hand (`C_bW_.m305_a`).
///
/// `Err` is returned when the three-way equity table (`3wh.dat`) is
/// missing, and for the hands on which HRC's own review dies with an
/// exception and leaves the hand unreviewed (see the text of the error).
pub fn review(hand: &ReviewHand, settings: &Settings) -> Result<Outcome, String> {
    let skipped = |reason: &str| Ok(Outcome::Skipped(reason.to_string()));
    let Some(hero) = hand.hero else { return skipped("Hero seat not found") };
    let hero_actions = &hand.hero_actions;
    if hero_actions.is_empty() {
        return skipped("Hero does not have any decisions in this hand.");
    }
    let blinds = hand.blinds;
    if hand.effective_stack as f64 / blinds[0] as f64 > settings.max_effective_bb {
        return Ok(Outcome::Skipped(format!(
            "Effective stacks are deeper than {:.2}BB",
            settings.max_effective_bb
        )));
    }
    if hand.hero_cards as i64 <= 0 {
        return skipped("Unknown holecards");
    }
    if !hand.push_fold {
        return skipped("Hand action is not push-or-fold.");
    }
    // The players in before the hero, and the hero, in the order they acted.
    // HRC takes every action of the street, so a player before the hero who
    // acts again after him makes the list non-increasing and the review die
    // (below). Outside HRC mode (the hand's [`HandSetup::compat`]) the list ends with the
    // hero's first action, the decision that is reviewed.
    let compat = hand.setup.compat;
    let preflop = &hand.preflop;
    let until = if compat.is_hrc() {
        preflop.len()
    } else {
        preflop.iter().position(|a| a.0 == hero).map_or(preflop.len(), |p| p + 1)
    };
    let seats: Vec<usize> = preflop[..until]
        .iter()
        .filter(|a| (a.1 != ActionKind::Fold && a.0 < hero) || a.0 == hero)
        .map(|a| a.0)
        .collect();
    if seats.len() > 3 {
        return skipped("More than 3 active players");
    }
    let n = hand.players;
    let hero_class = hand.hero_class.ok_or("the hero's cards are not two cards (HRC fails on this hand)")?;
    let played = hero_actions[0] != ActionKind::Fold;
    if seats.is_empty() || seats == [n - 1] {
        return Ok(Outcome::Reviewed(Review {
            seats,
            hero_class,
            played: true,
            eq_diff: f64::INFINITY,
            verdict: Verdict::Good,
            result: None,
            stage: 0,
        }));
    }

    let mut sign = if played { 1.0 } else { -1.0 };
    let (setup, bounty) = if settings.bounty > 0.0 && !compat.is_hrc() {
        // The hand as its history has it, button included.
        (hand.setup.clone(), Some(Bounty::Knockout(settings.bounty)))
    } else if settings.bounty > 0.0 {
        // HRC builds this hand from stacks and blinds alone: the button always
        // moves (HRC mode only).
        let mut setup = HandSetup::new(hand.stacks.clone(), blinds[0], blinds[1], blinds[2]).with_compat(compat);
        setup.skip_sb = hand.skip_sb;
        setup.moving_button = true;
        (setup, Some(Bounty::Knockout(settings.bounty)))
    } else {
        (hand.setup.clone(), None)
    };
    let calculator = Calculator::new(&setup, settings.payouts.clone(), 0, 0, None)?;
    let end = calculator.end_equities(&setup, 0, bounty.as_ref(), false)?;
    let mut solver = ThresholdSolver::new(&setup, end, super::tables(compat)?);
    if settings.normalize {
        let total = java_stream_sum(&icm_value(&settings.payouts, &setup.stacks, bounty.as_ref()));
        sign *= 1.0 / total;
    }
    if seats.windows(2).any(|w| w[1] <= w[0]) {
        return Err("a player acted twice before the hero's decision was complete; \
                    HRC's review fails on such a hand (array index out of bounds) and leaves it unreviewed"
            .to_string());
    }

    // The players before the first one in have folded; their decisions are not searched.
    for i in 0..seats[0] {
        solver.push_fixed[i] = true;
        for jj in 0..solver.call_fixed[i].len() {
            solver.call_fixed[i][jj] = true;
            for kk in 0..solver.over_fixed[i][jj].len() {
                solver.over_fixed[i][jj][kk] = true;
            }
        }
    }

    let no_value = || skipped("No valid EQDiff could be calculated.");
    let limit = settings.warning.max(settings.mistake);
    let tolerance = TOLERANCE[seats.len() - 1];
    let scale = (sign as f32).abs();
    let finish = |result: RangeEv, eq_diff: f64, stage: u8| {
        let mut result = result;
        for v in result.ev.iter_mut() {
            *v *= scale;
        }
        Ok(Outcome::Reviewed(Review {
            seats: seats.clone(),
            hero_class,
            played,
            eq_diff,
            verdict: verdict(eq_diff, settings),
            result: Some(result),
            stage,
        }))
    };

    for _ in 0..50 {
        solver.iterate();
    }
    let mut stage = 1;
    let mut result = solver.result(&seats);
    let mut eq_diff = sign * result.ev[hero_class] as f64;
    if eq_diff.is_nan() {
        return no_value();
    }
    if eq_diff < limit + 1.5 * tolerance {
        for _ in 0..100 {
            solver.iterate();
        }
        stage = 2;
        result = solver.result(&seats);
        eq_diff = sign * result.ev[hero_class] as f64;
        if eq_diff.is_nan() {
            return no_value();
        }
    }
    if !(eq_diff < limit + tolerance) {
        return finish(result, eq_diff, stage);
    }

    for _ in 0..350 {
        solver.iterate();
    }
    let mut refined = Refined::new(&solver)?;
    let first = seats[0];
    refined.set_push(first, &solver.push_result(first).range);
    if seats.len() == 1 {
        for j in first + 1..n {
            refined.set_call(first, j, &solver.call_result(first, j).range);
        }
    } else {
        let second = seats[1];
        refined.set_call(first, second, &solver.call_result(first, second).range);
        if seats.len() == 2 {
            for k in second + 1..n {
                refined.set_overcall(first, second, k, &solver.overcall_result(first, second, k).range);
            }
        } else {
            refined.set_overcall(first, second, seats[2], &solver.overcall_result(first, second, seats[2]).range);
        }
    }
    let result = refined.result(&seats);
    let eq_diff = sign * result.ev[hero_class] as f64;
    finish(result, eq_diff, 3)
}

/// Reviews every hand, on [`crate::resources::threads`] threads (`C_cr` with "Use Multi-Threading"); the
/// reviews are independent, so the results do not depend on the threads.
pub fn review_all(hands: &[ReviewHand], settings: &Settings) -> Vec<Result<Outcome, String>> {
    let threads = crate::resources::threads().min(hands.len());
    if threads <= 1 {
        return hands.iter().map(|h| review(h, settings)).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<Result<Outcome, String>>>> =
        hands.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                crate::resources::as_worker(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(hand) = hands.get(i) else { break };
                    *slots[i].lock().unwrap() = Some(review(hand, settings));
                })
            });
        }
    });
    slots.into_iter().map(|slot| slot.into_inner().unwrap().expect("every hand was reviewed")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_sum_is_compensated() {
        // 0.1 ten times: the plain sum is 0.9999999999999999.
        assert_eq!(java_stream_sum(&[0.1; 10]), 1.0);
        assert_eq!(java_stream_sum(&[50.0, 30.0, 20.0]), 100.0);
    }

    #[test]
    fn float_order() {
        assert_eq!(float_compare(-0.0, 0.0), Ordering::Less);
        assert_eq!(float_compare(f32::NAN, f32::INFINITY), Ordering::Greater);
        assert_eq!(float_compare(-f32::NAN, f32::NAN), Ordering::Equal);
        assert_eq!(float_compare(1.0, 1.0), Ordering::Equal);
    }

    #[test]
    fn cutoff_edges() {
        let ev: [f32; N] = std::array::from_fn(|c| c as f32);
        assert_eq!(cutoff(&ev, 0.0), 0.0);
        assert_eq!(cutoff(&ev, 1.0), 0.0);
        // The best class alone: halfway between the two highest values.
        assert_eq!(cutoff(&ev, class_weight(168) / 1326.0), 167.5);
    }
}
