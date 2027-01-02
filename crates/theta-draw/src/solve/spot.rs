//! One decision of a solved hand, for study: who acts, with what range, and what each hand does.

use super::blueprint::Blueprint;
use super::bucket_rows::mul_each;
use super::error::SolveError;
use super::hand_buckets::{buckets_with, BadugiHandBuckets};
use super::pairs::Policy;
use super::table::{bets, choices_worth, loss, At, Place, TableStrategy};
use super::tree::{Act, Node};
use crate::hands::combos;
use crate::hands::draw_value::Rng;
use crate::rules::{BetAction, Hand, Setup, Street};
use theta_cards::badugi::{ace_low, evaluate};

/// Replacements tried for each hand of a range at a draw. The rows put hundreds of hands together, so few do.
const DRAW_SAMPLES: usize = 12;

/// An action as the table sees it: of a draw, only the number of cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Choice {
    Bet(BetAction),
    Draw(u8),
}

impl From<Choice> for Act {
    fn from(choice: Choice) -> Act {
        match choice {
            Choice::Bet(b) => Act::Bet(b),
            Choice::Draw(n) => Act::Draw(n),
        }
    }
}

/// All hands with the same live cards.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Ranks of the live cards, highest first, the ace as 1.
    pub live: Vec<u8>,
    /// Share of the range.
    pub weight: f64,
    /// How often they take each choice of the spot.
    pub chances: Vec<f64>,
    /// What each choice wins from here on, in chips: folding 0. Empty unless asked for; None for a draw these hands do not
    /// make, and where no opponent's hand leaves room for them.
    pub values: Vec<Option<f64>>,
}

/// A mean of what can be counted.
#[derive(Clone, Copy, Default)]
pub(super) struct Mean(f64, f64);

impl Mean {
    pub fn add(&mut self, weight: f64, x: f64) {
        if weight > 0.0 && !x.is_nan() {
            self.0 += weight * x;
            self.1 += weight;
        }
    }

    pub fn get(self) -> Option<f64> {
        (self.1 > 0.0).then_some(self.0 / self.1)
    }
}

/// A seat by the name players use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seat {
    SmallBlind,
    BigBlind,
    Button,
    /// Seats before the button: 1 is the cutoff.
    Before(u8),
}

impl Seat {
    /// The seat `place` seats after the button, of `n`.
    fn at(place: usize, n: usize) -> Seat {
        match (place, n) {
            (0, _) => Seat::Button,
            (1, 2) => Seat::BigBlind,
            (1, _) => Seat::SmallBlind,
            (2, _) => Seat::BigBlind,
            _ => Seat::Before((n - place) as u8),
        }
    }

    pub fn of(h: &Hand, seat: usize) -> Seat {
        Seat::at((seat + h.n() - h.button()) % h.n(), h.n())
    }

    pub fn word(self) -> &'static str {
        match self {
            Seat::SmallBlind => "SB",
            Seat::BigBlind => "BB",
            Seat::Button => "BTN",
            Seat::Before(1) => "CO",
            Seat::Before(2) => "HJ",
            Seat::Before(3) => "LJ",
            Seat::Before(4) => "U7",
            Seat::Before(_) => "U8",
        }
    }
}

pub(super) fn players(h: &Hand) -> Vec<Seat> {
    (1..=h.n())
        .map(|i| (h.button() + i) % h.n())
        .filter(|&s| !h.folded(s))
        .map(|s| Seat::of(h, s))
        .collect()
}

/// A decision on the way to a spot, and what was done there.
#[derive(Clone, Debug)]
pub struct Step {
    pub actor: Seat,
    pub street: Street,
    /// Chips in the pot, and behind the actor, before it acts.
    pub pot: u32,
    pub stack: u32,
    pub choices: Vec<Choice>,
    /// How often the whole range takes each choice.
    pub mix: Vec<f64>,
    /// Which one the line takes.
    pub took: usize,
}

