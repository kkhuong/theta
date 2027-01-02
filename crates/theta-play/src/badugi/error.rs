//! Why Play refuses a move or cannot go on.

use std::fmt;
use theta_draw::rules::RuleError;
use theta_draw::solve::SolveError;

#[derive(Clone, Debug, PartialEq)]
pub enum PlayError {
    NoSession(u64),
    Rules(RuleError),
    Solve(SolveError),
    NotYourBet,
    NotYourDraw,
    /// The next hand, or a review, before this one is over.
    HandNotOver,
    /// A discard that is not a list of cards such as "KdQs".
    DiscardText,
    NotACard(String),
    NotHeld(String),
    NamedTwice(String),
    /// More than the strategy the bots play knows of.
    TooManyCards(u8),
    /// The bot's tree and the table do not agree on who acts: a fault of ours.
    OutOfStep,
}

impl fmt::Display for PlayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use PlayError::*;
        match self {
            NoSession(id) => write!(f, "no Badugi Play session {id}"),
            Rules(e) => e.fmt(f),
            Solve(e) => e.fmt(f),
            NotYourBet => f.write_str("not your betting turn"),
            NotYourDraw => f.write_str("not your draw turn"),
            HandNotOver => f.write_str("finish this hand first"),
            DiscardText => f.write_str("discard cards come in rank-suit pairs"),
            NotACard(s) => write!(f, "could not parse card {s}"),
            NotHeld(s) => write!(f, "{s} is not in your hand"),
            NamedTwice(s) => write!(f, "{s} is named twice"),
            TooManyCards(most) => write!(
                f,
                "at most {most} cards a draw at this table: the strategy the bots play knows no more"
            ),
            OutOfStep => f.write_str("the bot lost track of the hand; start a new session"),
        }
    }
}

impl std::error::Error for PlayError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PlayError::Rules(e) => Some(e),
            PlayError::Solve(e) => Some(e),
            _ => None,
        }
    }
}

impl From<RuleError> for PlayError {
    fn from(e: RuleError) -> Self {
        Self::Rules(e)
    }
}

impl From<SolveError> for PlayError {
    fn from(e: SolveError) -> Self {
        Self::Solve(e)
    }
}
