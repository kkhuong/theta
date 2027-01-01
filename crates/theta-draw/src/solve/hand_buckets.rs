//! Hands grouped into buckets: the same live cards (ranks), and the same number of cards thrown by the draw offered
//! beside standing pat. What the range trainers know about hands is here: how buckets meet, draw and compare.

use super::pairs::second_choice;
use crate::hands::classes::Classes;
use crate::hands::draw_value::{par_fill, Rng};
use crate::hands::{combo_index, combos};
use std::sync::{Arc, Mutex, OnceLock};
use theta_cards::cards::Card;

/// Factors kept of the table of card clashes. 96 follow the table seven times as closely and grade no better
/// (results/badugi_ranges_2026-12-31), so the fewer, faster ones stay.
pub(super) const RANK: usize = 32;

/// A hand this unlikely is dropped from a range. Kept, its weight would shrink into numbers a processor
/// handles some thirty times slower.
pub(super) const NEVER: f32 = 1e-15;

/// A hand as the solvers see it: every hand with the same live cards that is offered the same draws. Weakest first.
pub(super) type BadugiHandBucket = u16;

/// Chance that hands of two buckets share no card, as `RANK` factors per bucket: the sum of `left[i] * right[j]` over the
/// factors.
pub(super) struct Meets {
    pub left: Vec<[f32; RANK]>,
    pub right: Vec<[f32; RANK]>,
    /// The chance that two hands of the same bucket share no card.
    itself: Vec<f32>,
}

/// The buckets, and what a solver needs to know about them.
pub(super) struct BadugiHandBuckets {
    pub labels: Arc<Labels>,
    /// Share of random hands in each bucket.
    pub share: Vec<f32>,
    pub runs: Vec<Run>,
    /// Cards thrown by the draw beside standing pat, per draws left; 0 when there is none.
    pub count: [Vec<u8>; 4],
    /// Counted when first asked for: it takes seconds, and reading a strategy does without.
    meets: OnceLock<Meets>,
    /// Per draws left, the buckets that draw leads to, for every bucket.
    pub draws: [Vec<Vec<(BadugiHandBucket, f32)>>; 4],
}

/// For every bucket: the weight of a range it beats, ties with, and meets at all.
pub(super) struct Met {
    pub win: Vec<f32>,
    pub tie: Vec<f32>,
    pub all: Vec<f32>,
}

/// Neighbouring buckets, weakest first: either all of one showdown strength, or each alone at its own.
pub(super) struct Run {
    pub buckets: std::ops::Range<usize>,
    pub tied: bool,
}

fn runs(key: &[u32]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut at = 0;
    for g in key.chunk_by(|a, b| a == b) {
        let buckets = at..at + g.len();
        at = buckets.end;
        match out.last_mut() {
            Some(r) if !r.tied && g.len() == 1 => r.buckets.end = at,
            _ => out.push(Run {
                buckets,
                tied: g.len() > 1,
            }),
        }
    }
    out
}

/// Which bucket each hand is, without what the trainer needs to know about the buckets.
pub(super) struct Labels {
    /// Of each class, the draw beside standing pat per draws left. All the rest follows from it.
    pub second: Vec<[u8; 4]>,
    /// Strength and cards thrown per draws left. Weakest first, so a bucket's number grows with its strength.
    labels: Vec<(u32, [u8; 4])>,
    of_class: Vec<BadugiHandBucket>,
    /// Bucket of each hand.
    pub of: Vec<BadugiHandBucket>,
}

impl Labels {
    /// Those of this version of the draw table.
    fn new(max_draw: u8) -> Labels {
        let cl = Classes::get();
        let second: Vec<[u8; 4]> = par_fill(cl.count(), [0u8; 4], |k| {
            let i = cl.rep[k] as usize;
            [0, 1, 2, 3].map(|left| {
                if left == 0 {
                    0
                } else {
                    second_choice(i, left, max_draw)
                }
            })
        });
        Self::with(second)
    }

    /// Those a file was made with: what it holds keeps its meaning when the draw table gets better.
    pub fn with(second: Vec<[u8; 4]>) -> Labels {
        let all = combos();
        let cl = Classes::get();
        let label = |k: usize| {
            (
                all[cl.rep[k] as usize].key,
                second[k].map(|m| m.count_ones() as u8),
            )
        };
        let mut labels: Vec<_> = (0..cl.count()).map(label).collect();
        labels.sort_unstable();
        labels.dedup();
        let of_class: Vec<BadugiHandBucket> = (0..cl.count())
            .map(|k| labels.binary_search(&label(k)).unwrap() as u16)
            .collect();
        let of = cl.spread(&of_class);
        Labels {
            second,
            labels,
            of_class,
            of,
        }
    }

