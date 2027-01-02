//! A net that says at once what a spot after draw 2 is worth to every hand bucket of its two players, where solving it
//! ([`super::draw_two`]) takes seconds. `scripts/badugi/draw_two_net.py` trains it from [`super::lessons`] and describes the
//! net and its file; what is reckoned here is what is reckoned there, and each file brings an example to prove it.

use super::bucket_rows::add_to;
use super::hand_buckets::{buckets_with, BadugiHandBuckets};
use super::side_by_side::numbered;
use super::table::TableStrategy;
use std::path::Path;
use std::sync::Arc;
use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use theta_runtime::resources::threads;

#[cfg(feature = "gpu-cubecl")]
mod card;

const MAGIC: &[u8] = b"BADUGIN2";
/// The most bets a round in the games the lessons are of.
const BETS: u8 = 4;
/// Kinds of draws: no card to three.
const DRAWS: usize = 4;
/// What a bucket's net is told that changes with the spot: how the bucket stands, both ranges there and below it.
const TOLD: usize = 8;
/// As PyTorch's.
const NORM_EPS: f32 = 1e-5;
/// By how many pots the example's answer may differ: other processors round otherwise.
const SAME: f32 = 1e-3;

/// A spot at the start of the betting after draw 2, the first to act first.
#[derive(Clone)]
pub(super) struct Question {
    /// In big bets.
    pub pot: f32,
    /// Of 1 in all.
    pub ranges: [Vec<f32>; 2],
}

/// What a spot is worth to every bucket, in pots won from here on, against the part of the other's range it can meet.
pub(super) type Answer = [Vec<f32>; 2];

/// A product with a matrix, and a shift.
struct Linear {
    /// Input by input, so that many outputs are added up side by side.
    by_input: Vec<f32>,
    shift: Vec<f32>,
}

struct Norm {
    scale: Vec<f32>,
    shift: Vec<f32>,
}

/// Norm, product, all below 0 cut off, product; added to what came in.
struct Step {
    norm: Norm,
    up: Linear,
    down: Linear,
}

/// One step of the net of a bucket.
struct Layer {
    /// From the net of the spot: for each player a factor and a shift for every number.
    knobs: Linear,
    norm: Norm,
    product: Linear,
    /// Of what all buckets of a player say together.
    together: Linear,
}

pub struct Net {
    buckets: Arc<BadugiHandBuckets>,
    /// Buckets side by side that are counted as one where the spot is summed up.
    parts: usize,
    digest: Linear,
    first: Linear,
    middle: Vec<Step>,
    /// The part of a bucket's first product that is the same in every spot, a row a bucket.
    begin: Vec<f32>,
    /// The rest of it: what a bucket is told of the spot, and last whether it is the second player's.
    told: Linear,
    layers: Vec<Layer>,
    last: Linear,
    #[cfg(feature = "gpu-cubecl")]
    card: Option<card::Products>,
}

/// How the buckets of one player stand in a spot.
struct Stand {
    /// The share of the other's range each beats now.
    now: Vec<f32>,
    /// What each wins of the pot if those with a badugi stand pat, the others draw and nobody bets: standing pat, and
    /// drawing.
    pat: Vec<f32>,
    draw: Vec<f32>,
    /// The part of the other's range each can meet.
    met: Vec<f32>,
}

struct File<'a>(&'a [u8]);

impl File<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], Error> {
        let (now, rest) = self.0.split_at_checked(n).ok_or("the file ends early")?;
        self.0 = rest;
        Ok(now)
    }

    fn word(&mut self) -> Result<u64, Error> {
        let bytes = self.take(8)?.try_into().expect("eight bytes");
        Ok(u64::from_le_bytes(bytes))
    }

    fn floats(&mut self, n: usize) -> Result<Vec<f32>, Error> {
        let bytes = self.take(4 * n)?.as_chunks::<4>().0;
        Ok(bytes.iter().map(|b| f32::from_le_bytes(*b)).collect())
    }

    fn linear(&mut self, inputs: usize, outputs: usize) -> Result<Linear, Error> {
        let by_output = self.floats(inputs * outputs)?;
        let mut by_input = vec![0.0; by_output.len()];
        for (o, row) in by_output.chunks(inputs).enumerate() {
            for (i, x) in row.iter().enumerate() {
                by_input[i * outputs + o] = *x;
            }
        }
        Ok(Linear {
            by_input,
            shift: self.floats(outputs)?,
        })
    }

    fn norm(&mut self, n: usize) -> Result<Norm, Error> {
        Ok(Norm {
            scale: self.floats(n)?,
            shift: self.floats(n)?,
        })
    }
}

