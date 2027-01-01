//! The betting after draw 3 between two players, solved exactly for the ranges a trained strategy brings there.
//!
//! No card comes after it, so every hand is played on its own and every showdown is counted. What is still taken from
//! the training is how the two ranges got there, and the cards of folded players are not taken out of the deck.

use super::error::SolveError;
use super::kinds::kinds_with;
use super::last_round::{Hands, LastRound, LastRoundSpot};
use super::spot::{apply, live, players, Choice, Line, Reached, Row, Spot, Step};
use super::table::TableStrategy;
use crate::hands::combos;
use crate::rules::{BetAction, Hand, Street};

/// Iterations between two looks at how far the answer still is, and the most there are.
const ITERATIONS: (usize, usize) = (10, 1_000);
/// Good enough: what a perfect opponent wins on average, as a share of the pot.
pub const TARGET: f64 = 0.002;

/// The round after one way to play the hand until draw 3.
pub struct DrawThree {
    before: Vec<Choice>,
    /// The decisions of `before`.
    steps: Vec<Step>,
    start: Hand,
    solved: LastRound,
    /// What a perfect opponent wins on average, as a share of the pot.
    pub off: f64,
}

/// How much of `line` comes before a round this module solves. None when it does not get to one.
pub fn before<'a>(strategy: &TableStrategy, line: &'a [Choice]) -> Option<&'a [Choice]> {
    let last = line.iter().rposition(|c| matches!(c, Choice::Draw(_)))?;
    let before = &line[..=last];
    let mut h = Hand::start(strategy.spec().setup.clone()).ok()?;
    before.iter().try_for_each(|&c| apply(&mut h, c)).ok()?;
    starts(&h).then_some(before)
}

fn starts(h: &Hand) -> bool {
    h.street() == Street::Draw3 && h.actor().is_some() && players(h).len() == 2
}

impl DrawThree {
    /// Solves the betting after `before`, which ends with the last card drawn, until it is `off` by no more than
    /// `target`. Takes some seconds.
    pub fn solve(
        strategy: &TableStrategy,
        before: &[Choice],
        target: f64,
    ) -> Result<DrawThree, SolveError> {
        Self::solve_for(strategy, before, target, ITERATIONS.1)
    }

    fn solve_for(
        strategy: &TableStrategy,
        before: &[Choice],
        target: f64,
        most: usize,
    ) -> Result<DrawThree, SolveError> {
        let mut round = Self::unsolved(strategy, before)?;
        while round.off > target && round.solved.iterations() < most {
            round.solved.iterate(ITERATIONS.0);
            round.measure();
        }
        Ok(round)
    }

