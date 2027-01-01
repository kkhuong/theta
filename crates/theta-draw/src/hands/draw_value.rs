//! Draw choice by expected showdown value.
//!
//! [`DrawTable`] holds, for every hand and for 0 to 3 draws left, the expected showdown score
//! (win - lose, in -1..1) against the hands that reach showdown when both players draw this
//! way, and the best discard for each draw count. It is built once per process, last draw
//! first. [`choose_draw`] then scores one real decision with more samples, keeping the
//! player's own earlier discards out of the deck.
//!
//! This is an approximation: draws maximise showdown value, so there is no snowing, and the
//! opponent's cards and discards are treated as unseen. `bunching: none`.

use crate::hands::classes::Classes;
use crate::hands::{combo_index, combos};
use crate::solve::last_round::Hands;
use crate::solve::showdown::Kernel;
use std::sync::OnceLock;
use theta_cards::badugi::{ace_low, evaluate};
use theta_cards::cards::{suit, Card};

/// SplitMix64.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    /// The seed that goes on from here.
    pub(crate) fn state(&self) -> u64 {
        self.0
    }
    #[allow(clippy::should_implement_trait)] // Never ends, so an iterator's Option would only be in the way.
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (((self.next() >> 32) * n as u64) >> 32) as usize
    }
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

/// Fill `out` in parallel chunks; `f(index)` must not depend on the thread.
pub(crate) fn par_fill<T: Send + Clone>(
    n: usize,
    init: T,
    f: impl Fn(usize) -> T + Sync,
) -> Vec<T> {
    let mut out = vec![init; n];
    let threads = theta_runtime::resources::threads().clamp(1, 11);
    let chunk = n.div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (c, part) in out.chunks_mut(chunk).enumerate() {
            let f = &f;
            sc.spawn(move || {
                for (k, x) in part.iter_mut().enumerate() {
                    *x = f(c * chunk + k);
                }
            });
        }
    });
    out
}

const NONE: u8 = 255;

/// Discard masks worth trying: stand pat, and every mask whose kept cards form a Badugi.
/// Keep sets more than one card smaller than the best one are skipped.
pub fn candidates(hole: [Card; 4]) -> Vec<u8> {
    let mut valid = [false; 16];
    let mut top = 0;
    for keep in 1u8..16 {
        let (mut r, mut s, mut ok) = (0u16, 0u8, true);
        for i in 0..4 {
            if keep & (1 << i) != 0 {
                let (rb, sb) = (1u16 << ace_low(hole[i]), 1u8 << suit(hole[i]));
                if r & rb != 0 || s & sb != 0 {
                    ok = false;
                    break;
                }
                r |= rb;
                s |= sb;
            }
        }
        if ok {
            valid[keep as usize] = true;
            top = top.max(keep.count_ones());
        }
    }
    let mut out = vec![0u8];
    for keep in (1u8..15).rev() {
        if valid[keep as usize] && keep.count_ones() + 2 > top {
            out.push(!keep & 15);
        }
    }
    out
}

fn mask_bits(hole: [Card; 4]) -> u64 {
    hole.iter().fold(0, |m, &c| m | 1u64 << c)
}

/// Replace the masked cards with the first cards of `deck` that are not in `dead`.
#[inline]
fn replace(hole: [Card; 4], mask: u8, deck: &[Card], dead: u64) -> [Card; 4] {
    let mut out = hole;
    let mut it = deck.iter().copied().filter(|&c| dead & (1u64 << c) == 0);
    for i in 0..4 {
        if mask & (1 << i) != 0 {
            out[i] = it.next().expect("enough unseen cards");
        }
    }
    out
}

fn shuffled(rng: &mut Rng, take: usize) -> [Card; 52] {
    let mut d = [0u8; 52];
    for (i, c) in d.iter_mut().enumerate() {
        *c = i as u8;
    }
    for i in 0..take.min(51) {
        let j = i + rng.below(52 - i);
        d.swap(i, j);
    }
    d
}