    pub fn len(&self) -> usize {
        self.labels.len()
    }

    /// Changes if any hand gets another bucket.
    pub fn print(&self) -> u64 {
        let bytes: Vec<u8> = self.of.iter().flat_map(|x| x.to_le_bytes()).collect();
        super::blueprint::checksum(&bytes)
    }

    /// The draw hand `i` is offered beside standing pat, as a mask over its cards in order.
    pub fn draw(&self, i: usize, left: usize) -> u8 {
        let cl = Classes::get();
        cl.map_mask(i, self.second[cl.of[i] as usize][left])
    }
}

/// The bucket of every hand, for reading a finished strategy.
pub(super) fn bucket_of(max_draw: u8) -> Vec<BadugiHandBucket> {
    Labels::new(max_draw).of
}

impl BadugiHandBuckets {
    /// For every bucket, the weight of a range that shares no card with it.
    pub fn clear(&self, r: &[f32]) -> Vec<f32> {
        let mut out = vec![0f32; self.len()];
        let m = self.meets();
        against_all(&total(r, &m.right), &m.left, &mut out);
        out
    }

    /// Every bucket held against a range.
    pub fn against(&self, r: &[f32]) -> Met {
        let (mut win, mut tie) = (vec![0f32; self.len()], vec![0f32; self.len()]);
        let m = self.meets();
        let mut w = [0f32; RANK];
        for run in &self.runs {
            let at = run.buckets.clone();
            if run.tied {
                let gain = total(&r[at.clone()], &m.right[at.clone()]);
                against_all(&w, &m.left[at.clone()], &mut win[at.clone()]);
                against_all(&gain, &m.left[at.clone()], &mut tie[at]);
                w.iter_mut().zip(&gain).for_each(|(w, g)| *w += g);
            } else {
                climb(
                    &mut w,
                    &r[at.clone()],
                    &m.right[at.clone()],
                    &m.left[at.clone()],
                    &mut win[at.clone()],
                );
                // Alone at its strength, a bucket ties with itself.
                for ((t, r), x) in tie[at.clone()]
                    .iter_mut()
                    .zip(&r[at.clone()])
                    .zip(&m.itself[at])
                {
                    *t = r * x;
                }
            }
        }
        let mut all = vec![0f32; self.len()];
        against_all(&w, &m.left, &mut all);
        Met { win, tie, all }
    }

    /// For every bucket: what it nets against the part `fixed` of a range, whose chips change hands without a
    /// showdown, plus what it nets from the part `shown`, each already times the chips won.
    pub fn settle(&self, fixed: Option<&[f32]>, shown: Option<&[f32]>) -> Vec<f32> {
        let mut out = vec![0f32; self.len()];
        let met = self.meets();
        let base = fixed.map_or([0f32; RANK], |r| total(r, &met.right));
        let Some(shown) = shown else {
            against_all(&base, &met.left, &mut out);
            return out;
        };
        // Weaker buckets come first: start by losing to everything, and win each strength once passed.
        let mut w = total(shown, &met.right);
        w.iter_mut().zip(&base).for_each(|(w, b)| *w = b - *w);
        for run in &self.runs {
            let at = run.buckets.clone();
            if run.tied {
                let gain = total(&shown[at.clone()], &met.right[at.clone()]);
                w.iter_mut().zip(&gain).for_each(|(w, g)| *w += g);
                against_all(&w, &met.left[at.clone()], &mut out[at]);
                w.iter_mut().zip(&gain).for_each(|(w, g)| *w += g);
            } else {
                sweep(
                    &mut w,
                    &shown[at.clone()],
                    &met.right[at.clone()],
                    &met.left[at.clone()],
                    &mut out[at],
                );
            }
        }
        out
    }

    /// Values `after` a draw, for every bucket that throws `count` cards to get there. Whoever holds a hand now holds
    /// it against the opponents' cards of now: `clear` is the chance of each bucket to share none with them. The draw
    /// cannot change that chance, as new cards come from a deck without the opponents' cards. So the values are
    /// averaged over the hands such a deck gives.
    pub fn before_draw(
        &self,
        out: &mut [f32],
        left: usize,
        count: u8,
        after: &[f32],
        clear: &[f32],
    ) {
        for (i, o) in out
            .iter_mut()
            .enumerate()
            .filter(|x| self.count[left][x.0] == count)
        {
            let (mut value, mut met) = (0f32, 0f32);
            for &(j, p) in &self.draws[left][i] {
                value += p * after[j as usize];
                met += p * clear[j as usize];
            }
            *o = if met > 0.0 {
                value * clear[i] / met
            } else {
                0.0
            };
        }
    }

