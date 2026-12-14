//! Future Game Simulation: instead of valuing the stacks after a hand by
//! ICM directly, play out the next few hands with approximate push/fold
//! strategies, so that the cost of the blinds reaching a player is seen.
//!
//! Ported from HRC classes `kX` (the calculator and its recursion), `kP`
//! (model parameters), `qG` + `qI` (the simplified solver for a future
//! hand), `qT`/`kZ`/`la` (equities of its end states) and `rK`/`rL` (tables
//! for ranges that are a prefix of a hand ranking).
//!
//! A future hand is solved with one threshold per decision: a player pushes,
//! calls or overcalls with the top `k` classes of HRC's `necombined.range`
//! ranking. Only the first raiser, the first caller and the first overcaller
//! have decisions, and how often later players act is taken from range
//! frequencies without card removal across them. The value of a hand at
//! `depth` uses, for each of its end states, the value of the following hand
//! at `depth + 1`; at the last depth plain ICM takes over.

use crate::betting::{all_in_state, end_states_of, BettingState, EndState, HandSetup};
use crate::hands::{class_index, class_weight, NUM_CLASSES};
use crate::nash::{icm_value, settle_hand, Bounty};
use crate::{jmath, preflop, preflop3};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub mod review;

const N: usize = NUM_CLASSES;
/// "Any two cards": the whole ranking.
const ALL: i32 = 168;

/// Blinds that apply from a given depth on (`kP`'s "nextlevel").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextLevel {
    pub at_depth: usize,
    pub big_blind: i64,
    pub small_blind: i64,
    pub ante: i64,
}

/// Hand classes from strongest to weakest (`rF` over `necombined.range`).
fn ranking() -> &'static [usize] {
    static R: OnceLock<Vec<usize>> = OnceLock::new();
    R.get_or_init(|| {
        let order: Vec<usize> = include_str!("../data/necombined.range")
            .lines()
            .take(N)
            .map(|line| class_index(line.trim()).expect("bad class in necombined.range"))
            .collect();
        assert_eq!(order.len(), N, "necombined.range must list all 169 classes");
        order
    })
}

/// Results between two ranges that are each the top `i + 1` classes of the
/// ranking (`rK`): `[tie, first wins, second wins, sum]` for `first >= second`.
struct PairTable {
    data: Vec<f64>,
    /// Share of all hands in the top `i + 1` classes.
    cumulative: Vec<f64>,
}

impl PairTable {
    fn index(a: usize, b: usize) -> usize {
        4 * (a * (a + 1) / 2 + b)
    }

    fn build() -> Self {
        let order = ranking();
        let mut data = vec![0.0; Self::index(N, 0)];
        let mut cumulative = vec![0.0; N];
        let mut current = vec![[0.0f64; 3]; N];
        let mut previous = vec![[0.0f64; 3]; N];
        for a in 0..N {
            std::mem::swap(&mut current, &mut previous);
            let class = order[a];
            cumulative[a] = (class_weight(class) / 1326.0f32) as f64 + if a > 0 { cumulative[a - 1] } else { 0.0 };
            let mut run = [0.0f64; 3];
            for b in 0..N {
                let m = preflop::matchup(class, order[b]);
                for (k, r) in [m.tie, m.win, m.lose].into_iter().enumerate() {
                    run[k] += r;
                }
                current[b] = run;
                if a > 0 {
                    for k in 0..3 {
                        current[b][k] += previous[b][k];
                    }
                }
                if a >= b {
                    let i = Self::index(a, b);
                    let mut total = 0.0;
                    for k in 0..3 {
                        data[i + k] = current[b][k];
                        total += data[i + k];
                    }
                    data[i + 3] = total;
                }
            }
        }
        PairTable { data, cumulative }
    }

    /// Probability that two players hold hands from these two ranges.
    fn frequency(&self, a: i32, b: i32) -> f64 {
        let (a, b) = (a as usize, b as usize);
        self.data[if a < b { Self::index(b, a) } else { Self::index(a, b) } + 3]
    }

