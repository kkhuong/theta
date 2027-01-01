//! A net that says at once what a spot after draw 2 is worth to every hand bucket of its two players, where solving it
//! ([`super::draw_two`]) takes seconds. `scripts/badugi/draw_two_net.py` trains it from [`super::lessons`] and describes the
//! net and its file; what is reckoned here is what is reckoned there, and each file brings an example to prove it.

use super::hand_buckets::BadugiHandBuckets;
use std::path::Path;
use std::sync::Arc;
use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use theta_runtime::resources::threads;

const MAGIC: &[u8] = b"BADUGIN1";
/// Plain numbers of every bucket, beside what the net says by itself.
const PLAIN: usize = 4;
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
    /// Input by input, so that an input of 0 costs nothing, and half of them are.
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

pub(super) struct Net {
    buckets: Arc<BadugiHandBuckets>,
    first: Linear,
    middle: Vec<Step>,
    last: Norm,
    own: Linear,
    counts: Linear,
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

impl Linear {
    fn of(&self, x: &[f32]) -> Vec<f32> {
        let mut out = self.shift.clone();
        let rows = self.by_input.chunks_exact(out.len());
        for (&x, row) in x.iter().zip(rows).filter(|x| *x.0 != 0.0) {
            out.iter_mut().zip(row).for_each(|(o, w)| *o += x * w);
        }
        out
    }
}

impl Norm {
    fn of(&self, x: &[f32]) -> Vec<f32> {
        let n = x.len() as f32;
        let mean = x.iter().sum::<f32>() / n;
        let spread = x.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n;
        let by = 1.0 / (spread + NORM_EPS).sqrt();
        let scaled = x.iter().zip(&self.scale).zip(&self.shift);
        scaled.map(|((x, a), b)| (x - mean) * by * a + b).collect()
    }
}

impl Net {
    /// The net of the file, for hands grouped as in `buckets`.
    pub fn open(path: &Path, buckets: Arc<BadugiHandBuckets>) -> Result<Net, Error> {
        let bytes = std::fs::read(path).context(path.display())?;
        Self::read(&bytes, buckets).context(path.display())
    }

