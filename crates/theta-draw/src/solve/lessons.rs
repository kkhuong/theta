//! Solved spots from draw 2 on between two deep players, for a net to learn what such a spot is worth to every hand.
//!
//! With that, draw 1 can be solved without playing out what follows it. While it is solved, both ranges change from pass
//! to pass, so the lessons need ranges of all sorts and not only those of good play: a line of the trained strategy
//! leads to draw 1, and from there on both players act by rules made up for each lesson.

use super::error::SolveError;
use super::kinds::{kinds_with, Kinds, RANK};
use super::spot::Reached;
use super::table::{after, bets, worth, Place, TableStrategy};
use super::tree::Act;
use crate::hands::draw_value::Rng;
use crate::rules::{BetAction, Street};

/// A spot at the start of the betting after draw 2, the first to act first.
pub struct Lesson {
    /// The pot, in big bets.
    pub pot: f32,
    /// Each player's range by kind, 1 in all.
    pub ranges: [Vec<f32>; 2],
    /// What the spot is worth to each kind, in pots won from here on, against the part of the other's range it can
    /// meet. 0 where it meets none.
    pub values: [Vec<f32>; 2],
    /// What a perfect opponent still wins of the pot on average. Infinite, with all values 0, when nobody solved it yet.
    pub off: f32,
}

/// What a solver outside this program needs to know of the kinds, every table row by row.
pub struct Tables {
    /// The chance that hands of kinds `i` and `j` share no card is the sum of `left[i] * right[j]` over the factors.
    pub factors: usize,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// Kinds of one showdown strength share a number, the weakest 0.
    pub strength: Vec<f32>,
    /// Cards thrown by the draw beside standing pat, with one and with two draws left. 0: there is none.
    pub count: [Vec<f32>; 2],
    /// The chance that this draw of kind `i` ends in kind `j`, with one and with two draws left.
    pub draws: [Vec<f32>; 2],
}

pub fn tables(strategy: &TableStrategy) -> Tables {
    let kinds = kinds_with(&strategy.labels);
    let (meets, n) = (kinds.meets(), kinds.len());
    let mut strength = Vec::with_capacity(n);
    for run in &kinds.runs {
        for i in run.kinds.clone() {
            let next = strength.last().map_or(0.0, |x| x + 1.0);
            let same = run.tied && i > run.kinds.start;
            strength.push(if same { next - 1.0 } else { next });
        }
    }
    let draws = [1, 2].map(|left: usize| {
        let mut dense = vec![0.0; n * n];
        for (row, to) in dense.chunks_mut(n).zip(&kinds.draws[left]) {
            to.iter().for_each(|&(j, p)| row[j as usize] = p);
        }
        dense
    });
    Tables {
        factors: RANK,
        left: meets.left.concat(),
        right: meets.right.concat(),
        strength,
        count: [1, 2].map(|left: usize| kinds.count[left].iter().map(|&c| f32::from(c)).collect()),
        draws,
    }
}

/// The most passes a lesson takes.
const PASSES: u32 = 200;

/// A lesson made up from `rng`, solved to `target` of the pot, or left for another solver. None when the line it began
/// with ended, or left more than two players.
pub fn lesson(
    strategy: &TableStrategy,
    rng: &mut Rng,
    target: Option<f64>,
) -> Result<Option<Lesson>, SolveError> {
    let Some(mut place) = to_draw_one(strategy, rng)? else {
        return Ok(None);
    };
    play_on(strategy, &mut place, rng);
    let hand = &place.hand;
    let Some(first) = hand.actor().filter(|_| hand.street() == Street::Draw2) else {
        return Ok(None);
    };
    let live: Vec<usize> = (0..hand.n()).filter(|&s| !hand.folded(s)).collect();
    let (mut values, off) = match target {
        Some(target) => worth(strategy.spec(), &place, target, PASSES)?,
        None => ([0, 1].map(|_| vec![0.0; place.kinds.len()]), 0.0),
    };
    let pot = hand.pot() as f32;
    for (p, v) in values.iter_mut().enumerate() {
        let met = place.kinds.clear(&place.ranges[live[1 - p]]);
        let paid = hand.contrib(live[p]) as f32;
        for (v, m) in v.iter_mut().zip(met) {
            *v = if target.is_some() && m > 0.0 {
                (*v / m + paid) / pot
            } else {
                0.0
            };
        }
    }
    let mut ranges = [live[0], live[1]].map(|s| place.ranges[s].clone());
    if first == live[1] {
        ranges.reverse();
        values.reverse();
    }
    Ok(Some(Lesson {
        pot: pot / hand.stakes().big_bet() as f32,
        ranges,
        values,
        off: if target.is_some() {
            off as f32
        } else {
            f32::INFINITY
        },
    }))
}

/// A spot at the start of the betting after draw 1 with two players left. Of its actions some are picked blindly, in
/// some lessons all and in others none.
fn to_draw_one(strategy: &TableStrategy, rng: &mut Rng) -> Result<Option<Place>, SolveError> {
    let (blind, mut line) = (rng.unit(), Vec::new());
    while strategy.until(&line, Street::Draw1).is_none() {
        let Ok(Reached::Decision(spot)) = strategy.line(&line).map(|x| x.reached) else {
            return Ok(None);
        };
        if spot.street != Street::PreDraw {
            return Ok(None);
        }
        let often = |i: usize| {
            spot.rows
                .iter()
                .map(|r| r.weight * r.chances[i])
                .sum::<f64>()
        };
        let mut left = rng.unit();
        let played = (0..spot.choices.len()).find(|&i| {
            left -= often(i);
            left < 0.0
        });
        let pick = match played {
            Some(i) if rng.unit() >= blind => i,
            _ => rng.below(spot.choices.len()),
        };
        line.push(spot.choices[pick]);
    }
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
        let (kinds, left) = (&*place.kinds, place.hand.street().draws_left());
        let bets: Vec<BetAction> = bets(&place.hand, strategy.spec())
            .into_iter()
            .filter(|&b| b != BetAction::Fold)
            .collect();
        let range = &place.ranges[seat];
        let some = taste(kinds, rng);
        let (act, next) = if bets.is_empty() {
            // `some` of each kind stands pat, and the rest draws.
            let pat = range.iter().zip(&some).map(|(r, s)| r * s);
            let draws = range.iter().zip(&some).map(|(r, s)| r * (1.0 - s));
            let took: Vec<f32> = pat.chain(draws).collect();
            let count = rng.below(usize::from(strategy.spec().max_draw) + 1) as u8;
            let sent = kinds.sent(&took, left, count);
            (Act::Draw(count), kinds.replaced(&sent, left, count))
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

/// How much of each kind does something: more of the strong or of the weak, or of both ends, with some noise.
fn taste(kinds: &Kinds, rng: &mut Rng) -> Vec<f32> {
    let (middle, steep, noise) = (
        rng.unit(),
        16.0 * (rng.unit() - 0.5),
        rng.unit() * rng.unit(),
    );
    let (floor, both) = (rng.unit() * rng.unit(), rng.below(4) == 0);
    let n = kinds.len() as f64;
    (0..kinds.len())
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
            if let Some(x) = lesson(&s, &mut rng, Some(0.05)).unwrap() {
                break x;
            }
        };
        let kinds = kinds_with(&s.labels);
        let sum = |p: usize| {
            let met = kinds.clear(&x.ranges[1 - p]);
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
