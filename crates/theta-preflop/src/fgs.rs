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
//! frequencies without card removal across them. So at most three players
//! are all-in in a future hand; when the blinds and the ante put more than
//! three all-in, one the ante put all-in is left out and loses it
//! ([`ThresholdSolver::never_fold_all_in`]). The value of a hand at
//! `depth` uses, for each of its end states, the value of the following hand
//! at `depth + 1`; at the last depth plain ICM takes over.
//!
//! The future hands of a depth can be solved on a GPU, as one batch ([`gpu`]).

use crate::betting::{all_in_state, end_states_of, BettingState, Compat, EndState, HandSetup};
use crate::hands::{class_index, class_weight, NUM_CLASSES};
use crate::nash::{add_bounty_pool, icm_value, settle_finish, settle_hand, settle_start, Bounty};
use crate::{jmath, preflop, preflop3};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub mod gpu;
pub mod known;
pub mod review;

const N: usize = NUM_CLASSES;
/// "Any two cards": the whole ranking.
const ALL: i32 = 168;
/// Entries of the cache of [`ThresholdSolver::after_call0`] per pair of seats and player.
const CALL_SLOTS: usize = 64;
/// Candidate thresholds a search of the fast order of work values together
/// ([`ThresholdSolver::search_blocked`]).
const BLOCK: usize = 4;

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

    fn build(compat: Compat) -> Self {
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
                let m = preflop::matchup(class, order[b], compat);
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
/// Kept in theta's table cache (`fgs3-hrc` / `fgs3-theta`, [`crate::native::mapped`]): mapped and
/// shared between processes.
struct TripleTable {
    data: crate::native::mapped::Doubles,
}

/// Version of [`TripleTable::build`]'s numbers: part of the cache key, raised when they change.
const TRIPLE_TABLE_VERSION: u32 = 1;

impl TripleTable {
    fn index(a: usize, b: usize, c: usize) -> usize {
        14 * (a * (a + 1) * (a + 2) / 6) + (b * (b + 1) / 2 + c) * 14
    }

    /// A three-dimensional running sum over the ranking, by inclusion and exclusion, of each of the
    /// 13 outcomes; then each row's total, outcome by outcome.
    ///
    /// Done in two steps so that the large three-way table is read only once per triple of
    /// ranks, in parallel: (1) every sorted triple's outcomes, in ranking order, are gathered into
    /// the table itself (one plane of triples per task); (2) the running sums go over every
    /// ordered triple and read those rows, renumbered for the seat order, then overwrite each row
    /// with its sum. A row is only read before it is overwritten: the row of the sorted triple
    /// `x >= y >= z` is read at the triples whose largest rank is `x`, which come at plane `x`
    /// with `(y, z)` (the write) or `(z, y)` (`z < y`, earlier), or at an earlier plane. The
    /// additions are those of a single pass over the classes, in the same order, so the numbers
    /// are the same to the last bit (`triple_table_matches_one_pass`).
    fn build(results: &preflop3::Table) -> Self {
        Self::build_on(results, crate::resources::threads_for(crate::tuning::Workload::Fgs))
    }

    fn build_on(results: &preflop3::Table, threads: usize) -> Self {
        let order = ranking();
        let mut data = vec![0.0f64; Self::index(N, 0, 0)];
        // (1) Plane `a`: the triples `a >= b >= c`, each the outcomes of `(order[a], order[b], order[c])`.
        {
            let mut planes: Vec<(usize, &mut [f64])> = Vec::with_capacity(N);
            let mut rest = &mut data[..];
            for a in 0..N {
                let (plane, tail) = rest.split_at_mut(Self::index(a + 1, 0, 0) - Self::index(a, 0, 0));
                planes.push((a, plane));
                rest = tail;
            }
            // Largest planes first, taken as threads come free.
            planes.reverse();
            let gather = |(a, plane): &mut (usize, &mut [f64])| {
                let a = *a;
                for b in 0..=a {
                    for c in 0..=b {
                        let r = results.results(order[a], order[b], order[c]);
                        let at = Self::index(a, b, c) - Self::index(a, 0, 0);
                        plane[at..at + 13].copy_from_slice(&r);
                    }
                }
            };
            let threads = threads.clamp(1, N);
            if threads == 1 {
                planes.iter_mut().for_each(gather);
            } else {
                let next = std::sync::atomic::AtomicUsize::new(0);
                let slots: Vec<Mutex<&mut (usize, &mut [f64])>> = planes.iter_mut().map(Mutex::new).collect();
                std::thread::scope(|scope| {
                    for _ in 0..threads {
                        scope.spawn(|| loop {
                            let Some(slot) = slots.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { break };
                            gather(&mut slot.lock().unwrap());
                        });
                    }
                });
            }
        }
        // (2) The running sums, in place.
        let mut current = vec![[0.0f64; 13]; N * N];
        let mut previous = vec![[0.0f64; 13]; N * N];
        for a in 0..N {
            std::mem::swap(&mut current, &mut previous);
            for b in 0..N {
                let mut run = [0.0f64; 13];
                for c in 0..N {
                    let ([x, y, z], perm) = preflop3::sorted_id(a, b, c);
                    let i = Self::index(x, y, z);
                    let map = &preflop3::PERMS[perm];
                    let row: &[f64; 14] = data[i..i + 14].try_into().unwrap();
                    let r: [f64; 13] = std::array::from_fn(|k| row[map[k]]);
                    for k in 0..13 {
                        if !r[k].is_nan() {
                            run[k] += r[k];
                        }
                    }
                    let mut cell = run;
                    if a > 0 {
                        let p = &previous[b * N + c];
                        for k in 0..13 {
                            cell[k] += p[k];
                        }
                    }
                    if b > 0 {
                        let q = &current[(b - 1) * N + c];
                        for k in 0..13 {
                            cell[k] += q[k];
                        }
                    }
                    if a > 0 && b > 0 {
                        let p = &previous[(b - 1) * N + c];
                        for k in 0..13 {
                            cell[k] -= p[k];
                        }
                    }
                    current[b * N + c] = cell;
                    if a >= b && b >= c {
                        data[i..i + 13].copy_from_slice(&cell);
                    }
                }
            }
        }
        for row in data.chunks_exact_mut(14) {
            let mut total = 0.0;
            for k in 0..13 {
                total += row[k];
            }
            row[13] = total;
        }
        TripleTable { data: crate::native::mapped::Doubles::heap(data) }
    }

    /// The table for the three-way table of mode `compat`: mapped from theta's table cache, built
    /// (and cached) on a miss.
    fn load(compat: Compat) -> Result<Self, String> {
        let hrc = compat.is_hrc();
        let source = preflop3::key(hrc)?;
        let key = crate::native::mapped::key(&[
            b"fgs3",
            &source.to_le_bytes(),
            include_str!("../data/necombined.range").as_bytes(),
            &TRIPLE_TABLE_VERSION.to_le_bytes(),
        ]);
        let name = if hrc { "fgs3-hrc" } else { "fgs3-theta" };
        let data = crate::native::mapped::cached(name, key, Self::index(N, 0, 0), || {
            let results = preflop3::table(compat)?;
            match TripleTable::build(results).data.into_heap() {
                Some(v) => Ok(v),
                None => Err("the range table was not built in the heap".into()),
            }
        })?;
        Ok(TripleTable { data })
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
    /// The mode they were built for (also the mode of the review's HRC slips, [`review`]).
    compat: Compat,
}

/// The tables of mode `compat` (built from that mode's two- and three-way tables).
fn tables(compat: Compat) -> Result<&'static Tables, String> {
    let slot = &TABLES[usize::from(compat.is_hrc())];
    if let Some(t) = slot.get() {
        return Ok(t);
    }
    // One thread loads them (a cache miss builds the range table); the others wait for it.
    let _one = TABLES_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = slot.get() {
        return Ok(t);
    }
    let triple = TripleTable::load(compat)?;
    Ok(slot.get_or_init(|| Tables { pair: PairTable::build(compat), triple, compat }))
}

/// Fixed mode's tables, then HRC mode's.
static TABLES: [OnceLock<Tables>; 2] = [OnceLock::new(), OnceLock::new()];
static TABLES_INIT: Mutex<()> = Mutex::new(());

/// Bytes of the tables of results between top ranges that Future Game
/// Simulation works with (of both modes), 0 while they are not made. `load` makes those of that
/// mode, as creating a [`Calculator`] does.
pub fn tables_bytes(load: Option<Compat>) -> Result<usize, String> {
    if let Some(compat) = load {
        tables(compat)?;
    }
    let double = std::mem::size_of::<f64>();
    Ok(TABLES
        .iter()
        .filter_map(OnceLock::get)
        .map(|t| (t.pair.data.capacity() + t.pair.cumulative.capacity()) * double + t.triple.data.heap_bytes() + t.triple.data.mapped_bytes())
        .sum())
}

/// Bytes of FGS's range table mapped from theta's table cache (shared with other processes), 0
/// when it is in the heap or not made.
pub fn mapped_bytes() -> usize {
    TABLES.iter().filter_map(OnceLock::get).map(|t| t.triple.data.mapped_bytes()).sum()
}

/// Equities of the end states of a hand in which up to three players are
/// all-in (`qS`): for each set of players, `[player][outcome]`.
///
/// One flat array: each set is a block of `players x outcomes` numbers, player by player, so the
/// solver reads one player's outcomes of a set as one short run of memory.
struct EndEquities {
    n: usize,
    data: Vec<f64>,
    /// `(offset, outcomes)` of the block of each set: `one[i]` (only seat `i` is in),
    /// `two[i * n + j - i - 1]`, `three[(i * n + j - i - 1) * n + k - j - 1]`.
    one: Vec<(usize, usize)>,
    two: Vec<(usize, usize)>,
    three: Vec<(usize, usize)>,
}

/// The equities of one set of all-in players: `player(p)[outcome]`.
#[derive(Clone, Copy)]
struct EndBlock<'a> {
    data: &'a [f64],
    outcomes: usize,
}

