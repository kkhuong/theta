//! Solved spots from draw 2 on between two deep players, for a net to learn what such a spot is worth to every hand.
//!
//! With that, draw 1 can be solved without playing out what follows it. While it is solved, both ranges change from pass
//! to pass, so the lessons need ranges of all sorts and not only those of good play: a line of the trained strategy
//! leads to draw 1, and from there on both players act by rules made up for each lesson ([`question`]). Once there is a net,
//! it is best taught what it is really asked: the spots met while draw 1 is solved with it ([`Asker`]).

use super::bucket_rows::{mul, times};
use super::error::SolveError;
use super::hand_buckets::{buckets_with, BadugiHandBuckets, RANK};
use super::net::{self, Net};
use super::table::{after, bets, worth, DrawOne, Place, TableStrategy};
#[cfg(feature = "gpu-cubecl")]
use super::table::{card_grades, card_steps, worth_all, CardGrade};
use super::tree::Act;
use crate::hands::combos;
use crate::hands::draw_value::Rng;
use crate::rules::{BetAction, Street};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use theta_cards::badugi::evaluate;
use theta_runtime::error::Error;

/// A spot at the start of the betting after draw 2, the first to act first.
pub struct Lesson {
    /// The pot, in big bets.
    pub pot: f32,
    /// Each player's range by bucket, 1 in all.
    pub ranges: [Vec<f32>; 2],
    /// What the spot is worth to each bucket, held or not, in pots won from here on, against the part of the other's range
    /// it can meet.
    pub values: [Vec<f32>; 2],
    /// What a perfect opponent still wins of the pot on average. Infinite, with all values 0, when nobody solved it yet.
    pub off: f32,
}

/// What a solver outside this program needs to know of the buckets, every table row by row.
pub struct Tables {
    /// The chance that hands of buckets `i` and `j` share no card is the sum of `left[i] * right[j]` over the factors.
    pub factors: usize,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// Buckets of one showdown strength share a number, the weakest 0.
    pub strength: Vec<f32>,
    /// Cards thrown by the draw beside standing pat, with one and with two draws left. 0: there is none.
    pub count: [Vec<f32>; 2],
    /// The chance that this draw of bucket `i` ends in bucket `j`, with one and with two draws left.
    pub draws: [Vec<f32>; 2],
}

pub fn tables(strategy: &TableStrategy) -> Tables {
    let buckets = buckets_with(&strategy.labels);
    let (meets, n) = (buckets.meets(), buckets.len());
    let mut strength = Vec::with_capacity(n);
    for run in &buckets.runs {
        for i in run.buckets.clone() {
            let next = strength.last().map_or(0.0, |x| x + 1.0);
            let same = run.tied && i > run.buckets.start;
            strength.push(if same { next - 1.0 } else { next });
        }
    }
    let draws = [1, 2].map(|left: usize| {
        let mut dense = vec![0.0; n * n];
        for (row, to) in dense.chunks_mut(n).zip(&buckets.draws[left]) {
            to.iter().for_each(|&(j, p)| row[j as usize] = p);
        }
        dense
    });
    Tables {
        factors: RANK,
        left: meets.left.concat(),
        right: meets.right.concat(),
        strength,
        count: [1, 2]
            .map(|left: usize| buckets.count[left].iter().map(|&c| f32::from(c)).collect()),
        draws,
    }
}

/// The smallest part of a range that every bucket must be able to meet.
const LEAST_MET: f32 = 0.2;

/// The most passes a lesson takes when it is solved alone.
const PASSES: u32 = 400;

/// A spot to solve, made up by [`question`].
pub struct Question {
    place: Place,
    asked: net::Question,
}

/// A spot made up from `rng`. None when the line it began with ended, left more than two players, or led to a range of
/// hardly more than one bucket. Only for deep tables.
pub fn question(strategy: &TableStrategy, rng: &mut Rng) -> Result<Option<Question>, SolveError> {
    if !strategy.spec().never_all_in() {
        return Err(SolveError::StacksCount);
    }
    // Some lessons are of the strategy's own play to the end, and most are made up from draw 1 on.
    let made_up = rng.below(4) > 0;
    let until = if made_up {
        Street::Draw1
    } else {
        Street::Draw2
    };
    let Some(mut place) = played(strategy, until, rng)? else {
        return Ok(None);
    };
    play_on(strategy, &mut place, rng);
    if place.hand.street() != Street::Draw2 || place.hand.actor().is_none() {
        return Ok(None);
    }
    Question::of(place)
}

/// Passes of draw 1 a spot is taken from: the first few ask about play nobody comes back to, and the last of these ask
/// about all but the end.
const ASKED_IN: std::ops::Range<u32> = 6..60;
/// Of the spots after one draw 1, one in this many is a lesson.
const ONE_IN: usize = 3;

/// Solves draw 1 with a net and notes what the net is asked.
pub struct Asker<'a> {
    strategy: &'a TableStrategy,
    net: Net,
}