/// Numbers that are added up side by side.
const LANES: usize = 16;
/// Rows a product is taken of at once: with `LANES`, what a processor can hold at hand.
const ROWS: usize = 4;

/// The sum of `f` of every two, in as many parts side by side as fit: one after the other each would wait for the one before.
#[inline]
fn sum(a: &[f32], b: &[f32], f: impl Fn(f32, f32) -> f32) -> f32 {
    let ((a, rest), (b, rest_b)) = (a.as_chunks::<LANES>(), b.as_chunks::<LANES>());
    let mut parts = [0f32; LANES];
    for (a, b) in a.iter().zip(b) {
        for ((s, a), b) in parts.iter_mut().zip(a).zip(b) {
            *s += f(*a, *b);
        }
    }
    let rest = rest.iter().zip(rest_b).map(|(a, b)| f(*a, *b));
    parts.iter().sum::<f32>() + rest.sum::<f32>()
}

impl Linear {
    fn of(&self, x: &[f32]) -> Vec<f32> {
        let mut out = vec![0.0; self.shift.len()];
        self.add(x, &mut out);
        out
    }

    /// Adds the product of every row of `x` to that row of `out`.
    fn add(&self, x: &[f32], out: &mut [f32]) {
        let n = self.shift.len();
        let inputs = self.by_input.len() / n;
        if n == 1 {
            for (x, out) in x.chunks(inputs).zip(out) {
                *out += self.shift[0] + sum(x, &self.by_input, |x, w| x * w);
            }
            return;
        }
        let (xs, outs) = (x.chunks(ROWS * inputs), out.chunks_mut(ROWS * n));
        for (x, out) in xs.zip(outs) {
            if x.len() == ROWS * inputs && n.is_multiple_of(LANES) {
                self.rows(x, out);
            } else {
                let each = x.chunks(inputs).zip(out.chunks_mut(n));
                each.for_each(|(x, out)| self.row(x, out));
            }
        }
    }

    /// One row, some inputs at once over all outputs: what suits a wide product.
    fn row(&self, x: &[f32], out: &mut [f32]) {
        let n = out.len();
        add_to(out, &self.shift);
        let (xs, rest) = x.as_chunks::<ROWS>();
        let (by_four, by_one) = self.by_input.split_at(xs.len() * ROWS * n);
        for ([a, b, c, d], w) in xs.iter().zip(by_four.chunks_exact(ROWS * n)) {
            let (ab, cd) = w.split_at(2 * n);
            let ((wa, wb), (wc, wd)) = (ab.split_at(n), cd.split_at(n));
            for ((((o, wa), wb), wc), wd) in out.iter_mut().zip(wa).zip(wb).zip(wc).zip(wd) {
                *o += (a * wa + b * wb) + (c * wc + d * wd);
            }
        }
        for (x, w) in rest.iter().zip(by_one.chunks_exact(n)) {
            out.iter_mut().zip(w).for_each(|(o, w)| *o += x * w);
        }
    }

    /// `ROWS` rows at once, some outputs after the other.
    fn rows(&self, x: &[f32], out: &mut [f32]) {
        let n = self.shift.len();
        let (ab, cd) = x.split_at(x.len() / 2);
        let ((a, b), (c, d)) = (ab.split_at(ab.len() / 2), cd.split_at(cd.len() / 2));
        for at in (0..n).step_by(LANES) {
            let mut all = [[0f32; LANES]; ROWS];
            let inputs = a.iter().zip(b).zip(c).zip(d);
            for ((((a, b), c), d), row) in inputs.zip(self.by_input.chunks_exact(n)) {
                let row = row[at..].first_chunk::<LANES>().expect("a whole part");
                let x = [*a, *b, *c, *d];
                for r in 0..ROWS {
                    for l in 0..LANES {
                        all[r][l] += x[r] * row[l];
                    }
                }
            }
            for (out, all) in out.chunks_mut(n).zip(&all) {
                let out = out[at..].iter_mut().zip(&self.shift[at..]);
                out.zip(all).for_each(|((o, shift), s)| *o += s + shift);
            }
        }
    }
}

