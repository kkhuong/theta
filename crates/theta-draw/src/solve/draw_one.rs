//! How well draw 1 is played when a net says what follows it ([`super::net`]), measured by solving what follows.

use super::hand_buckets::buckets_with;
use super::net::{Answer, Net};
use super::spot::Choice;
use super::table::{loss, worth_of_many, DrawOne, Place, TableStrategy};
use crate::rules::Street;
use std::path::Path;
use theta_runtime::error::Error;

/// What a perfect opponent wins of the pot on average by leaving a strategy in draw 1.
#[derive(Clone, Copy, Debug)]
pub struct Grade {
    pub pot: u32,
    /// The trained table's strategy, which is played after draw 1 too.
    pub trained: f64,
    /// Draw 1 solved with the net, with every spot after it solved.
    pub solved: f64,
    /// The same as the net sees it.
    pub claimed: f64,
    /// By how many pots the net is wrong about those spots, for the hands held, each spot as often as it comes up.
    pub net: f64,
}

pub struct Grader<'a> {
    trained: &'a TableStrategy,
    net: Net,
    /// Of solving draw 1, and of each spot after it.
    passes: (u32, u32),
}

impl<'a> Grader<'a> {
    pub fn new(trained: &'a TableStrategy, net: &Path, passes: (u32, u32)) -> Result<Self, Error> {
        let net = Net::open(net, buckets_with(&trained.labels))?;
        Ok(Grader {
            trained,
            net,
            passes,
        })
    }

    /// Draw 1 after `line`, which ends with the last card of draw 1 and leaves two players.
    pub fn grade(&self, line: &[Choice]) -> Result<Grade, Error> {
        let start = self.trained.walk(line)?.place;
        let pot = start.hand.pot();
        let share = |chips: f64| chips / f64::from(pot);
        let trained = loss(self.trained, &start, Street::Draw1)?;
        let solved = DrawOne::solve(self.trained.spec(), &start, &self.net, self.passes.0);
        let mut solved = solved?;
        let spots = solved.arrivals();
        let asked: Result<Vec<_>, _> = spots.iter().map(|x| x.1.asked()).collect();
        let said = self.net.answers(&asked?);
        let truth = self.solve(&spots)?;
        let net = apart(&spots, &said, &truth)?;
        let claimed = solved.loss(said);
        Ok(Grade {
            pot,
            trained: share(trained),
            solved: share(solved.loss(truth)),
            claimed: share(claimed),
            net,
        })
    }

    fn solve(&self, spots: &[(f32, Place)]) -> Result<Vec<Answer>, Error> {
        let spots: Vec<&Place> = spots.iter().map(|x| &x.1).collect();
        let worth = worth_of_many(self.trained.spec(), &spots, self.passes.1)?;
        let all = spots.iter().zip(worth).map(|(x, w)| x.answer(w));
        Ok(all.collect::<Result<_, _>>()?)
    }
}

/// The mean gap between two answers over the hands held, each spot as often as it comes up.
fn apart(spots: &[(f32, Place)], said: &[Answer], truth: &[Answer]) -> Result<f64, Error> {
    let (mut all, mut far) = (0.0, 0.0);
    for (((often, spot), said), truth) in spots.iter().zip(said).zip(truth) {
        for (p, range) in spot.asked()?.ranges.iter().enumerate() {
            let gaps = said[p].iter().zip(&truth[p]).map(|(x, y)| (x - y).abs());
            let gap: f32 = gaps.zip(range).map(|(x, r)| x * r).sum();
            far += f64::from(often * gap);
            all += f64::from(*often);
        }
    }
    Ok(far / all)
}