    /// The same when the opponent draws: `before` and `after` are each bucket's chances to share no card with them.
    pub fn still_held(&self, v: &mut [f32], before: &[f32], after: &[f32]) {
        v.iter_mut()
            .zip(before)
            .zip(after)
            .filter(|x| *x.1 > 0.0)
            .for_each(|((v, b), a)| *v *= b / a);
    }

    /// The part of a range that throws `count` cards, still holding them. `took`: the range times its strategy,
    /// standing pat then drawing.
    pub fn sent(&self, took: &[f32], left: usize, count: u8) -> Vec<f32> {
        let k = self.len();
        if count == 0 {
            return took[..k].to_vec();
        }
        took[k..]
            .iter()
            .zip(&self.count[left])
            .map(|(w, &c)| if c == count { *w } else { 0.0 })
            .collect()
    }

    /// A range that threw `count` cards, after the replacements.
    pub fn replaced(&self, r: &[f32], left: usize, count: u8) -> Vec<f32> {
        if count == 0 {
            return r.to_vec();
        }
        let mut out = vec![0f32; self.len()];
        for (w, to) in r.iter().zip(&self.draws[left]).filter(|x| *x.0 > 0.0) {
            to.iter().for_each(|&(j, p)| out[j as usize] += w * p);
        }
        out
    }

    #[cfg(test)]
    pub fn meet(&self, i: usize, j: usize) -> f32 {
        self.meets().left[i]
            .iter()
            .zip(&self.meets().right[j])
            .map(|(x, y)| x * y)
            .sum()
    }

    pub fn len(&self) -> usize {
        self.share.len()
    }

    pub fn meets(&self) -> &Meets {
        self.meets.get_or_init(|| Meets::count(&self.labels))
    }

    pub fn new(made: Arc<Labels>) -> BadugiHandBuckets {
        let (all, cl) = (combos(), Classes::get());
        let Labels {
            second,
            labels,
            of_class,
            of,
        } = &*made;
        let n = labels.len();
        let mut size = vec![0f64; n];
        of.iter().for_each(|&k| size[k as usize] += 1.0);

        let draws = [0usize, 1, 2, 3].map(|left| {
            if left == 0 {
                return vec![];
            }
            let rows: Vec<Vec<(BadugiHandBucket, f32)>> = par_fill(cl.count(), Vec::new(), |k| {
                after_draw(all[cl.rep[k] as usize].cards, second[k][left], of, n)
            });
            let mut dense = vec![vec![0f64; n]; n];
            for (k, r) in rows.iter().enumerate() {
                let i = of_class[k] as usize;
                for &(j, p) in r {
                    dense[i][j as usize] += p as f64 * cl.size[k] as f64 / size[i];
                }
            }
            dense
                .iter()
                .map(|r| {
                    r.iter()
                        .enumerate()
                        .filter(|x| *x.1 > 0.0)
                        .map(|(j, &p)| (j as u16, p as f32))
                        .collect()
                })
                .collect()
        });
        BadugiHandBuckets {
            labels: made.clone(),
            meets: OnceLock::new(),
            share: size.iter().map(|x| (x / all.len() as f64) as f32).collect(),
            runs: runs(&labels.iter().map(|l| l.0).collect::<Vec<_>>()),
            count: [0, 1, 2, 3].map(|left| labels.iter().map(|l| l.1[left]).collect()),
            draws,
        }
    }
}

impl Meets {
    fn count(made: &Labels) -> Meets {
        let (all, cl) = (combos(), Classes::get());
        let Labels {
            labels,
            of_class,
            of,
            ..
        } = made;
        let n = labels.len();
        let mut size = vec![0f64; n];
        of.iter().for_each(|&k| size[k as usize] += 1.0);

        // Suit twins meet a whole bucket equally often, so one hand per class is enough.
        let meets: Vec<Vec<u32>> = par_fill(cl.count(), Vec::new(), |k| {
            let m = all[cl.rep[k] as usize].mask;
            let mut c = vec![0u32; n];
            for (h, &j) in all.iter().zip(of) {
                c[j as usize] += u32::from(h.mask & m == 0);
            }
            c
        });
        let mut meet = vec![0f64; n * n];
        for (k, c) in meets.iter().enumerate() {
            let i = of_class[k] as usize;
            for (x, &c) in meet[i * n..(i + 1) * n].iter_mut().zip(c) {
                *x += cl.size[k] as f64 * c as f64;
            }
        }
        let meet: Vec<f64> = (0..n * n)
            .map(|x| meet[x] / (size[x / n] * size[x % n]))
            .collect();
        let (left, right) = factor(&meet, n);
        Meets {
            itself: left.iter().zip(&right).map(|(x, y)| dot(x, y)).collect(),
            left,
            right,
        }
    }
}

