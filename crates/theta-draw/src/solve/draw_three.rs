//! The betting after draw 3 between two players, solved exactly for the ranges a trained strategy brings there.
//!
//! No card comes after it, so every hand is played on its own and every showdown is counted. What is still taken from
//! the training is how the two ranges got there, and the cards of folded players are not taken out of the deck.

use super::error::SolveError;
#[cfg(test)]
use super::hand_buckets::buckets_with;
use super::last_round::{Hands, LastRound, LastRoundSpot};
use super::spot::{apply, live, Choice, Line, Mean, Row, Step, Walk};
use super::stop::{go_on, so_far};
use super::table::{TableSpec, TableStrategy};
use crate::hands::combos;
use crate::rules::{BetAction, Hand, Street};

/// Iterations between two looks at how far the answer still is, and the most there are.
const ITERATIONS: (usize, usize) = (10, 1_000);
/// Good enough: what a player could still win by playing otherwise, as a share of the pot.
pub const TARGET: f64 = 0.002;

/// The round after one way to play the hand until draw 3.
pub struct DrawThree {
    before: Vec<Choice>,
    /// The decisions of `before`.
    steps: Vec<Step>,
    start: Hand,
    solved: LastRound,
    /// What the player who could win more by playing otherwise still could, as a share of the pot.
    pub off: f64,
}

impl DrawThree {
    /// Solves the betting after `before`, which ends with the last card drawn, until it is `off` by no more than
    /// `target`. Takes some seconds.
    pub fn solve(
        strategy: &TableStrategy,
        before: &[Choice],
        target: f64,
    ) -> Result<DrawThree, SolveError> {
        Self::after(strategy.spec(), before, strategy.walk(before)?, target)
    }

    /// The same for the ranges `walk` brings.
    pub(super) fn after(
        spec: &TableSpec,
        before: &[Choice],
        walk: Walk,
        target: f64,
    ) -> Result<DrawThree, SolveError> {
        Self::solve_for(spec, before, walk, target, ITERATIONS.1)
    }

    fn solve_for(
        spec: &TableSpec,
        before: &[Choice],
        walk: Walk,
        target: f64,
        most: usize,
    ) -> Result<DrawThree, SolveError> {
        let mut round = Self::unsolved(spec, before, walk)?;
        while round.off > target && round.solved.iterations() < most {
            go_on()?;
            round.solved.iterate(ITERATIONS.0);
            round.measure();
            so_far(Street::Draw3, round.off);
        }
        Ok(round)
    }

    /// The same round with the trained strategy's own play in it, to see how far `off` that is. After bets that
    /// training never saw it calls.
    #[cfg(test)]
    fn trained(strategy: &TableStrategy, before: &[Choice]) -> Result<DrawThree, SolveError> {
        let walk = strategy.walk(before)?;
        let mut round = Self::unsolved(strategy.spec(), before, walk)?;
        let buckets = buckets_with(&strategy.labels);
        let (of, k) = (&buckets.labels.of, buckets.len());
        let start = &round.start;
        round.solved.load_strategy(|path, _| {
            let mut h = start.clone();
            path.iter().try_for_each(|&b| h.bet(b))?;
            let (choices, at) = match strategy.here(&h, &buckets) {
                Err(SolveError::NeverPlayed) => {
                    let bets = h.legal_bets();
                    let calls = bets
                        .into_iter()
                        .find(|b| matches!(b, BetAction::Call | BetAction::Check));
                    return Ok(calls
                        .map(|b| (b, vec![1.0; of.len()]))
                        .into_iter()
                        .collect());
                }
                known => known?,
            };
            let rows = choices.iter().zip(at.chances.chunks(k));
            Ok(rows
                .filter_map(|(c, row)| match c {
                    Choice::Bet(b) => {
                        Some((*b, of.iter().map(|&i| row[i as usize] as f64).collect()))
                    }
                    Choice::Draw(_) => None,
                })
                .collect())
        })?;
        round.measure();
        Ok(round)
    }

    fn measure(&mut self) {
        self.off = self.solved.largest_gain() / self.solved.pot();
    }