    /// Showdown equity given `equity[outcome]` for tie / first wins / second wins.
    fn equity(&self, a: i32, b: i32, equity: &[f64]) -> f64 {
        let (a, b) = (a as usize, b as usize);
        let (i, map) = if a < b { (Self::index(b, a), [0, 2, 1]) } else { (Self::index(a, b), [0, 1, 2]) };
        let mut sum = 0.0;
        for k in 0..3 {
            sum += self.data[i + map[k]] * equity[k];
        }
        sum / self.data[i + 3]
    }
}

/// The same for three ranges (`rL`): 13 outcomes and their sum for `first >= second >= third`.
struct TripleTable {
    data: Vec<f64>,
}

impl TripleTable {
    fn index(a: usize, b: usize, c: usize) -> usize {
        14 * (a * (a + 1) * (a + 2) / 6) + (b * (b + 1) / 2 + c) * 14
    }

    fn build(results: &preflop3::Table) -> Self {
        let order = ranking();
        let mut data = vec![0.0; Self::index(N, 0, 0)];
        let mut current = vec![[0.0f64; 13]; N * N];
        let mut previous = vec![[0.0f64; 13]; N * N];
        for a in 0..N {
            std::mem::swap(&mut current, &mut previous);
            for b in 0..N {
                let mut run = [0.0f64; 13];
                for c in 0..N {
                    let r = results.results(order[a], order[b], order[c]);
                    for k in 0..13 {
                        if !r[k].is_nan() {
                            run[k] += r[k];
                        }
                    }
                    // Three-dimensional running sum by inclusion and exclusion.
                    let mut cell = run;
                    if a > 0 {
                        for k in 0..13 {
                            cell[k] += previous[b * N + c][k];
                        }
                    }
                    if b > 0 {
                        for k in 0..13 {
                            cell[k] += current[(b - 1) * N + c][k];
                        }
                    }
                    if a > 0 && b > 0 {
                        for k in 0..13 {
                            cell[k] -= previous[(b - 1) * N + c][k];
                        }
                    }
                    current[b * N + c] = cell;
                    if a >= b && b >= c {
                        let i = Self::index(a, b, c);
                        let mut total = 0.0;
                        for k in 0..13 {
                            data[i + k] = cell[k];
                            total += data[i + k];
                        }
                        data[i + 13] = total;
                    }
                }
            }
        }
        TripleTable { data }
    }

    fn frequency(&self, a: i32, b: i32, c: i32) -> f64 {
        let ([x, y, z], _) = preflop3::sorted(a as usize, b as usize, c as usize);
        self.data[Self::index(x, y, z) + 13]
    }

    fn equity(&self, a: i32, b: i32, c: i32, equity: &[f64]) -> f64 {
        let ([x, y, z], map) = preflop3::sorted(a as usize, b as usize, c as usize);
        let i = Self::index(x, y, z);
        let mut sum = 0.0;
        for k in 0..13 {
            sum += self.data[i + map[k]] * equity[k];
        }
        sum / self.data[i + 13]
    }
}

struct Tables {
    pair: PairTable,
    triple: TripleTable,
}

fn tables() -> Result<&'static Tables, String> {
    let results = preflop3::table()?;
    Ok(TABLES.get_or_init(|| Tables { pair: PairTable::build(), triple: TripleTable::build(results) }))
}

static TABLES: OnceLock<Tables> = OnceLock::new();

/// Bytes of the tables of results between top ranges that Future Game
/// Simulation works with, 0 while they are not made. `load` makes them, as
/// creating a [`Calculator`] does.
pub fn tables_bytes(load: bool) -> Result<usize, String> {
    if load {
        tables()?;
    }
    let double = std::mem::size_of::<f64>();
    Ok(TABLES.get().map_or(0, |t| (t.pair.data.capacity() + t.pair.cumulative.capacity() + t.triple.data.capacity()) * double))
}

/// Equities of the end states of a hand in which up to three players are
/// all-in (`qS`): `[player][outcome]` for each set of players.
struct EndEquities {
    /// `one[i]`: only seat `i` is in.
    one: Vec<Vec<Vec<f64>>>,
    /// `two[i][j - i - 1]`.
    two: Vec<Vec<Vec<Vec<f64>>>>,
    /// `three[i][j - i - 1][k - j - 1]`.
    three: Vec<Vec<Vec<Vec<Vec<f64>>>>>,
}