impl Norm {
    fn apply(&self, x: &mut [f32]) {
        let n = x.len() as f32;
        let mean = sum(x, x, |x, _| x) / n;
        let spread = sum(x, x, |x, _| (x - mean) * (x - mean)) / n;
        let by = 1.0 / (spread + NORM_EPS).sqrt();
        let scaled = x.iter_mut().zip(&self.scale).zip(&self.shift);
        scaled.for_each(|((x, a), b)| *x = (*x - mean) * by * a + b);
    }
}

impl Net {
    /// The net of the file for the game of `strategy`, which must be the one the lessons are of.
    pub fn open_for(strategy: &TableStrategy, path: &Path) -> Result<Net, Error> {
        if !Self::knows(strategy) {
            return Err(err!(
                "the net knows only games of {BETS} bets a round in which nobody is ever all in"
            ));
        }
        Self::open(path, buckets_with(&strategy.labels))
    }

    /// Whether the lessons are of the game of `strategy`.
    pub fn knows(strategy: &TableStrategy) -> bool {
        let spec = strategy.spec();
        spec.never_all_in() && spec.max_bets == BETS
    }

    /// The net of the file, for hands grouped as in `buckets`.
    fn open(path: &Path, buckets: Arc<BadugiHandBuckets>) -> Result<Net, Error> {
        let bytes = std::fs::read(path).context(path.display())?;
        Self::read(&bytes, buckets).context(path.display())
    }

    fn read(bytes: &[u8], buckets: Arc<BadugiHandBuckets>) -> Result<Net, Error> {
        let mut file = File(bytes);
        if file.take(MAGIC.len())? != MAGIC {
            return Err("not a net of badugi spots".into());
        }
        let n = buckets.len();
        let net = Self::parse(&mut file, buckets)?;
        let pot = file.floats(1)?[0];
        let ranges = [file.floats(n)?, file.floats(n)?];
        let want = [file.floats(n)?, file.floats(n)?].concat();
        if !file.0.is_empty() {
            return Err("more in the file than a net".into());
        }
        let got = net.one(&Question { pot, ranges }).concat();
        let far = got.iter().zip(&want).map(|(x, y)| (x - y).abs());
        // What is no number must not pass.
        if !far.clone().all(|x| x <= SAME) {
            let most = far.fold(0.0, f32::max);
            return Err(err!("the net's own example comes out {most} pots off"));
        }
        Ok(net)
    }

    /// The net alone, without the example that proves it.
    fn parse(file: &mut File, buckets: Arc<BadugiHandBuckets>) -> Result<Net, Error> {
        let (print, n) = (file.word()?, file.word()? as usize);
        if (print, n) != (buckets.labels.print(), buckets.len()) {
            return Err("a net for hands grouped in another way".into());
        }
        let mut shape = [0; 7];
        for x in &mut shape {
            *x = file.word()? as usize;
        }
        let [wide, steps, parts, digest, d, layers, mark] = shape;
        let fits = |x: usize, most: usize| (1..=most).contains(&x);
        if !(fits(wide, 1 << 14) && fits(d, 1 << 12) && fits(parts, n) && fits(digest, 1 << 12))
            || steps > 64
            || layers > 64
            || mark > 1 << 12
        {
            return Err(err!("a net of the shape {shape:?}"));
        }
        let marks = file.floats(n * mark)?;
        let digested = file.linear(n, digest)?;
        let first = file.linear(4 * parts + 6 + 2 * digest, wide)?;
        let middle = (0..steps)
            .map(|_| {
                Ok(Step {
                    norm: file.norm(wide)?,
                    up: file.linear(wide, wide)?,
                    down: file.linear(wide, wide)?,
                })
            })
            .collect::<Result<_, Error>>()?;
        // What a bucket is told: how it stands, what it is, its mark, and whose it is.
        let start = file.linear(TOLD + DRAWS + 1 + mark + 1, d)?;
        let count = &buckets.count[1];
        let mut begin = vec![0.0; n * d];
        for (i, row) in begin.chunks_mut(d).enumerate() {
            let mut same = vec![0.0; TOLD + DRAWS + 1];
            same[TOLD + usize::from(count[i])] = 1.0;
            same[TOLD + DRAWS] = i as f32 / n as f32;
            same.extend(&marks[i * mark..(i + 1) * mark]);
            same.push(0.0);
            start.add(&same, row);
        }
        let (told, whose) = (
            &start.by_input[..TOLD * d],
            &start.by_input[(TOLD + DRAWS + 1 + mark) * d..],
        );
        Ok(Net {
            parts,
            digest: digested,
            first,
            middle,
            begin,
            told: Linear {
                by_input: [told, whose].concat(),
                shift: vec![0.0; d],
            },
            layers: (0..layers)
                .map(|_| {
                    Ok(Layer {
                        knobs: file.linear(wide, 4 * d)?,
                        norm: file.norm(d)?,
                        product: file.linear(d, d)?,
                        together: file.linear(d, d)?,
                    })
                })
                .collect::<Result<_, Error>>()?,
            last: file.linear(d, 1)?,
            #[cfg(feature = "gpu-cubecl")]
            card: None,
            buckets,
        })
    }

