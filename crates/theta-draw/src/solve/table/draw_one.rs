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
use super::strategy::TableStrategy;
use crate::rules::Street;
use crate::solve::stop::{go_on, so_far};
use theta_runtime::gains::Rule;

/// Draw 1, played out by both.
pub(in crate::solve) struct DrawOne {
    duel: Duel,
    passes: u32,
    pot: f64,
}

/// Passes between two looks at how far the answer still is, as the net sees it.
const LOOK: u32 = 25;

impl DrawOne {
    /// Nothing solved yet. `at`: the start of the betting after draw 1.
    pub fn new(spec: &TableSpec, at: &Place) -> Result<DrawOne, SolveError> {
        if !spec.never_all_in() {
            return Err(SolveError::StacksCount);
        }
        let duel = Duel::laid_until(spec, at, Street::Draw1)?;
        // Who acts first here does so after the draw too, unless this is not the start of the round.
        let first = |x: &(f32, Place)| x.1.hand.actor() == at.hand.actor();
        if at.hand.street() != Street::Draw1 || !duel.arrivals().iter().all(first) {
            return Err(SolveError::NotADecision);
        }
        Ok(DrawOne {
            duel,
            passes: 0,
            pot: f64::from(at.hand.pot()),
        })
    }

    /// Solved until what the players could still win by playing otherwise, as the net sees it, is by the rule no more than the target,
    /// a share of the pot; and what it is then. At most `most` passes, and the best answer on the way. It is not to be passed on from there.
    pub fn solve(
        spec: &TableSpec,
        at: &Place,
        net: &Net,
        (target, rule): (f64, Rule),
        most: u32,
    ) -> Result<(DrawOne, f64), SolveError> {
        let mut one = Self::new(spec, at)?;
        // The answer does not come closer steadily, so the best one seen is kept.
        let mut best = (f64::INFINITY, Vec::new());
        loop {
            go_on()?;
            one.pass(net)?;
            let last = one.passes >= most;
            if !last && one.passes % LOOK != 0 {
                continue;
            }
            let said = one.said(net)?;
            let off = one.off(said, rule);
            if off < best.0 {
                best = (off, one.duel.averages());
            }
            so_far(Street::Draw1, best.0);
            if best.0 <= target || last {
                one.duel.play(&best.1);
                return Ok((one, best.0));
            }
        }
    }

    /// Both players learn once.
    pub fn pass(&mut self, net: &Net) -> Result<(), SolveError> {
        self.passes += 1;
        for p in 0..2 {
            let said = self.said(net)?;
            self.duel.know(said);
            self.duel.learn(p, self.passes);
        }
        Ok(())
    }

    /// What the net says of every spot after draw 2, in the order of [`Self::arrivals`].
    pub fn said(&self, net: &Net) -> Result<Vec<Answer>, SolveError> {
        let asked: Result<Vec<_>, _> = self.arrivals().iter().map(|x| x.1.asked()).collect();
        Ok(net.answers(&asked?))
    }

    pub fn strategy(&self) -> TableStrategy {
        self.duel.strategy(u64::from(self.passes))
    }

    /// The spots after draw 2 this strategy leads to, and how often.
    pub fn arrivals(&self) -> Vec<(f32, Place)> {
        self.duel.arrivals()
    }

    /// What a perfect opponent wins on average by leaving this strategy in draw 1, as a share of the pot, when the spots
    /// after draw 2 are worth `beyond`, in the order of [`Self::arrivals`].
    pub fn loss(&mut self, beyond: Vec<Answer>) -> f64 {
        self.off(beyond, Rule::Average)
    }

    fn off(&mut self, beyond: Vec<Answer>, rule: Rule) -> f64 {
        self.duel.know(beyond);
        rule.of(&self.duel.gains()) / self.pot
    }
}

impl Place {
    /// The two players left, the first to act first.
    pub fn two(&self) -> Result<[usize; 2], SolveError> {
        let two = self.hand.facing().filter(|_| self.live().len() == 2);
        two.ok_or(SolveError::NotADecision)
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

    /// The start of draw 1 after a hand nobody raised.
    fn quiet() -> (TableSpec, Place) {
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
            buckets,
        };
        (spec, at)
    }

    /// A net that only knows who wins if everyone draws once more and nobody bets. Betting into that game is learned to
    /// the end, in its own eyes, and what the two win there adds up.
    #[test]
    fn draw_one_is_solved_for_what_the_net_says() {
        let (spec, at) = quiet();
        let net = silent(at.buckets.clone());
        let (mut solved, off) = DrawOne::solve(&spec, &at, &net, (0.0, Rule::Average), 60).unwrap();
        let spots = solved.arrivals();
        // Nine ways to end the betting with two in, and sixteen ways to draw.
        assert_eq!(spots.len(), 9 * 16);
        let often: f32 = spots.iter().map(|x| x.0).sum();
        assert!(often > 0.5 && often < 1.001, "{often}");
        assert!((-1e-4..0.01).contains(&off), "{off}");
        let said = solved.said(&net).unwrap();
        assert!((solved.loss(said) - off).abs() < 1e-6);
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
        assert!(DrawOne::new(&spec, &later).is_err());
    }

    /// What the tree and the answers of the net take of a pass.
    #[test]
    #[ignore = "a timing"]
    fn a_pass_takes() {
        let (spec, at) = quiet();
        let net = silent(at.buckets.clone());
        let mut one = DrawOne::new(&spec, &at).unwrap();
        one.pass(&net).unwrap();
        let time = |what: &str, work: &mut dyn FnMut()| {
            let begun = std::time::Instant::now();
            (0..10).for_each(|_| work());
            eprintln!("{what}: {:?}", begun.elapsed() / 10);
        };
        time("the spots", &mut || drop(one.arrivals()));
        time("the net", &mut || drop(one.said(&net).unwrap()));
        time("learning", &mut || one.duel.learn(0, 2));
    }
}