/// Map a discard mask from sorted card order to the order of `hole`.
pub(crate) fn unsort(hole: [Card; 4], sorted_mask: u8) -> u8 {
    let mut s = hole;
    s.sort_unstable();
    let mut m = 0;
    for i in 0..4 {
        if sorted_mask & (1 << i) != 0 {
            m |= 1 << hole.iter().position(|&c| c == s[i]).unwrap();
        }
    }
    m
}

struct Level {
    score: Vec<f32>,
    /// Best discard (sorted order) for each draw count 0..4; NONE when no candidate.
    by_count: Vec<[u8; 4]>,
    best: Vec<u8>,
}

/// Expected showdown score and best draws for every hand. Worked out once per suit class.
pub struct DrawTable {
    /// Index = draws left, 0..3.
    levels: Vec<Level>,
    /// Hands reaching showdown after three draws from a random deal.
    final_range: Vec<f64>,
    slope: [f64; 4],
}

fn showdown_scores(k: &Kernel, range: &[f64]) -> Vec<f32> {
    let m = k.masses(range);
    k.showdown_sums(range, 1.0)
        .into_iter()
        .zip(m)
        .map(|(v, m)| if m > 0.0 { (v / m) as f32 } else { 0.0 })
        .collect()
}

/// Average score over every suit twin.
fn symmetric(v: &[f64]) -> Vec<f64> {
    let c = Classes::get();
    c.spread(&c.mean(v))
}

/// Mean value of the hands one draw can give. One and two cards are enumerated; three are sampled.
fn draw_value(
    hole: [Card; 4],
    mask: u8,
    live: &[Card],
    decks: &[[Card; 52]],
    dead: u64,
    value: impl Fn(usize) -> f64,
) -> f64 {
    let slots: Vec<usize> = (0..4).filter(|i| mask & (1 << i) != 0).collect();
    let mut x = hole;
    let (mut sum, mut n) = (0.0, 0.0);
    match slots.len() {
        0 => return value(combo_index(hole)),
        1 => {
            for &c in live {
                x[slots[0]] = c;
                sum += value(combo_index(x));
            }
            n = live.len() as f64;
        }
        2 => {
            for (i, &c) in live.iter().enumerate() {
                x[slots[0]] = c;
                for &d in &live[i + 1..] {
                    x[slots[1]] = d;
                    sum += value(combo_index(x));
                }
            }
            n = (live.len() * (live.len() - 1) / 2) as f64;
        }
        _ => {
            for d in decks {
                sum += value(combo_index(replace(hole, mask, d, dead)));
                n += 1.0;
            }
        }
    }
    sum / n
}

fn unseen(dead: u64) -> Vec<Card> {
    (0..52u8).filter(|&c| dead & (1 << c) == 0).collect()
}

fn build_level(next: &[f32], left: usize, cands: &[Vec<u8>], samples: usize) -> Level {
    let all = combos();
    let cl = Classes::get();
    // Shared decks, so noise moves similar hands together.
    let mut rng = Rng::new(left as u64);
    let decks: Vec<[Card; 52]> = (0..samples).map(|_| shuffled(&mut rng, 8)).collect();
    let rows = par_fill(cl.count(), (0f32, [NONE; 4], 0u8), |k| {
        let i = cl.rep[k] as usize;
        let h = all[i];
        let live = unseen(h.mask);
        let mut by = [NONE; 4];
        let mut by_v = [f64::NEG_INFINITY; 4];
        for &mask in &cands[k] {
            let c = mask.count_ones() as usize;
            let v = draw_value(h.cards, mask, &live, &decks, h.mask, |j| next[j] as f64);
            if v > by_v[c] {
                by_v[c] = v;
                by[c] = mask;
            }
        }
        let mut b = 0;
        for c in 1..4 {
            if by_v[c] > by_v[b] + 1e-6 {
                b = c;
            }
        }
        (by_v[b] as f32, by, by[b])
    });
    let map = |i: usize, m: u8| if m == NONE { NONE } else { cl.map_mask(i, m) };
    Level {
        score: cl.of.iter().map(|&k| rows[k as usize].0).collect(),
        by_count: (0..all.len())
            .map(|i| rows[cl.of[i] as usize].1.map(|m| map(i, m)))
            .collect(),
        best: (0..all.len())
            .map(|i| map(i, rows[cl.of[i] as usize].2))
            .collect(),
    }
}

