//! The bunching effect at the enumerated engine's three-way showdowns ([`crate::bunching::three_way`]): the players who folded shift the orders of
//! finish, measured against the ranges that are there and measured again when those have moved.
//!
//! The showdown's own numbers ([`End::table`], its weights and totals) stay the plain tables', on the CPU and on the GPU; the shift is added where they
//! are read, and [`End::hand_evs_cross`] and [`End::ev`] are the only readers: EVs, totals, best responses and exploitability are all of the same game.

use super::folded::on_threads;
use super::*;
use crate::bunching::three_way::{measure, Shift, NOISE};
use crate::bunching::FolderModel;

/// Measured again at the earliest when the solve has half as many iterations again: until then one iteration in `n` moves a range by a share of it only.
const WAIT: f64 = 1.5;
/// The iterations from which it is measured to [`NOISE`]; before, in proportion coarser (the ranges are not the solve's yet), but never more than [`COARSE`] times.
const SETTLED: f64 = 60.0;
const COARSE: f64 = 5.0;

fn noise(iterations: usize) -> f64 {
    // (None yet: ranges somebody set.)
    if iterations == 0 { NOISE } else { NOISE * (SETTLED / iterations as f64).clamp(1.0, COARSE) }
}

/// How far a range may move, as a share of itself (of a folder: of what they do not fold), before the shift is measured again. The shift is a
/// hundredth of equity or so and follows the ranges in proportion: 5 % of it is below the noise of measuring it.
const MOVED: f64 = 0.05;
/// A folder who plays fewer hands than this is taken to play this many: next to nothing of the shift is theirs.
const PLAYED: f64 = 0.02;
/// The other two players' ranges together (the product of their shares of all hands) below which a player's side is not measured and keeps the plain
/// table: one deal in 100,000.
const RARE: f64 = 1e-5;

/// A three-way showdown's folders and what they shift.
#[derive(Debug, Clone)]
pub(super) struct EndShift {
    pub(super) folders: Folders,
    /// The folders' ranges the shift was measured with, then the three players'; empty: never measured.
    pub(super) ranges: Vec<Hands>,
    /// The solve's iterations when it was measured, and how finely.
    at: usize,
    noise: f64,
    /// Somebody set a strategy since (a nodelock, a plot): measured again at the next look, finely.
    edited: bool,
    /// Per player of the showdown. `None`: the plain table's.
    shift: [Option<Arc<Shift>>; 3],
    /// [`End::shifted_total`] of the showdown as it is, once somebody asked.
    total: OnceLock<Option<Vec<f64>>>,
}

/// The share of all hands in a range.
fn mass(range: &[f64]) -> f64 {
    range.iter().zip(prior()).map(|(r, p)| r * p).sum()
}

impl EndShift {
    pub(super) fn new(folders: Folders) -> Self {
        EndShift { folders, ranges: Vec::new(), at: 0, noise: 0.0, edited: false, shift: [None, None, None], total: OnceLock::new() }
    }

    fn moved(&self, now: &[Hands]) -> bool {
        if self.ranges.len() != now.len() {
            return true;
        }
        self.ranges.iter().zip(now).enumerate().any(|(i, (was, is))| {
            let apart: f64 = was.iter().zip(is).zip(prior()).map(|((a, b), p)| (a - b).abs() * p).sum();
            let whole = if i < self.folders.len() { (1.0 - mass(was)).max(PLAYED) } else { mass(was) };
            apart > MOVED * whole
        })
    }

    fn of(&self, local: usize) -> Option<&Shift> {
        self.shift[local].as_deref()
    }

    pub(super) fn bytes(&self) -> usize {
        let ranges = self.ranges.iter().map(|r| r.capacity() * 8 + 24).sum::<usize>();
        ranges + self.folders.iter().map(|f| f.capacity() * 16 + 24).sum::<usize>() + self.shift.iter().flatten().map(|s| (s.share.capacity() + s.often.capacity()) * 8).sum::<usize>()
    }

    /// The ranges it was measured with, onto a tape or from it ([`super::state`]): the shift is made from them again.
    pub(super) fn state(&mut self, t: &mut dyn state::Tape) -> Result<(), String> {
        // Whether it was measured, and 2 more when a strategy was set since.
        let mut there = u64::from(!self.ranges.is_empty()) + 2 * u64::from(self.edited);
        let mut at = self.at as u64;
        t.word(&mut there)?;
        t.word(&mut at)?;
        t.floats(std::slice::from_mut(&mut self.noise))?;
        ensure!(there <= 3 && at <= u64::from(u32::MAX) && self.noise >= 0.0, "the numbers of the solve are damaged (three-way ranges)");
        (self.edited, self.at) = (there & 2 == 2, at as usize);
        self.ranges.resize((there & 1) as usize * (self.folders.len() + 3), vec![0.0; N]);
        self.ranges.iter_mut().try_for_each(|r| t.floats(r))
    }
}

impl End {
    /// What the folders add to the EV of a class (`h`, of the player at `local`), whose outcomes are worth `equity`.
    pub(super) fn shifted(&self, local: usize, h: usize, equity: &[f64]) -> f64 {
        let Some(s) = self.shift.as_ref().and_then(|s| s.of(local)) else { return 0.0 };
        let k = self.outcomes();
        s.share[h * k..(h + 1) * k].iter().zip(equity).map(|(s, e)| s * e).sum()
    }

