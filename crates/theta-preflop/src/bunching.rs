//! The bunching effect in the enumerated (push/fold) engine: the players who folded before a showdown
//! did not fold random hands, so the cards left (in the live hands and on the board) are not random.
//!
//! Folded hands are mostly weak (low cards, few aces), so the players still in hold aces and broadways a
//! little more often and the board brings high cards a little more often. GTO Wizard and the Monte Carlo
//! engine deal every seat a hand and so have it built in; without this module the enumerated engine
//! removes only the two (or three) live hands from the deck.
//!
//! The model, for a two-way showdown of classes `a` and `b` with folders `F` (each folder `j` folding
//! class `x` with probability `phi_j(x)`, read from the strategy being solved):
//!
//! - **Who meets whom** (exact for independent folders): the pair's weight is multiplied by
//!   `M(a, b)`, the average over the combo pairs of `a` and `b` of `prod_j P(j folds | those four cards
//!   are dead) / P(j folds)`. `P(j folds | D)` is exact by inclusion-exclusion over the folder's 1326
//!   combos (`S - sum s(d) + sum phi(d, d')`, [`FolderModel`]). The folders are independent of each other
//!   (two folders may hold the same card): the error of that is second order (each folder's hand is
//!   only a little away from random), see `results/pushfold_bunching_2026-12-22/`.
//! - **The board** (second order): the folders hold each card of rank `r` with probability `q_r` (from
//!   their fold ranges), so a board is dealt with weight `prod over its cards (1 - q_rank)`. Written as
//!   `mean * (1 + eps_r)` per card, the outcome probabilities are `E[outcome * prod (1 + eps)]` over their
//!   total, expanded to second order in `eps`: the matchup's board rank moments `E[outcome n_r]` and
//!   `E[outcome pairs_rs]` ([`BoardTable`], enumerated by `theta-data gen2-bunch` over every board of every
//!   matchup). Random folders (`q` the same for every card) give `eps = 0`: no change.
//!
//! The folders are every player who folded on the way to the showdown and is not in it, a third player who put
//! chips in and then folded included (their range is then the product of their actions' frequencies: the raise
//! or call, then the fold). Three-way showdowns keep the plain three-way table: the models tried (a pairwise fit
//! of the board shift, per deal or per class) missed an independent Monte Carlo by up to 0.004 equity per class at
//! the cost a solver can afford (`results/bunching_3way_2026-12-22/`). The preflop GPU kernel relies on this: it
//! reads the plain three-way table only, and a solve with a bunched end that has three-way updates stays on the CPU
//! (`Solver::gpu_refusal`).
//!
//! The solver normalises the weights per class (`m(a) = sum_b co(a, b) M(a, b) / sum_b co(a, b)`), so a
//! class reaches every end node as often as without bunching: the folders change only whom it meets
//! there and what the board brings ([`crate::nash`]).

use crate::hands::{class_of_cards, class_weight, combos, NUM_CLASSES};
use std::sync::OnceLock;

const N: usize = NUM_CLASSES;
/// Unordered class pairs `i >= j`, the two-way table's records.
pub const PAIRS: usize = N * (N + 1) / 2;
const RANKS: usize = 13;

/// Whether the enumerated engine models the bunching effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Bunching {
    /// Only the live hands leave the deck (HRC's model).
    #[default]
    None,
    /// The folded players' hands leave the deck too, drawn from their fold ranges.
    Folded,
}

impl Bunching {
    /// The option's value as written in arguments and outputs.
    pub fn name(self) -> &'static str {
        match self {
            Bunching::None => "none",
            Bunching::Folded => "folded",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "none" => Some(Bunching::None),
            "folded" => Some(Bunching::Folded),
            _ => None,
        }
    }

    /// The default of a solve: on, except in HRC mode, which promises HRC's numbers.
    pub fn default_for(compat: theta_runtime::compat::Compat) -> Self {
        if compat.is_hrc() {
            Bunching::None
        } else {
            Bunching::Folded
        }
    }
}

#[inline]
fn pair_index(i: usize, j: usize) -> usize {
    debug_assert!(i >= j);
    i * (i + 1) / 2 + j
}

// ---------------------------------------------------------------------------------------------------
// The board table
// ---------------------------------------------------------------------------------------------------

