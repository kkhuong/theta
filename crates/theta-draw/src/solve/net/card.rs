//! The products of [`super::Net`] on a graphics card, in CubeCL: one source for CUDA, Vulkan and Metal. How the buckets stand
//! in a spot is reckoned by the processor ([`super::Net::stands`]), and so are the last sums; what is between is as in
//! `Net::spot` and `Net::bucket_values`, for many spots side by side.
//!
//! - [`product`]: rows times a matrix, a thread for each number that comes out.
//! - [`level`]: [`super::Norm`] of rows, a thread a row.
//! - [`layer`]: one step of the nets of all buckets, a thread for each bucket of each player of each spot.
//! - [`together`]: what the buckets of a player say, as often as they are held.

#![allow(clippy::too_many_arguments, clippy::assign_op_pattern)]

use super::{answer, Answer, Linear, Net, Norm, Question, NORM_EPS, TOLD};
use crate::solve::card_groups::{group, groups};
use crate::solve::side_by_side::numbered;
use cubecl::prelude::*;
use theta_runtime::cubecl_device::{device, no_panic, CubeBuf};
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_runtime::gpu_fault::DeviceError;
use theta_runtime::resources::threads;

/// The widest net of a bucket.
const WIDE: usize = 128;
/// Spots side by side: a buffer of all their buckets stays below the 128 MB some cards allow.
const AT_ONCE: usize = 72;

/// `out` = `x` times the matrix, whose rows are the outputs, and `shift`; what is below 0 cut off with `cut`; added to what was
/// in `out` with `more`.
#[cube(launch)]
fn product(
    x: &[f32],
    matrix: &[f32],
    shift: &[f32],
    out: &mut [f32],
    rows: u32,
    inputs: u32,
    outputs: u32,
    cut: u32,
    more: u32,
) {
    if ABSOLUTE_POS < rows as usize * outputs as usize {
        let row = ABSOLUTE_POS / outputs as usize;
        let output = ABSOLUTE_POS % outputs as usize;
        let mut sum = shift[output];
        for i in 0..inputs as usize {
            sum += x[row * inputs as usize + i] * matrix[output * inputs as usize + i];
        }
        if cut == 1u32 {
            sum = max(sum, 0.0f32);
        }
        if more == 1u32 {
            sum += out[ABSOLUTE_POS];
        }
        out[ABSOLUTE_POS] = sum;
    }
}

/// What a row whose numbers add up to `sum`, and their squares' distances from the mean to `spread`, is multiplied by.
#[cube]
fn by_spread(spread: f32, width: u32) -> f32 {
    1.0f32 / f32::sqrt(spread / f32::cast_from(width) + NORM_EPS)
}

#[cube(launch)]
fn level(x: &[f32], scale: &[f32], shift: &[f32], out: &mut [f32], rows: u32, width: u32) {
    if ABSOLUTE_POS < rows as usize {
        let at = ABSOLUTE_POS * width as usize;
        let mut mean = 0.0f32;
        for i in 0..width as usize {
            mean += x[at + i];
        }
        mean = mean / f32::cast_from(width);
        let mut spread = 0.0f32;
        for i in 0..width as usize {
            let far = x[at + i] - mean;
            spread += far * far;
        }
        let by = by_spread(spread, width);
        for i in 0..width as usize {
            out[at + i] = (x[at + i] - mean) * by * scale[i] + shift[i];
        }
    }
}

/// A row of `y` is a bucket of a player; `said`, a row a player, is added to all of its buckets first. `knobs`: a row a spot,
/// for each player the factors and then the shifts.
#[cube(launch)]
fn layer(
    y: &mut [f32],
    said: &[f32],
    knobs: &[f32],
    scale: &[f32],
    shift: &[f32],
    matrix: &[f32],
    lift: &[f32],
    players: u32,
    buckets: u32,
    width: u32,
) {
    if ABSOLUTE_POS < players as usize * buckets as usize {
        let d = width as usize;
        let player = ABSOLUTE_POS / buckets as usize;
        let at = ABSOLUTE_POS * d;
        let turn = player * 2 * d;
        let mut was = Array::<f32>::new(WIDE);
        let mut x = Array::<f32>::new(WIDE);
        let mut mean = 0.0f32;
        for i in 0..d {
            let now = y[at + i] + said[player * d + i];
            was[i] = now;
            let turned = now * (1.0f32 + knobs[turn + i]) + knobs[turn + d + i];
            x[i] = turned;
            mean += turned;
        }
        mean = mean / f32::cast_from(width);
        let mut spread = 0.0f32;
        for i in 0..d {
            let far = x[i] - mean;
            spread += far * far;
        }
        let by = by_spread(spread, width);
        for i in 0..d {
            x[i] = (x[i] - mean) * by * scale[i] + shift[i];
        }
        for o in 0..d {
            let mut sum = lift[o];
            for i in 0..d {
                sum += x[i] * matrix[o * d + i];
            }
            y[at + o] = was[o] + max(sum, 0.0f32);
        }
    }
}