impl<'a> EndBlock<'a> {
    #[inline]
    fn player(&self, p: usize) -> &'a [f64] {
        &self.data[p * self.outcomes..(p + 1) * self.outcomes]
    }
}

impl EndEquities {
    fn new(n: usize) -> Self {
        let none = (usize::MAX, 0);
        EndEquities { n, data: Vec::new(), one: vec![none; n], two: vec![none; n * n], three: vec![none; n * n * n] }
    }

    /// A zeroed block for the set of all-in players `set` (seats in increasing order) with
    /// `outcomes` end states, to be filled at `[player * outcomes + outcome]`.
    fn add(&mut self, set: &[usize], outcomes: usize) -> &mut [f64] {
        let n = self.n;
        let at = self.data.len();
        let slot = match *set {
            [i] => &mut self.one[i],
            [i, j] => &mut self.two[i * n + j - i - 1],
            [i, j, k] => &mut self.three[(i * n + j - i - 1) * n + k - j - 1],
            _ => unreachable!(),
        };
        *slot = (at, outcomes);
        self.data.resize(at + n * outcomes, 0.0);
        &mut self.data[at..]
    }

    #[inline]
    fn block(&self, (at, outcomes): (usize, usize)) -> EndBlock<'_> {
        EndBlock { data: &self.data[at..at + self.n * outcomes], outcomes }
    }

    fn one(&self, i: usize) -> EndBlock<'_> {
        self.block(self.one[i])
    }

    fn two(&self, i: usize, jj: usize) -> EndBlock<'_> {
        self.block(self.two[i * self.n + jj])
    }

    fn three(&self, i: usize, jj: usize, kk: usize) -> EndBlock<'_> {
        self.block(self.three[(i * self.n + jj) * self.n + kk])
    }

    /// `player`'s equities of the first `len` outcomes of a set's block (the solver's hot path).
    #[inline]
    fn outcomes_of(&self, (at, outcomes): (usize, usize), player: usize, len: usize) -> &[f64] {
        &self.data[at + player * outcomes..][..len]
    }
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
    /// Remembered values of `after_push(player, i, 0)` (`(i * n + player) * 169 + push[i]`), each
    /// tagged with `row_version[i] + 1` when it was computed (0: none). Off (empty) for HRC's own
    /// order of work (`THETA_FGS=classic`, hand reviews); the values are the same either way.
    push_memo: Vec<std::cell::Cell<(u64, f64)>>,
    /// Bumped whenever a call or overcall threshold of row `i` (a push by seat `i`) changes.
    row_version: Vec<u32>,
    /// Remembered values of `after_call(player, i, j, 0)` ([`Self::after_call0`]).
    call_memo: Vec<std::cell::Cell<(u64, f64)>>,
    /// Bumped whenever an overcall threshold after the push of `i` and the call of `j` changes
    /// (`i * n + j`).
    over_version: Vec<u32>,
    /// The fast order of work ([`Self::with_memo`]).
    fast: bool,
    /// In the fast order of work, `call` and `over` again as flat arrays (`call_flat[i * n + jj]`,
    /// `over_flat[(i * n + jj) * n + kk]`), kept equal to them: one load instead of two or three
    /// dependent ones on the solver's hot path.
    call_flat: Vec<i32>,
    over_flat: Vec<i32>,
    /// This solver's number among those that used the thread's memo arrays (in the high bits of
    /// every memo tag, [`MemoPool`]): entries of earlier solvers never match.
    memo_generation: u64,
}

/// The memo arrays of the last solver of this thread, reused by the next one: they are large
/// (about 0.3 MB with six players, 1 MB with nine) and a deep simulation solves tens of
/// thousands of hands, so clearing new ones for each was a cost of its own. A solver's tags carry
/// its generation, so what an earlier solver left behind is never taken for its own.
#[derive(Default)]
struct MemoPool {
    push: Vec<std::cell::Cell<(u64, f64)>>,
    call: Vec<std::cell::Cell<(u64, f64)>>,
    generation: u64,
}

/// Generations live in the tags' bits from 40 up.
const GENERATION_SHIFT: u32 = 40;

thread_local! {
    static MEMO_POOL: std::cell::RefCell<MemoPool> = std::cell::RefCell::new(MemoPool::default());
}

impl Drop for ThresholdSolver<'_> {
    fn drop(&mut self) {
        if self.fast {
            let (push, call) = (std::mem::take(&mut self.push_memo), std::mem::take(&mut self.call_memo));
            MEMO_POOL.with(|pool| {
                let mut pool = pool.borrow_mut();
                if push.len() >= pool.push.len() && call.len() >= pool.call.len() {
                    pool.push = push;
                    pool.call = call;
                }
            });
        }
    }
}