const MAGIC: &[u8; 8] = b"THBUNCH2";
const VERSION: u32 = 2;
/// Rank pairs `r <= s`.
const RANK_PAIRS: usize = RANKS * (RANKS + 1) / 2;
/// Moments per class pair and outcome: the 13 ranks, then the 91 rank pairs.
const BINS: usize = RANKS + RANK_PAIRS;

/// `theta-data gen2-bunch`'s numbers as the file `data/bunch2.tbn`: the magic, a version, the record,
/// moment and outcome counts (u32 LE), then a zstd frame of the f32 LE values, record by record, moment by
/// moment (`E[outcome n_r]` for the 13 ranks, then `E[outcome pairs_rs]` for the 91 rank pairs `r <= s`
/// in the order `s (s + 1) / 2 + r`), outcome by outcome (tie, the higher class wins, the lower wins).
pub fn encode_board_table(values: &[f32]) -> Vec<u8> {
    assert_eq!(values.len(), PAIRS * BINS * 3, "a board table has {PAIRS} x {BINS} x 3 values");
    let raw: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
    let mut out = Vec::with_capacity(raw.len() / 2 + 24);
    out.extend_from_slice(MAGIC);
    for v in [VERSION, PAIRS as u32, BINS as u32, 3] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&zstd::encode_all(&raw[..], 19).expect("zstd in memory"));
    out
}

/// Reads a board table file.
pub fn decode_board_table(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.len() < 24 || &bytes[..8] != MAGIC {
        return Err("not a theta bunching board table (THBUNCH2)".into());
    }
    let word = |i: usize| u32::from_le_bytes(bytes[8 + 4 * i..12 + 4 * i].try_into().unwrap());
    if word(0) != VERSION || word(1) as usize != PAIRS || word(2) as usize != BINS || word(3) != 3 {
        return Err(format!("bunching board table: unexpected header {} {} {} {}", word(0), word(1), word(2), word(3)));
    }
    let raw = zstd::decode_all(&bytes[24..]).map_err(|e| format!("bunching board table: {e}"))?;
    if raw.len() != PAIRS * BINS * 3 * 4 {
        return Err(format!("bunching board table: {} bytes of values, expected {}", raw.len(), PAIRS * BINS * 3 * 4));
    }
    let values: Vec<f32> = raw.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
    if values.iter().any(|v| !v.is_finite()) {
        return Err("bunching board table: a value is not finite".into());
    }
    Ok(values)
}

static BOARD_DATA: &[u8] = include_bytes!("../data/bunch2.tbn");

/// The change of each two-way outcome when one card of a rank leaves the deck (module docs).
pub struct BoardTable {
    values: Vec<f32>,
}

impl BoardTable {
    /// The table built into the program.
    pub fn get() -> Result<&'static BoardTable, String> {
        static T: OnceLock<Result<BoardTable, String>> = OnceLock::new();
        T.get_or_init(|| decode_board_table(BOARD_DATA).map(|values| BoardTable { values })).as_ref().map_err(Clone::clone)
    }

    /// The board's rank moments of the matchup `a` against `b`, outcomes from `a`'s side `[tie, a wins,
    /// b wins]`: 13 ranks, then 91 rank pairs (file format above).
    #[inline]
    pub fn of(&self, a: usize, b: usize) -> [[f32; 3]; BINS] {
        let (i, j, swap) = if a >= b { (a, b, false) } else { (b, a, true) };
        let base = pair_index(i, j) * BINS * 3;
        let mut out = [[0f32; 3]; BINS];
        for (m, o) in out.iter_mut().enumerate() {
            let v = &self.values[base + m * 3..base + m * 3 + 3];
            *o = if swap { [v[0], v[2], v[1]] } else { [v[0], v[1], v[2]] };
        }
        out
    }

    pub fn bytes(&self) -> usize {
        self.values.capacity() * 4
    }
}

// ---------------------------------------------------------------------------------------------------
// Combo patterns of the class pairs
// ---------------------------------------------------------------------------------------------------

/// For each unordered class pair, the different ways its combos can be dealt together, as far as a
/// folder can tell: the classes of the four cross pairs of cards (one card of each hand), with how many
/// combo pairs have them. The ranks of the four cards and the two hands' own classes are the same for
/// every combo pair of a class pair.
struct Patterns {
    /// `start[p]..start[p + 1]`: the patterns of pair `p`.
    start: Vec<u32>,
    cross: Vec<[u8; 4]>,
    count: Vec<u16>,
    /// Ranks of the four cards of pair `p`.
    ranks: Vec<[u8; 4]>,
}

