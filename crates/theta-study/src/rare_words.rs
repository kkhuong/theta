//! What a user reads of a rare decision: the words of each [`Mark`], and the problem an answer's quality names for it. Which decision is marked is
//! `crate::rarespots::lines`'s to say.

use crate::rarespots::lines::Mark;
use theta_runtime::quality::{NotGood, Problem};

/// What the solver did too little of at a decision that is not solved yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TooLittle {
    /// A sampled solve deals hands.
    Deals,
    /// A counted one works on every hand, each as often as it comes there.
    Work,
}

/// What a mark means where nobody gets to the decision, whatever its solver does.
pub const NOBODY_GETS_HERE: &str = "Nobody gets here, so there is nothing to solve it against: the numbers here are not a strategy.";

/// What a mark means, in a few words.
pub fn in_short(mark: Mark, too_little: TooLittle) -> String {
    match (mark, too_little) {
        (Mark::NotSolvedYet, TooLittle::Deals) => "hardly any hand comes here, and too few deals did: the numbers are not a strategy",
        (Mark::NotSolvedYet, TooLittle::Work) => "hardly any hand comes here, and the solver hardly worked on it: the numbers are not a strategy",
        (Mark::RareLine, _) => "hardly any hand comes here: solved for ranges that are no more than a guess",
    }
    .into()
}

/// The same in full sentences, for the note above a decision. `nobody` gets there: no hand does, or no two that fit together. `too_little`: what its solver would do
/// too little of.
pub fn in_full(mark: Mark, nobody: bool, too_little: TooLittle) -> &'static str {
    match (mark, too_little) {
        (Mark::NotSolvedYet, _) if nobody => NOBODY_GETS_HERE,
        (Mark::NotSolvedYet, TooLittle::Deals) => "Too few deals came by to solve it: the numbers here are not a strategy.",
        (Mark::NotSolvedYet, TooLittle::Work) => "Almost nobody gets here, so the solver hardly worked on it: the numbers are leftovers, not a strategy.",
        (Mark::RareLine, TooLittle::Deals) => "This spot itself is solved, but the ranges that get here rest on few deals: another solve can have others, and give other frequencies here.",
        (Mark::RareLine, TooLittle::Work) => "This spot is solved, but for ranges that hardly ever get here: another solve can have other ranges on the way, and then another answer.",
    }
}

/// What the quality of the decision at `line` says of its mark.
pub fn not_good(mark: Mark, too_little: TooLittle, line: &str) -> NotGood {
    let problem = match mark {
        Mark::NotSolvedYet => Problem::Decision,
        Mark::RareLine => Problem::RareLine,
    };
    NotGood {
        line: Some(line.into()),
        ..NotGood::new(problem, in_short(mark, too_little))
    }
}