impl Step {
    pub(super) fn at(
        h: &Hand,
        choices: &[Choice],
        mix: Vec<f64>,
        choice: Choice,
    ) -> Result<Step, SolveError> {
        let seat = h.actor().ok_or(SolveError::NotADecision)?;
        Ok(Step {
            actor: Seat::of(h, seat),
            street: h.street(),
            pot: h.pot(),
            stack: h.stacks()[seat],
            choices: choices.to_vec(),
            mix,
            took: choices
                .iter()
                .position(|&c| c == choice)
                .ok_or(SolveError::NoSuchLine)?,
        })
    }
}

/// A line of play: its decisions, and where it leads.
#[derive(Clone, Debug)]
pub struct Line {
    pub steps: Vec<Step>,
    pub reached: Reached,
}

/// Where a line leads.
#[derive(Clone, Debug)]
pub enum Reached {
    Decision(Spot),
    /// The hand is over: one of `left` is there when everyone else folded, more show their hands.
    Over {
        pot: u32,
        left: Vec<Seat>,
    },
}

impl Line {
    /// Of `steps` to `h`: the decision there, by its choices, the share of the range training never brought there and its
    /// rows, or None when the hand is over.
    pub(super) fn to(
        h: &Hand,
        steps: Vec<Step>,
        at: Option<(Vec<Choice>, f64, Vec<Row>)>,
    ) -> Result<Line, SolveError> {
        let reached = match at {
            Some((choices, unseen, rows)) => Reached::Decision(Spot::at(h, choices, unseen, rows)?),
            None => Reached::over(h),
        };
        Ok(Line { steps, reached })
    }

    /// The decision it leads to.
    pub fn spot(self) -> Result<Spot, SolveError> {
        match self.reached {
            Reached::Decision(spot) => Ok(spot),
            Reached::Over { .. } => Err(SolveError::NotADecision),
        }
    }
}

impl Reached {
    pub(super) fn over(h: &Hand) -> Reached {
        Reached::Over {
            pot: h.pot(),
            left: players(h),
        }
    }
}