fn patterns() -> &'static Patterns {
    static P: OnceLock<Patterns> = OnceLock::new();
    P.get_or_init(|| {
        let t = combos();
        let mut p = Patterns { start: Vec::with_capacity(PAIRS + 1), cross: Vec::new(), count: Vec::new(), ranks: Vec::with_capacity(PAIRS) };
        for i in 0..N {
            for j in 0..=i {
                p.start.push(p.cross.len() as u32);
                let mut seen: Vec<([u8; 4], u16)> = Vec::new();
                let (ci, cj) = (&t.class_combos[i], &t.class_combos[j]);
                let first = (ci[0] as usize, cj[0] as usize);
                p.ranks.push([t.high[first.0] >> 2, t.low[first.0] >> 2, t.high[first.1] >> 2, t.low[first.1] >> 2]);
                for &x in ci {
                    for &y in cj {
                        let (x, y) = (x as usize, y as usize);
                        if t.cards[x] & t.cards[y] != 0 {
                            continue;
                        }
                        let (a1, a2, b1, b2) = (t.high[x], t.low[x], t.high[y], t.low[y]);
                        let mut key = [
                            class_of_cards(a1, b1) as u8,
                            class_of_cards(a1, b2) as u8,
                            class_of_cards(a2, b1) as u8,
                            class_of_cards(a2, b2) as u8,
                        ];
                        key.sort_unstable();
                        match seen.iter_mut().find(|(k, _)| *k == key) {
                            Some((_, c)) => *c += 1,
                            None => seen.push((key, 1)),
                        }
                    }
                }
                for (k, c) in seen {
                    p.cross.push(k);
                    p.count.push(c);
                }
            }
        }
        p.start.push(p.cross.len() as u32);
        p
    })
}

// ---------------------------------------------------------------------------------------------------
// Folders
// ---------------------------------------------------------------------------------------------------

/// One folder's fold range and the sums that give `P(folds | dead cards)` by inclusion-exclusion.
#[derive(Debug, Clone)]
pub struct FolderModel {
    /// Fold probability per class.
    phi: [f64; N],
    /// Folded combos, weighted: `sum over combos of phi`.
    total: f64,
    /// `s[r]`: folded combos holding one given card of rank `r`.
    card: [f64; RANKS],
}

impl FolderModel {
    /// From the fold probability of each class (values outside `[0, 1]` are clamped).
    pub fn new(fold: &[f64]) -> Self {
        assert_eq!(fold.len(), N);
        let mut phi = [0.0; N];
        for (p, &f) in phi.iter_mut().zip(fold) {
            *p = if f.is_nan() { 0.0 } else { f.clamp(0.0, 1.0) };
        }
        let total = (0..N).map(|c| class_weight(c) as f64 * phi[c]).sum();
        let mut card = [0.0; RANKS];
        for (r, s) in card.iter_mut().enumerate() {
            // Partner of the same rank: 3 pair combos; of another rank: 1 suited and 3 offsuit.
            *s = 3.0 * phi[r * 14];
            for r2 in (0..RANKS).filter(|&r2| r2 != r) {
                let (hi, lo) = (r.max(r2), r.min(r2));
                *s += phi[hi * 13 + lo] + 3.0 * phi[lo * 13 + hi];
            }
        }
        FolderModel { phi, total, card }
    }

    /// Whether the folder folds anything at all.
    pub fn folds(&self) -> bool {
        self.total > 1e-12
    }

    /// Probability that this folder holds one given card of rank `r`, given that they folded (no other
    /// card known).
    pub fn holds(&self, r: usize) -> f64 {
        if self.folds() {
            self.card[r] / self.total
        } else {
            0.0
        }
    }

    /// `P(folds | the single hand of class `x` is dead) / P(folds)`, averaged over the combos of `x`.
    pub fn single(&self, x: usize) -> f64 {
        if !self.folds() {
            return 1.0;
        }
        let (row, col) = (x / 13, x % 13);
        let (hi, lo) = (row.max(col), row.min(col));
        // Folded combos avoiding the hand: total - s(c1) - s(c2) + phi(the hand itself); of 1225.
        let left = self.total - self.card[hi] - self.card[lo] + self.phi[x];
        (left / 1225.0) / (self.total / 1326.0)
    }
}

