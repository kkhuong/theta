//! The parts of a parsed sizing, for writing HRC's notation back as its
//! settings pages do (`qA.toString`, `qz.toString`); the number formats are
//! Java's, so the text itself is written where they are available.

use super::{PostflopSizings, PostflopTerm, Sizings, Term};

/// What the number of a sizing term counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// `2.5bb`.
    BigBlinds,
    /// `3x`: of the previous raise.
    Times,
    /// `90%`: the number is the fraction of the pot (0.9).
    Pot,
    /// `66g`: the number is the fraction (0.66).
    GeometricHint,
    /// `2e`.
    Geometric,
    /// `all-in`; the number is 0.
    AllIn,
}

impl Sizings {
    /// The sizes in order, each a base and what is added per caller.
    pub fn terms(&self) -> Vec<Vec<(Unit, f64)>> {
        let term = |t: &Term| match *t {
            Term::BigBlinds(x) => (Unit::BigBlinds, x),
            Term::Times(x) => (Unit::Times, x),
            Term::Pot(x) => (Unit::Pot, x),
            Term::AllIn => (Unit::AllIn, 0.0),
        };
        self.list.iter().map(|sizing| sizing.0.iter().map(term).collect()).collect()
    }
}

impl PostflopSizings {
    /// The sizes in order.
    pub fn terms(&self) -> Vec<(Unit, f64)> {
        self.list
            .iter()
            .map(|t| match *t {
                PostflopTerm::GeometricHint(x) => (Unit::GeometricHint, x),
                PostflopTerm::Pot(x) => (Unit::Pot, x),
                PostflopTerm::Geometric(n) => (Unit::Geometric, f64::from(n)),
                PostflopTerm::Times(x) => (Unit::Times, x),
                PostflopTerm::BigBlinds(x) => (Unit::BigBlinds, x),
                PostflopTerm::AllIn => (Unit::AllIn, 0.0),
            })
            .collect()
    }
}