impl<'a> Asker<'a> {
    pub fn new(strategy: &'a TableStrategy, net: &Path) -> Result<Self, Error> {
        let net = Net::open_for(strategy, net)?;
        Ok(Asker { strategy, net })
    }

    /// Some spots after draw 2 of one solve of draw 1, each as it was in a pass of its own. None when the line led to no
    /// draw 1 for two. Half the time both bring somewhat other ranges than the strategy's, as another solver would have it.
    pub fn questions(&self, rng: &mut Rng) -> Result<Vec<Question>, SolveError> {
        let Some(mut place) = played(self.strategy, Street::Draw1, rng)? else {
            return Ok(Vec::new());
        };
        if rng.below(2) == 0 {
            for seat in place.two()? {
                let mut some = taste(&place.buckets, rng);
                mul(&mut some, &place.ranges[seat]);
                let all: f32 = some.iter().sum();
                if all > 1e-6 {
                    place.ranges[seat] = times(&some, 1.0 / all);
                }
            }
        }
        let mut one = DrawOne::new(self.strategy.spec(), &place)?;
        // Each spot is of a pass of its own, rather late than early, and many are left out: others of another draw 1 teach more.
        let some = f64::from(ASKED_IN.end - ASKED_IN.start);
        let mut of = |_| {
            let pass = ASKED_IN.start + (some * rng.unit().sqrt()) as u32;
            (rng.below(ONE_IN) == 0).then_some(pass)
        };
        let when: Vec<Option<u32>> = one.arrivals().iter().map(&mut of).collect();
        let mut met = Vec::new();
        for pass in 1..ASKED_IN.end {
            let now = one.arrivals().into_iter().zip(&when);
            met.extend(now.filter(|x| *x.1 == Some(pass)).map(|x| x.0 .1));
            one.pass(&self.net)?;
        }
        let all = met.into_iter().map(Question::of);
        all.filter_map(Result::transpose).collect()
    }
}

impl Question {
    fn of(place: Place) -> Result<Option<Question>, SolveError> {
        let asked = place.asked()?;
        // The table of who meets whom is a close fit, and fails against a range of hardly more than one bucket.
        let met = asked.ranges.iter().flat_map(|r| place.buckets.clear(r));
        let enough = met.fold(f32::INFINITY, f32::min) >= LEAST_MET;
        Ok(enough.then_some(Question { place, asked }))
    }

    /// The same number for the same spot: common lines are made up again and again, and one of each is enough.
    pub fn print(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        let net::Question { pot, ranges } = &self.asked;
        let numbers = std::iter::once(pot).chain(ranges.iter().flatten());
        numbers.for_each(|x| x.to_bits().hash(&mut hash));
        hash.finish()
    }

    /// The lesson, from what the spot is worth to the two players (`duel::worth`).
    fn answered(&self, (worth, off): ([Vec<f32>; 2], f64)) -> Result<Lesson, SolveError> {
        Ok(self.lesson(self.place.answer(worth)?, off as f32))
    }

    fn lesson(&self, values: [Vec<f32>; 2], off: f32) -> Lesson {
        let net::Question { pot, ranges } = self.asked.clone();
        Lesson {
            pot,
            ranges,
            values,
            off,
        }
    }

    /// The lesson, solved on the processor to `target` of the pot.
    pub fn solve(&self, strategy: &TableStrategy, target: f64) -> Result<Lesson, SolveError> {
        let solved = worth(strategy.spec(), &self.place, target, PASSES)?;
        self.answered(solved)
    }

    /// The lesson left for a solver outside this program.
    pub fn open(&self) -> Lesson {
        let none = self.asked.ranges.each_ref().map(|r| vec![0.0; r.len()]);
        self.lesson(none, f32::INFINITY)
    }
}

/// The lessons of many spots, solved side by side on the graphics card with `passes` passes.
#[cfg(feature = "gpu-cubecl")]
pub fn solve_on_card(
    strategy: &TableStrategy,
    questions: &[Question],
    passes: u32,
) -> Result<Vec<Lesson>, Error> {
    let solved = worth_all(strategy.spec(), &places(questions), passes)?;
    let all = questions.iter().zip(solved).map(|(q, x)| q.answered(x));
    Ok(all.collect::<Result<_, _>>()?)
}

/// The card held to the processor on these spots: how far one step of it is from the processor's at most within `steps`
/// passes, in pots, and what the processor finds in its strategies after `passes` passes.
#[cfg(feature = "gpu-cubecl")]
pub fn check_card(
    strategy: &TableStrategy,
    questions: &[Question],
    steps: u32,
    passes: u32,
) -> Result<Vec<(f32, CardGrade)>, Error> {
    let (spec, places) = (strategy.spec(), places(questions));
    let steps = card_steps(spec, &places, steps)?;
    Ok(steps
        .into_iter()
        .zip(card_grades(spec, &places, passes)?)
        .collect())
}

#[cfg(feature = "gpu-cubecl")]
fn places(questions: &[Question]) -> Vec<&Place> {
    questions.iter().map(|q| &q.place).collect()
}