    fn unsolved(spec: &TableSpec, before: &[Choice], walk: Walk) -> Result<DrawThree, SolveError> {
        let (place, h) = (&walk.place, walk.place.hand.clone());
        let two = h.street() == Street::Draw3 && place.live().len() == 2;
        let seats = h.facing().filter(|_| two);
        let seats = seats.ok_or(SolveError::NotADecision)?;
        let labels = &place.buckets.labels;
        let (of, held) = (&labels.of, labels.hands());
        // A bucket's share is split evenly among its hands.
        let reach = seats.map(|s| {
            let range = &place.ranges[s];
            of.iter()
                .map(|&bucket| range[bucket as usize] as f64 / held[bucket as usize])
                .collect()
        });
        let spot = LastRoundSpot {
            pot: h.pot() as f64,
            bet: spec.setup.stakes.big_bet() as f64,
            stack0: h.stacks()[seats[0]] as f64,
            stack1: h.stacks()[seats[1]] as f64,
            cap: Some(spec.max_bets),
        };
        Ok(DrawThree {
            before: before.to_vec(),
            steps: walk.steps,
            start: h,
            solved: LastRound::build(Hands::all(), None, spot, 0, [0.0; 2], reach)?,
            off: f64::INFINITY,
        })
    }

    /// Every decision of `line`, which starts as the solved one does. Those after draw 3 are exact.
    /// With the `values` of the last one's choices.
    pub fn line(&self, line: &[Choice], values: bool) -> Result<Line, SolveError> {
        let rest = line.strip_prefix(&self.before[..]);
        let rest = rest.ok_or(SolveError::NoSuchLine)?;
        let (mut h, mut node) = (self.start.clone(), self.solved.root());
        let mut ranges = self.solved.ranges().clone();
        let (mut steps, mut path) = (self.steps.clone(), Vec::new());
        for &choice in rest {
            let (player, choices, rows) = self.at(node).ok_or(SolveError::NotADecision)?;
            let mut after = h.clone();
            apply(&mut after, choice)?;
            let range = &mut ranges[player];
            let total: f64 = range.iter().sum();
            let took: Vec<Vec<f64>> = rows.iter().map(|r| part(range, r)).collect();
            let mix = took.iter().map(|t| t.iter().sum::<f64>() / total);
            let step = Step::at(&h, &choices, mix.collect(), choice)?;
            let next = took[step.took].clone();
            if next.iter().sum::<f64>() <= 0.0 {
                return Err(SolveError::NeverPlayed);
            }
            *range = next;
            path.push(step.took);
            steps.push(step);
            node = self.solved.follow(&path)?;
            h = after;
        }
        let worth = match self.solved.actor_at(node).filter(|_| values) {
            Some(player) => {
                let mut worth = self.solved.values_at(node, &ranges[1 - player])?;
                // It counts from before the round, with half of the pot each.
                let seat = h.actor().ok_or(SolveError::NotADecision)?;
                let paid = self.solved.pot() / 2.0 + f64::from(h.street_put(seat));
                worth.iter_mut().flatten().for_each(|v| *v += paid);
                worth
            }
            None => Vec::new(),
        };
        let at = self.at(node).map(|(player, choices, rows)| {
            let rows = by_live_cards(&ranges[player], &rows, &worth);
            (choices, 0.0, rows)
        });
        Line::to(&h, steps, at)
    }

    /// Who decides at `node`, between what, and how often every hand takes each.
    fn at(&self, node: usize) -> Option<(usize, Vec<Choice>, Vec<Vec<f32>>)> {
        let player = self.solved.actor_at(node)?;
        let bets: &[BetAction] = self.solved.actions(node);
        let rows = (0..bets.len()).map(|i| self.solved.action_freq(node, i));
        Some((
            player,
            bets.iter().map(|&b| Choice::Bet(b)).collect(),
            rows.collect(),
        ))
    }
}

/// The part of a range that takes an action.
fn part(range: &[f64], often: &[f32]) -> Vec<f64> {
    range
        .iter()
        .zip(often)
        .map(|(r, &f)| r * f as f64)
        .collect()
}