/// Threshold solver for one future hand (`qG` + `qI`).
struct ThresholdSolver<'a> {
    n: usize,
    tables: &'a Tables,
    end: EndEquities,
    /// Ranking index up to which each seat pushes when folded to.
    push: Vec<i32>,
    /// `call[i][j - i - 1]`: seat `j` calling seat `i`'s push.
    call: Vec<Vec<i32>>,
    /// `over[i][j - i - 1][k - j - 1]`: seat `k` overcalling.
    over: Vec<Vec<Vec<i32>>>,
    // Smoothed versions of the thresholds; the integers above are their rounding.
    push_avg: Vec<f32>,
    call_avg: Vec<Vec<f32>>,
    over_avg: Vec<Vec<Vec<f32>>>,
    // Thresholds forced by a blind being all-in.
    push_fixed: Vec<bool>,
    call_fixed: Vec<Vec<bool>>,
    over_fixed: Vec<Vec<Vec<bool>>>,
    damping: f32,
    iteration: i32,
}

/// `Math.round(float)`: half up.
fn round_half_up(x: f32) -> i32 {
    let floor = x.floor();
    (if x - floor >= 0.5 { floor + 1.0 } else { floor }) as i32
}

impl<'a> ThresholdSolver<'a> {
    const PUSH_WINDOW: i32 = 14;
    const CALL_WINDOW: i32 = 8;
    const OVER_WINDOW: i32 = 3;

    fn new(setup: &HandSetup, end: EndEquities, tables: &'a Tables) -> Self {
        let n = setup.players();
        let mut push = vec![50; n];
        push[n - 1] = ALL;
        let call: Vec<Vec<i32>> = (0..n).map(|i| vec![20; n - i - 1]).collect();
        let over: Vec<Vec<Vec<i32>>> =
            (0..n).map(|i| (0..n - i - 1).map(|j| vec![5; n - i - 1 - j - 1]).collect()).collect();
        let mut s = ThresholdSolver {
            n,
            tables,
            end,
            push_avg: push.iter().map(|&x| x as f32).collect(),
            call_avg: call.iter().map(|r| r.iter().map(|&x| x as f32).collect()).collect(),
            over_avg: over.iter().map(|p| p.iter().map(|r| r.iter().map(|&x| x as f32).collect()).collect()).collect(),
            push_fixed: vec![false; n],
            call_fixed: call.iter().map(|r| vec![false; r.len()]).collect(),
            over_fixed: over.iter().map(|p| p.iter().map(|r| vec![false; r.len()]).collect()).collect(),
            push,
            call,
            over,
            damping: 1.0,
            iteration: 0,
        };

        // A blind that is all-in has no choice: it "calls" with everything,
        // and nobody else can be all-in against it and a third player.
        let state = BettingState::new(setup);
        let (sb, bb) = (n - 2, n - 1);
        let sb_all_in = state.stacks[sb] == 0;
        let bb_all_in = state.stacks[bb] == 0;
        if sb_all_in {
            for i in 0..sb {
                s.fix_call(i, sb, ALL);
                for j in i + 1..sb {
                    s.fix_over(i, j, sb, ALL);
                    for k in j + 1..sb {
                        s.fix_over(i, j, k, 0);
                    }
                }
            }
        }
        let covered = |seat: usize| state.bets[seat] + state.stacks[seat] <= state.bets[bb];
        for i in 0..bb {
            if !bb_all_in && !covered(i) {
                continue;
            }
            s.fix_call(i, bb, ALL);
            for j in i + 1..bb {
                if !bb_all_in && !covered(j) {
                    continue;
                }
                s.fix_over(i, j, bb, ALL);
                if bb_all_in {
                    for k in j + 1..bb {
                        s.fix_over(i, j, k, 0);
                    }
                }
            }
        }
        if sb_all_in && bb_all_in {
            for i in 0..sb.saturating_sub(1) {
                for j in i + 1..sb {
                    s.fix_call(i, j, 0);
                }
            }
        }
        s
    }