    fn read(bytes: &[u8], buckets: Arc<BadugiHandBuckets>) -> Result<Net, Error> {
        let mut file = File(bytes);
        if file.take(MAGIC.len())? != MAGIC {
            return Err("not a net of badugi spots".into());
        }
        let (print, n) = (file.word()?, file.word()? as usize);
        if (print, n) != (buckets.labels.print(), buckets.len()) {
            return Err("a net for hands grouped in another way".into());
        }
        let (width, steps) = (file.word()? as usize, file.word()? as usize);
        if !(1..=1 << 14).contains(&width) || steps > 64 {
            return Err(err!("a net {width} wide with {steps} steps"));
        }
        let net = Net {
            buckets,
            first: file.linear(2 * n + 2, width)?,
            middle: (0..steps)
                .map(|_| {
                    Ok(Step {
                        norm: file.norm(width)?,
                        up: file.linear(width, width)?,
                        down: file.linear(width, width)?,
                    })
                })
                .collect::<Result<_, Error>>()?,
            last: file.norm(width)?,
            own: file.linear(width, 2 * n)?,
            counts: file.linear(width, 2 * (PLAIN + 1))?,
        };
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

    /// The answers to many questions, side by side.
    pub fn answers(&self, all: &[Question]) -> Vec<Answer> {
        let part = all.len().div_ceil(threads()).max(1);
        std::thread::scope(|sc| {
            let running: Vec<_> = all
                .chunks(part)
                .map(|some| sc.spawn(|| some.iter().map(|x| self.one(x)).collect::<Vec<_>>()))
                .collect();
            let done = running.into_iter();
            done.flat_map(|x| x.join().expect("a thread of the net"))
                .collect()
        })
    }

    fn one(&self, x: &Question) -> Answer {
        let n = self.buckets.len();
        let held = |r: &f32| (r * n as f32).min(50.0).sqrt();
        let mut seen: Vec<f32> = x.ranges.iter().flatten().map(held).collect();
        seen.extend([x.pot.ln(), 1.0 / x.pot]);
        let mut now = self.first.of(&seen);
        for step in &self.middle {
            let mut up = step.up.of(&step.norm.of(&now));
            up.iter_mut().for_each(|x| *x = x.max(0.0));
            let more = step.down.of(&up);
            now.iter_mut().zip(more).for_each(|(x, y)| *x += y);
        }
        let now = self.last.of(&now);
        let (own, counts) = (self.own.of(&now), self.counts.of(&now));

        // How often each bucket is held and can meet the other, and what the two then win together: one pot.
        let (mut all, mut won) = (0.0, 0.0);
        let mut out = [0, 1].map(|p| {
            let plain = self.plain(&x.ranges[1 - p]);
            let (counts, own) = (&counts[p * (PLAIN + 1)..], &own[p * n..]);
            let value = |i: usize| {
                let plain = plain.each_ref().map(|x| x[i]);
                let counted = plain.iter().zip(&counts[1..]).map(|(x, c)| x * c);
                own[i] + counts[0] + counted.sum::<f32>() + (plain[1] + plain[2]) / 2.0
            };
            let values: Vec<f32> = (0..n).map(value).collect();
            for ((v, r), met) in values.iter().zip(&x.ranges[p]).zip(&plain[3]) {
                all += r * met / 2.0;
                won += r * met * v;
            }
            values
        });
        let short = (1.0 - won / all) / 2.0;
        out.iter_mut().flatten().for_each(|x| *x += short);
        out
    }

    /// The share of the other's range each bucket beats now; what it wins of the pot if those with a badugi stand pat, the
    /// others draw and nobody bets, standing pat and drawing; and the part of the other's range it can meet.
    fn plain(&self, other: &[f32]) -> [Vec<f32>; PLAIN] {
        let (buckets, left) = (&*self.buckets, 1);
        let count = &buckets.count[left];
        let mut met = buckets.clear(other);
        met.iter_mut().for_each(|x| *x = x.max(1e-3));
        let wins = |held: &[f32]| -> Vec<f32> {
            let net = buckets.settle(None, Some(held));
            let won = net.iter().zip(&met).map(|(x, m)| (1.0 + x / m) / 2.0);
            won.collect()
        };
        let who = |pat: bool| -> Vec<f32> {
            let of = other.iter().zip(count);
            of.map(|(r, &c)| if (c == 0) == pat { *r } else { 0.0 })
                .collect()
        };
        let mut ends = buckets.replaced(&who(false), left, 1);
        ends.iter_mut().zip(who(true)).for_each(|(x, r)| *x += r);
        let stand = wins(&ends);
        let drawn = |(i, &c): (usize, &u8)| {
            let to = buckets.draws[left][i].iter();
            if c == 0 {
                stand[i]
            } else {
                to.map(|&(j, p)| p * stand[j as usize]).sum()
            }
        };
        let draw = count.iter().enumerate().map(drawn).collect();
        [wins(other), stand, draw, met]
    }
}

/// The file of a net that says nothing of its own, so that the plain numbers are its answer, with this example.
#[cfg(test)]
fn silent_file(b: Arc<BadugiHandBuckets>, example: impl Fn(&Net, &Question) -> Answer) -> Vec<u8> {
    let (n, width) = (b.len(), 2);
    let weights = (2 * n + 2) * width
        + width
        + 2 * width
        + 2 * n * (width + 1)
        + 2 * (PLAIN + 1) * (width + 1);
    let mut file = MAGIC.to_vec();
    for x in [b.labels.print(), n as u64, width as u64, 0] {
        file.extend(x.to_le_bytes());
    }
    file.extend(vec![0u8; 4 * weights]);
    let question = Question {
        pot: 3.0,
        ranges: [b.share.clone(), b.share.clone()],
    };
    let mut read = File(&file[40..]);
    let net = Net {
        first: read.linear(2 * n + 2, width).unwrap(),
        middle: vec![],
        last: read.norm(width).unwrap(),
        own: read.linear(width, 2 * n).unwrap(),
        counts: read.linear(width, 2 * (PLAIN + 1)).unwrap(),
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
}
