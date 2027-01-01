//! Hands grouped into buckets: the same live cards (ranks), and the same number of cards thrown by the draw offered
//! beside standing pat. What the range trainers know about hands is here: how buckets meet, draw and compare.

use super::bucket_rows::{add_to, sample};
use super::pairs::second_choice;
use super::tree::Act;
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

/// How often, at least, each number of cards is tried when the trained player's own draw is sampled.
const DRAW_FLOOR: f32 = 0.3;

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

/// A walk from one number of cards on, by either trainer.
pub(super) trait After {
    type Update;
    /// What it is worth to every bucket of the trained player.
    fn walk(&self, rng: &mut Rng, out: &mut Vec<Self::Update>) -> Vec<f32>;
    /// Notes for later what it was worth, against a range that weighs `weight`.
    fn learn(&self, worth: &[f32], weight: f32, out: &mut Vec<Self::Update>);
    /// Adds `times` times what it is expected to be worth.
    fn guess(&self, to: &mut [f32], times: f32);
}

/// A trained player's draw.
pub(super) struct OwnDraw<'a> {
    /// Draws left, and the most cards of one.
    pub left: usize,
    pub most: u8,
    /// With so many draws left or more one number of cards is tried for all hands at once. 0: never.
    pub sample_from: u8,
    /// What the range it plays against weighs, and the chance of each bucket to share no card with it.
    pub weight: f32,
    pub clear: &'a [f32],
    /// How often every bucket stands pat and draws.
    pub chances: &'a [f32],
}