/// `M(a, b)` for every unordered class pair (index `i * (i + 1) / 2 + j`, `i >= j`): the average over
/// the pair's combos of `prod_j P(j folds | the four cards dead) / P(j folds)` (module docs).
pub fn pair_weights(folders: &[FolderModel]) -> Vec<f64> {
    let folders: Vec<&FolderModel> = folders.iter().filter(|f| f.folds()).collect();
    if folders.is_empty() {
        return vec![1.0; PAIRS];
    }
    let p = patterns();
    // P(folds | D) / P(folds) = W(D) / 1128 * 1326 / total.
    let scale: Vec<f64> = folders.iter().map(|f| 1326.0 / (1128.0 * f.total)).collect();
    let mut out = vec![0.0; PAIRS];
    let mut base = vec![0.0; folders.len()];
    let mut index = 0;
    for i in 0..N {
        for j in 0..=i {
            let ranks = p.ranks[index];
            for (b, f) in base.iter_mut().zip(&folders) {
                *b = f.total - f.card[ranks[0] as usize] - f.card[ranks[1] as usize] - f.card[ranks[2] as usize]
                    - f.card[ranks[3] as usize]
                    + f.phi[i]
                    + f.phi[j];
            }
            let (from, to) = (p.start[index] as usize, p.start[index + 1] as usize);
            let (mut sum, mut count) = (0.0, 0.0);
            for k in from..to {
                let cross = p.cross[k];
                let mut product = 1.0;
                for ((b, f), s) in base.iter().zip(&folders).zip(&scale) {
                    let w = b + f.phi[cross[0] as usize] + f.phi[cross[1] as usize] + f.phi[cross[2] as usize] + f.phi[cross[3] as usize];
                    product *= w.max(0.0) * s;
                }
                let c = p.count[k] as f64;
                sum += c * product;
                count += c;
            }
            out[index] = if count > 0.0 { sum / count } else { 1.0 };
            index += 1;
        }
    }
    out
}

/// Probability that the folders hold each given card of a rank, as far as the board is concerned: the
/// sum over the folders of [`FolderModel::holds`], scaled from a 52-card deck to the 48 cards left after
/// the two live hands (exact for random folders: `2 / 48` each).
pub fn removed_per_card(folders: &[FolderModel]) -> [f64; RANKS] {
    let mut q = [0.0; RANKS];
    for f in folders.iter().filter(|f| f.folds()) {
        for (r, v) in q.iter_mut().enumerate() {
            *v += f.holds(r) * 52.0 / 48.0;
        }
    }
    q
}

/// Each card stays in the deck with probability `1 - q[rank]`; a board's weight is the product over its
/// cards. Relative to the mean, `1 - q[r] = mean * (1 + eps[r])`: `eps` is what the board moments are
/// weighted with (all zero for random folders).
pub fn board_weights(q: &[f64; RANKS]) -> [f64; RANKS] {
    let mean = q.iter().map(|v| 1.0 - v).sum::<f64>() / RANKS as f64;
    let mut eps = [0.0; RANKS];
    if mean > 0.0 {
        for (e, v) in eps.iter_mut().zip(q) {
            *e = (1.0 - v) / mean - 1.0;
        }
    }
    eps
}

/// The outcome probabilities `[tie, a wins, b wins]` of the matchup `a` against `b` (plain outcome weights
/// `r`, any scale) on the folders' board: `E[outcome * prod over board cards (1 + eps_rank)]` to second order,
/// clamped at 0 (not renormalised).
pub fn board_outcomes(board: &BoardTable, a: usize, b: usize, r: [f64; 3], eps: &[f64; RANKS]) -> [f64; 3] {
    let frequency = r[0] + r[1] + r[2];
    let moments = board.of(a, b);
    let mut n = [0.0f64; 3];
    for k in 0..3 {
        n[k] = r[k] / frequency;
    }
    for (rank, row) in moments[..RANKS].iter().enumerate() {
        for k in 0..3 {
            n[k] += eps[rank] * row[k] as f64;
        }
    }
    for s_rank in 0..RANKS {
        for r_rank in 0..=s_rank {
            let e = eps[r_rank] * eps[s_rank];
            let row = &moments[RANKS + s_rank * (s_rank + 1) / 2 + r_rank];
            for k in 0..3 {
                n[k] += e * row[k] as f64;
            }
        }
    }
    n.map(|v| v.max(0.0))
}

