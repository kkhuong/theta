//! One decision of a solved hand, for study: who acts, with what range, and what each hand does.

use super::blueprint::Blueprint;
use super::error::SolveError;
use super::kinds::{kinds_with, Kinds};
use super::pairs::Policy;
use super::table::{bets, At, TableStrategy};
use super::tree::{Act, Node};
use crate::hands::combos;
use crate::rules::{BetAction, Hand, Setup, Street};
use theta_cards::badugi::{ace_low, evaluate};

/// Replacements tried for each hand of a range at a draw. The rows put hundreds of hands together, so few do.
const DRAW_SAMPLES: usize = 12;

/// An action as the table sees it: of a draw, only the number of cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Bet(BetAction),
    Draw(u8),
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

    fn of(h: &Hand, seat: usize) -> Seat {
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

fn players(h: &Hand) -> Vec<Seat> {
    (1..=h.n())
        .map(|i| (h.button() + i) % h.n())
        .filter(|&s| !h.folded(s))
        .map(|s| Seat::of(h, s))
        .collect()
}

#[derive(Clone, Debug)]
pub struct Spot {
    pub actor: Seat,
    /// Players still in, in the order they act after a draw.
    pub players: Vec<Seat>,
    pub street: Street,
    pub pot: u32,
    /// Chips the actor must add to stay in.
    pub to_call: u32,
    pub choices: Vec<Choice>,
    /// Share of the range that training never brought here. Its rows show every choice alike.
    pub unseen: f64,
    /// Weakest first. Live cards the range does not have are left out.
    pub rows: Vec<Row>,
}

impl Blueprint {
    /// The decision after `line`, from the deal on.
    pub fn spot(&self, line: &[Choice]) -> Result<Spot, SolveError> {
        let mut setup = Setup::heads_up(1);
        setup.stacks = vec![self.stack(); 2];
        let mut h = Hand::start(setup)?;
        let mut range = [vec![1.0; combos().len()], vec![1.0; combos().len()]];
        let mut node = 0;
        for &choice in line {
            let q = self.s.g.actor(node);
            let act = match choice {
                Choice::Draw(n) => {
                    h.draw(((1u16 << n.min(7)) - 1) as u8)?;
                    Act::Draw(n)
                }
                Choice::Bet(b) => {
                    h.bet(b)?;
                    Act::Bet(b)
                }
            };
            range[q] = match choice {
                Choice::Draw(n) => self.advance_as(node, &range[q], n, 0.0, DRAW_SAMPLES),
                Choice::Bet(b) => self
                    .bet_freq(node, b)
                    .ok_or(SolveError::NoSuchLine)?
                    .iter()
                    .zip(&range[q])
                    .map(|(f, r)| f * r)
                    .collect(),
            };
            if range[q].iter().sum::<f64>() <= 0.0 {
                return Err(SolveError::NeverPlayed);
            }
            node = self.next(node, act).ok_or(SolveError::NoSuchLine)?;
        }
        let Node::Decide { player, bets, .. } = &self.s.g.tree.nodes[node] else {
            return Err(SolveError::NotADecision);
        };
        let choices: Vec<Choice> = if bets.is_empty() {
            (0..=self.s.g.spec.max_draw).map(Choice::Draw).collect()
        } else {
            bets.iter().map(|&b| Choice::Bet(b)).collect()
        };
        let seat = h.actor().ok_or(SolveError::NotADecision)?;
        Ok(Spot {
            actor: Seat::of(&h, seat),
            players: players(&h),
            street: h.street(),
            pot: h.pot(),
            to_call: h.bet_to().saturating_sub(h.street_put(seat)),
            unseen: self.unseen(node, &range[*player]),
            rows: self.rows(node, &range[*player], &choices),
            choices,
        })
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
                }
            })
            .collect()
    }
}