/// The closest product of two thin tables to the symmetric `n` by `n` table `m`.
fn factor(m: &[f64], n: usize) -> (Vec<[f32; RANK]>, Vec<[f32; RANK]>) {
    let times = |q: &[[f64; RANK]]| -> Vec<[f64; RANK]> {
        par_fill(n, [0f64; RANK], |i| {
            let mut out = [0f64; RANK];
            for (x, row) in m[i * n..(i + 1) * n].iter().zip(q) {
                out.iter_mut().zip(row).for_each(|(o, y)| *o += x * y);
            }
            out
        })
    };
    let mut rng = Rng::new(1);
    let mut q: Vec<[f64; RANK]> = (0..n)
        .map(|_| [0; RANK].map(|_| rng.unit() - 0.5))
        .collect();
    for _ in 0..30 {
        // Repeated multiplication turns the columns towards the directions that matter most.
        q = times(&q);
        for c in 0..RANK {
            for _ in 0..2 {
                for b in 0..c {
                    let d: f64 = q.iter().map(|r| r[b] * r[c]).sum();
                    q.iter_mut().for_each(|r| r[c] -= d * r[b]);
                }
            }
            let len = q
                .iter()
                .map(|r| r[c] * r[c])
                .sum::<f64>()
                .sqrt()
                .max(1e-300);
            q.iter_mut().for_each(|r| r[c] /= len);
        }
    }
    let single = |v: &[[f64; RANK]]| v.iter().map(|r| r.map(|x| x as f32)).collect();
    (single(&times(&q)), single(&q))
}

/// Chance of each bucket after throwing `mask` from `hole`, every replacement counted.
fn after_draw(
    hole: [Card; 4],
    mask: u8,
    of: &[BadugiHandBucket],
    n: usize,
) -> Vec<(BadugiHandBucket, f32)> {
    let slots: Vec<usize> = (0..4).filter(|i| mask & (1 << i) != 0).collect();
    let live: Vec<Card> = (0..52).filter(|c| !hole.contains(c)).collect();
    let mut hits = vec![0u32; n];
    fn fill(x: &mut [Card; 4], slots: &[usize], live: &[Card], hit: &mut impl FnMut([Card; 4])) {
        let Some((&s, rest)) = slots.split_first() else {
            return hit(*x);
        };
        for (i, &c) in live.iter().enumerate() {
            x[s] = c;
            fill(x, rest, &live[i + 1..], hit);
        }
    }
    let mut total = 0u32;
    fill(&mut hole.clone(), &slots, &live, &mut |x| {
        hits[of[combo_index(x)] as usize] += 1;
        total += 1;
    });
    hits.iter()
        .enumerate()
        .filter(|x| *x.1 > 0)
        .map(|(j, &c)| (j as u16, c as f32 / total as f32))
        .collect()
}

/// The buckets for one draw limit, counted once per process.
pub(super) fn buckets(max_draw: u8) -> Arc<BadugiHandBuckets> {
    static MADE: Mutex<Vec<(u8, Arc<Labels>)>> = Mutex::new(Vec::new());
    let labels = {
        let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
        match made.iter().find(|k| k.0 == max_draw) {
            Some(k) => k.1.clone(),
            None => {
                let k = Arc::new(Labels::new(max_draw));
                made.push((max_draw, k.clone()));
                k
            }
        }
    };
    buckets_with(&labels)
}

/// The buckets of these labels, counted once per process.
pub(super) fn buckets_with(labels: &Arc<Labels>) -> Arc<BadugiHandBuckets> {
    static MADE: Mutex<Vec<Arc<BadugiHandBuckets>>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = made.iter().find(|k| k.labels.second == labels.second) {
        return k.clone();
    }
    let k = Arc::new(BadugiHandBuckets::new(labels.clone()));
    made.push(k.clone());
    k
}