/// `sum over m of row[PERMS[perm][m]] * e[m]`, added up in the order of `m` (the three-way
/// equity's numerator, [`TripleTable::equity`]). One copy per renumbering, so the offsets are
/// constants and no bounds are checked inside: the same operations in the same order.
#[inline(always)]
fn three_way_sum(row: &[f64; 14], perm: usize, e: &[f64; 13]) -> f64 {
    #[inline(always)]
    fn sum<const P: usize>(row: &[f64; 14], e: &[f64; 13]) -> f64 {
        let map = &preflop3::PERMS[P];
        let mut sum = 0.0;
        for m in 0..13 {
            sum += row[map[m]] * e[m];
        }
        sum
    }
    match perm {
        0 => sum::<0>(row, e),
        1 => sum::<1>(row, e),
        2 => sum::<2>(row, e),
        3 => sum::<3>(row, e),
        4 => sum::<4>(row, e),
        _ => sum::<5>(row, e),
    }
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
            push_memo: Vec::new(),
            row_version: vec![0; n],
            call_memo: Vec::new(),
            over_version: vec![0; n * n],
            fast: false,
            call_flat: Vec::new(),
            over_flat: Vec::new(),
            memo_generation: 0,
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
        if !setup.compat.is_hrc() {
            s.never_fold_all_in(&state);
        }
        s
    }

    /// A player whose whole stack went into the ante or a blind has no choice left: he is in with every hand. HRC
    /// (above) says so for an all-in blind facing a push; an all-in small blind who is first in and players the ante
    /// put all-in have a searched threshold there, which finds "everything" only as closely as the search does, and not
    /// at all where folding costs nothing (HRC mode keeps that; docs/reference/hrc-differences.md).
    ///
    /// At most three players are in a pot here. The all-in blinds keep their places (as above); a player the ante put
    /// all-in takes one that is left when it is his turn. With none left, the fourth all-in player is left out and
    /// loses his ante.
    fn never_fold_all_in(&mut self, state: &BettingState) {
        let (sb, bb) = (self.n - 2, self.n - 1);
        let all_in = |seat: usize| state.stacks[seat] == 0;
        let blinds = usize::from(all_in(sb)) + usize::from(all_in(bb));
        for x in (0..bb).filter(|&x| all_in(x)) {
            self.push[x] = ALL;
            self.push_avg[x] = ALL as f32;
            self.push_fixed[x] = true;
            for i in 0..if x == sb { 0 } else { x } {
                if blinds < 2 {
                    self.fix_call(i, x, ALL);
                }
                if blinds == 0 {
                    for j in i + 1..x {
                        self.fix_over(i, j, x, ALL);
                    }
                }
            }
        }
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
        self.end.one(seat).player(player)[0]
    }

    fn two_way(&self, player: usize, i: usize, jj: usize) -> f64 {
        self.tables.pair.equity(self.push[i], self.call[i][jj], self.end.two(i, jj).player(player))
    }

    fn three_way(&self, player: usize, i: usize, jj: usize, kk: usize) -> f64 {
        self.tables.triple.equity(self.push[i], self.call[i][jj], self.over[i][jj][kk], self.end.three(i, jj, kk).player(player))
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
                return self.after_push0(player, seat) * p + self.value(player, seat + 1) * (1.0 - p);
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
            self.after_push0(player, seat) * p + folded * (1.0 - p)
        } else {
            folded
        }
    }

    /// The faster order of work of the default mode ([`FgsMode::Batched`]), with the same results
    /// to the last bit: values of the action after a push or a call are remembered while the
    /// thresholds they depend on stay the same (`push_memo`, `call_memo`), the chains of
    /// "this player calls with probability q, else the next one" are walked from their end in a
    /// loop instead of a recursion (the same operations on the same numbers).
    fn with_memo(mut self) -> Self {
        let n = self.n;
        let empty = std::cell::Cell::new((0, 0.0));
        MEMO_POOL.with(|pool| {
            let mut pool = pool.borrow_mut();
            pool.generation += 1;
            let (mut push, mut call) = (std::mem::take(&mut pool.push), std::mem::take(&mut pool.call));
            if pool.generation >= 1 << (64 - GENERATION_SHIFT) {
                // Wrapped around: forget everything.
                push.clear();
                call.clear();
                pool.generation = 1;
            }
            if push.len() < n * n * 169 {
                push.resize(n * n * 169, empty.clone());
            }
            if call.len() < n * n * n * CALL_SLOTS {
                call.resize(n * n * n * CALL_SLOTS, empty.clone());
            }
            self.push_memo = push;
            self.call_memo = call;
            self.memo_generation = pool.generation << GENERATION_SHIFT;
        });
        self.call_flat = vec![0; n * n];
        self.over_flat = vec![0; n * n * n];
        for i in 0..n {
            for (jj, &c) in self.call[i].iter().enumerate() {
                self.call_flat[i * n + jj] = c;
                for (kk, &o) in self.over[i][jj].iter().enumerate() {
                    self.over_flat[(i * n + jj) * n + kk] = o;
                }
            }
        }
        self.fast = true;
        self
    }

    fn set_call(&mut self, i: usize, jj: usize, value: i32) {
        self.call[i][jj] = value;
        if self.fast {
            self.call_flat[i * self.n + jj] = value;
        }
    }

    fn set_over(&mut self, i: usize, jj: usize, kk: usize, value: i32) {
        self.over[i][jj][kk] = value;
        if self.fast {
            self.over_flat[(i * self.n + jj) * self.n + kk] = value;
        }
    }

    /// [`Self::after_call`] in the fast order of work: from the last possible overcaller back.
    fn fast_after_call(&self, player: usize, i: usize, j: usize, skip: usize) -> f64 {
        let n = self.n;
        let jj = j - i - 1;
        let (push, call) = (self.push[i], self.call_flat[i * n + jj]);
        let pair = &self.tables.pair;
        // `two_way`.
        let (a, b) = (push as usize, call as usize);
        let (row, map) = if a < b { (PairTable::index(b, a), [0, 2, 1]) } else { (PairTable::index(a, b), [0, 1, 2]) };
        let e = self.end.outcomes_of(self.end.two[i * n + jj], player, 3);
        let mut sum = 0.0;
        for k in 0..3 {
            sum += pair.data[row + map[k]] * e[k];
        }
        let mut acc = sum / pair.data[row + 3];
        let both = pair.data[row + 3];
        let triple = &self.tables.triple.data;
        let over = &self.over_flat[(i * n + jj) * n..][..n];
        let ends = &self.end.three[(i * n + jj) * n..][..n];
        for k in (j + skip + 1..n).rev() {
            let kk = k - j - 1;
            let ([x, y, z], perm) = preflop3::sorted_id(a, b, over[kk] as usize);
            let row: &[f64; 14] = triple[TripleTable::index(x, y, z)..][..14].try_into().unwrap();
            let total = row[13];
            // `overcall_frequency`.
            let q = total / both;
            if q > 0.0 {
                // `three_way`.
                let e = self.end.outcomes_of(ends[kk], player, 13).try_into().unwrap();
                acc = three_way_sum(row, perm, e) / total * q + acc * (1.0 - q);
            }
        }
        acc
    }

    /// [`Self::after_call_with_fold`] in the fast order of work, for `k < n`.
    fn fast_overcall(&self, player: usize, i: usize, j: usize, k: usize, folded: f64) -> f64 {
        let n = self.n;
        let (jj, kk) = (j - i - 1, k - j - 1);
        let (a, b) = (self.push[i] as usize, self.call_flat[i * n + jj] as usize);
        let both = self.tables.pair.data[if a < b { PairTable::index(b, a) } else { PairTable::index(a, b) } + 3];
        let triple = &self.tables.triple.data;
        let ([x, y, z], perm) = preflop3::sorted_id(a, b, self.over_flat[(i * n + jj) * n + kk] as usize);
        let row: &[f64; 14] = triple[TripleTable::index(x, y, z)..][..14].try_into().unwrap();
        let total = row[13];
        let q = total / both;
        if q > 0.0 {
            let e = self.end.outcomes_of(self.end.three[(i * n + jj) * n + kk], player, 13).try_into().unwrap();
            three_way_sum(row, perm, e) / total * q + folded * (1.0 - q)
        } else {
            folded
        }
    }

    /// [`Self::after_push`] in the fast order of work: from the last possible caller back.
    fn fast_after_push(&self, player: usize, i: usize, skip: usize) -> f64 {
        let mut acc = self.uncontested(player, i);
        let push = self.push[i];
        let pushed = self.push_frequency(i);
        let calls = &self.call_flat[i * self.n..][..self.n];
        for j in (i + skip + 1..self.n).rev() {
            // `call_frequency`.
            let q = self.tables.pair.frequency(push, calls[j - i - 1]) / pushed;
            if q > 0.0 {
                acc = self.after_call0(player, i, j) * q + acc * (1.0 - q);
            }
        }
        acc
    }

    /// `after_call(player, i, j, 0)`: the value for `player` once `j` called the push of `i`,
    /// remembered while `push[i]`, `call[i][j - i - 1]` and the overcall thresholds after `i` and
    /// `j` stay the same; it depends on nothing else. A small cache per pair of seats and player,
    /// indexed by the two thresholds (a newer value replaces an older one in its slot).
    #[inline]
    fn after_call0(&self, player: usize, i: usize, j: usize) -> f64 {
        if self.call_memo.is_empty() {
            return self.after_call(player, i, j, 0);
        }
        let (slot, tag) = self.call_slot(player, i, j, self.push[i] as usize, self.call_flat[i * self.n + j - i - 1] as usize);
        let (have, value) = self.call_memo[slot].get();
        if have == tag {
            return value;
        }
        let value = self.fast_after_call(player, i, j, 0);
        self.call_memo[slot].set((tag, value));
        value
    }

    /// `after_push(player, i, 0)`, remembered while the thresholds of row `i` stay the same. It
    /// depends on nothing else: `push[i]` (part of the index), `call[i]`, `over[i]`, the equities
    /// of the end states and the tables. Never called while a threshold of row `i` other than
    /// `push[i]` is moved by a search (the searches of calls and overcalls go through
    /// `after_push` with `skip > 0` and `after_call`).
    #[inline]
    fn after_push0(&self, player: usize, i: usize) -> f64 {
        if self.push_memo.is_empty() {
            return self.after_push(player, i, 0);
        }
        let slot = (i * self.n + player) * 169 + self.push[i] as usize;
        let tag = self.memo_generation | (self.row_version[i] as u64 + 1);
        let (have, value) = self.push_memo[slot].get();
        if have == tag {
            return value;
        }
        let value = self.after_push(player, i, 0);
        self.push_memo[slot].set((tag, value));
        value
    }

    /// Probability that seat `j` calls the push of seat `i`.
    fn call_frequency(&self, i: usize, j: usize) -> f64 {
        self.tables.pair.frequency(self.push[i], self.call[i][j - i - 1]) / self.push_frequency(i)
    }

    /// EV after seat `i` pushed and the seats before `i + skip + 1` folded (`qG.a(int,int,int)`).
    fn after_push(&self, player: usize, i: usize, mut skip: usize) -> f64 {
        if self.fast {
            return self.fast_after_push(player, i, skip);
        }
        loop {
            let j = i + skip + 1;
            if j >= self.n {
                return self.uncontested(player, i);
            }
            let q = self.call_frequency(i, j);
            if q > 0.0 {
                return self.after_call0(player, i, j) * q + self.after_push(player, i, skip + 1) * (1.0 - q);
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
            self.after_call0(player, i, j) * q + folded * (1.0 - q)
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
        if self.fast {
            return self.fast_after_call(player, i, j, skip);
        }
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
        if self.fast {
            return self.fast_overcall(player, i, j, k, folded);
        }
        let q = self.overcall_frequency(i, j, k);
        if q > 0.0 {
            self.three_way(player, i, j - i - 1, k - j - 1) * q + folded * (1.0 - q)
        } else {
            folded
        }
    }

    /// Slot and tag of `after_call(player, i, j, 0)` in [`Self::call_memo`] for the push and call
    /// thresholds `push` and `call` (the overcall thresholds are those in force).
    #[inline(always)]
    fn call_slot(&self, player: usize, i: usize, j: usize, push: usize, call: usize) -> (usize, u64) {
        let pair = i * self.n + j;
        let (push, call) = (push as u64, call as u64);
        let slot = (pair * self.n + player) * CALL_SLOTS + ((push * 7 + call) as usize & (CALL_SLOTS - 1));
        // `over_version` counts changes, at most one per iteration: far below 2^24.
        let tag = self.memo_generation | (((self.over_version[pair] as u64) << 16 | push << 8 | call) + 1);
        (slot, tag)
    }

    /// [`Self::fast_after_call`] with `skip` 0 for up to [`BLOCK`] pairs of push and call
    /// thresholds (`push[l]`, `call[l]`) at once, into `out[l]`. Each lane does exactly the
    /// operations of `fast_after_call` on its thresholds, in the same order, so each value has
    /// the same bits; the lanes are only laid side by side, so that their chains of dependent
    /// additions overlap (one alone is latency-bound). A lane's three-way sum is also worked out
    /// when its overcall frequency is 0 and then not used.
    fn fast_after_call_block(&self, player: usize, i: usize, j: usize, push: &[usize], call: &[usize], out: &mut [f64]) {
        let m = push.len();
        debug_assert!(m <= BLOCK && call.len() == m && out.len() == m);
        let n = self.n;
        let jj = j - i - 1;
        let pair = &self.tables.pair;
        let e2 = self.end.outcomes_of(self.end.two[i * n + jj], player, 3);
        let (mut acc, mut both) = ([0.0f64; BLOCK], [0.0f64; BLOCK]);
        for l in 0..m {
            let (a, b) = (push[l], call[l]);
            let (row, map) = if a < b { (PairTable::index(b, a), [0, 2, 1]) } else { (PairTable::index(a, b), [0, 1, 2]) };
            let mut sum = 0.0;
            for k in 0..3 {
                sum += pair.data[row + map[k]] * e2[k];
            }
            acc[l] = sum / pair.data[row + 3];
            both[l] = pair.data[row + 3];
        }
        let triple = &self.tables.triple.data;
        let over = &self.over_flat[(i * n + jj) * n..][..n];
        let ends = &self.end.three[(i * n + jj) * n..][..n];
        for k in (j + 1..n).rev() {
            let kk = k - j - 1;
            let e: &[f64; 13] = self.end.outcomes_of(ends[kk], player, 13).try_into().unwrap();
            let c = over[kk] as usize;
            let (mut sums, mut totals) = ([0.0f64; BLOCK], [0.0f64; BLOCK]);
            for l in 0..m {
                let ([x, y, z], perm) = preflop3::sorted_id(push[l], call[l], c);
                let row: &[f64; 14] = triple[TripleTable::index(x, y, z)..][..14].try_into().unwrap();
                totals[l] = row[13];
                sums[l] = three_way_sum(row, perm, e);
            }
            for l in 0..m {
                let q = totals[l] / both[l];
                if q > 0.0 {
                    acc[l] = sums[l] / totals[l] * q + acc[l] * (1.0 - q);
                }
            }
        }
        out.copy_from_slice(&acc[..m]);
    }

    /// `after_call0(player, i, j)` with the push threshold of `i` at `push[l]` and the call
    /// threshold of `j` at `call[l]`, for each lane `l`: remembered values where there are, the
    /// others worked out together ([`Self::fast_after_call_block`]) and remembered.
    fn after_call0_block(&self, player: usize, i: usize, j: usize, push: &[usize], call: &[usize], out: &mut [f64]) {
        let m = push.len();
        let (mut miss, mut mp, mut mc, mut slots) = ([0usize; BLOCK], [0usize; BLOCK], [0usize; BLOCK], [(0usize, 0u64); BLOCK]);
        let mut misses = 0;
        for l in 0..m {
            let (slot, tag) = self.call_slot(player, i, j, push[l], call[l]);
            let (have, value) = self.call_memo[slot].get();
            if have == tag {
                out[l] = value;
            } else {
                miss[misses] = l;
                mp[misses] = push[l];
                mc[misses] = call[l];
                slots[misses] = (slot, tag);
                misses += 1;
            }
        }
        if misses == 0 {
            return;
        }
        let mut values = [0.0f64; BLOCK];
        self.fast_after_call_block(player, i, j, &mp[..misses], &mc[..misses], &mut values[..misses]);
        for x in 0..misses {
            out[miss[x]] = values[x];
            let (slot, tag) = slots[x];
            self.call_memo[slot].set((tag, values[x]));
        }
    }

    /// The push search's values in the fast order of work: `value_with_fold(seat, seat, folded)`
    /// with `push[seat]` at `ts[l]`, for each lane (the same bits as one at a time).
    fn push_values(&self, seat: usize, folded: f64, ts: &[i32], out: &mut [f64]) {
        let (n, m) = (self.n, ts.len());
        let pair = &self.tables.pair;
        debug_assert!(seat < n - 1);
        // `after_push0(seat, seat)` of each lane whose push frequency is positive.
        let mut after = [0.0f64; BLOCK];
        let (mut todo, mut todo_count) = ([0usize; BLOCK], 0);
        let tag = self.memo_generation | (self.row_version[seat] as u64 + 1);
        for l in 0..m {
            if pair.cumulative[ts[l] as usize] > 0.0 {
                let slot = (seat * n + seat) * 169 + ts[l] as usize;
                let (have, value) = self.push_memo[slot].get();
                if have == tag {
                    after[l] = value;
                } else {
                    todo[todo_count] = l;
                    todo_count += 1;
                }
            }
        }
        if todo_count > 0 {
            // `fast_after_push(seat, seat, 0)` for the lanes not remembered, side by side.
            let start = self.uncontested(seat, seat);
            let (mut acc, mut pushed, mut push) = ([start; BLOCK], [0.0f64; BLOCK], [0usize; BLOCK]);
            for x in 0..todo_count {
                push[x] = ts[todo[x]] as usize;
                pushed[x] = pair.cumulative[push[x]];
            }
            let calls = &self.call_flat[seat * n..][..n];
            for j in (seat + 1..n).rev() {
                let call = calls[j - seat - 1];
                let (mut q, mut lanes, mut lp, mut lc, mut count) = ([0.0f64; BLOCK], [0usize; BLOCK], [0usize; BLOCK], [0usize; BLOCK], 0);
                for x in 0..todo_count {
                    q[x] = pair.frequency(push[x] as i32, call) / pushed[x];
                    if q[x] > 0.0 {
                        lanes[count] = x;
                        lp[count] = push[x];
                        lc[count] = call as usize;
                        count += 1;
                    }
                }
                if count == 0 {
                    continue;
                }
                let mut values = [0.0f64; BLOCK];
                self.after_call0_block(seat, seat, j, &lp[..count], &lc[..count], &mut values[..count]);
                for y in 0..count {
                    let x = lanes[y];
                    acc[x] = values[y] * q[x] + acc[x] * (1.0 - q[x]);
                }
            }
            for x in 0..todo_count {
                let l = todo[x];
                after[l] = acc[x];
                let slot = (seat * n + seat) * 169 + push[x];
                self.push_memo[slot].set((tag, acc[x]));
            }
        }
        for l in 0..m {
            let p = pair.cumulative[ts[l] as usize];
            out[l] = if p > 0.0 { after[l] * p + folded * (1.0 - p) } else { folded };
        }
    }

    /// The call search's values in the fast order of work: `after_push_with_fold(j, i, jj,
    /// folded)` with `call[i][jj]` at `ts[l]`, for each lane (the same bits as one at a time).
    fn call_values(&self, i: usize, jj: usize, folded: f64, ts: &[i32], out: &mut [f64]) {
        let j = i + jj + 1;
        debug_assert!(j < self.n);
        let pair = &self.tables.pair;
        let push = self.push[i];
        let pushed = self.push_frequency(i);
        let (mut q, mut lanes, mut lp, mut lc, mut count) = ([0.0f64; BLOCK], [0usize; BLOCK], [0usize; BLOCK], [0usize; BLOCK], 0);
        for l in 0..ts.len() {
            q[l] = pair.frequency(push, ts[l]) / pushed;
            if q[l] > 0.0 {
                lanes[count] = l;
                lp[count] = push as usize;
                lc[count] = ts[l] as usize;
                count += 1;
            } else {
                out[l] = folded;
            }
        }
        let mut values = [0.0f64; BLOCK];
        self.after_call0_block(j, i, j, &lp[..count], &lc[..count], &mut values[..count]);
        for y in 0..count {
            let l = lanes[y];
            out[l] = values[y] * q[l] + folded * (1.0 - q[l]);
        }
    }

    /// The overcall search's values in the fast order of work: `after_call_with_fold(k, i, j,
    /// kk, folded)` (seat `k = j + kk + 1` overcalling) with the overcall threshold at `ts[l]`,
    /// for each lane: [`Self::fast_overcall`]'s operations, lane by lane, side by side.
    fn over_values(&self, i: usize, jj: usize, kk: usize, folded: f64, ts: &[i32], out: &mut [f64]) {
        let n = self.n;
        let j = i + jj + 1;
        let k = j + kk + 1;
        debug_assert!(k < n);
        let (a, b) = (self.push[i] as usize, self.call_flat[i * n + jj] as usize);
        let both = self.tables.pair.data[if a < b { PairTable::index(b, a) } else { PairTable::index(a, b) } + 3];
        let triple = &self.tables.triple.data;
        let e: &[f64; 13] = self.end.outcomes_of(self.end.three[(i * n + jj) * n + kk], k, 13).try_into().unwrap();
        let (mut sums, mut totals) = ([0.0f64; BLOCK], [0.0f64; BLOCK]);
        for l in 0..ts.len() {
            let ([x, y, z], perm) = preflop3::sorted_id(a, b, ts[l] as usize);
            let row: &[f64; 14] = triple[TripleTable::index(x, y, z)..][..14].try_into().unwrap();
            totals[l] = row[13];
            sums[l] = three_way_sum(row, perm, e);
        }
        for l in 0..ts.len() {
            let q = totals[l] / both;
            out[l] = if q > 0.0 { sums[l] / totals[l] * q + folded * (1.0 - q) } else { folded };
        }
    }

    /// [`Self::search`] with the candidates valued [`BLOCK`] at a time by `block` (which must give
    /// for each candidate what `set` then `evaluate` would): the same candidates in the same
    /// order, the same comparisons, so the same threshold. The bounds of the search only widen
    /// as it goes (the best so far moves outwards with `follow`), so every candidate of a block
    /// is one the one-at-a-time search tries too.
    fn search_blocked(
        &mut self,
        window: i32,
        follow: bool,
        get: impl Fn(&Self) -> i32,
        set: impl Fn(&mut Self, i32),
        block: impl Fn(&Self, &[i32], &mut [f64]),
    ) -> i32 {
        let original = get(self);
        let mut best = original;
        let mut best_value = f32::from_bits(1) as f64; // Float.MIN_VALUE
        let anchor = |best: i32| if follow { best } else { original };
        let (mut ts, mut vs) = ([0i32; BLOCK], [0.0f64; BLOCK]);
        let mut t = original;
        loop {
            let low = (anchor(best) - window).max(0);
            if t < low {
                break;
            }
            let m = ((t - low + 1) as usize).min(BLOCK);
            for (l, slot) in ts[..m].iter_mut().enumerate() {
                *slot = t - l as i32;
            }
            block(self, &ts[..m], &mut vs[..m]);
            for l in 0..m {
                if vs[l] > best_value {
                    best_value = vs[l];
                    best = ts[l];
                }
            }
            t -= m as i32;
        }
        let mut t = original + 1;
        loop {
            let high = (anchor(best) + window).min(169);
            if t >= high {
                break;
            }
            let m = ((high - t) as usize).min(BLOCK);
            for (l, slot) in ts[..m].iter_mut().enumerate() {
                *slot = t + l as i32;
            }
            block(self, &ts[..m], &mut vs[..m]);
            for l in 0..m {
                if vs[l] > best_value {
                    best_value = vs[l];
                    best = ts[l];
                }
            }
            t += m as i32;
        }
        set(self, original);
        best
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
                let window = width(Self::PUSH_WINDOW, self.iteration);
                let best = if self.fast {
                    self.search_blocked(window, true, |s| s.push[seat], |s, t| s.push[seat] = t, |s, ts, out| {
                        s.push_values(seat, folded, ts, out)
                    })
                } else {
                    self.search(window, true, |s| s.push[seat], |s, t| s.push[seat] = t, |s| s.value_with_fold(seat, seat, folded))
                };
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
                    let window = width(Self::CALL_WINDOW, self.iteration);
                    if self.fast {
                        self.search_blocked(window, true, |s| s.call[i][jj], |s, t| s.set_call(i, jj, t), |s, ts, out| {
                            s.call_values(i, jj, folded, ts, out)
                        })
                    } else {
                        self.search(window, true, |s| s.call[i][jj], |s, t| s.set_call(i, jj, t), |s| {
                            s.after_push_with_fold(j, i, jj, folded)
                        })
                    }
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
                        let window = width(Self::OVER_WINDOW, self.iteration);
                        if self.fast {
                            self.search_blocked(window, false, |s| s.over[i][jj][kk], |s, t| s.set_over(i, jj, kk, t), |s, ts, out| {
                                s.over_values(i, jj, kk, folded, ts, out)
                            })
                        } else {
                            self.search(window, false, |s| s.over[i][jj][kk], |s, t| s.set_over(i, jj, kk, t), |s| {
                                s.after_call_with_fold(k, i, j, kk, folded)
                            })
                        }
                    };
                    self.over_avg[i][jj][kk] = target as f32 * step + self.over_avg[i][jj][kk] * (1.0 - step);
                }
            }
        }

        for i in 0..n {
            self.push[i] = round_half_up(self.push_avg[i]);
            let mut changed = false;
            for jj in 0..self.call[i].len() {
                let call = round_half_up(self.call_avg[i][jj]);
                changed |= call != self.call[i][jj];
                self.set_call(i, jj, call);
                let mut over_changed = false;
                for kk in 0..self.over[i][jj].len() {
                    let over = round_half_up(self.over_avg[i][jj][kk]);
                    over_changed |= over != self.over[i][jj][kk];
                    self.set_over(i, jj, kk, over);
                }
                if over_changed {
                    self.over_version[i * n + i + 1 + jj] += 1;
                }
                changed |= over_changed;
            }
            if changed {
                self.row_version[i] += 1;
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
    /// Next hands valued when first met, or breadth first ([`FgsMode`]).
    mode: FgsMode,
    /// The device's part of the breadth-first valuation (`None`: all of it on the CPU).
    gpu: Option<std::sync::Arc<gpu::Run>>,
    /// Future hands simulated so far ([`Self::simulated`]).
    simulated: std::sync::atomic::AtomicUsize,
}

impl Calculator {
    pub fn new(
        template: &HandSetup,
        payouts: Vec<f64>,
        depth: usize,
        depth_3way: usize,
        next_level: Option<NextLevel>,
    ) -> Result<Self, String> {
        tables(template.compat)?;
        let made = Calculator {
            payouts,
            depth,
            depth_3way,
            next_level,
            template: template.clone(),
            cache: (0..=depth).map(|_| Mutex::new(HashMap::new())).collect(),
            stop: STOP.with(|stop| stop.borrow().clone()).or_else(crate::interrupt::flag),
            stopped: if STOP.with(|stop| stop.borrow().is_some()) { STOPPED } else { crate::interrupt::STOPPED },
            mode: mode(),
            gpu: gpu::current(),
            simulated: Default::default(),
        };
        made.take_known();
        Ok(made)
    }

    fn setup_at(&self, depth: usize, stacks: &[i64], skip_sb: bool) -> HandSetup {
        let mut setup = self.template.clone();
        setup.stacks = stacks.to_vec();
        setup.skip_sb = skip_sb;
        // A splash pot belongs to the hand being solved only.
        setup.splash = 0;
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
        settle_hand(&self.payouts, setup, end, bounty, true, &mut |next, bounty| {
            if simulate {
                self.value(&next.stacks, next.skip_sb, depth + 1, bounty)
            } else {
                Ok(icm_value(&self.payouts, &next.stacks, bounty))
            }
        })
    }

    /// [`Self::end_equities`] in the default mode on one thread: the end states valued by ICM are
    /// valued together ([`crate::equity::icm_many`]), the others from the next hands (valued
    /// before, breadth first). The same numbers to the last bit.
    fn end_equities_batched(&self, setup: &HandSetup, depth: usize, bounty: Option<&Bounty>) -> Result<EndEquities, String> {
        let n = setup.players();
        let sets = all_in_sets(n);
        // Per set: (prizes and bounties won, next seating, value of the next hand or the
        // number of its ICM valuation).
        enum Next {
            Value(Vec<f64>),
            Icm(usize),
        }
        let mut settled: Vec<Vec<(Vec<f64>, crate::equity::NextHand, Next)>> = Vec::with_capacity(sets.len());
        let mut icm_stacks: Vec<Vec<f64>> = Vec::new();
        let mut icm_pools: Vec<(Vec<i64>, Option<Bounty>)> = Vec::new();
        for set in &sets {
            let states = end_states_of(&all_in_state(setup, set), None, &[]);
            let mut row = Vec::with_capacity(states.len());
            for end in &states {
                let simulate = depth < self.depth && !end.split && (depth < self.depth_3way || end.contestants < 3);
                let (out, next, next_bounty) = settle_start(&self.payouts, setup, end, bounty, true);
                let value = if simulate {
                    Next::Value(self.value(&next.stacks, next.skip_sb, depth + 1, next_bounty.as_ref())?)
                } else {
                    icm_stacks.push(crate::equity::to_chips(&next.stacks));
                    icm_pools.push((next.stacks.clone(), next_bounty));
                    Next::Icm(icm_stacks.len() - 1)
                };
                row.push((out, next, value));
            }
            settled.push(row);
        }
        let mut icm = crate::equity::icm_many(&icm_stacks, &self.payouts);
        for (values, (stacks, bounty)) in icm.iter_mut().zip(&icm_pools) {
            add_bounty_pool(values, stacks, bounty.as_ref());
        }
        let mut end = EndEquities::new(n);
        for (set, row) in sets.iter().zip(settled) {
            let outcomes = row.len();
            let block = end.add(set, outcomes);
            for (outcome, (mut out, next, value)) in row.into_iter().enumerate() {
                let survivors = match &value {
                    Next::Value(v) => v,
                    Next::Icm(k) => &icm[*k],
                };
                settle_finish(&mut out, &next, survivors);
                for (p, e) in out.into_iter().enumerate() {
                    block[p * outcomes + outcome] = e;
                }
            }
        }
        Ok(end)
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
        let sets = all_in_sets(n);
        // The hands right after the one being solved are worked on in
        // parallel; each result is a pure function of its inputs, so the
        // outcome does not depend on the number of threads.
        let parallel = parallel && !NESTED.with(|n| n.get());
        let threads = if parallel { crate::resources::threads_for(crate::tuning::Workload::Fgs).min(sets.len()) } else { 1 };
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
        let mut end = EndEquities::new(n);
        for (set, result) in sets.iter().zip(results) {
            let equity = result.expect("every set was computed")?;
            let outcomes = equity.first().map_or(0, Vec::len);
            let block = end.add(set, outcomes);
            for (p, row) in equity.iter().enumerate() {
                block[p * outcomes..(p + 1) * outcomes].copy_from_slice(row);
            }
        }
        Ok(end)
    }

    fn cache_key(stacks: &[i64], skip_sb: bool, bounty: Option<&Bounty>) -> CacheKey {
        let bounty_key = match bounty {
            None => Vec::new(),
            Some(Bounty::Knockout(amount)) => vec![amount.to_bits()],
            Some(Bounty::Progressive { bounties, factor }) => {
                bounties.iter().chain([factor]).map(|b| b.to_bits()).collect()
            }
        };
        (stacks.to_vec(), skip_sb, bounty_key)
    }

    fn stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(|stop| stop.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Equity of each player before a hand at `depth` (`kX.a(kG, ld)`).
    pub fn value(&self, stacks: &[i64], skip_sb: bool, depth: usize, bounty: Option<&Bounty>) -> Result<Vec<f64>, String> {
        let n = stacks.len();
        if n <= 1 || depth > self.depth {
            return Ok(icm_value(&self.payouts, stacks, bounty));
        }
        let key = Self::cache_key(stacks, skip_sb, bounty);
        if let Some(hit) = self.cache[depth].lock().unwrap().get(&key) {
            return Ok(hit.clone());
        }
        if self.mode == FgsMode::Batched && depth < self.depth && !IN_BATCH.with(|b| b.get()) {
            // Every hand this one leads to, valued level by level from the last depth up; then
            // this hand is valued below exactly as without batching, every next hand at hand.
            self.prepare(vec![Item { stacks: stacks.to_vec(), skip_sb, bounty: bounty.cloned() }], depth);
            if let Some(hit) = self.cache[depth].lock().unwrap().get(&key) {
                return Ok(hit.clone());
            }
        }
        self.solve(stacks, skip_sb, depth, bounty, depth == 1, key)
    }

    /// Values the hand (not in the cache) and remembers it.
    fn solve(
        &self,
        stacks: &[i64],
        skip_sb: bool,
        depth: usize,
        bounty: Option<&Bounty>,
        parallel: bool,
        key: CacheKey,
    ) -> Result<Vec<f64>, String> {
        let n = stacks.len();
        if self.stopped() {
            // Looked at on every thread: the hands after the first are valued in parallel, on
            // threads the watch of the calculation's own thread does not reach. Deep depths
            // (up to 20) can take long.
            return Err(self.stopped.to_string());
        }
        if let Some(why) = self.gpu.as_ref().and_then(|g| g.strict_failure()) {
            return Err(why);
        }
        // A tree that is being built values its end nodes here, and can be given up.
        crate::interrupt::check()?;

        let setup = self.setup_at(depth, stacks, skip_sb);
        let end = if self.mode == FgsMode::Batched && !parallel {
            self.end_equities_batched(&setup, depth, bounty)?
        } else {
            self.end_equities(&setup, depth, bounty, parallel)?
        };
        let mut solver = ThresholdSolver::new(&setup, end, tables(self.template.compat)?);
        if self.mode == FgsMode::Batched {
            solver = solver.with_memo();
        }
        for _ in 0..Self::iterations(depth) {
            solver.iterate();
        }
        let values = Self::checked((0..n).map(|p| solver.value(p, 0)).collect())?;
        self.cache[depth].lock().unwrap().insert(key, values.clone());
        self.simulated.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(values)
    }

    /// The device decision this calculator was made under and what came of it, for the answer ([`gpu::Run::block`]).
    pub fn device_block(&self) -> Option<serde_json::Value> {
        self.gpu.as_ref()?.block()
    }

    /// Rounds of the threshold solver for a hand at `depth`.
    fn iterations(depth: usize) -> usize {
        if depth <= 1 {
            200
        } else {
            50
        }
    }

    /// A solved hand's values: rounding below 0 becomes 0, anything else that is no equity is an error.
    fn checked(mut values: Vec<f64>) -> Result<Vec<f64>, String> {
        let scale: f64 = values.iter().map(|v| v.abs()).sum();
        for (p, v) in values.iter_mut().enumerate() {
            if *v < 0.0 && *v >= -(scale * 1e-7).max(1e-10) {
                *v = 0.0;
            }
            if *v < 0.0 || v.is_nan() {
                return Err(format!("FGS produced an invalid equity for player {p}: {v}"));
            }
        }
        Ok(values)
    }

    /// The hands that follow the ends of a hand at `depth` and are simulated (at `depth + 1`).
    fn next_items(&self, setup: &HandSetup, depth: usize, ends: &[EndState], bounty: Option<&Bounty>, out: &mut Vec<Item>) {
        for end in ends {
            let simulate = depth < self.depth && !end.split && (depth < self.depth_3way || end.contestants < 3);
            if !simulate {
                continue;
            }
            let _ = settle_hand(&self.payouts, setup, end, bounty, true, &mut |next, bounty| {
                if next.stacks.len() > 1 {
                    out.push(Item { stacks: next.stacks.clone(), skip_sb: next.skip_sb, bounty: bounty.cloned() });
                }
                Ok(vec![0.0; next.stacks.len()])
            });
        }
    }

    /// The hands that follow the hand `item` at `depth` ([`Self::end_equities`]'s end states).
    fn children(&self, item: &Item, depth: usize) -> Vec<Item> {
        let setup = self.setup_at(depth, &item.stacks, item.skip_sb);
        let mut out = Vec::new();
        for set in all_in_sets(setup.players()) {
            let states = end_states_of(&all_in_state(&setup, &set), None, &[]);
            self.next_items(&setup, depth, &states, item.bounty.as_ref(), &mut out);
        }
        out
    }

    /// Values, before the ends of a tree for `setup` are valued at depth 0, every hand they lead
    /// to ([`Self::prepare`]). Only where and in which order the work is done changes.
    pub fn prepare_ends(&self, setup: &HandSetup, ends: &[EndState], bounty: Option<&Bounty>) {
        if self.mode != FgsMode::Batched || self.depth == 0 {
            return;
        }
        let mut roots = Vec::new();
        self.next_items(setup, 0, ends, bounty, &mut roots);
        self.prepare(roots, 1);
    }

    /// Breadth-first valuation (`THETA_FGS` unset or `batched`): the different hands at each depth
    /// below `roots` are collected level by level, then valued from the last depth up, each level
    /// as one batch on every thread allowed, so that a hand is valued once, with all the hands it
    /// leads to already known. Each value is the one [`Self::value`] computes for that hand (the
    /// same code on the same inputs), so the results are identical to the last bit. On a failure
    /// (or a stop) it gives up quietly: the hands not valued are then valued as they are met,
    /// which reports the failure.
    fn prepare(&self, roots: Vec<Item>, depth: usize) {
        if depth == 0 || depth > self.depth || roots.is_empty() {
            return;
        }
        let before = IN_BATCH.with(|b| b.replace(true));
        let threads = crate::resources::threads_for(crate::tuning::Workload::Fgs);
        // levels[l]: the hands at depth `depth + l` not valued yet.
        let mut levels: Vec<Vec<Item>> = Vec::new();
        let mut current = self.distinct(roots, depth);
        let mut d = depth;
        loop {
            let last = d == self.depth || current.is_empty();
            let next = if last {
                Vec::new()
            } else {
                let found = parallel_map(&current, threads, |item| self.children(item, d));
                self.distinct(found.into_iter().flatten().collect(), d + 1)
            };
            levels.push(current);
            if last || self.stopped() {
                break;
            }
            current = next;
            d += 1;
        }
        let failed = std::sync::atomic::AtomicBool::new(false);
        for (l, items) in levels.iter().enumerate().rev() {
            let d = depth + l;
            if failed.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let solve = |item: &Item, parallel: bool| {
                if failed.load(std::sync::atomic::Ordering::Relaxed) || self.stopped() {
                    failed.store(true, std::sync::atomic::Ordering::Relaxed);
                    return;
                }
                let key = Self::cache_key(&item.stacks, item.skip_sb, item.bounty.as_ref());
                if self.solve(&item.stacks, item.skip_sb, d, item.bounty.as_ref(), parallel, key).is_err() {
                    failed.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            };
            if let Some(run) = &self.gpu {
                // What it leaves (small batches, a device that failed) is valued below.
                self.solve_on_device(run, items, d, threads);
            }
            let left: Vec<&Item>;
            let items: &[&Item] = {
                let cache = self.cache[d].lock().unwrap();
                left = items.iter().filter(|i| self.gpu.is_none() || !cache.contains_key(&Self::cache_key(&i.stacks, i.skip_sb, i.bounty.as_ref()))).collect();
                &left
            };
            if items.is_empty() {
                continue;
            }
            if items.len() * 2 <= threads {
                // Few hands: one after the other, each with the threads of its end states.
                for item in items {
                    solve(item, true);
                }
            } else {
                parallel_map(items, threads, |item| solve(item, false));
            }
        }
        IN_BATCH.with(|b| b.set(before));
    }

    /// `items` once each, without those already valued at `depth`.
    fn distinct(&self, items: Vec<Item>, depth: usize) -> Vec<Item> {
        let cache = self.cache[depth].lock().unwrap();
        let mut seen = std::collections::HashSet::new();
        items
            .into_iter()
            .filter(|item| {
                let key = Self::cache_key(&item.stacks, item.skip_sb, item.bounty.as_ref());
                !cache.contains_key(&key) && seen.insert(key)
            })
            .collect()
    }
}

/// Every set of one, two or three players being all-in, in the order [`Calculator::end_equities`] values them.
fn all_in_sets(n: usize) -> Vec<Vec<usize>> {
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
    sets
}

/// A hand to value: stacks in seat order, dead small blind, bounties.
struct Item {
    stacks: Vec<i64>,
    skip_sb: bool,
    bounty: Option<Bounty>,
}

/// `f` over `items` on up to `threads` threads (each a worker with a budget of one), results in
/// the order of `items`. Small chunks, taken as threads come free: the costs differ.
fn parallel_map<T: Sync, R: Send>(items: &[T], threads: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = threads.min(items.len());
    if threads <= 1 {
        return crate::resources::as_worker(|| items.iter().map(&f).collect());
    }
    let chunk = (items.len() / (threads * 16)).clamp(1, crate::tuning::number("fgs.chunk", None, 64));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let parts: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    crate::resources::as_worker(|| {
                        let before = IN_BATCH.with(|b| b.replace(true));
                        let mut done = Vec::new();
                        loop {
                            let first = next.fetch_add(chunk, std::sync::atomic::Ordering::Relaxed);
                            if first >= items.len() {
                                break;
                            }
                            for i in first..(first + chunk).min(items.len()) {
                                done.push((i, f(&items[i])));
                            }
                        }
                        IN_BATCH.with(|b| b.set(before));
                        done
                    })
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("an FGS worker panicked")).collect()
    });
    let mut out: Vec<Option<R>> = (0..items.len()).map(|_| None).collect();
    for (i, r) in parts.into_iter().flatten() {
        out[i] = Some(r);
    }
    out.into_iter().map(|r| r.expect("every item was done")).collect()
}