/// Hands with the same live cards put together, weakest first.
fn by_live_cards(range: &[f64], rows: &[Vec<f32>], worth: &[Vec<f64>]) -> Vec<Row> {
    let total: f64 = range.iter().sum();
    let mut of: Vec<usize> = (0..range.len()).filter(|&i| range[i] > 0.0).collect();
    let key = |i: usize| combos()[i].key;
    of.sort_by_key(|&i| key(i));
    of.chunk_by(|&a, &b| key(a) == key(b))
        .map(|same| {
            let weight: f64 = same.iter().map(|&i| range[i]).sum();
            let often = |row: &Vec<f32>| {
                same.iter().map(|&i| range[i] * row[i] as f64).sum::<f64>() / weight
            };
            let mean = |row: &Vec<f64>| {
                let mut all = Mean::default();
                same.iter().for_each(|&i| all.add(range[i], row[i]));
                all.get()
            };
            Row {
                live: live(combos()[same[0]].cards),
                weight: weight / total,
                chances: rows.iter().map(often).collect(),
                values: worth.iter().map(mean).collect(),
            }
        })
        .collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::solve::spot::Reached;
    use crate::solve::table::{gains, TableSpec, TableTrainer};
    use theta_runtime::gains::Rule;
    use BetAction::*;
    use Choice::{Bet as B, Draw as D};

    /// A three-player hand: the button folds, the small blind calls, both draw three times.
    const TO_DRAW_THREE: [Choice; 13] = [
        B(Fold),
        B(Call),
        B(Check),
        D(1),
        D(1),
        B(Check),
        B(Check),
        D(1),
        D(1),
        B(Check),
        B(Check),
        D(1),
        D(0),
    ];

    #[test]
    fn a_line_is_cut_at_the_last_card_drawn() {
        let t = TableTrainer::new(TableSpec::whole_hand(3, 400, 1)).unwrap();
        let s = t.strategy();
        let line: Vec<Choice> = TO_DRAW_THREE
            .into_iter()
            .chain([B(Check), B(Bet)])
            .collect();
        assert_eq!(s.until(&line, Street::Draw3), Some(&line[..13]));
        // One of them still draws, and three are left.
        assert_eq!(s.until(&line[..12], Street::Draw3), None);
        assert_eq!(
            s.until(
                &[B(Call), B(Call), B(Check), D(1), D(1), D(1)],
                Street::Draw3
            ),
            None
        );
        assert_eq!(s.until(&[], Street::Draw3), None);
    }

    /// What came before is told as the trained strategy tells it, and the round has the bets of the rules.
    /// The way to `street` with two players left where each range does what it does most, so that training has been there.
    pub(in crate::solve) fn most_played(s: &TableStrategy, street: Street) -> Vec<Choice> {
        let mut line = Vec::new();
        while s.until(&line, street).is_none() {
            let x = s
                .line(&line)
                .and_then(Line::spot)
                .unwrap_or_else(|e| panic!("{line:?}: {e}"));
            let often = |i: usize| x.rows.iter().map(|r| r.weight * r.chances[i]).sum::<f64>();
            let stays = (0..x.choices.len()).filter(|&i| x.choices[i] != B(Fold));
            let most = stays.max_by(|&i, &j| often(i).total_cmp(&often(j)));
            line.push(x.choices[most.unwrap()]);
        }
        line
    }

    #[test]
    fn a_solved_round_goes_on_from_the_trained_line() {
        let mut spec = TableSpec::whole_hand(2, 400, 1);
        spec.max_bets = 1;
        let mut t = TableTrainer::new(spec).unwrap();
        t.train(400, 2);
        let s = t.strategy();
        let mut line = most_played(&s, Street::Draw3);
        let to_draw_three = line.len();
        let exact =
            DrawThree::solve_for(s.spec(), &line, s.walk(&line).unwrap(), TARGET, 10).unwrap();
        assert!(exact.off < 0.05, "{}", exact.off);
        // A few hundred passes play it worse, and by how much is the same counted by hand buckets.
        let trained = DrawThree::trained(&s, &line).unwrap();
        assert!(trained.off > exact.off, "{} {}", trained.off, exact.off);
        let at = s.walk(&line).unwrap().place;
        let by_buckets = gains(&s, &at, Street::Draw3).unwrap();
        let by_buckets = Rule::Worst.of(&by_buckets) / f64::from(at.hand.pot());
        assert!(
            (by_buckets / trained.off - 1.0).abs() < 0.1,
            "{by_buckets} {}",
            trained.off
        );
        line.push(B(Bet));
        let (told, was) = (exact.line(&line, false).unwrap(), s.line(&line).unwrap());
        assert_eq!(told.steps.len(), was.steps.len());
        for (x, y) in told.steps.iter().zip(&was.steps) {
            let place = |s: &Step| (s.actor, s.street, s.pot, s.stack, s.choices.clone(), s.took);
            assert_eq!(place(x), place(y));
            assert!((x.mix.iter().sum::<f64>() - 1.0).abs() < 1e-4);
        }
        let Reached::Decision(spot) = told.reached else {
            panic!("the other has a bet to answer");
        };
        // One bet a round is all this table plays.
        assert_eq!(spot.choices, [B(Fold), B(Call)]);
        // The best hand never folds.
        let best = spot.rows.last().unwrap();
        assert!(
            best.live == [4, 3, 2, 1] && best.chances[0] < 0.01,
            "{best:?}"
        );
        assert!((spot.rows.iter().map(|r| r.weight).sum::<f64>() - 1.0).abs() < 1e-9);
        // A hand that ends, and a line that is not this round's.
        let over = [&line[..], &[B(Call)]].concat();
        assert!(matches!(
            exact.line(&over, false).unwrap().reached,
            Reached::Over { .. }
        ));
        assert_eq!(line.len(), to_draw_three + 1);
        assert!(matches!(
            exact.line(&line[1..], false),
            Err(SolveError::NoSuchLine)
        ));
    }

    /// The same play priced by two solvers that share no walk: by buckets to the end, and hand by hand.
    #[test]
    fn choices_are_worth_the_same_by_bucket_and_by_hand() {
        let mut spec = TableSpec::whole_hand(2, 400, 1);
        spec.max_bets = 2;
        let mut t = TableTrainer::new(spec).unwrap();
        t.train(200, 2);
        let s = t.strategy();
        let mut line = most_played(&s, Street::Draw3);
        let by_hand = DrawThree::trained(&s, &line).unwrap();
        for bet in [None, Some(B(Bet))] {
            line.extend(bet);
            let (one, two) = (
                s.line_with_values(&line).unwrap().spot().unwrap(),
                by_hand.line(&line, true).unwrap().spot().unwrap(),
            );
            let pot = f64::from(one.pot);
            assert_eq!(
                (one.rows.len(), &one.choices),
                (two.rows.len(), &two.choices)
            );
            let (mut apart, mut all) = (0.0, 0.0);
            for (x, y) in one.rows.iter().zip(&two.rows) {
                for (a, choice) in one.choices.iter().enumerate() {
                    let (v, w) = (x.values[a].unwrap(), y.values[a].unwrap());
                    if *choice == B(Fold) {
                        assert!(v.abs() < 1e-3 && w.abs() < 1e-3, "{v} {w}");
                    }
                    assert!(v < 2.0 * pot && v > -2.0 * pot);
                    apart += x.weight * (v - w).abs();
                }
                let won = |r: &Row| -> f64 {
                    let each = r.chances.iter().zip(&r.values);
                    each.map(|(c, v)| c * v.unwrap()).sum()
                };
                all += x.weight * won(x);
            }
            assert!(apart < 0.02 * pot, "{apart} of {pot}");
            // Who acts can always fold, or take its share of the pot.
            assert!(all > 0.0 && all < pot, "{all} of {pot}");
        }
        // Nobody asked, nobody counted.
        assert!(s.line(&line).unwrap().spot().unwrap().rows[0]
            .values
            .is_empty());
    }

    /// At a draw each hand has the numbers it throws, and no others.
    #[test]
    fn a_draw_is_priced_for_who_makes_it() {
        let mut spec = TableSpec::whole_hand(2, 400, 1);
        spec.max_bets = 1;
        let mut t = TableTrainer::new(spec).unwrap();
        t.train(400, 2);
        let s = t.strategy();
        let mut line = most_played(&s, Street::Draw2);
        line.extend([B(Check), B(Check)]);
        let spot = s.line_with_values(&line).unwrap().spot().unwrap();
        assert!(spot.choices.iter().all(|c| matches!(c, D(_))));
        for row in &spot.rows {
            assert!(row.values[0].is_some());
            for (n, v) in row.values.iter().enumerate() {
                assert!(v.is_some() || row.chances[n] == 0.0, "{row:?}");
            }
        }
        // The best hand there is, a Badugi, stands pat: a card thrown would cost it.
        let best = spot.rows.last().unwrap();
        let drawn = best.values[1..]
            .iter()
            .flatten()
            .copied()
            .fold(f64::MIN, f64::max);
        assert!(
            best.live.len() == 4 && best.values[0].unwrap() > drawn,
            "{best:?}"
        );
    }

    /// A file's strategy after draw 3 beside the exact answer, the small blind having raised and bet every round.
    /// FILE, PLAYERS.
    #[test]
    #[ignore = "needs a trained file"]
    fn beside_the_trained_answer() {
        let players: usize = std::env::var("PLAYERS").unwrap().parse().unwrap();
        let file = std::env::var("FILE").unwrap();
        let s = TableStrategy::open_filed(TableSpec::kept(players), file.as_ref()).unwrap();
        let mut line = vec![B(Fold); players - 2];
        line.extend([B(Raise), B(Call)]);
        for _ in 0..3 {
            line.extend([D(1), D(1), B(Bet), B(Call)]);
        }
        line.truncate(line.len() - 2);
        for step in s.line(&line).unwrap().steps {
            let took = 100.0 * step.mix[step.took];
            eprint!(
                "{} {:?} {took:.1}%, ",
                step.actor.word(),
                step.choices[step.took]
            );
        }
        eprintln!();
        let at = std::time::Instant::now();
        let exact = DrawThree::solve(&s, s.until(&line, Street::Draw3).unwrap(), TARGET).unwrap();
        let n = exact.solved.iterations();
        eprintln!(
            "{n} iterations in {:?}, off by {:.3}% of the pot",
            at.elapsed(),
            100.0 * exact.off
        );
        for more in [vec![], vec![B(Check)], vec![B(Bet)], vec![B(Bet), B(Raise)]] {
            let all: Vec<Choice> = line.iter().copied().chain(more).collect();
            for (name, l) in [
                ("trained", s.line(&all)),
                ("exact", exact.line(&all, false)),
            ] {
                let Ok(Line {
                    reached: Reached::Decision(x),
                    ..
                }) = l
                else {
                    eprintln!("{name}: none");
                    continue;
                };
                let mix = |f: &dyn Fn(&Row) -> bool| -> Vec<String> {
                    let of: Vec<&Row> = x.rows.iter().filter(|r| f(r)).collect();
                    let w: f64 = of.iter().map(|r| r.weight).sum();
                    (0..x.choices.len())
                        .map(|i| {
                            format!(
                                "{:.1}",
                                100.0 * of.iter().map(|r| r.weight * r.chances[i]).sum::<f64>() / w
                            )
                        })
                        .collect()
                };
                eprintln!(
                    "{name:8}{:?} {:?}: all {:?} badugis {:?} three-card {:?}",
                    x.actor,
                    x.choices,
                    mix(&|_| true),
                    mix(&|r| r.live.len() == 4),
                    mix(&|r| r.live.len() == 3)
                );
            }
        }
        let off = DrawThree::trained(&s, &exact.before).unwrap().off;
        eprintln!(
            "the trained answer is off by {:.2}% of the pot",
            100.0 * off
        );
        for (name, cut) in [("draw 3", line.len()), ("draw 2", line.len() - 4)] {
            let at = std::time::Instant::now();
            let loss = s.loss_after(&line[..cut], Street::Draw3).unwrap();
            eprintln!(
                "from {name} on a perfect opponent wins {:.2}% of the pot, found in {:?}",
                100.0 * loss,
                at.elapsed()
            );
        }
    }
}
