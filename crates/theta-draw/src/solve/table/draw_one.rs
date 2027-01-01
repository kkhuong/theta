//! Solves draw 1 between two players who are never all in, its betting and its draw. What follows is not played: a net
//! says what each spot after draw 2 is worth, for the ranges that come there by the average play so far. Asked for the
//! play of each pass instead, the answers jump about and the solve stops far from the end (README.md, draw 1 with a net).
//!
//! How good that is, only solving those spots shows ([`super::super::draw_one`]).

use super::super::error::SolveError;
use super::super::net::{Answer, Net, Question};
use super::duel::Duel;
use super::rest::Place;
use super::spec::TableSpec;
use crate::rules::Street;

/// Draw 1, played out by both.
pub(in crate::solve) struct DrawOne {
    duel: Duel,
}

impl DrawOne {
    /// `at`: the start of the betting after draw 1.
    pub fn solve(
        spec: &TableSpec,
        at: &Place,
        net: &Net,
        passes: u32,
    ) -> Result<DrawOne, SolveError> {
        Self::watched(spec, at, net, passes, |_, _| ())
    }

    /// The same, and `see` is shown the spots after draw 2 as the net is first asked about them in each pass.
    pub fn watched(
        spec: &TableSpec,
        at: &Place,
        net: &Net,
        passes: u32,
        mut see: impl FnMut(u32, &[(f32, Place)]),
    ) -> Result<DrawOne, SolveError> {
        if !spec.never_all_in() {
            return Err(SolveError::StacksCount);
        }
        let mut duel = Duel::laid_until(spec, at, Street::Draw1)?;
        // Who acts first here does so after the draw too, unless this is not the start of the round.
        let first = |x: &(f32, Place)| x.1.hand.actor() == at.hand.actor();
        if at.hand.street() != Street::Draw1 || !duel.arrivals().iter().all(first) {
            return Err(SolveError::NotADecision);
        }
        for pass in 1..=passes {
            for p in 0..2 {
                let spots = duel.arrivals();
                if p == 0 {
                    see(pass, &spots);
                }
                let asked: Result<Vec<_>, _> = spots.iter().map(|x| x.1.asked()).collect();
                duel.know(net.answers(&asked?));
                duel.learn(p, pass);
            }
        }
        Ok(DrawOne { duel })
    }

    /// The spots after draw 2 this strategy leads to, and how often.
    pub fn arrivals(&self) -> Vec<(f32, Place)> {
        self.duel.arrivals()
    }

    /// What a perfect opponent wins on average by leaving this strategy in draw 1, in chips, when the spots after draw 2
    /// are worth `beyond`, in the order of [`Self::arrivals`].
    pub fn loss(&mut self, beyond: Vec<Answer>) -> f64 {
        self.duel.know(beyond);
        self.duel.loss()
    }
}

impl Place {
    /// The two players left, the first to act first.
    pub fn two(&self) -> Result<[usize; 2], SolveError> {
        let hand = &self.hand;
        let first = hand.actor().ok_or(SolveError::NotADecision)?;
        let mut others = (0..hand.n()).filter(|&s| s != first && !hand.folded(s));
        match (others.next(), others.next()) {
            (Some(other), None) => Ok([first, other]),
            _ => Err(SolveError::NotADecision),
        }
    }

    /// This spot at the start of a round of betting, as a net is asked.
    pub fn asked(&self) -> Result<Question, SolveError> {
        Ok(Question {
            pot: self.hand.pot() as f32 / self.hand.stakes().big_bet() as f32,
            ranges: self.two()?.map(|s| self.ranges[s].clone()),
        })
    }

    /// What the spot is worth as a net answers, from what `duel::worth` says.
    pub fn answer(&self, mut worth: [Vec<f32>; 2]) -> Result<Answer, SolveError> {
        let (two, pot) = (self.two()?, self.hand.pot() as f32);
        for (p, v) in worth.iter_mut().enumerate() {
            let met = self.buckets.clear(&self.ranges[two[1 - p]]);
            let paid = self.hand.contrib(two[p]) as f32;
            v.iter_mut()
                .zip(met)
                .for_each(|(v, m)| *v = (*v / m + paid) / pot);
        }
        Ok(worth)
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::net::silent;
    use super::*;
    use crate::rules::{BetAction, Hand};
    use crate::solve::hand_buckets::buckets;
    use crate::solve::table::{after, bets};
    use crate::solve::tree::Act;

    /// A net that only knows who wins if everyone draws once more and nobody bets. Betting into that game is learned to
    /// the end, in its own eyes, and what the two win there adds up.
    #[test]
    fn draw_one_is_solved_for_what_the_net_says() {
        let spec = TableSpec::whole_hand(2, 400, 1);
        let buckets = buckets(spec.max_draw);
        let mut hand = Hand::start(spec.setup.clone()).unwrap();
        while hand.street() != Street::Draw1 {
            let quiet = |b: &BetAction| matches!(b, BetAction::Check | BetAction::Call);
            let quiet = bets(&hand, &spec).into_iter().find(quiet);
            hand = after(&hand, quiet.map_or(Act::Draw(2), Act::Bet));
        }
        let at = Place {
            hand,
            ranges: vec![buckets.share.clone(); 2],
            buckets: buckets.clone(),
        };
        let net = silent(buckets);
        let mut solved = DrawOne::solve(&spec, &at, &net, 60).unwrap();
        let spots = solved.arrivals();
        // Nine ways to end the betting with two in, and sixteen ways to draw.
        assert_eq!(spots.len(), 9 * 16);
        let often: f32 = spots.iter().map(|x| x.0).sum();
        assert!(often > 0.5 && often < 1.001, "{often}");
        let asked: Vec<_> = spots.iter().map(|x| x.1.asked().unwrap()).collect();
        let off = solved.loss(net.answers(&asked)) / f64::from(at.hand.pot());
        assert!((-1e-4..0.01).contains(&off), "{off}");
        let worth = solved.duel.worth(false);
        let all = |p: usize| {
            worth[p]
                .iter()
                .zip(&at.ranges[p])
                .map(|(v, r)| v * r)
                .sum::<f32>()
        };
        assert!(
            (all(0) + all(1)).abs() < 0.01 * at.hand.pot() as f32,
            "{} {}",
            all(0),
            all(1)
        );
        // In the middle of the round the other acts first after the draw.
        let bet = bets(&at.hand, &spec)
            .into_iter()
            .find(|b| *b != BetAction::Check);
        let later = Place {
            hand: after(&at.hand, Act::Bet(bet.unwrap())),
            ..at
        };
        assert!(DrawOne::solve(&spec, &later, &net, 1).is_err());
    }
}