    fn fix_call(&mut self, i: usize, j: usize, value: i32) {
        self.call[i][j - i - 1] = value;
        self.call_avg[i][j - i - 1] = value as f32;
        self.call_fixed[i][j - i - 1] = true;
    }

    fn fix_over(&mut self, i: usize, j: usize, k: usize, value: i32) {
        self.over[i][j - i - 1][k - j - 1] = value;
        self.over_avg[i][j - i - 1][k - j - 1] = value as f32;
        self.over_fixed[i][j - i - 1][k - j - 1] = true;
    }

    /// Everyone folds to `seat`, who takes the pot (`qG.b(int,int)`).
    fn uncontested(&self, player: usize, seat: usize) -> f64 {
        self.end.one[seat][player][0]
    }

    fn two_way(&self, player: usize, i: usize, jj: usize) -> f64 {
        self.tables.pair.equity(self.push[i], self.call[i][jj], &self.end.two[i][jj][player])
    }

    fn three_way(&self, player: usize, i: usize, jj: usize, kk: usize) -> f64 {
        self.tables.triple.equity(self.push[i], self.call[i][jj], self.over[i][jj][kk], &self.end.three[i][jj][kk][player])
    }

    fn push_frequency(&self, seat: usize) -> f64 {
        self.tables.pair.cumulative[self.push[seat] as usize]
    }

    /// EV of `player` when the action is on `seat` with nobody in yet (`qG.a(int,int)`).
    fn value(&self, player: usize, mut seat: usize) -> f64 {
        loop {
            if seat >= self.n - 1 {
                return self.uncontested(player, self.n - 1);
            }
            let p = self.push_frequency(seat);
            if p > 0.0 {
                return self.after_push(player, seat, 0) * p + self.value(player, seat + 1) * (1.0 - p);
            }
            seat += 1;
        }
    }

    /// The same with the value of `seat` folding supplied (`qG.a(int,int,double)`).
    fn value_with_fold(&self, player: usize, seat: usize, folded: f64) -> f64 {
        if seat >= self.n - 1 {
            return self.uncontested(player, self.n - 1);
        }
        let p = self.push_frequency(seat);
        if p > 0.0 {
            self.after_push(player, seat, 0) * p + folded * (1.0 - p)
        } else {
            folded
        }
    }

    /// Probability that seat `j` calls the push of seat `i`.
    fn call_frequency(&self, i: usize, j: usize) -> f64 {
        self.tables.pair.frequency(self.push[i], self.call[i][j - i - 1]) / self.push_frequency(i)
    }

    /// EV after seat `i` pushed and the seats before `i + skip + 1` folded (`qG.a(int,int,int)`).
    fn after_push(&self, player: usize, i: usize, mut skip: usize) -> f64 {
        loop {
            let j = i + skip + 1;
            if j >= self.n {
                return self.uncontested(player, i);
            }
            let q = self.call_frequency(i, j);
            if q > 0.0 {
                return self.after_call(player, i, j, 0) * q + self.after_push(player, i, skip + 1) * (1.0 - q);
            }
            skip += 1;
        }
    }

    fn after_push_with_fold(&self, player: usize, i: usize, skip: usize, folded: f64) -> f64 {
        let j = i + skip + 1;
        if j >= self.n {
            return self.uncontested(player, i);
        }
        let q = self.call_frequency(i, j);
        if q > 0.0 {
            self.after_call(player, i, j, 0) * q + folded * (1.0 - q)
        } else {
            folded
        }
    }

    /// Probability that seat `k` overcalls after `i` pushed and `j` called.
    fn overcall_frequency(&self, i: usize, j: usize, k: usize) -> f64 {
        let jj = j - i - 1;
        let both = self.tables.pair.frequency(self.push[i], self.call[i][jj]);
        self.tables.triple.frequency(self.push[i], self.call[i][jj], self.over[i][jj][k - j - 1]) / both
    }