fn empty_level(score: Vec<f32>) -> Level {
    Level {
        score,
        by_count: Vec::new(),
        best: Vec::new(),
    }
}

impl DrawTable {
    /// The shared table, built on first use.
    pub fn get() -> &'static DrawTable {
        static T: OnceLock<DrawTable> = OnceLock::new();
        T.get_or_init(DrawTable::build)
    }

    fn build() -> DrawTable {
        let n = combos().len();
        let hands = Hands::all();
        let cl = Classes::get();
        let cands = par_fill(cl.count(), Vec::new(), |k| candidates(cl.rep_cards(k)));
        let mut t = DrawTable {
            levels: Vec::new(),
            final_range: vec![1.0; n],
            slope: [1.0; 4],
        };
        // The first pass only finds a realistic showdown range.
        for samples in [200, 1000] {
            let base: Vec<f64> = showdown_scores(hands.kernel(), &t.final_range)
                .into_iter()
                .map(f64::from)
                .collect();
            t.levels = vec![empty_level(
                symmetric(&base).into_iter().map(|x| x as f32).collect(),
            )];
            for left in 1..4 {
                let l = build_level(&t.levels[left - 1].score, left, &cands, samples);
                t.levels.push(l);
            }
            let mut r = vec![1.0; n];
            for left in (1..4).rev() {
                r = t.advance(&r, left, None, 4);
            }
            t.final_range = r;
        }
        for left in 1..4 {
            t.slope[left] = t.fit_slope(left);
        }
        t
    }

    /// Least-squares slope of the showdown result on the difference of two hands' scores.
    fn fit_slope(&self, left: usize) -> f64 {
        let all = combos();
        let mut rng = Rng::new(77 + left as u64);
        // Ranges on later streets come from earlier draws.
        let mut r = vec![1.0; all.len()];
        for l in ((left + 1)..4).rev() {
            r = self.advance(&r, l, None, 1);
        }
        let mut cum = Vec::with_capacity(r.len());
        let mut acc = 0.0;
        for &x in &r {
            acc += x;
            cum.push(acc);
        }
        let (mut sxy, mut sxx) = (0.0, 0.0);
        for _ in 0..200_000 {
            let mut pick = || {
                let u = rng.unit() * acc;
                cum.partition_point(|&c| c <= u).min(cum.len() - 1)
            };
            let (a, b) = (pick(), pick());
            if all[a].mask & all[b].mask != 0 {
                continue;
            }
            let x = (self.levels[left].score[a] - self.levels[left].score[b]) as f64;
            let deck = shuffled(&mut rng, 52);
            let mut dead = all[a].mask | all[b].mask;
            let mut hs = [all[a].cards, all[b].cards];
            for l in (1..=left).rev() {
                for h in hs.iter_mut() {
                    let m = self.best(*h, l);
                    *h = replace(*h, m, &deck, dead);
                    dead |= mask_bits(*h);
                }
            }
            let y = (evaluate(hs[0]).cmp(&evaluate(hs[1])) as i8) as f64;
            sxy += x * y;
            sxx += x * x;
        }
        (sxy / sxx).clamp(0.5, 2.0)
    }

    /// Expected showdown score with `left` draws to come.
    pub fn score(&self, hole: [Card; 4], left: usize) -> f64 {
        self.levels[left].score[combo_index(hole)] as f64
    }

    /// Table discard for `hole`, in `hole` order.
    pub fn best(&self, hole: [Card; 4], left: usize) -> u8 {
        unsort(hole, self.levels[left].best[combo_index(hole)])
    }

    /// Best discard of each draw count 0..4 for hand index `i`, in sorted card order.
    pub(crate) fn by_count(&self, i: usize, left: usize) -> [Option<u8>; 4] {
        self.levels[left].by_count[i].map(|m| (m != NONE).then_some(m))
    }

    /// Table discard and score for hand index `i`.
    pub(crate) fn at(&self, i: usize, left: usize) -> (u8, f32) {
        (
            self.levels[left].best.get(i).copied().unwrap_or(0),
            self.levels[left].score[i],
        )
    }

    pub fn slope(&self, left: usize) -> f64 {
        self.slope[left]
    }

    /// Approximate leaf for a betting round with `left` draws still to come.
    pub fn leaf(&self, left: usize) -> Kernel {
        Hands::all().kernel().with_expected(
            self.levels[left].score.iter().map(|&x| x as f64).collect(),
            self.slope[left],
        )
    }

    /// [`Self::leaf`] for a subset of hands.
    pub fn leaf_on(&self, left: usize, ids: &[usize]) -> Kernel {
        Kernel::new(&ids.iter().map(|&i| combos()[i]).collect::<Vec<_>>()).with_expected(
            ids.iter()
                .map(|&i| self.levels[left].score[i] as f64)
                .collect(),
            self.slope[left],
        )
    }

    /// Move a range through one draw. `count` keeps only hands that would draw that many,
    /// with a small share of every other hand drawing that many too.
    pub fn advance(
        &self,
        range: &[f64],
        left: usize,
        count: Option<u8>,
        samples: usize,
    ) -> Vec<f64> {
        let all = combos();
        let lv = &self.levels[left];
        advance_with(range, left, samples, |i| {
            let mut mask = lv.best[i];
            let mut w = 1.0;
            if let Some(c) = count {
                if mask.count_ones() != c as u32 {
                    w = OFF_POLICY;
                    mask = match lv.by_count[i].get(c as usize) {
                        Some(&m) if m != NONE => m,
                        _ => fallback_mask(all[i].cards, c),
                    };
                }
            }
            (mask, w)
        })
    }

    /// Showdown score of every hand against `opp`.
    pub fn showdown_against(&self, opp: &[f64]) -> Vec<f64> {
        showdown_scores(Hands::all().kernel(), opp)
            .into_iter()
            .map(f64::from)
            .collect()
    }

    pub fn final_range(&self) -> &[f64] {
        &self.final_range
    }
}