impl TableStrategy {
    /// The decision after `line`, from the deal on. Ranges are kept by kind, as in training.
    pub fn spot(&self, line: &[Choice]) -> Result<Spot, SolveError> {
        let kinds = kinds_with(&self.labels);
        let k = kinds.len();
        let mut h = Hand::start(self.spec.setup.clone())?;
        let mut range = vec![kinds.share.clone(); h.n()];
        for &choice in line {
            let seat = h.actor().ok_or(SolveError::NotADecision)?;
            let (choices, At { chances: rows, .. }) = self.here(&h, &kinds)?;
            let at = choices.iter().position(|&c| c == choice);
            let took: Vec<f32> = rows
                .iter()
                .enumerate()
                .map(|(x, s)| s * range[seat][x % k])
                .collect();
            range[seat] = match choice {
                Choice::Bet(b) => {
                    h.bet(b)?;
                    let a = at.ok_or(SolveError::NoSuchLine)?;
                    took[a * k..(a + 1) * k].to_vec()
                }
                Choice::Draw(n) => {
                    let left = h.street().draws_left();
                    h.draw(((1u16 << n.min(7)) - 1) as u8)?;
                    at.ok_or(SolveError::NoSuchLine)?;
                    kinds.replaced(&kinds.sent(&took, left, n), left, n)
                }
            };
            let sum: f32 = range[seat].iter().sum();
            if sum <= 0.0 {
                return Err(SolveError::NeverPlayed);
            }
            range[seat].iter_mut().for_each(|x| *x /= sum);
        }
        let seat = h.actor().ok_or(SolveError::NotADecision)?;
        let (
            choices,
            At {
                chances: rows,
                seen,
            },
        ) = self.here(&h, &kinds)?;
        let drawing = matches!(choices[0], Choice::Draw(_));
        let counts = &kinds.count[h.street().draws_left()];
        // Kinds of one strength hold the same live cards and differ in the draw they are offered.
        let mut one = vec![0usize; k];
        kinds
            .labels
            .of
            .iter()
            .enumerate()
            .for_each(|(i, &kind)| one[kind as usize] = i);
        let of: Vec<usize> = (0..k).filter(|&i| range[seat][i] > 0.0).collect();
        let key = |i: usize| combos()[one[i]].key;
        let unseen = of
            .iter()
            .filter(|&&i| !seen[i])
            .fold(0.0, |sum, &i| sum + range[seat][i] as f64);
        let rows = of
            .chunk_by(|&a, &b| key(a) == key(b))
            .map(|same| {
                let (mut weight, mut chances) = (0.0, vec![0.0; choices.len()]);
                for &i in same {
                    let w = range[seat][i] as f64;
                    weight += w;
                    for a in 0..rows.len() / k {
                        chances[if drawing { a * counts[i] as usize } else { a }] +=
                            w * rows[a * k + i] as f64;
                    }
                }
                chances.iter_mut().for_each(|c| *c /= weight);
                Row {
                    live: live(combos()[one[same[0]]].cards),
                    weight,
                    chances,
                }
            })
            .collect();
        Ok(Spot {
            actor: Seat::of(&h, seat),
            players: players(&h),
            street: h.street(),
            pot: h.pot(),
            to_call: h.bet_to().saturating_sub(h.street_put(seat)),
            choices,
            unseen,
            rows,
        })
    }

    /// The choices of the player to act, and what every kind does: a row of kinds per bet, or for standing pat and
    /// for drawing.
    fn here(&self, h: &Hand, kinds: &Kinds) -> Result<(Vec<Choice>, At), SolveError> {
        let bets = bets(h, &self.spec);
        let rows = self.rows_at(h, kinds)?.ok_or(SolveError::NeverPlayed)?;
        let choices = if bets.is_empty() {
            (0..=self.spec.max_draw).map(Choice::Draw).collect()
        } else {
            bets.into_iter().map(Choice::Bet).collect()
        };
        Ok((choices, rows))
    }
}

fn live(cards: [u8; 4]) -> Vec<u8> {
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
        let s = small().spot(&[]).unwrap();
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
        let open = b.spot(&[]).unwrap();
        let drew = b
            .spot(&[Choice::Bet(Raise), Choice::Bet(Call), Choice::Draw(1)])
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
            b.spot(&[Choice::Bet(Check)]),
            Err(SolveError::Rules(RuleError::IllegalBet(Check)))
        ));
        assert!(matches!(
            b.spot(&[Choice::Draw(1)]),
            Err(SolveError::Rules(RuleError::NotDrawing))
        ));
        assert!(matches!(
            b.spot(&[Choice::Bet(Fold)]),
            Err(SolveError::NotADecision)
        ));
        assert!(b
            .spot(&[Choice::Bet(Call), Choice::Bet(Check), Choice::Draw(4)])
            .is_err());
    }

    #[test]
    fn a_table_is_read_by_the_names_of_its_seats() {
        let mut t = TableTrainer::new(TableSpec::whole_hand(3, 400, 1)).unwrap();
        t.train(40, 2);
        let b = t.strategy();
        let s = b.spot(&[]).unwrap();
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
            .spot(&[Choice::Bet(Fold), Choice::Bet(Call), Choice::Bet(Check)])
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
}