/// How the next hands are valued: `THETA_FGS=classic` values each one when it is first met
/// (recursively, as HRC does); the default (`batched`) values them breadth first
/// ([`Calculator::prepare`]). Both give the same values to the last bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FgsMode {
    Classic,
    Batched,
}

thread_local! {
    static MODE: std::cell::Cell<Option<FgsMode>> = const { std::cell::Cell::new(None) };
    /// Set while a breadth-first valuation runs on this thread (or this is one of its workers).
    static IN_BATCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Sets the mode of the calculators made on this thread from now on (None: `THETA_FGS`); returns
/// the setting before. For tests and comparisons.
pub fn set_mode(mode: Option<FgsMode>) -> Option<FgsMode> {
    MODE.with(|m| m.replace(mode))
}

/// The mode a calculator made now on this thread gets.
pub fn mode() -> FgsMode {
    MODE.with(|m| m.get()).unwrap_or_else(|| match theta_runtime::environment::FGS.or(theta_runtime::environment::Way::Batched) {
        theta_runtime::environment::Way::Classic => FgsMode::Classic,
        theta_runtime::environment::Way::Batched => FgsMode::Batched,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranking_tables() {
        let Ok(t) = tables(Compat::Hrc) else {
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

    /// The table as it was built before the outcomes were split over threads: one pass, all 13
    /// outcomes of a cell together.
    fn triple_reference(results: &preflop3::Table) -> Vec<f64> {
        let order = ranking();
        let mut data = vec![0.0; TripleTable::index(N, 0, 0)];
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
                        let i = TripleTable::index(a, b, c);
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
        data
    }

    /// The range table from theta's table cache (mapped; built and written on a miss) is the one
    /// built here, bit for bit, in either mode.
    #[test]
    fn cached_triple_table_is_bit_identical() {
        for compat in [Compat::Hrc, Compat::Fixed] {
            let Ok(results) = preflop3::table(compat) else {
                eprintln!("3wh.dat not available; skipping");
                return;
            };
            let built = TripleTable::build(results);
            for _ in 0..2 {
                let cached = TripleTable::load(compat).unwrap();
                assert_eq!(cached.data.is_mapped(), crate::native::mapped::tables_dir().is_some() && !cfg!(feature = "checked-kernels"));
                assert_eq!(cached.data.len(), built.data.len());
                assert!(cached.data.iter().zip(built.data.iter()).all(|(a, b)| a.to_bits() == b.to_bits()));
            }
        }
    }

    /// The triple table built in two steps, on any number of threads, is the one-pass table, bit
    /// for bit, from HRC's numbers and from theta's own (every entry of both).
    #[test]
    fn triple_table_matches_one_pass() {
        for hrc in [true, false] {
            let Ok(results) = preflop3::load(hrc) else {
                eprintln!("3wh.dat not available; skipping");
                return;
            };
            let reference = triple_reference(&results);
            for threads in [1, 3, 11] {
                let built = TripleTable::build_on(&results, threads);
                assert_eq!(built.data.len(), reference.len());
                let same = built.data.iter().zip(&reference).all(|(a, b)| a.to_bits() == b.to_bits());
                assert!(same, "hrc {hrc}, {threads} threads");
            }
        }
    }

    /// A stopped calculator gives up instead of simulating the next hands.
    #[test]
    fn a_stopped_calculation_ends() {
        if tables(Compat::Hrc).is_err() {
            eprintln!("3wh.dat not available; skipping");
            return;
        }
        let setup = HandSetup::new(vec![150000, 150000, 150000], 10000, 5000, 0).with_compat(crate::betting::Compat::Hrc);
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

    /// The memo arrays are reused by every solver of a thread ([`MemoPool`]): hands of many calculators valued in turn, on
    /// several threads, before and after the generation counter wraps around (its numbers then come again, and what the
    /// first solvers left must be forgotten), have the values a new calculator gives on a new thread, to the last bit.
    #[test]
    fn memo_arrays_keep_nothing_of_earlier_calculators() {
        if tables(Compat::Fixed).is_err() {
            eprintln!("3wh.dat not available; skipping");
            return;
        }
        // Blinds 0.5/1, big-blind ante 1bb; the calculators differ in players, stacks, prizes and depth, so that
        // the same slots hold different values.
        let hands: Vec<(Vec<i64>, Vec<f64>, usize)> = vec![
            (vec![120_000, 75_000, 200_000], vec![50.0, 30.0, 20.0], 2),
            (vec![120_000, 75_000, 200_000], vec![70.0, 30.0], 2),
            (vec![90_000, 140_000, 60_000, 210_000], vec![50.0, 30.0, 20.0], 1),
            (vec![90_000, 60_000, 140_000, 210_000], vec![50.0, 30.0, 20.0], 1),
            (vec![110_000, 70_000, 160_000, 90_000, 130_000], vec![50.0, 30.0, 20.0, 10.0], 1),
            (vec![30_000, 250_000], vec![65.0, 35.0], 3),
        ];
        let calculator = |(stacks, payouts, depth): &(Vec<i64>, Vec<f64>, usize)| {
            let before = set_mode(Some(FgsMode::Batched));
            let c = Calculator::new(&HandSetup::new(stacks.clone(), 10_000, 5_000, 10_000).with_compat(Compat::Fixed), payouts.clone(), *depth, 1, None).unwrap();
            set_mode(before);
            c
        };
        let bits = |v: Vec<f64>| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        // `turn` moves chips between the first two seats: another hand of the same calculator.
        let stacks = |stacks: &[i64], turn: i64| {
            let mut s = stacks.to_vec();
            (s[0], s[1]) = (s[0] - 1_000 * turn, s[1] + 1_000 * turn);
            s
        };
        const TURNS: i64 = 4;
        let fresh: Vec<Vec<Vec<u64>>> = std::thread::scope(|scope| {
            let of = |h: usize, turn: i64| {
                let (hand, calculator, stacks, bits) = (&hands[h], &calculator, &stacks, &bits);
                scope.spawn(move || {
                    set_nested(true);
                    bits(calculator(hand).value(&stacks(&hand.0, turn), false, 1, None).unwrap())
                })
            };
            (0..hands.len()).map(|h| (0..TURNS).map(|t| of(h, t).join().unwrap()).collect()).collect()
        });
        std::thread::scope(|scope| {
            for thread in 0..4usize {
                let (hands, fresh, calculator, stacks, bits) = (&hands, &fresh, &calculator, &stacks, &bits);
                scope.spawn(move || {
                    // Every hand on this thread itself, so that it goes through this thread's arrays.
                    set_nested(true);
                    let last = 1u64 << (64 - GENERATION_SHIFT);
                    // Generations 1, 2, ... first; then the end of the counter, which starts them again; twice.
                    for (round, start) in [0, last - 2 - thread as u64, last - 20].into_iter().enumerate() {
                        MEMO_POOL.with(|pool| pool.borrow_mut().generation = start);
                        let all: Vec<Calculator> = hands.iter().map(calculator).collect();
                        for turn in 0..TURNS {
                            for step in 0..all.len() {
                                let h = (step * [1, 5][thread % 2] + thread + round) % all.len();
                                let got = bits(all[h].value(&stacks(&hands[h].0, turn), false, 1, None).unwrap());
                                assert_eq!(got, fresh[h][turn as usize], "thread {thread}, round {round}, hand {h}, turn {turn}");
                            }
                        }
                        let now = MEMO_POOL.with(|pool| pool.borrow().generation);
                        assert!(now > 0 && now < last - 100, "the counter did not wrap around: {now}");
                    }
                });
            }
        });
    }

    fn solved(stacks: &[i64], ante: i64, compat: Compat, payouts: &[f64]) -> (ThresholdSolver<'static>, Vec<f64>) {
        let setup = HandSetup::new(stacks.to_vec(), 100, 50, ante).with_compat(compat);
        let calculator = Calculator::new(&setup, payouts.to_vec(), 1, 1, None).unwrap();
        let end = calculator.end_equities(&setup, 1, None, false).unwrap();
        let mut solver = ThresholdSolver::new(&setup, end, tables(compat).unwrap());
        for _ in 0..200 {
            solver.iterate();
        }
        let values = (0..stacks.len()).map(|p| solver.value(p, 0)).collect();
        (solver, values)
    }

    /// A player with no chips left after the ante and the blinds is in with every hand, whoever acted before him, while
    /// the pot has a place (three at most, the all-in blinds first).
    #[test]
    fn players_all_in_from_the_blinds_or_the_ante_never_fold() {
        // Prizes where folding costs him nothing too (a seat for everyone): no search would find "everything" there.
        for payouts in [&[50.0, 30.0, 20.0][..], &[10.0; 6]] {
            for (stacks, ante) in [
                (&[900, 700, 40, 800][..], 0), // small blind all-in, first in when folded to
                (&[900, 40, 800], 0),
                (&[40, 800], 0),
                (&[900, 700, 60, 800], 10),
                (&[10, 700, 500, 800], 10), // first to act all-in from the ante
                (&[900, 8, 500, 800], 10),  // the button
                (&[900, 8, 9, 800], 10),
                (&[900, 700, 8, 9, 800], 10),
                (&[900, 700, 8, 600, 800], 10), // no blind all-in: he has the third place after two others
                (&[900, 8, 9, 7, 60], 10),
            ] {
                let (s, values) = solved(stacks, ante, Compat::Fixed, payouts);
                let n = stacks.len();
                let setup = HandSetup::new(stacks.to_vec(), 100, 50, ante);
                let state = BettingState::new(&setup);
                let all_in: Vec<bool> = state.stacks.iter().map(|&x| x == 0).collect();
                assert!(all_in[..n - 1].contains(&true), "{stacks:?}: nobody is all-in");
                for i in (0..n).filter(|&i| all_in[i]) {
                    // The places the all-in blinds behind him take; the rest of three are for whoever comes first.
                    let kept = (n - 2..n).filter(|&b| b > i && all_in[b]).count();
                    let want = |place: usize| if place + kept <= 3 { ALL } else { 0 };
                    assert_eq!(s.push[i], want(1), "{stacks:?}: seat {i} first in");
                    for a in 0..i {
                        assert_eq!(s.call[a][i - a - 1], want(2), "{stacks:?}: seat {i} after a push of {a}");
                        for b in a + 1..i {
                            assert_eq!(s.over[a][b - a - 1][i - b - 1], want(3), "{stacks:?}: seat {i} after {a} and {b}");
                        }
                    }
                }
                let pool: f64 = payouts.iter().take(n).sum();
                assert!((values.iter().sum::<f64>() - pool).abs() < 1e-6, "{stacks:?}: {values:?}");
            }
        }
    }

    /// Where nobody but the big blind is all-in, both modes set up the same solver, and HRC mode never sets the new rule.
    #[test]
    fn only_all_in_players_are_forced() {
        for (stacks, ante) in [(&[900, 700, 500, 800][..], 10), (&[900, 700, 500, 60], 10), (&[900, 300], 0)] {
            for compat in [Compat::Fixed, Compat::Hrc] {
                let (s, _) = solved(stacks, ante, compat, &[50.0, 30.0, 20.0]);
                assert!(!s.push_fixed.contains(&true), "{stacks:?} {compat:?}");
            }
        }
        let (s, _) = solved(&[900, 700, 40, 800], 0, Compat::Hrc, &[50.0, 30.0, 20.0]);
        assert!(!s.push_fixed.contains(&true));
    }

    #[test]
    fn rounding() {
        assert_eq!(round_half_up(0.49999997), 0);
        assert_eq!(round_half_up(0.5), 1);
        assert_eq!(round_half_up(2.5), 3);
        assert_eq!(round_half_up(167.4), 167);
    }
}