    /// The same net, which answers on the graphics card from here on, where this program has one built in.
    pub fn on_card(self) -> Result<Net, Error> {
        #[cfg(feature = "gpu-cubecl")]
        return Ok(Net {
            card: Some(card::Products::new(&self)?),
            ..self
        });
        #[cfg(not(feature = "gpu-cubecl"))]
        Ok(self)
    }

    /// The answers to many questions, side by side. What a card fails to answer, the processor does.
    pub(super) fn answers(&self, all: &[Question]) -> Vec<Answer> {
        #[cfg(feature = "gpu-cubecl")]
        if let Some(card) = &self.card {
            match card.answers(self, all) {
                Ok(said) => return said,
                Err(e) => eprintln!("the net goes on without the card: {e:?}"),
            }
        }
        numbered(all.len(), threads(), |i| self.one(&all[i]))
    }

    fn one(&self, x: &Question) -> Answer {
        let stands = self.stands(x);
        let spot = self.spot(&self.seen(x, &stands));
        let knobs: Vec<_> = self.layers.iter().map(|l| l.knobs.of(&spot)).collect();
        let said = [0, 1].map(|p| {
            let told = self.told(p, x, &stands[p]);
            self.bucket_values(p, &x.ranges[p], &told, &knobs)
        });
        answer(x, &stands, said)
    }

    /// How the buckets of both players stand.
    fn stands(&self, x: &Question) -> [Stand; 2] {
        [0, 1].map(|p| self.stand(&x.ranges[1 - p]))
    }

    /// What the net of the spot is told.
    fn seen(&self, x: &Question, stands: &[Stand; 2]) -> Vec<f32> {
        let (n, count) = (self.buckets.len(), &self.buckets.count[1]);
        let counted = |range: &[f32]| {
            let mut parts = vec![0.0; self.parts];
            for (i, r) in range.iter().enumerate() {
                parts[i * self.parts / n] += 8.0 * r;
            }
            parts
        };
        let mut seen: Vec<f32> = x.ranges.iter().flat_map(|r| counted(r)).collect();
        seen.extend(x.ranges.iter().flat_map(|r| counted(&self.after_draw(r))));
        for range in &x.ranges {
            let pat = range.iter().zip(count).filter(|x| *x.1 == 0);
            seen.push(pat.map(|x| x.0).sum());
        }
        for (range, stand) in x.ranges.iter().zip(stands) {
            seen.push(range.iter().zip(&stand.met).map(|(r, m)| r * m).sum());
        }
        seen.extend([x.pot.ln(), 1.0 / x.pot]);
        for range in &x.ranges {
            let digest = self.digest.of(&self.held(range));
            seen.extend(digest.iter().map(|x| x / 8.0));
        }
        seen
    }

    /// The spot summed up, for the nets of all buckets, from what is [`Self::seen`] of it.
    fn spot(&self, seen: &[f32]) -> Vec<f32> {
        let mut now = self.first.of(seen);
        for step in &self.middle {
            let mut up = now.clone();
            step.norm.apply(&mut up);
            let mut up = step.up.of(&up);
            up.iter_mut().for_each(|x| *x = x.max(0.0));
            step.down.add(&up, &mut now);
        }
        now
    }