/// Does `choice` at `h`. Which cards a draw throws does not matter: only the number is seen.
pub(super) fn apply(h: &mut Hand, choice: Choice) -> Result<(), SolveError> {
    match choice {
        Choice::Draw(n) => h.draw(((1u16 << n.min(7)) - 1) as u8)?,
        Choice::Bet(b) => h.bet(b)?,
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Spot {
    pub actor: Seat,
    /// Players still in, in the order they act after a draw.
    pub players: Vec<Seat>,
    pub street: Street,
    pub pot: u32,
    /// Chips behind the actor.
    pub stack: u32,
    /// Chips the actor must add to stay in.
    pub to_call: u32,
    pub choices: Vec<Choice>,
    /// Share of the range that training never brought here. Its rows show every choice alike.
    pub unseen: f64,
    /// Weakest first. Live cards the range does not have are left out.
    pub rows: Vec<Row>,
}

impl Spot {
    pub(super) fn at(
        h: &Hand,
        choices: Vec<Choice>,
        unseen: f64,
        rows: Vec<Row>,
    ) -> Result<Spot, SolveError> {
        let seat = h.actor().ok_or(SolveError::NotADecision)?;
        Ok(Spot {
            actor: Seat::of(h, seat),
            players: players(h),
            street: h.street(),
            pot: h.pot(),
            stack: h.stacks()[seat],
            to_call: h.bet_to().saturating_sub(h.street_put(seat)),
            choices,
            unseen,
            rows,
        })
    }
}

impl Blueprint {
    /// Every decision of `line`, from the deal on, and the one it leads to.
    pub fn line(&self, line: &[Choice]) -> Result<Line, SolveError> {
        let mut setup = Setup::heads_up(1);
        setup.stacks = vec![self.stack(); 2];
        let mut h = Hand::start(setup)?;
        let mut range = [vec![1.0; combos().len()], vec![1.0; combos().len()]];
        let (mut node, mut steps) = (0, Vec::new());
        for &choice in line {
            let Some((player, choices)) = self.choices(node) else {
                return Err(SolveError::NotADecision);
            };
            let mut after = h.clone();
            apply(&mut after, choice)?;
            let mut mix = vec![0.0; choices.len()];
            for row in self.rows(node, &range[player], &choices) {
                mix.iter_mut()
                    .zip(&row.chances)
                    .for_each(|(m, c)| *m += row.weight * c);
            }
            steps.push(Step::at(&h, &choices, mix, choice)?);
            range[player] = match choice {
                Choice::Draw(n) => self.advance_as(node, &range[player], n, 0.0, DRAW_SAMPLES),
                Choice::Bet(b) => self
                    .bet_freq(node, b)
                    .ok_or(SolveError::NoSuchLine)?
                    .iter()
                    .zip(&range[player])
                    .map(|(f, r)| f * r)
                    .collect(),
            };
            if range[player].iter().sum::<f64>() <= 0.0 {
                return Err(SolveError::NeverPlayed);
            }
            node = self
                .next(node, choice.into())
                .ok_or(SolveError::NoSuchLine)?;
            h = after;
        }
        let at = self.choices(node).map(|(player, choices)| {
            let unseen = self.unseen(node, &range[player]);
            let rows = self.rows(node, &range[player], &choices);
            (choices, unseen, rows)
        });
        Line::to(&h, steps, at)
    }

    /// Who decides at `node`, and between what. None when the hand is over.
    fn choices(&self, node: usize) -> Option<(usize, Vec<Choice>)> {
        let Node::Decide { player, bets, .. } = &self.s.g.tree.nodes[node] else {
            return None;
        };
        let choices = if bets.is_empty() {
            (0..=self.s.g.spec.max_draw).map(Choice::Draw).collect()
        } else {
            bets.iter().map(|&b| Choice::Bet(b)).collect()
        };
        Some((*player, choices))
    }

    fn unseen(&self, node: usize, range: &[f64]) -> f64 {
        let total: f64 = range.iter().sum();
        let lost: f64 = range
            .iter()
            .enumerate()
            .filter(|x| *x.1 > 0.0 && !self.s.seen(&self.s.g.here(node, x.0 as u32, 0)))
            .map(|x| x.1)
            .sum();
        lost / total
    }

    fn rows(&self, node: usize, range: &[f64], choices: &[Choice]) -> Vec<Row> {
        let all = combos();
        let mut by_strength: Vec<u32> = (0..all.len() as u32)
            .filter(|&i| range[i as usize] > 0.0)
            .collect();
        by_strength.sort_by_key(|&i| all[i as usize].key);
        let total: f64 = range.iter().sum();
        by_strength
            .chunk_by(|&a, &b| all[a as usize].key == all[b as usize].key)
            .map(|hands| {
                let mut weight = 0.0;
                let mut chances = vec![0.0; choices.len()];
                for &i in hands {
                    let w = range[i as usize];
                    let here = self.s.g.here(node, i, 0);
                    weight += w;
                    for (a, p) in self.s.policy(&here)[..here.n].iter().enumerate() {
                        // A draw's menu lists the cards to throw; the choices go by their number.
                        let to = if here.nbets == 0 {
                            here.menu[a].count_ones() as usize
                        } else {
                            a
                        };
                        chances[to] += w * *p as f64;
                    }
                }
                chances.iter_mut().for_each(|c| *c /= weight);
                Row {
                    live: live(all[hands[0] as usize].cards),
                    weight: weight / total,
                    chances,
                    values: Vec::new(),
                }
            })
            .collect()
    }
}

/// Where a line has led, and every seat's range there, by bucket.
pub(super) struct Walk {
    pub place: Place,
    pub steps: Vec<Step>,
}

impl TableStrategy {
    /// How much of `line` comes before the betting after a draw (`street`), when two players are left there. None when
    /// more are, or the line does not get there.
    pub fn until<'a>(&self, line: &'a [Choice], street: Street) -> Option<&'a [Choice]> {
        let mut h = Hand::start(self.spec.setup.clone()).ok()?;
        let mut choices = line.iter();
        while h.street() != street {
            apply(&mut h, *choices.next()?).ok()?;
        }
        let before = &line[..line.len() - choices.len()];
        (h.actor().is_some() && players(&h).len() == 2).then_some(before)
    }

    /// A line to the betting after a draw (`street`) with two players left, and how often it is played: by the strategy, but
    /// each action picked blindly in this share (`blind`) of cases. None when the line went elsewhere.
    pub fn some_line(
        &self,
        street: Street,
        blind: f64,
        rng: &mut Rng,
    ) -> Option<(Vec<Choice>, f64)> {
        let (mut line, mut often) = (Vec::new(), 1.0);
        while self.until(&line, street).is_none() {
            let Reached::Decision(x) = self.line(&line).ok()?.reached else {
                return None;
            };
            // More than two are left at that round.
            if x.street.index() >= street.index() {
                return None;
            }
            let share = |i: usize| x.rows.iter().map(|r| r.weight * r.chances[i]).sum();
            let mix: Vec<f64> = (0..x.choices.len()).map(share).collect();
            let pick = if rng.unit() < blind {
                rng.below(mix.len())
            } else {
                let mut left = rng.unit() * mix.iter().sum::<f64>();
                let hit = mix.iter().position(|m| {
                    left -= m;
                    left < 0.0
                });
                hit.unwrap_or(mix.len() - 1)
            };
            often *= mix[pick];
            line.push(x.choices[pick]);
        }
        Some((line, often))
    }

    /// What a perfect opponent wins on average from this strategy after `line`, with the ranges the line brings, as a
    /// share of the pot: by leaving the strategy until the round `until` is over, its draw included. Every line from
    /// there on is played: seconds after draw 2, many minutes from the deal.
    pub fn loss_after(&self, line: &[Choice], until: Street) -> Result<f64, SolveError> {
        let x = self.walk(line)?;
        x.place.hand.actor().ok_or(SolveError::NotADecision)?;
        Ok(loss(self, &x.place, until)? / f64::from(x.place.hand.pot()))
    }

    /// Every decision of `line`, from the deal on, and the one it leads to.
    pub fn line(&self, line: &[Choice]) -> Result<Line, SolveError> {
        self.arrive(self.walk(line)?, false)
    }

    /// The same with what each choice is worth, if both play on by this strategy. Takes a second or more: see [`Place::priced`].
    pub fn line_with_values(&self, line: &[Choice]) -> Result<Line, SolveError> {
        self.arrive(self.walk(line)?, true)
    }

    /// The decisions of a walk, and the one it leads to. With the `values` of its choices where they can be counted.
    pub(super) fn arrive(&self, walk: Walk, values: bool) -> Result<Line, SolveError> {
        let Walk { place, steps } = walk;
        let worth = (values && place.priced()).then(|| choices_worth(self, &place));
        let worth = worth.transpose()?;
        let Place {
            hand,
            ranges,
            buckets,
        } = &place;
        let reached = match hand.actor() {
            Some(seat) => {
                let worth = worth.as_deref();
                Reached::Decision(self.spot_at(hand, buckets, &ranges[seat], worth)?)
            }
            None => Reached::over(hand),
        };
        Ok(Line { steps, reached })
    }

    pub(super) fn walk(&self, line: &[Choice]) -> Result<Walk, SolveError> {
        self.walk_with(line, None)
    }

    /// The same where seat `free` may have done what the strategy never does with any hand, though it is one of its choices:
    /// nobody asks for its range, which then stays as it was.
    pub(super) fn walk_with(
        &self,
        line: &[Choice],
        free: Option<usize>,
    ) -> Result<Walk, SolveError> {
        let buckets = buckets_with(&self.labels);
        let hand = Hand::start(self.spec.setup.clone())?;
        let deal = Place {
            ranges: vec![buckets.share.clone(); hand.n()],
            hand,
            buckets,
        };
        self.walk_on(deal, line, free)
    }

    /// The decisions of `line`, which starts at `from`.
    pub(super) fn walk_from(&self, from: Place, line: &[Choice]) -> Result<Walk, SolveError> {
        self.walk_on(from, line, None)
    }

    fn walk_on(
        &self,
        from: Place,
        line: &[Choice],
        free: Option<usize>,
    ) -> Result<Walk, SolveError> {
        let Place {
            hand: mut h,
            ranges: mut range,
            buckets,
        } = from;
        let mut steps = Vec::new();
        for &choice in line {
            let seat = h.actor().ok_or(SolveError::NotADecision)?;
            let mut after = h.clone();
            apply(&mut after, choice)?;
            let (choices, at) = match self.here(&h, &buckets) {
                Err(SolveError::NeverPlayed) if free == Some(seat) => {
                    h = after;
                    continue;
                }
                here => here?,
            };
            let left = h.street().draws_left();
            let mut took = at.chances;
            mul_each(&mut took, &range[seat]);
            // The part of the range that takes each choice, still holding its cards.
            let part = |x: usize| buckets.part(&took, left, x, choices[x].into());
            let sum = |r: &[f32]| r.iter().map(|&x| x as f64).sum::<f64>();
            let mix = (0..choices.len()).map(|x| sum(&part(x))).collect();
            let step = Step::at(&h, &choices, mix, choice)?;
            let mut next = part(step.took);
            if let Choice::Draw(n) = choice {
                next = buckets.replaced(&next, left, n);
            }
            let total = sum(&next);
            if total > 0.0 {
                next.iter_mut()
                    .for_each(|x| *x = (*x as f64 / total) as f32);
                range[seat] = next;
            } else if free != Some(seat) {
                return Err(SolveError::NeverPlayed);
            }
            steps.push(step);
            h = after;
        }
        Ok(Walk {
            place: Place {
                hand: h,
                ranges: range,
                buckets,
            },
            steps,
        })
    }

    /// The decision at `h` of a player with `range`.
    fn spot_at(
        &self,
        h: &Hand,
        buckets: &BadugiHandBuckets,
        range: &[f32],
        worth: Option<&[f32]>,
    ) -> Result<Spot, SolveError> {
        let k = buckets.len();
        let (choices, at) = self.here(h, buckets)?;
        let drawing = matches!(choices[0], Choice::Draw(_));
        let counts = &buckets.count[h.street().draws_left()];
        // Buckets of one strength hold the same live cards and differ in the draw they are offered.
        let mut one = vec![0usize; k];
        for (i, &bucket) in buckets.labels.of.iter().enumerate() {
            one[bucket as usize] = i;
        }
        let of: Vec<usize> = (0..k).filter(|&i| range[i] > 0.0).collect();
        let key = |i: usize| combos()[one[i]].key;
        let unseen = of
            .iter()
            .filter(|&&i| !at.seen[i])
            .fold(0.0, |sum, &i| sum + range[i] as f64);
        let rows = of
            .chunk_by(|&a, &b| key(a) == key(b))
            .map(|same| {
                let (mut weight, mut chances) = (0.0, vec![0.0; choices.len()]);
                let mut values = vec![Mean::default(); worth.map_or(0, |_| choices.len())];
                for &i in same {
                    let w = range[i] as f64;
                    weight += w;
                    for a in 0..at.chances.len() / k {
                        let to = if drawing { a * counts[i] as usize } else { a };
                        chances[to] += w * at.chances[a * k + i] as f64;
                        // Who has nothing to throw has no draw to be worth anything.
                        let some = a == 0 || !drawing || counts[i] > 0;
                        if let Some(worth) = worth.filter(|_| some) {
                            values[to].add(w, f64::from(worth[a * k + i]));
                        }
                    }
                }
                chances.iter_mut().for_each(|c| *c /= weight);
                Row {
                    live: live(combos()[one[same[0]]].cards),
                    weight,
                    chances,
                    values: values.into_iter().map(Mean::get).collect(),
                }
            })
            .collect();
        Spot::at(h, choices, unseen, rows)
    }

    /// The choices of the player to act, and what every bucket does: a row of buckets per bet, or for standing pat and
    /// for drawing.
    pub(super) fn here(
        &self,
        h: &Hand,
        buckets: &BadugiHandBuckets,
    ) -> Result<(Vec<Choice>, At), SolveError> {
        let bets = bets(h, &self.spec);
        let rows = self.rows_at(h, buckets)?.ok_or(SolveError::NeverPlayed)?;
        let choices = if bets.is_empty() {
            (0..=self.spec.max_draw).map(Choice::Draw).collect()
        } else {
            bets.into_iter().map(Choice::Bet).collect()
        };
        Ok((choices, rows))
    }
}