    /// The same round with the trained strategy's own play in it, to see how far `off` that is. After bets that
    /// training never saw it calls.
    pub fn trained(strategy: &TableStrategy, before: &[Choice]) -> Result<DrawThree, SolveError> {
        let mut round = Self::unsolved(strategy, before)?;
        let kinds = kinds_with(&strategy.labels);
        let (of, k) = (&kinds.labels.of, kinds.len());
        let start = &round.start;
        round.solved.load_strategy(|path, _| {
            let mut h = start.clone();
            path.iter().try_for_each(|&b| h.bet(b))?;
            let (choices, at) = match strategy.here(&h, &kinds) {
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
        self.off = self.solved.exploitability() / self.solved.pot();
    }

    fn unsolved(strategy: &TableStrategy, before: &[Choice]) -> Result<DrawThree, SolveError> {
        let walk = strategy.walk(before)?;
        let h = walk.hand;
        let first = h.actor().filter(|_| starts(&h));
        let first = first.ok_or(SolveError::NotADecision)?;
        let other = (0..h.n()).find(|&s| s != first && !h.folded(s));
        let seats = [first, other.ok_or(SolveError::NotADecision)?];
        let of = &walk.kinds.labels.of;
        let mut held = vec![0.0; walk.kinds.len()];
        of.iter().for_each(|&kind| held[kind as usize] += 1.0);
        // A kind's share is split evenly among its hands.
        let reach = seats.map(|s| {
            let range = &walk.ranges[s];
            of.iter()
                .map(|&kind| range[kind as usize] as f64 / held[kind as usize])
                .collect()
        });
        let spec = strategy.spec();
        let spot = LastRoundSpot {
            pot: h.pot() as f64,
            bet: spec.setup.stakes.big_bet() as f64,
            stack0: h.stacks()[first] as f64,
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
    pub fn line(&self, line: &[Choice]) -> Result<Line, SolveError> {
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
        let reached = match self.at(node) {
            Some((player, choices, rows)) => {
                let rows = by_live_cards(&ranges[player], &rows);
                Reached::Decision(Spot::at(&h, choices, 0.0, rows)?)
            }
            None => Reached::over(&h),
        };
        Ok(Line { steps, reached })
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
fn by_live_cards(range: &[f64], rows: &[Vec<f32>]) -> Vec<Row> {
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
            Row {
                live: live(combos()[same[0]].cards),
                weight: weight / total,
                chances: rows.iter().map(often).collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solve::table::{TableSpec, TableTrainer};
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
        assert_eq!(before(&s, &line), Some(&line[..13]));
        // One of them still draws, and three are left.
        assert_eq!(before(&s, &line[..12]), None);
        assert_eq!(
            before(&s, &[B(Call), B(Call), B(Check), D(1), D(1), D(1)]),
            None
        );
        assert_eq!(before(&s, &[]), None);
    }

    /// What came before is told as the trained strategy tells it, and the round has the bets of the rules.
    #[test]
    fn a_solved_round_goes_on_from_the_trained_line() {
        let mut spec = TableSpec::whole_hand(2, 400, 1);
        spec.max_bets = 1;
        let mut t = TableTrainer::new(spec).unwrap();
        t.train(400, 2);
        let s = t.strategy();
        // What each range does most, so that training has been there.
        let mut line = Vec::new();
        while before(&s, &line).is_none() {
            let x = s.spot(&line).unwrap_or_else(|e| panic!("{line:?}: {e}"));
            let often = |i: usize| x.rows.iter().map(|r| r.weight * r.chances[i]).sum::<f64>();
            let stays = (0..x.choices.len()).filter(|&i| x.choices[i] != B(Fold));
            let most = stays.max_by(|&i, &j| often(i).total_cmp(&often(j)));
            line.push(x.choices[most.unwrap()]);
        }
        let to_draw_three = line.len();
        let exact = DrawThree::solve_for(&s, &line, TARGET, 10).unwrap();
        assert!(exact.off < 0.05, "{}", exact.off);
        // A few hundred passes play it worse.
        let trained = DrawThree::trained(&s, &line).unwrap();
        assert!(trained.off > exact.off, "{} {}", trained.off, exact.off);
        line.push(B(Bet));
        let (told, was) = (exact.line(&line).unwrap(), s.line(&line).unwrap());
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
            exact.line(&over).unwrap().reached,
            Reached::Over { .. }
        ));
        assert_eq!(line.len(), to_draw_three + 1);
        assert!(matches!(
            exact.line(&line[1..]),
            Err(SolveError::NoSuchLine)
        ));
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
        let exact = DrawThree::solve(&s, before(&s, &line).unwrap(), TARGET).unwrap();
        let n = exact.solved.iterations();
        eprintln!(
            "{n} iterations in {:?}, off by {:.3}% of the pot",
            at.elapsed(),
            100.0 * exact.off
        );
        for more in [vec![], vec![B(Check)], vec![B(Bet)], vec![B(Bet), B(Raise)]] {
            let all: Vec<Choice> = line.iter().copied().chain(more).collect();
            for (name, l) in [("trained", s.line(&all)), ("exact", exact.line(&all))] {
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
    }
}