/// Neighbouring buckets: their part of a range, and their factors.
pub(super) struct Part<'a> {
    pub range: &'a [f32],
    pub right: &'a [[f32; RANK]],
    pub left: &'a [[f32; RANK]],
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

    /// How many hands each bucket has.
    pub fn hands(&self) -> Vec<f64> {
        let mut hands = vec![0.0; self.len()];
        self.of.iter().for_each(|&k| hands[k as usize] += 1.0);
        hands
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
        self.by_strength(r, |at, x, gain| {
            let Some(gain) = gain else {
                w = climb(w, &x, &mut win[at.clone()]);
                // Alone at its strength, a bucket ties with itself.
                for ((t, r), x) in tie[at.clone()].iter_mut().zip(x.range).zip(&m.itself[at]) {
                    *t = r * x;
                }
                return;
            };
            against_all(&w, x.left, &mut win[at.clone()]);
            against_all(&gain, x.left, &mut tie[at]);
            add_to(&mut w, &gain);
        });
        let mut all = vec![0f32; self.len()];
        against_all(&w, &m.left, &mut all);
        Met { win, tie, all }
    }

    /// Goes through a range from weak to strong, neighbours together as in `runs`: where they are, what is known of them, and,
    /// where they are all of one strength, their factors.
    #[inline(always)]
    fn by_strength(
        &self,
        range: &[f32],
        mut see: impl FnMut(std::ops::Range<usize>, Part, Option<[f32; RANK]>),
    ) {
        let m = self.meets();
        for run in &self.runs {
            let at = run.buckets.clone();
            let part = Part {
                range: &range[at.clone()],
                right: &m.right[at.clone()],
                left: &m.left[at.clone()],
            };
            let gain = run.tied.then(|| total(part.range, part.right));
            see(at, part, gain);
        }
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
        self.by_strength(shown, |at, x, gain| {
            let Some(gain) = gain else {
                w = sweep(w, &x, &mut out[at]);
                return;
            };
            add_to(&mut w, &gain);
            against_all(&w, x.left, &mut out[at]);
            add_to(&mut w, &gain);
        });
        out
    }

    /// Values `after` a draw, for every bucket that throws `count` cards to get there. Whoever holds a hand now holds
    /// it against the opponents' cards of now: `clear` is the chance of each bucket to share none with them. The draw
    /// cannot change that chance, as new cards come from a deck without the opponents' cards. So the values are
    /// averaged over the hands such a deck gives.
    fn before_draw(&self, out: &mut [f32], left: usize, count: u8, after: &[f32], clear: &[f32]) {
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

    /// The worth of standing pat and of drawing, from that `after` each number of cards, none first.
    #[inline]
    pub fn draw_choices(
        &self,
        left: usize,
        clear: &[f32],
        after: impl Iterator<Item = Vec<f32>>,
    ) -> Vec<f32> {
        let k = self.len();
        let mut worth = vec![0f32; 2 * k];
        let (pat, drawn) = worth.split_at_mut(k);
        for (count, after) in (0u8..).zip(after) {
            if count == 0 {
                pat.copy_from_slice(&after);
            } else {
                self.before_draw(drawn, left, count, &after, clear);
            }
        }
        worth
    }

    /// [`Self::before_draw`] when the opponent draws: `before` and `after` are each bucket's chances to share no card with them.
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

    /// The part of a range that does `act`, choice `choice` of its decision (`took` as in [`Self::sent`]).
    pub fn part(&self, took: &[f32], left: usize, choice: usize, act: Act) -> Vec<f32> {
        let k = self.len();
        match act {
            Act::Draw(count) => self.sent(took, left, count),
            Act::Bet(_) => took[choice * k..(choice + 1) * k].to_vec(),
        }
    }

    /// What standing pat and drawing are worth to a trained player. `next`: what follows a number of cards.
    #[inline]
    pub fn own_draw<A: After>(
        &self,
        draw: &OwnDraw,
        next: impl Fn(u8) -> A,
        rng: &mut Rng,
        out: &mut Vec<A::Update>,
    ) -> Vec<f32> {
        let &OwnDraw { left, weight, .. } = draw;
        let sampled = draw.sample_from > 0 && left >= draw.sample_from as usize;
        let only = sampled.then(|| self.number_drawn(draw, rng));
        let after = (0..=draw.most).map(|count| {
            let next = next(count);
            let Some((one, often)) = only else {
                return next.walk(rng, out);
            };
            // The guess stands in where a number is not followed and is taken out again where it is, so any guess leaves
            // the mean right.
            let mut worth = vec![0f32; self.len()];
            if count as usize != one {
                next.guess(&mut worth, weight);
                return worth;
            }
            next.guess(&mut worth, weight - weight / often);
            let found = next.walk(rng, out);
            next.learn(&found, weight, out);
            let all = worth.iter_mut().zip(&found);
            all.for_each(|(w, g)| *w += g / often);
            worth
        });
        self.draw_choices(left, draw.clear, after)
    }

    /// One number of cards for all hands at once, as often as a random hand picks it, and its chance.
    fn number_drawn(&self, draw: &OwnDraw, rng: &mut Rng) -> (usize, f32) {
        let (pat, drawn) = draw.chances.split_at(self.len());
        let counts = &self.count[draw.left];
        let mut mass = [0f32; 5];
        for (((share, pat), drawn), &count) in self.share.iter().zip(pat).zip(drawn).zip(counts) {
            mass[0] += share * pat;
            mass[count as usize] += share * drawn;
        }
        sample(rng, &mass[..=draw.most as usize], DRAW_FLOOR)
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
        let (n, size) = (labels.len(), made.hands());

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
        let (n, size) = (labels.len(), made.hands());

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

// The loops a walk spends its time in. Time them in a build with one codegen unit, as releases have: with more, small
// functions in them may not be inlined, and a showdown then takes twice as long. So the innermost loops count
// and zip nothing, and sum in an array of their own, which nothing else can point to.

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
    for c in 0..RANK / 8 {
        for l in 0..8 {
            lanes[l] += a[c * 8 + l] * b[c * 8 + l];
        }
    }
    lanes.iter().sum()
}

/// Every bucket against one set of factors.
#[inline(never)]
pub(super) fn against_all(w: &[f32; RANK], left: &[[f32; RANK]], out: &mut [f32]) {
    out.iter_mut().zip(left).for_each(|(o, l)| *o = dot(l, w));
}

/// Goes through buckets each alone at their strength, weakest first, with the factors `w`: `pass` gives what one comes to
/// from how much of it there is and its right and left factors, and takes it into `w`.
#[inline(always)]
fn one_by_one(
    mut w: [f32; RANK],
    part: &Part,
    out: &mut [f32],
    pass: impl Fn(&mut [f32; RANK], f32, &[f32; RANK], &[f32; RANK]) -> f32,
) -> [f32; RANK] {
    let all = part.range.iter().zip(part.right).zip(part.left);
    for (((&r, right), left), o) in all.zip(out) {
        *o = pass(&mut w, r, right, left);
    }
    w
}

/// What each beats.
#[inline(never)]
fn climb(w: [f32; RANK], part: &Part, win: &mut [f32]) -> [f32; RANK] {
    one_by_one(w, part, win, |w, r, right, left| {
        let beaten = dot(left, w);
        if r != 0.0 {
            for f in 0..RANK {
                w[f] += r * right[f];
            }
        }
        beaten
    })
}

/// Stop losing to one, take its own value while tied with itself, then start winning against it.
#[inline(never)]
pub(super) fn sweep(w: [f32; RANK], shown: &Part, out: &mut [f32]) -> [f32; RANK] {
    one_by_one(w, shown, out, |w, s, right, left| {
        let mut lanes = [0f32; 8];
        for c in 0..RANK / 8 {
            for l in 0..8 {
                let f = c * 8 + l;
                let gain = s * right[f];
                let tie = w[f] + gain;
                lanes[l] += left[f] * tie;
                w[f] = tie + gain;
            }
        }
        lanes.iter().sum()
    })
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