    /// EV after `i` pushed, `j` called and the seats before `j + skip + 1` folded (`qG.a(int,int,int,int)`).
    fn after_call(&self, player: usize, i: usize, j: usize, mut skip: usize) -> f64 {
        loop {
            let k = j + skip + 1;
            if k >= self.n {
                return self.two_way(player, i, j - i - 1);
            }
            let q = self.overcall_frequency(i, j, k);
            if q > 0.0 {
                return self.three_way(player, i, j - i - 1, k - j - 1) * q
                    + self.after_call(player, i, j, skip + 1) * (1.0 - q);
            }
            skip += 1;
        }
    }

    fn after_call_with_fold(&self, player: usize, i: usize, j: usize, skip: usize, folded: f64) -> f64 {
        let k = j + skip + 1;
        if k >= self.n {
            return self.two_way(player, i, j - i - 1);
        }
        let q = self.overcall_frequency(i, j, k);
        if q > 0.0 {
            self.three_way(player, i, j - i - 1, k - j - 1) * q + folded * (1.0 - q)
        } else {
            folded
        }
    }

    /// Tries thresholds around the current one and returns the best.
    /// `follow` lets the search range move along with the best found so far.
    fn search(
        &mut self,
        window: i32,
        follow: bool,
        get: impl Fn(&Self) -> i32,
        set: impl Fn(&mut Self, i32),
        evaluate: impl Fn(&Self) -> f64,
    ) -> i32 {
        let original = get(self);
        let mut best = original;
        let mut best_value = f32::from_bits(1) as f64; // Float.MIN_VALUE
        let anchor = |best: i32| if follow { best } else { original };
        let mut t = original;
        while t >= (anchor(best) - window).max(0) {
            set(self, t);
            let v = evaluate(self);
            if v > best_value {
                best_value = v;
                best = t;
            }
            t -= 1;
        }
        let mut t = original + 1;
        while t < (anchor(best) + window).min(169) {
            set(self, t);
            let v = evaluate(self);
            if v > best_value {
                best_value = v;
                best = t;
            }
            t += 1;
        }
        set(self, original);
        best
    }

    /// One round of best responses, each averaged into the running thresholds (`qI.a()`).
    fn iterate(&mut self) {
        self.damping = (self.damping as f64 + 0.11f32 as f64 * jmath::ln((self.iteration + 10) as f64)) as f32;
        let step = 1.0f32 / self.damping;
        let width = |minimum: i32, iteration: i32| (169 / (1 + iteration)).max(minimum);
        let n = self.n;

        for seat in 0..n - 1 {
            let target = if self.push_fixed[seat] {
                self.push[seat]
            } else {
                let folded = self.value(seat, seat + 1);
                let best = self.search(
                    width(Self::PUSH_WINDOW, self.iteration),
                    true,
                    |s| s.push[seat],
                    |s, t| s.push[seat] = t,
                    |s| s.value_with_fold(seat, seat, folded),
                );
                best.max(1)
            };
            self.push_avg[seat] = target as f32 * step + self.push_avg[seat] * (1.0 - step);
        }
        for i in 0..n {
            for jj in 0..self.call[i].len() {
                let j = i + 1 + jj;
                let target = if self.call_fixed[i][jj] {
                    self.call[i][jj]
                } else {
                    let folded = self.after_push(j, i, jj + 1);
                    self.search(
                        width(Self::CALL_WINDOW, self.iteration),
                        true,
                        |s| s.call[i][jj],
                        |s, t| s.call[i][jj] = t,
                        |s| s.after_push_with_fold(j, i, jj, folded),
                    )
                };
                self.call_avg[i][jj] = target as f32 * step + self.call_avg[i][jj] * (1.0 - step);
            }
        }
        for i in 0..n {
            for jj in 0..self.over[i].len() {
                for kk in 0..self.over[i][jj].len() {
                    let j = i + jj + 1;
                    let k = i + jj + kk + 2;
                    let target = if self.over_fixed[i][jj][kk] {
                        self.over[i][jj][kk]
                    } else {
                        let folded = self.after_call(k, i, j, kk + 1);
                        self.search(
                            width(Self::OVER_WINDOW, self.iteration),
                            false,
                            |s| s.over[i][jj][kk],
                            |s, t| s.over[i][jj][kk] = t,
                            |s| s.after_call_with_fold(k, i, j, kk, folded),
                        )
                    };
                    self.over_avg[i][jj][kk] = target as f32 * step + self.over_avg[i][jj][kk] * (1.0 - step);
                }
            }
        }

        for i in 0..n {
            self.push[i] = round_half_up(self.push_avg[i]);
            for jj in 0..self.call[i].len() {
                self.call[i][jj] = round_half_up(self.call_avg[i][jj]);
                for kk in 0..self.over[i][jj].len() {
                    self.over[i][jj][kk] = round_half_up(self.over_avg[i][jj][kk]);
                }
            }
        }
        self.iteration += 1;
    }
}

