//! One decision of a solved hand, for study: who acts, with what range, and what each hand does.

use super::blueprint::Blueprint;
use super::error::SolveError;
use super::pairs::Policy;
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

#[derive(Clone, Debug)]
pub struct Spot {
    /// The button acts, or the big blind.
    pub button_acts: bool,
    pub street: Street,
    pub pot: u32,
    /// Chips the actor must add to stay in.
    pub to_call: u32,
    pub choices: Vec<Choice>,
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
                Choice::Bet(b) => self.bet_freq(node, b).ok_or(SolveError::NoSuchLine)?.iter().zip(&range[q]).map(|(f, r)| f * r).collect(),
            };
            if range[q].iter().sum::<f64>() <= 0.0 {
                return Err(SolveError::NeverPlayed);
            }
            node = self.next(node, act).ok_or(SolveError::NoSuchLine)?;
        }
        let Node::Decide { player, bets, .. } = &self.s.g.tree.nodes[node] else { return Err(SolveError::NotADecision) };
        let choices: Vec<Choice> = if bets.is_empty() { (0..=self.s.g.spec.max_draw).map(Choice::Draw).collect() } else { bets.iter().map(|&b| Choice::Bet(b)).collect() };
        let seat = h.actor().ok_or(SolveError::NotADecision)?;
        Ok(Spot {
            button_acts: seat == h.button(),
            street: h.street(),
            pot: h.pot(),
            to_call: h.bet_to().saturating_sub(h.street_put(seat)),
            rows: self.rows(node, &range[*player], &choices),
            choices,
        })
    }

    fn rows(&self, node: usize, range: &[f64], choices: &[Choice]) -> Vec<Row> {
        let all = combos();
        let mut by_strength: Vec<u32> = (0..all.len() as u32).filter(|&i| range[i as usize] > 0.0).collect();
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
                        let to = if here.nbets == 0 { here.menu[a].count_ones() as usize } else { a };
                        chances[to] += w * *p as f64;
                    }
                }
                chances.iter_mut().for_each(|c| *c /= weight);
                Row { live: live(all[hands[0] as usize].cards), weight: weight / total, chances }
            })
            .collect()
    }
}

fn live(cards: [u8; 4]) -> Vec<u8> {
    let mask = evaluate(cards).live;
    let mut ranks: Vec<u8> = (0..4).filter(|i| mask & (1 << i) != 0).map(|i| ace_low(cards[i])).collect();
    ranks.sort_unstable_by(|a, b| b.cmp(a));
    ranks
}

#[cfg(test)]
mod tests {
    use super::super::blueprint::small;
    use super::*;
    use crate::rules::RuleError;
    use BetAction::*;

    #[test]
    fn the_first_spot_has_every_hand_dealt() {
        let s = small().spot(&[]).unwrap();
        assert!(s.button_acts);
        assert_eq!((s.pot, s.to_call, s.rows.len()), (15, 5, 1092));
        assert_eq!(s.choices, [Fold, Call, Raise].map(Choice::Bet));
        // 17,160 of 270,725 hands are dealt as a Badugi.
        let four: f64 = s.rows.iter().filter(|r| r.live.len() == 4).map(|r| r.weight).sum();
        assert!((four - 17_160.0 / 270_725.0).abs() < 1e-9);
        assert_eq!(s.rows.last().unwrap().live, [4, 3, 2, 1]);
        assert!(s.rows.iter().all(|r| (r.chances.iter().sum::<f64>() - 1.0).abs() < 1e-5));
    }

    #[test]
    fn a_range_narrows_along_the_line() {
        let b = small();
        let open = b.spot(&[]).unwrap();
        let drew = b.spot(&[Choice::Bet(Raise), Choice::Bet(Call), Choice::Draw(1)]).unwrap();
        assert!(drew.button_acts);
        assert_eq!(drew.choices.len(), 4);
        // The button's range at its draw is what it raised.
        let raised: f64 = open.rows.iter().map(|r| r.weight * r.chances[2]).sum();
        let of = |s: &Spot| s.rows.iter().find(|r| r.live == [13, 12, 11, 10]).map_or(0.0, |r| r.weight);
        let want = open.rows.iter().find(|r| r.live == [13, 12, 11, 10]).map(|r| r.weight * r.chances[2] / raised).unwrap();
        assert!((of(&drew) - want).abs() < 1e-6);
    }

    #[test]
    fn a_line_that_cannot_be_is_refused() {
        let b = small();
        assert!(matches!(b.spot(&[Choice::Bet(Check)]), Err(SolveError::Rules(RuleError::IllegalBet(Check)))));
        assert!(matches!(b.spot(&[Choice::Draw(1)]), Err(SolveError::Rules(RuleError::NotDrawing))));
        assert!(matches!(b.spot(&[Choice::Bet(Fold)]), Err(SolveError::NotADecision)));
        assert!(b.spot(&[Choice::Bet(Call), Choice::Bet(Check), Choice::Draw(4)]).is_err());
    }
}