/// A spot at the start of the betting after a draw (`until`) with two players left, by the strategy. Of its actions some
/// are picked blindly, in some lessons many and in half of them none.
fn played(
    strategy: &TableStrategy,
    until: Street,
    rng: &mut Rng,
) -> Result<Option<Place>, SolveError> {
    let blind = if rng.below(2) == 0 { 0.0 } else { rng.unit() };
    let Some((line, _)) = strategy.some_line(until, blind, rng) else {
        return Ok(None);
    };
    match strategy.walk(&line) {
        Ok(walk) => Ok(Some(walk.place)),
        Err(SolveError::NeverPlayed) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Both play the round after draw 1 and its draw by made-up rules.
fn play_on(strategy: &TableStrategy, place: &mut Place, rng: &mut Rng) {
    while place.hand.street() == Street::Draw1 {
        let Some(seat) = place.hand.actor() else {
            return;
        };
        let (buckets, left) = (&*place.buckets, place.hand.street().draws_left());
        let bets: Vec<BetAction> = bets(&place.hand, strategy.spec())
            .into_iter()
            .filter(|&b| b != BetAction::Fold)
            .collect();
        let range = &place.ranges[seat];
        let some = taste(buckets, rng);
        let (act, next) = if bets.is_empty() {
            // `some` of each bucket stands pat, and the rest draws. Mostly those who have a badugi, as in good play.
            let some: Vec<f32> = if rng.below(2) == 0 {
                let (pat, snow) = (1.0 - rng.unit().powi(4), rng.unit().powi(4));
                let pick = |&badugi: &bool| if badugi { pat as f32 } else { snow as f32 };
                badugis(buckets).iter().map(pick).collect()
            } else {
                some
            };
            let pat = range.iter().zip(&some).map(|(r, s)| r * s);
            let draws = range.iter().zip(&some).map(|(r, s)| r * (1.0 - s));
            let took: Vec<f32> = pat.chain(draws).collect();
            let count = rng.below(usize::from(strategy.spec().max_draw) + 1) as u8;
            let sent = buckets.sent(&took, left, count);
            (Act::Draw(count), buckets.replaced(&sent, left, count))
        } else {
            let next = range.iter().zip(&some).map(|(r, s)| r * s).collect();
            (Act::Bet(bets[rng.below(bets.len())]), next)
        };
        let all: f32 = next.iter().sum();
        // A choice nobody makes is made by everyone.
        if all > 1e-6 {
            place.ranges[seat] = next.iter().map(|x| x / all).collect();
        } else if let Act::Draw(_) = act {
            continue;
        }
        place.hand = after(&place.hand, act);
    }
}

/// Which buckets are four cards that count.
fn badugis(buckets: &BadugiHandBuckets) -> Vec<bool> {
    let mut out = vec![false; buckets.len()];
    for (hand, &bucket) in combos().iter().zip(&buckets.labels.of) {
        out[bucket as usize] = evaluate(hand.cards).is_pat();
    }
    out
}

/// How much of each bucket does something: more of the strong or of the weak, or of both ends, with some noise.
fn taste(buckets: &BadugiHandBuckets, rng: &mut Rng) -> Vec<f32> {
    // From all alike to a sharp line between those who do and those who do not.
    let steep = (5.0 * rng.unit()).exp() - 1.0;
    let steep = if rng.below(2) == 0 { steep } else { -steep };
    let (middle, noise) = (rng.unit(), rng.unit() * rng.unit());
    let (floor, both) = (rng.unit() * rng.unit(), rng.below(4) == 0);
    let n = buckets.len() as f64;
    (0..buckets.len())
        .map(|i| {
            let strength = i as f64 / n - middle;
            let strength = if both {
                2.0 * strength.abs() - 0.5
            } else {
                strength
            };
            let share = 1.0 / (1.0 + (-steep * strength).exp());
            let share = share * (1.0 - noise) + noise * rng.unit();
            (floor + (1.0 - floor) * share) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::table::{TableSpec, TableTrainer};

    /// Two players share out the pot: what it is worth to both, weighed by how often they meet, is one pot.
    #[test]
    fn a_lesson_shares_out_the_pot() {
        let mut t = TableTrainer::new(TableSpec::whole_hand(2, 400, 1)).unwrap();
        t.train(40, 2);
        let (s, mut rng) = (t.strategy(), Rng::new(3));
        let x = loop {
            if let Some(x) = question(&s, &mut rng).unwrap() {
                break x.solve(&s, 0.05).unwrap();
            }
        };
        let buckets = buckets_with(&s.labels);
        let sum = |p: usize| {
            let met = buckets.clear(&x.ranges[1 - p]);
            let of = |v: &[f32]| {
                (0..met.len())
                    .map(|i| x.ranges[p][i] * met[i] * v[i])
                    .sum::<f32>()
            };
            of(&x.values[p]) / of(&vec![1.0; met.len()])
        };
        assert!(
            (sum(0) + sum(1) - 1.0).abs() < 0.01,
            "{} {}",
            sum(0),
            sum(1)
        );
        for r in &x.ranges {
            assert!((r.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        }
    }
}