pub(super) fn live(cards: [u8; 4]) -> Vec<u8> {
    let mask = evaluate(cards).live;
    let mut ranks: Vec<u8> = (0..4)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| ace_low(cards[i]))
        .collect();
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    ranks
}

#[cfg(test)]
mod tests {
    use super::super::blueprint::small;
    use super::super::table::{TableSpec, TableTrainer};
    use super::*;
    use crate::rules::RuleError;
    use BetAction::*;

    #[test]
    fn the_first_spot_has_every_hand_dealt() {
        let s = small().line(&[]).and_then(Line::spot).unwrap();
        assert_eq!(
            (s.actor, &s.players[..]),
            (Seat::Button, &[Seat::BigBlind, Seat::Button][..])
        );
        assert_eq!((s.pot, s.to_call, s.rows.len()), (15, 5, 1092));
        assert_eq!(s.choices, [Fold, Call, Raise].map(Choice::Bet));
        // 17,160 of 270,725 hands are dealt as a Badugi.
        let four: f64 = s
            .rows
            .iter()
            .filter(|r| r.live.len() == 4)
            .map(|r| r.weight)
            .sum();
        assert!((four - 17_160.0 / 270_725.0).abs() < 1e-9);
        assert_eq!(s.rows.last().unwrap().live, [4, 3, 2, 1]);
        assert!(s
            .rows
            .iter()
            .all(|r| (r.chances.iter().sum::<f64>() - 1.0).abs() < 1e-5));
    }