// The loops a walk spends its time in. Time them in a build with one codegen unit, as releases have: with more, the
// small functions in them are not inlined and a showdown takes many times as long.

/// The factors of a range.
#[inline(never)]
pub(super) fn total(r: &[f32], right: &[[f32; RANK]]) -> [f32; RANK] {
    let mut t = [0f32; RANK];
    for (&w, x) in r.iter().zip(right).filter(|x| *x.0 != 0.0) {
        for f in 0..RANK {
            t[f] += w * x[f];
        }
    }
    t
}

/// The sum of products. In lanes: added one after another, the sum would use one of the processor's eight.
#[inline(always)]
pub(super) fn dot(a: &[f32; RANK], b: &[f32; RANK]) -> f32 {
    let mut lanes = [0f32; 8];
    for (a, b) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0) {
        for l in 0..8 {
            lanes[l] += a[l] * b[l];
        }
    }
    lanes.iter().sum()
}

/// Every bucket against one set of factors.
#[inline(never)]
pub(super) fn against_all(w: &[f32; RANK], left: &[[f32; RANK]], out: &mut [f32]) {
    out.iter_mut().zip(left).for_each(|(o, l)| *o = dot(l, w));
}

/// Buckets each alone at their strength, weakest first: what each beats.
#[inline(never)]
fn climb(
    w: &mut [f32; RANK],
    r: &[f32],
    right: &[[f32; RANK]],
    left: &[[f32; RANK]],
    win: &mut [f32],
) {
    for (((&r, y), x), o) in r.iter().zip(right).zip(left).zip(win) {
        *o = dot(x, w);
        if r != 0.0 {
            w.iter_mut().zip(y).for_each(|(w, y)| *w += r * y);
        }
    }
}

/// Buckets each alone at their strength: stop losing to one, take its own value while tied with itself, then start
/// winning against it.
#[inline(never)]
pub(super) fn sweep(
    w: &mut [f32; RANK],
    shown: &[f32],
    right: &[[f32; RANK]],
    left: &[[f32; RANK]],
    out: &mut [f32],
) {
    for (((&s, r), x), o) in shown.iter().zip(right).zip(left).zip(out) {
        let mut lanes = [0f32; 8];
        for ((w, r), x) in w
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip(r.as_chunks::<8>().0)
            .zip(x.as_chunks::<8>().0)
        {
            for l in 0..8 {
                let gain = s * r[l];
                let tie = w[l] + gain;
                lanes[l] += x[l] * tie;
                w[l] = tie + gain;
            }
        }
        *o = lanes.iter().sum();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chips that change hands whatever happens weigh the same before a draw and after it: otherwise folding, paid
    /// for before the draw, and going on, settled after it, could not be compared.
    #[test]
    fn a_draw_does_not_change_what_sunk_chips_weigh() {
        let k = buckets(3);
        // An opponent who holds low cards, and may throw some.
        let n = k.len();
        let range: Vec<f32> = k
            .share
            .iter()
            .enumerate()
            .map(|(i, s)| if i % 3 == 0 { s * i as f32 } else { 0.0 })
            .collect();
        let held = k.clear(&range);
        for left in 1..4 {
            for count in 1..4u8 {
                let mut before = vec![f32::NAN; n];
                k.before_draw(&mut before, left, count, &held, &held);
                for i in (0..n).filter(|&i| k.count[left][i] == count) {
                    assert!(
                        (before[i] - held[i]).abs() <= 1e-4 * held[i].abs(),
                        "bucket {i}: {} for {}",
                        before[i],
                        held[i]
                    );
                }
                let part = k.sent(&[vec![0f32; n], range.clone()].concat(), left, count);
                let (before, after) = (k.clear(&part), k.clear(&k.replaced(&part, left, count)));
                let mut v = after.clone();
                k.still_held(&mut v, &before, &after);
                assert!(v
                    .iter()
                    .zip(&before)
                    .all(|(v, b)| (v - b).abs() <= 1e-4 * b.abs()));
            }
        }
    }

    /// A file of one computer is read on another: the draws offered and the buckets may not depend on the processor.
    #[test]
    fn buckets_are_the_same_on_every_computer() {
        let l = Labels::new(3);
        let sum = |bytes: Vec<u8>| super::super::blueprint::checksum(&bytes);
        let got = (
            l.labels.len(),
            sum(l.second.iter().flatten().copied().collect()),
            sum(l.of.iter().flat_map(|x| x.to_le_bytes()).collect()),
        );
        assert_eq!(got, (1145, 12697504736197508521, 9040845413311772268));
    }
}