    /// The share of each order of finish over all hands, the folders counted: each player's classes added up, and the mean of the three players' sides
    /// (they are measured one by one: apart by the noise). `None`: nothing was measured here.
    pub(super) fn shifted_total(&self) -> Option<&[f64]> {
        let shift = self.shift.as_ref()?;
        shift.total.get_or_init(|| self.add_up(shift)).as_deref()
    }

    /// A number of the showdown changed: [`Self::shifted_total`] is to be added up again.
    pub(super) fn total_changed(&mut self) {
        if let Some(s) = &mut self.shift {
            s.total.take();
        }
    }

    fn add_up(&self, shift: &EndShift) -> Option<Vec<f64>> {
        let k = self.outcomes();
        let (mut out, mut sides) = (vec![0.0; k], 0.0);
        for local in 0..self.reach.len() {
            let Some(s) = shift.of(local) else { continue };
            let (mut side, mut all) = (vec![0.0; k], 0.0);
            for h in (0..N).filter(|&h| self.reach[local][h] > 0.0) {
                let (row, by) = (&self.table[local][h * k..(h + 1) * k], self.reach[local][h] * s.often[h]);
                let weight: f64 = row.iter().sum();
                for ((o, r), d) in side.iter_mut().zip(row).zip(&s.share[h * k..(h + 1) * k]) {
                    *o += by * (r + weight * d);
                }
                all += by * weight;
            }
            if all > EPS {
                out.iter_mut().zip(&side).for_each(|(o, s)| *o += s / all);
                sides += 1.0;
            }
        }
        (sides > 0.0).then(|| out.iter().map(|o| o / sides).collect())
    }
}

/// The shift of each end's three sides for the ranges it is given.
fn measured(jobs: &[&EndShift]) -> Vec<[Option<Arc<Shift>>; 3]> {
    let models: Vec<Vec<FolderModel>> = jobs.iter().map(|e| e.ranges[..e.folders.len()].iter().map(|f| FolderModel::new(f)).collect()).collect();
    let sides: Vec<(usize, usize)> = (0..jobs.len()).flat_map(|j| (0..3).map(move |local| (j, local))).collect();
    let mut done = on_threads(&sides, |&(j, local)| {
        let ranges = &jobs[j].ranges[jobs[j].folders.len()..];
        let others: f64 = (0..3).filter(|&l| l != local).map(|l| mass(&ranges[l])).product();
        (others >= RARE).then(|| measure(local, [&ranges[0], &ranges[1], &ranges[2]], &models[j], jobs[j].noise)).flatten().map(Arc::new)
    })
    .into_iter();
    jobs.iter().map(|_| std::array::from_fn(|_| done.next().expect("three sides an end"))).collect()
}

impl Solver {
    /// Measures again where a range moved ([`MOVED`]) since the last time, or it was measured coarser than now, but not before [`WAIT`].
    pub(super) fn refresh_shifts(&mut self) {
        let iterations = self.iterations;
        let mut jobs: Vec<(usize, EndShift)> = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            let NodeKind::End(end) = &node.kind else { continue };
            let Some(s) = &end.shift else { continue };
            if !s.edited && (iterations as f64) < WAIT * s.at as f64 {
                continue;
            }
            let noise = if s.edited { NOISE } else { noise(iterations) };
            let mut now: Vec<Hands> = s.folders.iter().map(|f| self.folded_range(f)).collect();
            now.extend(end.reach.iter().cloned());
            if s.edited || s.noise > noise || s.moved(&now) {
                jobs.push((index, EndShift { ranges: now, at: iterations, noise, ..EndShift::new(s.folders.clone()) }));
            }
        }
        let shifts = measured(&jobs.iter().map(|j| &j.1).collect::<Vec<_>>());
        for ((index, mut new), shift) in jobs.into_iter().zip(shifts) {
            new.shift = shift;
            if let NodeKind::End(end) = &mut self.nodes[index].kind {
                end.shift = Some(Box::new(new));
            }
        }
    }

    /// A strategy was set by hand: every shift is looked at again.
    pub(super) fn strategies_set(&mut self) {
        for node in &mut self.nodes {
            if let NodeKind::End(End { shift: Some(s), .. }) = &mut node.kind {
                s.edited = true;
            }
        }
    }

    /// The shifts of the ranges a file has.
    pub(super) fn shifts_of_the_folded(&mut self) {
        let of = |n: &Node| n.end().and_then(|e| e.shift.as_deref()).is_some_and(|s| !s.ranges.is_empty());
        let ends: Vec<usize> = (0..self.nodes.len()).filter(|&i| of(&self.nodes[i])).collect();
        let shifts = measured(&ends.iter().filter_map(|&i| self.nodes[i].end()?.shift.as_deref()).collect::<Vec<_>>());
        for (i, shift) in ends.into_iter().zip(shifts) {
            if let NodeKind::End(End { shift: Some(s), .. }) = &mut self.nodes[i].kind {
                s.shift = shift;
                s.total.take();
            }
        }
    }

    /// Whether three-way showdowns have folders that were never counted: a hand from a file of before 2026-12-29, until it is solved on.
    pub fn three_way_folds_uncounted(&self) -> bool {
        self.iterations > 0 && self.nodes.iter().filter_map(Node::end).filter_map(|e| e.shift.as_ref()).any(|s| s.ranges.is_empty())
    }
}