    #[test]
    fn a_range_narrows_along_the_line() {
        let b = small();
        let open = b.line(&[]).and_then(Line::spot).unwrap();
        let drew = b
            .line(&[Choice::Bet(Raise), Choice::Bet(Call), Choice::Draw(1)])
            .and_then(Line::spot)
            .unwrap();
        assert_eq!(drew.actor, Seat::Button);
        assert_eq!(drew.choices.len(), 4);
        // The button's range at its draw is what it raised.
        let raised: f64 = open.rows.iter().map(|r| r.weight * r.chances[2]).sum();
        let of = |s: &Spot| {
            s.rows
                .iter()
                .find(|r| r.live == [13, 12, 11, 10])
                .map_or(0.0, |r| r.weight)
        };
        let want = open
            .rows
            .iter()
            .find(|r| r.live == [13, 12, 11, 10])
            .map(|r| r.weight * r.chances[2] / raised)
            .unwrap();
        assert!((of(&drew) - want).abs() < 1e-6);
    }

    #[test]
    fn a_line_that_cannot_be_is_refused() {
        let b = small();
        assert!(matches!(
            b.line(&[Choice::Bet(Check)]).and_then(Line::spot),
            Err(SolveError::Rules(RuleError::IllegalBet(Check)))
        ));
        assert!(matches!(
            b.line(&[Choice::Draw(1)]).and_then(Line::spot),
            Err(SolveError::Rules(RuleError::NotDrawing))
        ));
        assert!(matches!(
            b.line(&[Choice::Bet(Fold)]).and_then(Line::spot),
            Err(SolveError::NotADecision)
        ));
        assert!(b
            .line(&[Choice::Bet(Call), Choice::Bet(Check), Choice::Draw(4)])
            .and_then(Line::spot)
            .is_err());
    }