#[cube(launch)]
fn together(y: &[f32], ranges: &[f32], all: &mut [f32], players: u32, buckets: u32, width: u32) {
    if ABSOLUTE_POS < players as usize * width as usize {
        let player = ABSOLUTE_POS / width as usize;
        let i = ABSOLUTE_POS % width as usize;
        let mut sum = 0.0f32;
        for b in 0..buckets as usize {
            let row = player * buckets as usize + b;
            sum += ranges[row] * y[row * width as usize + i];
        }
        all[ABSOLUTE_POS] = sum;
    }
}

/// The start of every bucket of every player: what is the same in each spot, and what it is told of this one.
#[cube(launch)]
fn start(
    begin: &[f32],
    told: &[f32],
    matrix: &[f32],
    y: &mut [f32],
    players: u32,
    buckets: u32,
    width: u32,
    inputs: u32,
) {
    if ABSOLUTE_POS < players as usize * buckets as usize {
        let d = width as usize;
        let bucket = ABSOLUTE_POS % buckets as usize;
        for o in 0..d {
            let mut sum = begin[bucket * d + o];
            for i in 0..inputs as usize {
                sum += told[ABSOLUTE_POS * inputs as usize + i] * matrix[o * inputs as usize + i];
            }
            y[ABSOLUTE_POS * d + o] = sum;
        }
    }
}

/// The answer of every bucket, `said` added first.
#[cube(launch)]
fn finish(
    y: &[f32],
    said: &[f32],
    matrix: &[f32],
    shift: &[f32],
    out: &mut [f32],
    players: u32,
    buckets: u32,
    width: u32,
) {
    if ABSOLUTE_POS < players as usize * buckets as usize {
        let d = width as usize;
        let player = ABSOLUTE_POS / buckets as usize;
        let mut sum = shift[0];
        for i in 0..d {
            sum += (y[ABSOLUTE_POS * d + i] + said[player * d + i]) * matrix[i];
        }
        out[ABSOLUTE_POS] = sum;
    }
}

/// [`Linear`] on the card.
struct Matrix {
    /// Output by output.
    by_output: CubeBuf,
    shift: CubeBuf,
    inputs: u32,
    outputs: u32,
}

impl Matrix {
    fn new(c: &Client, x: &Linear) -> Matrix {
        let outputs = x.shift.len();
        let inputs = x.by_input.len() / outputs;
        let turned = |at: usize| x.by_input[at % inputs * outputs + at / inputs].to_bits();
        Matrix {
            by_output: CubeBuf::from_words(c, x.by_input.len(), turned),
            shift: CubeBuf::of_floats(c, &x.shift),
            inputs: inputs as u32,
            outputs: outputs as u32,
        }
    }

    fn of(&self, c: &Client, x: &CubeBuf, rows: usize, cut: bool) -> CubeBuf {
        let out = CubeBuf::empty(c, rows * self.outputs as usize);
        self.launch(c, x, &out, rows, cut, false);
        out
    }

    fn launch(&self, c: &Client, x: &CubeBuf, out: &CubeBuf, rows: usize, cut: bool, more: bool) {
        product::launch(
            c,
            groups(rows * self.outputs as usize),
            group(),
            x.arg(),
            self.by_output.arg(),
            self.shift.arg(),
            out.arg(),
            rows as u32,
            self.inputs,
            self.outputs,
            u32::from(cut),
            u32::from(more),
        );
    }
}

/// [`Norm`] on the card.
struct Level {
    scale: CubeBuf,
    shift: CubeBuf,
}

impl Level {
    fn new(c: &Client, x: &Norm) -> Level {
        Level {
            scale: CubeBuf::of_floats(c, &x.scale),
            shift: CubeBuf::of_floats(c, &x.shift),
        }
    }
}

pub(super) struct Card {
    client: Client,
    width: u32,
    first: Matrix,
    middle: Vec<(Level, Matrix, Matrix)>,
    begin: CubeBuf,
    told: Matrix,
    /// The knobs, the norm, the product and what is made of all buckets together.
    layers: Vec<(Matrix, Level, Matrix, Matrix)>,
    last: Matrix,
}