    /// What the net of a bucket is told of the spot, for every bucket of player `p`.
    fn told(&self, p: usize, x: &Question, stand: &Stand) -> Vec<f32> {
        let (own, other) = (&x.ranges[p], &x.ranges[1 - p]);
        let (held, others) = (self.held(own), self.held(other));
        let (mut weaker, mut others_weaker) = (0.0, 0.0);
        let mut told = Vec::with_capacity(own.len() * (TOLD + 1));
        for i in 0..own.len() {
            weaker += own[i];
            others_weaker += other[i];
            told.extend([
                stand.now[i],
                stand.pat[i],
                stand.draw[i],
                stand.met[i],
                held[i] / 3.0,
                others[i] / 3.0,
                weaker,
                others_weaker,
                p as f32,
            ]);
        }
        told
    }

    /// What the net of a bucket answers, for every bucket of player `p`. `knobs`: of every layer, as the spot turns them.
    fn bucket_values(&self, p: usize, own: &[f32], told: &[f32], knobs: &[Vec<f32>]) -> Vec<f32> {
        let d = self.told.shift.len();
        let mut y = self.begin.clone();
        self.told.add(told, &mut y);
        let (mut turned, mut more) = (vec![0.0; ROWS * d], vec![0.0; ROWS * d]);
        for (layer, knobs) in self.layers.iter().zip(knobs) {
            let (by, to) = knobs[2 * d * p..2 * d * (p + 1)].split_at(d);
            let mut all = vec![0.0; d];
            for (some, own) in y.chunks_mut(ROWS * d).zip(own.chunks(ROWS)) {
                let (turned, more) = (&mut turned[..some.len()], &mut more[..some.len()]);
                for (turned, row) in turned.chunks_mut(d).zip(some.chunks(d)) {
                    for (((t, y), by), to) in turned.iter_mut().zip(row).zip(by).zip(to) {
                        *t = y * (1.0 + by) + to;
                    }
                    layer.norm.apply(turned);
                }
                more.fill(0.0);
                layer.product.add(turned, more);
                for ((row, more), r) in some.chunks_mut(d).zip(more.chunks(d)).zip(own) {
                    for ((y, more), all) in row.iter_mut().zip(more).zip(&mut all) {
                        *y += more.max(0.0);
                        *all += r * *y;
                    }
                }
            }
            let all = layer.together.of(&all);
            y.chunks_mut(d).for_each(|row| add_to(row, &all));
        }
        let mut own = vec![0.0; own.len()];
        self.last.add(&y, &mut own);
        own
    }

    /// How much of a range each bucket is, where 1 is an even share.
    fn held(&self, range: &[f32]) -> Vec<f32> {
        let n = range.len() as f32;
        range.iter().map(|r| (r * n).min(50.0).sqrt()).collect()
    }

    /// A range after the last draw, when those with a badugi stand pat and the others draw.
    fn after_draw(&self, range: &[f32]) -> Vec<f32> {
        let count = &self.buckets.count[1];
        let who = |pat: bool| -> Vec<f32> {
            let of = range.iter().zip(count);
            of.map(|(r, &c)| if (c == 0) == pat { *r } else { 0.0 })
                .collect()
        };
        let mut ends = self.buckets.replaced(&who(false), 1, 1);
        ends.iter_mut().zip(who(true)).for_each(|(x, r)| *x += r);
        ends
    }

    fn stand(&self, other: &[f32]) -> Stand {
        let (buckets, left) = (&*self.buckets, 1);
        let mut met = buckets.clear(other);
        met.iter_mut().for_each(|x| *x = x.max(1e-3));
        let wins = |held: &[f32]| -> Vec<f32> {
            let net = buckets.settle(None, Some(held));
            let won = net.iter().zip(&met).map(|(x, m)| (1.0 + x / m) / 2.0);
            won.collect()
        };
        let pat = wins(&self.after_draw(other));
        let drawn = |(i, &c): (usize, &u8)| {
            let to = buckets.draws[left][i].iter();
            if c == 0 {
                pat[i]
            } else {
                to.map(|&(j, p)| p * pat[j as usize]).sum()
            }
        };
        let draw = buckets.count[left].iter().enumerate().map(drawn).collect();
        Stand {
            now: wins(other),
            pat,
            draw,
            met,
        }
    }
}