    #[test]
    fn a_table_is_read_by_the_names_of_its_seats() {
        let mut t = TableTrainer::new(TableSpec::whole_hand(3, 400, 1)).unwrap();
        t.train(40, 2);
        let b = t.strategy();
        let s = b.line(&[]).and_then(Line::spot).unwrap();
        assert_eq!(
            (s.actor, &s.players[..]),
            (
                Seat::Button,
                &[Seat::SmallBlind, Seat::BigBlind, Seat::Button][..]
            )
        );
        assert_eq!((s.pot, s.to_call, s.rows.len()), (15, 10, 1092));
        let four: f64 = s
            .rows
            .iter()
            .filter(|r| r.live.len() == 4)
            .map(|r| r.weight)
            .sum();
        assert!((four - 17_160.0 / 270_725.0).abs() < 1e-5);
        assert!(s
            .rows
            .iter()
            .all(|r| (r.chances.iter().sum::<f64>() - 1.0).abs() < 1e-5));
        // The button out of it, the blinds draw: the small blind first.
        let s = b
            .line(&[Choice::Bet(Fold), Choice::Bet(Call), Choice::Bet(Check)])
            .and_then(Line::spot)
            .unwrap();
        assert_eq!((s.actor, s.players.len(), s.pot), (Seat::SmallBlind, 2, 20));
        assert_eq!(s.choices.len(), 4);
        assert!(s
            .rows
            .iter()
            .all(|r| (r.chances.iter().sum::<f64>() - 1.0).abs() < 1e-5));
        // Of six seats.
        assert_eq!(
            (0..6).map(|p| Seat::at(p, 6).word()).collect::<Vec<_>>(),
            ["BTN", "SB", "BB", "LJ", "HJ", "CO"]
        );
    }