/// The bunched two-way table of one showdown: `table[(a * N + b) * 3 + k]` is the weight of classes
/// `a` and `b` meeting there with outcome `k` (tie, `a` wins, `b` wins), and `norm[a]` the factor that
/// makes the weights of `a` sum to what they are without bunching (the solver divides by it).
pub struct TwoWay {
    pub table: Vec<f64>,
    pub norm: Vec<f64>,
}

/// Builds [`TwoWay`] from the plain two-way table (`results[(a * N + b) * 3 + k]`, the engine's
/// `two_way`), the folders, and the board table.
pub fn two_way(results: &[f64], folders: &[FolderModel], board: &BoardTable) -> TwoWay {
    two_way_parts(results, folders, Some(board))
}

/// [`two_way`] with or without the board part (`None`: only who meets whom; for the checks).
pub fn two_way_parts(results: &[f64], folders: &[FolderModel], board: Option<&BoardTable>) -> TwoWay {
    let pairs = pair_weights(folders);
    let eps = board_weights(&removed_per_card(folders));
    let mut table = vec![0.0; N * N * 3];
    // First the unordered pairs, then the mirror.
    let mut grand = 0.0;
    for a in 0..N {
        for b in 0..=a {
            let m = pairs[pair_index(a, b)];
            let r = &results[(a * N + b) * 3..(a * N + b) * 3 + 3];
            let frequency = r[0] + r[1] + r[2];
            if frequency <= 0.0 {
                continue;
            }
            let mut out = [r[0], r[1], r[2]];
            if let Some(board) = board {
                let n = board_outcomes(board, a, b, [r[0], r[1], r[2]], &eps);
                for k in 0..3 {
                    out[k] = frequency * n[k];
                }
            }
            // Keep the pair's frequency: the board moves outcomes, not how often the hands meet.
            let sum: f64 = out.iter().sum();
            let fix = if sum > 0.0 { frequency / sum } else { 0.0 };
            for o in &mut out {
                *o *= fix * m;
            }
            table[(a * N + b) * 3..(a * N + b) * 3 + 3].copy_from_slice(&out);
            if a != b {
                table[(b * N + a) * 3..(b * N + a) * 3 + 3].copy_from_slice(&[out[0], out[2], out[1]]);
            }
            grand += if a == b { frequency * m } else { 2.0 * frequency * m };
        }
    }
    // The joint weights sum to what the plain table sums to (1): the end node's total stays a probability.
    let plain: f64 = results.iter().sum();
    let z = if grand > 0.0 { plain / grand } else { 1.0 };
    for v in table.iter_mut() {
        *v *= z;
    }
    let mut norm = vec![1.0; N];
    for (a, n) in norm.iter_mut().enumerate() {
        let (mut with, mut without) = (0.0, 0.0);
        for b in 0..N {
            let i = (a * N + b) * 3;
            with += table[i] + table[i + 1] + table[i + 2];
            without += results[i] + results[i + 1] + results[i + 2];
        }
        if with > 0.0 && without > 0.0 {
            *n = with / without;
        }
    }
    TwoWay { table, norm }
}