/// From what the nets of all buckets say: that is how much more the spot is worth than if nobody bets, and then both are
/// moved by the same, as what the two win together, as often as each bucket is held and can meet the other, is one pot.
fn answer(x: &Question, stands: &[Stand; 2], mut said: Answer) -> Answer {
    let (mut all, mut won) = (0.0, 0.0);
    for ((values, range), stand) in said.iter_mut().zip(&x.ranges).zip(stands) {
        let plain = stand.pat.iter().zip(&stand.draw);
        for ((v, (pat, draw)), (r, met)) in values
            .iter_mut()
            .zip(plain)
            .zip(range.iter().zip(&stand.met))
        {
            *v += (pat + draw) / 2.0;
            all += r * met / 2.0;
            won += r * met * *v;
        }
    }
    let short = (1.0 - won / all) / 2.0;
    said.iter_mut().flatten().for_each(|x| *x += short);
    said
}

/// The file of a net that says nothing of its own, so that how the buckets stand is its answer, with this example.
#[cfg(test)]
fn silent_file(b: Arc<BadugiHandBuckets>, example: impl Fn(&Net, &Question) -> Answer) -> Vec<u8> {
    let n = b.len();
    let (wide, parts, digest, d) = (2, 3, 2, 2);
    let weights = (n + 1) * digest
        + (4 * parts + 6 + 2 * digest + 1) * wide
        + (TOLD + DRAWS + 1 + 1 + 1) * d
        + (d + 1);
    let mut file = MAGIC.to_vec();
    for x in [
        b.labels.print(),
        n as u64,
        wide as u64,
        0,
        parts as u64,
        digest as u64,
        d as u64,
        0,
        0,
    ] {
        file.extend(x.to_le_bytes());
    }
    file.extend(vec![0u8; 4 * weights]);
    let question = Question {
        pot: 3.0,
        ranges: [b.share.clone(), b.share.clone()],
    };
    let nothing = |inputs: usize, n: usize| Linear {
        by_input: vec![0.0; inputs * n],
        shift: vec![0.0; n],
    };
    let net = Net {
        parts,
        digest: nothing(b.len(), digest),
        first: nothing(4 * parts + 6 + 2 * digest, wide),
        middle: vec![],
        begin: vec![0.0; n * d],
        told: nothing(TOLD + 1, d),
        layers: vec![],
        last: nothing(d, 1),
        #[cfg(feature = "gpu-cubecl")]
        card: None,
        buckets: b,
    };
    let answer = example(&net, &question);
    for x in [
        vec![question.pot],
        question.ranges.concat(),
        answer.concat(),
    ] {
        file.extend(x.iter().flat_map(|x| x.to_le_bytes()));
    }
    file
}

/// A net without an opinion ([`silent_file`]).
#[cfg(test)]
pub(super) fn silent(buckets: Arc<BadugiHandBuckets>) -> Net {
    let file = silent_file(buckets.clone(), |net, x| net.one(x));
    Net::read(&file, buckets).unwrap()
}

#[cfg(test)]
mod tests {
    use super::super::hand_buckets::buckets;
    use super::*;

    #[test]
    fn a_net_proves_itself_and_shares_out_the_pot() {
        let file = silent_file(buckets(3), |net, x| net.one(x));
        let net = Net::read(&file, buckets(3)).unwrap();
        let b = buckets(3);
        let x = Question {
            pot: 5.0,
            ranges: [b.share.clone(), b.share.iter().rev().copied().collect()],
        };
        let [a, c] = &net.answers(&[x.clone(), x.clone(), x.clone()])[2];
        let of = |p: usize, v: &[f32]| -> f32 {
            let met = b.clear(&x.ranges[1 - p]);
            (0..v.len()).map(|i| x.ranges[p][i] * met[i] * v[i]).sum()
        };
        let all = of(0, &vec![1.0; a.len()]);
        assert!(((of(0, a) + of(1, c)) / all - 1.0).abs() < 1e-3);
        // The best hand wins the most.
        let best = a.len() - 1;
        assert!(a[best] > 0.8 && a[0] < 0.5, "{} {}", a[best], a[0]);

        let wrong = silent_file(buckets(3), |net, x| {
            net.one(x).map(|v| v.iter().map(|v| v + 0.01).collect())
        });
        assert!(Net::read(&wrong, buckets(3)).is_err());
        assert!(Net::read(&file[..file.len() - 4], buckets(3)).is_err());
    }