    /// A line names every decision on its way, how the range splits there, and where the hand ends.
    #[test]
    fn a_line_keeps_its_steps() {
        let mut t = TableTrainer::new(TableSpec::whole_hand(3, 400, 1)).unwrap();
        t.train(40, 2);
        let table = t.strategy();
        let call = [
            Choice::Bet(Fold),
            Choice::Bet(Call),
            Choice::Bet(Check),
            Choice::Draw(1),
        ];
        let raised = [Choice::Bet(Raise), Choice::Bet(Call), Choice::Draw(1)];
        for (line, seats) in [
            (
                table.line(&call).unwrap(),
                &[
                    Seat::Button,
                    Seat::SmallBlind,
                    Seat::BigBlind,
                    Seat::SmallBlind,
                ][..],
            ),
            (
                small().line(&raised).unwrap(),
                &[Seat::Button, Seat::BigBlind, Seat::BigBlind][..],
            ),
        ] {
            assert_eq!(
                line.steps.iter().map(|s| s.actor).collect::<Vec<_>>(),
                seats
            );
            for step in &line.steps {
                assert!(
                    (step.mix.iter().sum::<f64>() - 1.0).abs() < 1e-5,
                    "{step:?}"
                );
                assert!(step.mix[step.took] > 0.0);
            }
            assert!(matches!(line.reached, Reached::Decision(_)));
        }
        // What a step says of a range is what its own spot says.
        let first = table.line(&[]).and_then(Line::spot).unwrap();
        let raise: f64 = first.rows.iter().map(|r| r.weight * r.chances[2]).sum();
        assert!((table.line(&call).unwrap().steps[0].mix[2] - raise).abs() < 1e-5);
        // Everyone folds: the hand is over, and no decision is left.
        let over = [Choice::Bet(Fold), Choice::Bet(Fold)];
        let Reached::Over { pot, left } = table.line(&over).unwrap().reached else {
            panic!("the hand goes on");
        };
        assert_eq!((pot, left), (15, vec![Seat::BigBlind]));
        assert!(matches!(
            table.line(&over).and_then(Line::spot),
            Err(SolveError::NotADecision)
        ));
    }
}