/// Move a range through one draw. `f` gives each hand's discard (sorted order) and the
/// share of its weight that makes that draw.
pub(crate) fn advance_with(
    range: &[f64],
    left: usize,
    samples: usize,
    f: impl Fn(usize) -> (u8, f64),
) -> Vec<f64> {
    let all = combos();
    let mut out = vec![0.0; all.len()];
    for (i, &w) in range.iter().enumerate() {
        if w <= 0.0 {
            continue;
        }
        let (mask, share) = f(i);
        let w = w * share;
        if w <= 0.0 {
            continue;
        }
        if mask == 0 {
            out[i] += w;
            continue;
        }
        let mut rng = Rng::new((i as u64) << 8 | 0x40 | left as u64);
        for _ in 0..samples {
            let d = shuffled(&mut rng, 8);
            out[combo_index(replace(all[i].cards, mask, &d, all[i].mask))] += w / samples as f64;
        }
    }
    symmetric(&out)
}

/// Weight of a hand whose table draw count differs from the one seen.
pub const OFF_POLICY: f64 = 0.03;

/// Throw the `count` least useful cards: dead cards first, then the highest.
pub(crate) fn fallback_mask(hole: [Card; 4], count: u8) -> u8 {
    let live = evaluate(hole).live;
    let mut idx = [0usize, 1, 2, 3];
    idx.sort_by_key(|&i| (live & (1 << i) != 0, std::cmp::Reverse(ace_low(hole[i]))));
    idx[..count.min(4) as usize]
        .iter()
        .fold(0, |m, &i| m | 1 << i)
}

/// Value of each 4-card hand after the last draw, indexed by [`combo_index`].
pub struct Continuation<'a> {
    pub ev: &'a [f64],
}

/// Score of each draw mask 0..16 (NEG_INFINITY when not tried), and the best mask.
#[derive(Clone, Debug)]
pub struct DrawChoice {
    pub scores: [f64; 16],
    pub best: u8,
}