/// The separable weight of each class at a three-way showdown: `prod_j P(j folds | its cards dead) /
/// P(j folds)`, normalised so that its average over random classes is 1.
pub fn single_weights(folders: &[FolderModel]) -> Vec<f64> {
    let mut w = vec![1.0; N];
    for f in folders.iter().filter(|f| f.folds()) {
        for (x, v) in w.iter_mut().enumerate() {
            *v *= f.single(x);
        }
    }
    let mean: f64 = (0..N).map(|x| w[x] * class_weight(x) as f64).sum::<f64>() / 1326.0;
    if mean > 0.0 {
        for v in w.iter_mut() {
            *v /= mean;
        }
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::class_index;
    use crate::preflop;

    /// Brute force `P(folds | D) / P(folds)` for one folder over its 1326 combos.
    fn brute_ratio(fold: &[f64], dead: u64) -> f64 {
        let t = combos();
        let (mut all, mut left, mut n_left) = (0.0, 0.0, 0.0);
        for c in 0..1326 {
            let f = fold[t.class[c] as usize];
            all += f;
            if t.cards[c] & dead == 0 {
                left += f;
                n_left += 1.0;
            }
        }
        (left / n_left) / (all / 1326.0)
    }

    fn some_fold_range(seed: u64) -> Vec<f64> {
        let mut s = seed | 1;
        (0..N)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                (s >> 11) as f64 / (1u64 << 53) as f64
            })
            .collect()
    }

    /// The inclusion-exclusion counts equal brute force, pair by pair, for two folders.
    #[test]
    fn pair_weights_match_brute_force() {
        let folds = [some_fold_range(3), some_fold_range(11)];
        let models: Vec<FolderModel> = folds.iter().map(|f| FolderModel::new(f)).collect();
        let got = pair_weights(&models);
        let t = combos();
        for (a, b) in [("AA", "KK"), ("AKs", "AQo"), ("T9s", "T8s"), ("72o", "72o"), ("JJ", "J9s"), ("A5s", "54s")] {
            let (i, j) = {
                let (x, y) = (class_index(a).unwrap(), class_index(b).unwrap());
                (x.max(y), x.min(y))
            };
            let (mut sum, mut n) = (0.0, 0.0);
            for &x in &t.class_combos[i] {
                for &y in &t.class_combos[j] {
                    let dead = t.cards[x as usize] | t.cards[y as usize];
                    if dead.count_ones() < 4 {
                        continue;
                    }
                    sum += folds.iter().map(|f| brute_ratio(f, dead)).product::<f64>();
                    n += 1.0;
                }
            }
            let want = sum / n;
            let have = got[pair_index(i, j)];
            assert!((want - have).abs() < 1e-12, "{a} {b}: {have} vs brute force {want}");
        }
    }

    #[test]
    fn single_weight_matches_brute_force() {
        let fold = some_fold_range(5);
        let f = FolderModel::new(&fold);
        let t = combos();
        for name in ["AA", "AKs", "72o", "T9s"] {
            let x = class_index(name).unwrap();
            let want: f64 = t.class_combos[x].iter().map(|&c| brute_ratio(&fold, t.cards[c as usize])).sum::<f64>()
                / t.class_combos[x].len() as f64;
            assert!((f.single(x) - want).abs() < 1e-12, "{name}");
        }
    }

    /// Folders who fold everything (or a range that is the same for every class) change nothing.
    #[test]
    fn random_folders_change_nothing() {
        let models = vec![FolderModel::new(&[0.7; N]); 3];
        assert!(pair_weights(&models).iter().all(|&m| (m - 1.0).abs() < 1e-12));
        let q = removed_per_card(&models);
        assert!(q.iter().all(|&v| (v - 3.0 * 2.0 / 48.0).abs() < 1e-12));
        assert!(single_weights(&models).iter().all(|&m| (m - 1.0).abs() < 1e-12));
    }

    /// The board moments agree with the two-way table: the ranks on a board add up to 5 cards and 10
    /// pairs of cards, so `sum_r E[o n_r] = 5 P(o)` and `sum_rs E[o pairs_rs] = 10 P(o)`.
    #[test]
    fn board_moments_match_the_two_way_table() {
        let board = BoardTable::get().expect("board table built in");
        for (a, b) in [(0, 0), (168, 0), (100, 37), (14 * 8, 12 * 13 + 11), (12 * 14, 12 * 13 + 3)] {
            let m = preflop::matchup(a, b, theta_runtime::compat::Compat::Fixed);
            let p = [m.tie / m.frequency(), m.win / m.frequency(), m.lose / m.frequency()];
            let moments = board.of(a, b);
            for k in 0..3 {
                let first: f64 = moments[..RANKS].iter().map(|r| r[k] as f64).sum();
                let second: f64 = moments[RANKS..].iter().map(|r| r[k] as f64).sum();
                assert!((first - 5.0 * p[k]).abs() < 1e-5, "pair {a} {b} outcome {k}: {first} vs {}", 5.0 * p[k]);
                assert!((second - 10.0 * p[k]).abs() < 1e-5, "pair {a} {b} outcome {k}: {second} vs {}", 10.0 * p[k]);
            }
            let swapped = board.of(b, a);
            for r in 0..BINS {
                assert_eq!([moments[r][0], moments[r][2], moments[r][1]], swapped[r]);
            }
        }
    }
}
