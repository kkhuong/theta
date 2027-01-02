//! What each hand gains by playing at one decision of a push/fold hand: pushing, calling a push or overcalling, against folding
//! ([`PushFoldHand`]). The hand is solved with the threshold solver of Future Game Simulation ([`super::ThresholdSolver`], plain ICM or ICM with
//! knockout bounties at the end states), and read in one of two ways: from the thresholds, where every range is the top of one ranking (HRC's
//! `qG`), or with the ranges of the decision and of those right behind it replaced by the hands that gain from playing, with exact card
//! removal (`qJ`/`qK`, [`Refined`]).

use theta_runtime::error::Error;
use super::{round_half_up, ranking, Calculator, PairTable, ThresholdSolver, TripleTable, N};
use crate::betting::HandSetup;
use crate::hands::class_weight;
use crate::nash::Bounty;
use crate::{preflop, preflop3};
use std::cmp::Ordering;
use std::sync::OnceLock;

/// A decision's range and values (`qE`).
#[derive(Debug, Clone, PartialEq)]
pub struct RangeEv {
    /// Per hand class, how often the hand is played (pushed, called): 0 or 1.
    pub range: [f32; N],
    /// Per hand class, equity of playing minus equity of folding, in the unit of the prizes.
    pub ev: [f32; N],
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

    /// Seat `j`'s call of seat `i`'s push (`qG.b(int,int)`). The fold is valued
    /// from the seat after `j`.
    fn call_result(&self, i: usize, j: usize) -> RangeEv {
        let fold = self.after_push(j, i, j - i) as f32;
        let ev = std::array::from_fn(|class| self.class_call(j, class, i, j, 0) as f32 - fold);
        by_value(ev, self.call[i][j - i - 1])
    }

    /// Seat `k`'s overcall (`qG.b(int,int,int)`).
    fn overcall_result(&self, i: usize, j: usize, k: usize) -> RangeEv {
        let fold = self.after_call(k, i, j, k - j) as f32;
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

/// `class` against a range: `[tie, class wins, range wins]` (`rE.a(int, double[])`).
fn class_vs_range(class: usize, range: &[f64; N]) -> [f64; 3] {
    let mut out = [0.0; 3];
    for (other, &weight) in range.iter().enumerate() {
        if weight > 0.0 {
            let m = preflop::matchup(class, other);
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
    push: Vec<Node<'a>>,
    call: Vec<Vec<Node<'a>>>,
    over: Vec<Vec<Vec<Node<'a>>>>,
}

impl<'a> Refined<'a> {
    fn new(solver: &'a ThresholdSolver<'a>) -> Result<Self, Error> {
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
        Ok(Refined { n, table: preflop3::table()?, push, call, over })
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
        let outcomes = class_vs_range(class, &self.call[i][skip].range);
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
        let outcomes = permute(class_vs_range(class, &self.push[i].range), &[0, 2, 1]);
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

/// One push/fold hand, solved by thresholds, and what each hand class gains by playing at a decision of it. A decision is the seats that are in
/// before it and the one that decides, in the order they act: one seat may push, the second call, the third overcall.
pub struct PushFoldHand {
    solver: ThresholdSolver<'static>,
}

impl PushFoldHand {
    /// The hand of `setup` with prizes by plain ICM at its end, nothing searched yet.
    pub fn new(setup: &HandSetup, payouts: &[f64], bounty: Option<&Bounty>) -> Result<Self, Error> {
        let end = Calculator::new(setup, payouts.to_vec(), 0, 0, None)?.end_equities(setup, 0, bounty, false)?;
        Ok(PushFoldHand { solver: ThresholdSolver::new(setup, end, super::tables()?) })
    }

    /// The seats before `first` have folded: their decisions are not searched.
    pub fn folded_before(&mut self, first: usize) {
        let solver = &mut self.solver;
        for i in 0..first {
            solver.push_fixed[i] = true;
            solver.call_fixed[i].fill(true);
            solver.over_fixed[i].iter_mut().for_each(|over| over.fill(true));
        }
    }

    /// Searches every threshold `times` more times.
    pub fn iterate(&mut self, times: usize) {
        for _ in 0..times {
            self.solver.iterate();
        }
    }

    /// The decision of `seats` by the thresholds: every range behind it is the top of one ranking (`qG`).
    pub fn values(&self, seats: &[usize]) -> RangeEv {
        self.solver.result(seats)
    }

    /// The same once the ranges of the decision and of those right behind it are the hands that gain from playing, with exact card removal
    /// (`qJ`, `qK`). An error where the three-way table is missing.
    pub fn exact_values(&self, seats: &[usize]) -> Result<RangeEv, Error> {
        let solver = &self.solver;
        let mut refined = Refined::new(solver)?;
        let (first, n) = (seats[0], solver.n);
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
        Ok(refined.result(seats))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