type CacheKey = (Vec<i64>, bool, Vec<u64>);

thread_local! {
    static STOP: std::cell::RefCell<Option<std::sync::Arc<std::sync::atomic::AtomicBool>>> = const { std::cell::RefCell::new(None) };
}

/// The error of a calculation that was stopped through [`set_stop`].
pub const STOPPED: &str = "the equity calculation was stopped";

thread_local! {
    /// Set on threads that already value many hands side by side ([`crate::nash::EndSet`]):
    /// the next hands are then simulated on the thread itself. Only where the work runs changes.
    static NESTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Says whether this thread is one of many valuing hands side by side; returns the setting before.
pub(crate) fn set_nested(nested: bool) -> bool {
    NESTED.with(|n| n.replace(nested))
}

/// Gives the calculators made on this thread from now on a flag that ends their work: once
/// it is set, valuing a future hand fails with [`STOPPED`] instead of simulating it. Returns
/// the flag installed before, to be put back afterwards. Deep simulations with many players
/// take long, and without this nothing could end one that is no longer wanted.
pub fn set_stop(flag: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
    STOP.with(|stop| stop.replace(flag))
}

/// Values hands by simulating the following ones (`kX`).
pub struct Calculator {
    payouts: Vec<f64>,
    /// Number of future hands to play out.
    depth: usize,
    /// Three-way pots are only followed up while the depth is below this.
    depth_3way: usize,
    next_level: Option<NextLevel>,
    /// Blinds, antes and rules of the hand being solved.
    template: HandSetup,
    /// Values of future hands by depth.
    cache: Vec<Mutex<HashMap<CacheKey, Vec<f64>>>>,
    /// Set from outside to end the calculation ([`set_stop`], else the flag of the thread's
    /// [`crate::interrupt`] watch), and the error it ends with.
    stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    stopped: &'static str,
}

impl Calculator {
    pub fn new(
        template: &HandSetup,
        payouts: Vec<f64>,
        depth: usize,
        depth_3way: usize,
        next_level: Option<NextLevel>,
    ) -> Result<Self, String> {
        tables()?;
        Ok(Calculator {
            payouts,
            depth,
            depth_3way,
            next_level,
            template: template.clone(),
            cache: (0..=depth).map(|_| Mutex::new(HashMap::new())).collect(),
            stop: STOP.with(|stop| stop.borrow().clone()).or_else(crate::interrupt::flag),
            stopped: if STOP.with(|stop| stop.borrow().is_some()) { STOPPED } else { crate::interrupt::STOPPED },
        })
    }

    fn setup_at(&self, depth: usize, stacks: &[i64], skip_sb: bool) -> HandSetup {
        let mut setup = self.template.clone();
        setup.stacks = stacks.to_vec();
        setup.skip_sb = skip_sb;
        if let Some(level) = self.next_level.as_ref().filter(|l| depth >= l.at_depth) {
            setup.big_blind = level.big_blind;
            setup.small_blind = level.small_blind;
            setup.ante = level.ante;
        }
        setup
    }

    /// Equity of each player once a hand at `depth` has ended in `end` (`kX.a(kG, lE, ld)`).
    pub fn end(&self, setup: &HandSetup, depth: usize, end: &EndState, bounty: Option<&Bounty>) -> Result<Vec<f64>, String> {
        // Split pots and, beyond `depth_3way`, three-way pots are not followed up.
        let simulate = depth < self.depth && !end.split && (depth < self.depth_3way || end.contestants < 3);
        settle_hand(&self.payouts, setup, end, bounty, &mut |next, bounty| {
            if simulate {
                self.value(&next.stacks, next.skip_sb, depth + 1, bounty)
            } else {
                Ok(icm_value(&self.payouts, &next.stacks, bounty))
            }
        })
    }

    /// Equities of every end state of a hand at `depth` in which one, two or three players are
    /// all-in (`qT`, and `DirectEndEquitySource` when nothing is simulated).
    fn end_equities(&self, setup: &HandSetup, depth: usize, bounty: Option<&Bounty>, parallel: bool) -> Result<EndEquities, String> {
        let n = setup.players();
        let equities = |players: &[usize]| -> Result<Vec<Vec<f64>>, String> {
            let states = end_states_of(&all_in_state(setup, players), None, &[]);
            let mut by_player = vec![vec![0.0; states.len()]; n];
            for (outcome, state) in states.iter().enumerate() {
                for (p, e) in self.end(setup, depth, state, bounty)?.into_iter().enumerate() {
                    by_player[p][outcome] = e;
                }
            }
            Ok(by_player)
        };
        // Every set of one, two or three players being all-in.
        let mut sets: Vec<Vec<usize>> = Vec::new();
        for i in 0..n {
            sets.push(vec![i]);
            for j in i + 1..n {
                sets.push(vec![i, j]);
                for k in j + 1..n {
                    sets.push(vec![i, j, k]);
                }
            }
        }
        // The hands right after the one being solved are worked on in
        // parallel; each result is a pure function of its inputs, so the
        // outcome does not depend on the number of threads.
        let parallel = parallel && !NESTED.with(|n| n.get());
        let threads = if parallel { crate::resources::threads().min(sets.len()) } else { 1 };
        let mut results: Vec<Option<Result<Vec<Vec<f64>>, String>>> = Vec::new();
        if threads <= 1 {
            results.extend(sets.iter().map(|set| Some(equities(set))));
        } else {
            let next = std::sync::atomic::AtomicUsize::new(0);
            let slots: Vec<Mutex<Option<Result<Vec<Vec<f64>>, String>>>> = sets.iter().map(|_| Mutex::new(None)).collect();
            std::thread::scope(|scope| {
                for _ in 0..threads {
                    scope.spawn(|| {
                        crate::resources::as_worker(|| loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(set) = sets.get(i) else { break };
                            *slots[i].lock().unwrap() = Some(equities(set));
                        })
                    });
                }
            });
            results.extend(slots.into_iter().map(|slot| slot.into_inner().unwrap()));
        }
        let mut end = EndEquities {
            one: Vec::new(),
            two: (0..n).map(|_| Vec::new()).collect(),
            three: (0..n).map(|i| (i + 1..n).map(|_| Vec::new()).collect()).collect(),
        };
        for (set, result) in sets.iter().zip(results) {
            let equity = result.expect("every set was computed")?;
            match set[..] {
                [_] => end.one.push(equity),
                [i, _] => end.two[i].push(equity),
                [i, j, _] => end.three[i][j - i - 1].push(equity),
                _ => unreachable!(),
            }
        }
        Ok(end)
    }

    /// Equity of each player before a hand at `depth` (`kX.a(kG, ld)`).
    pub fn value(&self, stacks: &[i64], skip_sb: bool, depth: usize, bounty: Option<&Bounty>) -> Result<Vec<f64>, String> {
        let n = stacks.len();
        if n <= 1 || depth > self.depth {
            return Ok(icm_value(&self.payouts, stacks, bounty));
        }
        let bounty_key = match bounty {
            None => Vec::new(),
            Some(Bounty::Knockout(amount)) => vec![amount.to_bits()],
            Some(Bounty::Progressive { bounties, factor }) => {
                bounties.iter().chain([factor]).map(|b| b.to_bits()).collect()
            }
        };
        let key = (stacks.to_vec(), skip_sb, bounty_key);
        if let Some(hit) = self.cache[depth].lock().unwrap().get(&key) {
            return Ok(hit.clone());
        }
        if self.stop.as_ref().is_some_and(|stop| stop.load(std::sync::atomic::Ordering::Relaxed)) {
            // Looked at on every thread: the hands after the first are valued in parallel, on
            // threads the watch of the calculation's own thread does not reach. Deep depths
            // (up to 20) can take long.
            return Err(self.stopped.to_string());
        }
        // A tree that is being built values its end nodes here, and can be given up.
        crate::interrupt::check()?;

        let setup = self.setup_at(depth, stacks, skip_sb);
        let end = self.end_equities(&setup, depth, bounty, depth == 1)?;
        let mut solver = ThresholdSolver::new(&setup, end, tables()?);
        for _ in 0..if depth <= 1 { 200 } else { 50 } {
            solver.iterate();
        }
        let mut values: Vec<f64> = (0..n).map(|p| solver.value(p, 0)).collect();
        let scale: f64 = values.iter().map(|v| v.abs()).sum();
        for (p, v) in values.iter_mut().enumerate() {
            if *v < 0.0 && *v >= -(scale * 1e-7).max(1e-10) {
                *v = 0.0;
            }
            if *v < 0.0 || v.is_nan() {
                return Err(format!("FGS produced an invalid equity for player {p}: {v}"));
            }
        }
        self.cache[depth].lock().unwrap().insert(key, values.clone());
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking_tables() {
        let Ok(t) = tables() else {
            eprintln!("3wh.dat not available; skipping");
            return;
        };
        // The whole ranking against itself is every deal.
        assert!((t.pair.frequency(ALL, ALL) - 1.0).abs() < 1e-9);
        assert!((t.triple.frequency(ALL, ALL, ALL) - 1.0).abs() < 1e-9);
        assert!((t.pair.cumulative[168] - 1.0).abs() < 1e-6);
        // Aces against any two win about 85%.
        let aces = t.pair.equity(0, ALL, &[0.5, 1.0, 0.0]);
        assert!((aces - 0.852).abs() < 0.002, "{aces}");
        assert!((t.pair.equity(ALL, 0, &[0.5, 0.0, 1.0]) - aces).abs() < 1e-12);
        // Symmetric ranges split three ways.
        let third = t.triple.equity(40, 40, 40, &[1.0 / 3.0, 0.5, 0.5, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!((third - 1.0 / 3.0).abs() < 1e-9, "{third}");
    }

    /// A stopped calculator gives up instead of simulating the next hands.
    #[test]
    fn a_stopped_calculation_ends() {
        if tables().is_err() {
            eprintln!("3wh.dat not available; skipping");
            return;
        }
        let setup = HandSetup::new(vec![150000, 150000, 150000], 10000, 5000, 0);
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let before = set_stop(Some(flag.clone()));
        let calculator = Calculator::new(&setup, vec![50.0, 30.0, 20.0], 2, 1, None).unwrap();
        set_stop(before);
        let value = calculator.value(&setup.stacks, false, 1, None).unwrap();
        assert!((value.iter().sum::<f64>() - 100.0).abs() < 1e-6, "{value:?}");
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
        // What is cached is still answered; anything new is refused.
        assert!(calculator.value(&setup.stacks, false, 1, None).is_ok());
        assert_eq!(calculator.value(&[140000, 160000, 150000], false, 1, None).unwrap_err(), STOPPED);
        // A calculator made without a flag is not affected.
        let free = Calculator::new(&setup, vec![50.0, 30.0, 20.0], 1, 1, None).unwrap();
        assert!(free.value(&[140000, 160000, 150000], false, 1, None).is_ok());
    }

    #[test]
    fn rounding() {
        assert_eq!(round_half_up(0.49999997), 0);
        assert_eq!(round_half_up(0.5), 1);
        assert_eq!(round_half_up(2.5), 3);
        assert_eq!(round_half_up(167.4), 167);
    }
}