    /// 2-max is played with eight bets a round, which no lesson is of.
    #[test]
    fn a_net_is_not_asked_about_another_game() {
        use crate::solve::table::{TableSpec, TableTrainer};
        let mut t = TableTrainer::new(TableSpec::kept_with(2, 60)).unwrap();
        t.train(1, 2);
        let strategy = t.strategy();
        assert!(strategy.spec().never_all_in());
        let refused = Net::open_for(&strategy, Path::new("no such file"));
        let why = refused.err().unwrap().to_string();
        assert!(why.contains("4 bets"), "{why}");
    }

    /// A net of every part, its weights picked blindly.
    #[cfg(feature = "gpu-cubecl")]
    fn blind(b: &Arc<BadugiHandBuckets>) -> Net {
        let n = b.len();
        let (wide, steps, parts, digest, d, layers, mark) = (20, 2, 3, 5, 24, 2, 3);
        let linear = |inputs: usize, outputs: usize| (inputs + 1) * outputs;
        let weights = n * mark
            + linear(n, digest)
            + linear(4 * parts + 6 + 2 * digest, wide)
            + steps * (2 * wide + 2 * linear(wide, wide))
            + linear(TOLD + DRAWS + 1 + mark + 1, d)
            + layers * (linear(wide, 4 * d) + 2 * d + 2 * linear(d, d))
            + linear(d, 1);
        let mut file = MAGIC.to_vec();
        for x in [
            b.labels.print() as usize,
            n,
            wide,
            steps,
            parts,
            digest,
            d,
            layers,
            mark,
        ] {
            file.extend((x as u64).to_le_bytes());
        }
        let mut rng = crate::hands::draw_value::Rng::new(5);
        let blind = (0..weights).map(|_| (rng.unit() - 0.5) as f32 / 3.0);
        file.extend(blind.flat_map(f32::to_le_bytes));
        // Without an example.
        let mut rest = File(&file[8..]);
        Net::parse(&mut rest, b.clone()).unwrap()
    }

    /// The card answers as the processor does, more spots than it takes at once.
    #[cfg(feature = "gpu-cubecl")]
    #[test]
    fn a_card_answers_as_the_processor() {
        let b = buckets(3);
        let trained = std::env::var("NET").map(|x| Net::open(Path::new(&x), b.clone()).unwrap());
        let net = trained.unwrap_or_else(|_| blind(&b));
        let n = b.len();
        let spots: Vec<Question> = (0..100)
            .map(|i| {
                let range = |sharp: f32| -> Vec<f32> {
                    let of = |j: usize| b.share[j] * (sharp * j as f32 / n as f32).exp();
                    let all: f32 = (0..n).map(of).sum();
                    (0..n).map(|j| of(j) / all).collect()
                };
                Question {
                    pot: 1.0 + i as f32 / 10.0,
                    ranges: [range(i as f32 / 8.0), range(-(i as f32) / 20.0)],
                }
            })
            .collect();
        let want = net.answers(&spots);
        let net = net.on_card().unwrap();
        net.card
            .as_ref()
            .unwrap()
            .answers(&net, &spots[..2])
            .unwrap();
        let at = std::time::Instant::now();
        let got = net.card.as_ref().unwrap().answers(&net, &spots).unwrap();
        eprintln!("100 answers of the card in {:?}", at.elapsed());
        let all = |x: &[Answer]| x.iter().flatten().flatten().copied().collect::<Vec<_>>();
        let (want, got) = (all(&want), all(&got));
        assert_eq!(want.len(), got.len());
        let far = want.iter().zip(&got).map(|(x, y)| (x - y).abs());
        // What is no number must not pass.
        assert!(far.clone().all(|x| x < 1e-4), "{}", far.fold(0.0, f32::max));
        let spread = want.iter().fold(0.0f32, |x, y| x.max(y.abs()));
        assert!(spread > 0.5, "{spread}");
    }

    /// A net made by `draw_two_net.py`, in NET.
    #[test]
    #[ignore = "needs the file of a net"]
    fn a_trained_net_is_read() {
        let file = std::env::var("NET").unwrap();
        let b = buckets(3);
        let net = Net::open(Path::new(&file), b.clone()).unwrap();
        let x = Question {
            pot: 3.0,
            ranges: [b.share.clone(), b.share.clone()],
        };
        let many = vec![x; 144];
        let at = std::time::Instant::now();
        net.answers(&many);
        eprintln!("144 answers in {:?}", at.elapsed());
    }
}