impl Card {
    /// The products of `net` on the card of this computer.
    pub fn new(net: &Net) -> Result<Card, Error> {
        let width = net.told.shift.len();
        if width > WIDE {
            return Err(err!("a net {width} wide, and the card takes {WIDE}"));
        }
        let (client, _) = device()?;
        let c = &client;
        let (matrix, norm) = (|x| Matrix::new(c, x), |x| Level::new(c, x));
        let middle = net.middle.iter();
        let layers = net.layers.iter();
        Ok(Card {
            width: width as u32,
            first: matrix(&net.first),
            middle: middle
                .map(|s| (norm(&s.norm), matrix(&s.up), matrix(&s.down)))
                .collect(),
            begin: CubeBuf::of_floats(c, &net.begin),
            told: matrix(&net.told),
            layers: layers
                .map(|l| {
                    let (product, all) = (matrix(&l.product), matrix(&l.together));
                    (matrix(&l.knobs), norm(&l.norm), product, all)
                })
                .collect(),
            last: matrix(&net.last),
            client,
        })
    }

    pub fn answers(&self, net: &Net, all: &[Question]) -> Result<Vec<Answer>, DeviceError> {
        let mut out = Vec::with_capacity(all.len());
        for some in all.chunks(AT_ONCE) {
            let stands = numbered(some.len(), threads(), |i| {
                let (x, stands) = (&some[i], net.stands(&some[i]));
                let told = [0, 1].map(|p| net.told(p, x, &stands[p])).concat();
                (net.seen(x, &stands), told, stands)
            });
            let n = net.buckets.len();
            // On the stream of the weights, whichever thread asks.
            let said = self.begin.on_its_stream(|| {
                no_panic(|| {
                    let told = stands.iter().map(|x| &x.1[..]).collect::<Vec<_>>();
                    let seen = stands.iter().map(|x| &x.0[..]).collect::<Vec<_>>();
                    let ranges = some.iter().flat_map(|x| x.ranges.iter().map(|r| &r[..]));
                    let ranges = ranges.collect::<Vec<_>>();
                    let values = self.run(&seen.concat(), &told.concat(), &ranges.concat(), n);
                    values.read_f32(&self.client)
                })
            })?;
            for ((x, (_, _, stands)), said) in some.iter().zip(&stands).zip(said.chunks(2 * n)) {
                let (one, two) = said.split_at(n);
                out.push(answer(x, stands, [one.to_vec(), two.to_vec()]));
            }
        }
        Ok(out)
    }

    /// What the nets of all `buckets` say, from what the spots' nets have `seen`, the buckets are `told`, and the ranges.
    fn run(&self, seen: &[f32], told: &[f32], ranges: &[f32], buckets: usize) -> CubeBuf {
        let (c, d) = (&self.client, self.width as usize);
        let spots = seen.len() / self.first.inputs as usize;
        let (players, cells) = (2 * spots, 2 * spots * buckets);
        let now = self.first.of(c, &CubeBuf::of_floats(c, seen), spots, false);
        for (norm, up, down) in &self.middle {
            let x = CubeBuf::empty(c, now.len());
            level::launch(
                c,
                groups(spots),
                group(),
                now.arg(),
                norm.scale.arg(),
                norm.shift.arg(),
                x.arg(),
                spots as u32,
                up.inputs,
            );
            down.launch(c, &up.of(c, &x, spots, true), &now, spots, false, true);
        }
        let y = CubeBuf::empty(c, cells * d);
        start::launch(
            c,
            groups(cells),
            group(),
            self.begin.arg(),
            CubeBuf::of_floats(c, told).arg(),
            self.told.by_output.arg(),
            y.arg(),
            players as u32,
            buckets as u32,
            self.width,
            TOLD as u32 + 1,
        );
        let ranges = CubeBuf::of_floats(c, ranges);
        let mut said = CubeBuf::from_words(c, players * d, |_| 0);
        for (knobs, norm, step, all) in &self.layers {
            layer::launch(
                c,
                groups(cells),
                group(),
                y.arg(),
                said.arg(),
                knobs.of(c, &now, spots, false).arg(),
                norm.scale.arg(),
                norm.shift.arg(),
                step.by_output.arg(),
                step.shift.arg(),
                players as u32,
                buckets as u32,
                self.width,
            );
            let sum = CubeBuf::empty(c, players * d);
            together::launch(
                c,
                groups(players * d),
                group(),
                y.arg(),
                ranges.arg(),
                sum.arg(),
                players as u32,
                buckets as u32,
                self.width,
            );
            said = all.of(c, &sum, players, false);
        }
        let out = CubeBuf::empty(c, cells);
        finish::launch(
            c,
            groups(cells),
            group(),
            y.arg(),
            said.arg(),
            self.last.by_output.arg(),
            self.last.shift.arg(),
            out.arg(),
            players as u32,
            buckets as u32,
            self.width,
        );
        out
    }
}