/// Choose a draw. `draws_left` is 1 on the last draw, 3 before any draw. `dead` holds cards
/// this player threw on earlier draws. `last` optionally values hands after the final draw.
pub fn choose_draw(
    table: &DrawTable,
    hole: [Card; 4],
    draws_left: u8,
    dead: u64,
    last: Option<&Continuation>,
    seed: u64,
) -> DrawChoice {
    let left = draws_left.clamp(1, 3) as usize;
    let dead = dead | mask_bits(hole);
    let value = |i: usize| -> f64 {
        match last {
            Some(c) if left == 1 => c.ev[i],
            _ => table.levels[left - 1].score[i] as f64,
        }
    };
    let mut rng = Rng::new(seed);
    let decks: Vec<[Card; 52]> = (0..4000).map(|_| shuffled(&mut rng, 20)).collect();
    let live = unseen(dead);
    let mut scores = [f64::NEG_INFINITY; 16];
    let mut best = 0u8;
    for mask in candidates(hole) {
        let v = draw_value(hole, mask, &live, &decks, dead, value);
        scores[mask as usize] = v;
        if v > scores[best as usize] + 1e-9 {
            best = mask;
        }
    }
    DrawChoice { scores, best }
}

/// Cards thrown by `mask`, in hole order.
pub fn discard_text(hole: [Card; 4], mask: u8) -> String {
    theta_cards::badugi::masked_text(hole, mask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_cards::badugi::parse_hand;

    fn pick(s: &str, left: u8) -> String {
        let h = parse_hand(s).unwrap();
        discard_text(h, choose_draw(DrawTable::get(), h, left, 0, None, 1).best)
    }

    #[test]
    fn obvious_draws() {
        for left in 1..=3 {
            assert_eq!(pick("As2h3d4c", left), "");
            assert_eq!(pick("As2h3dKd", left), "Kd");
            assert_eq!(pick("2d3s3dQs", left), "3dQs");
            assert_eq!(pick("KcKdKhKs", left).len(), 6);
        }
        // A king-high badugi is broken with three draws left.
        assert_eq!(pick("As2h3dKc", 3), "Kc");
    }

    #[test]
    fn more_draws_are_worth_more() {
        let t = DrawTable::get();
        let h = parse_hand("As2h3dKd").unwrap();
        assert!(t.score(h, 1) > t.score(h, 0));
        assert!(t.score(h, 2) > t.score(h, 1));
        assert!(t.score(h, 3) > t.score(h, 2));
        for l in 1..4 {
            assert!((0.7..1.5).contains(&t.slope(l)), "slope {}", t.slope(l));
        }
    }

    #[test]
    fn stronger_draws_score_higher() {
        let t = DrawTable::get();
        let order = [
            ["As2h3dKd", "As2h6dKd", "2s5h8dKd", "7s9hTdKd"],
            ["As2hKdKc", "As5hKdKc", "4s7hKdKc", "8sThKdKc"],
        ];
        for row in order {
            for l in 1..4 {
                let v: Vec<f64> = row
                    .iter()
                    .map(|s| t.score(parse_hand(s).unwrap(), l))
                    .collect();
                assert!(v.windows(2).all(|w| w[0] > w[1]), "{l} draws left: {v:?}");
            }
        }
    }

    #[test]
    fn dead_cards_are_not_drawn() {
        let t = DrawTable::get();
        let h = parse_hand("As2h3dKd").unwrap();
        // Every club is dead, so this hand can never make a badugi.
        let clubs: u64 = (0..13).fold(0, |m, r| m | 1 << (r * 4));
        let live = choose_draw(t, h, 1, 0, None, 1).scores[8];
        let gone = choose_draw(t, h, 1, clubs, None, 1).scores[8];
        assert!(gone < live - 0.05, "{gone} vs {live}");
    }

    #[test]
    fn advancing_a_range_keeps_its_weight() {
        let t = DrawTable::get();
        let r = vec![1.0; combos().len()];
        let a = t.advance(&r, 3, None, 2);
        assert!((a.iter().sum::<f64>() - r.len() as f64).abs() < 1e-6);
    }
}
