//! Why a solver refuses a game or a question.

use crate::rules::RuleError;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum SolveError {
    Rules(RuleError),
    // The game.
    PlayersLeft {
        found: usize,
        want: usize,
    },
    Draws(u8),
    DrawLimit(u8),
    StackTooShort {
        stack: u32,
        least: u32,
    },
    NoDecision,
    DeckTooShort {
        cards: usize,
        need: usize,
    },
    CardTwice,
    /// A listed deal repeats a card or uses one the deck does not have.
    BadDeal,
    NoDeals,
    // Ranges.
    RangeLength {
        found: usize,
        want: usize,
    },
    RangeWeight,
    RangeEmpty,
    /// No pair of hands of the two ranges can be held at once.
    RangesClash,
    // Settings that do not go together.
    TwinsNotAlike,
    GroupsNeedShortMenu,
    NeedsFullDeck,
    RangeTrainingNeeds,
    // Size.
    TreeTooLarge,
    TooManyRows {
        rows: usize,
        limit: usize,
        iterations: u64,
    },
    // Questions.
    FirstActor(usize),
    NotADecision,
    NoSuchLine,
    LineTooLong {
        step: usize,
    },
    IllegalStep {
        step: usize,
        action: usize,
        choices: usize,
    },
    OtherActions(String),
    HandNotInSolve,
    /// The file of a strategy went away or cannot be read.
    StrategyFile,
    AfterOwnDraw,
    NeverPlayed,
}

impl fmt::Display for SolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use SolveError::*;
        match self {
            Rules(e) => e.fmt(f),
            PlayersLeft { found, want } => write!(f, "this solver needs {want} players left in the hand, not {found}"),
            Draws(n) => write!(f, "{n} draws: 0 to 3"),
            DrawLimit(n) => write!(f, "{n} cards a draw: at most 4"),
            StackTooShort { stack, least } => write!(f, "a stack of {stack} chips: at least {least}"),
            NoDecision => f.write_str("no decisions in this game"),
            DeckTooShort { cards, need } => write!(f, "{cards} cards in the deck: {need} are needed so that it cannot run out"),
            CardTwice => f.write_str("a card is in the deck twice"),
            BadDeal => f.write_str("a deal repeats a card or uses one outside the deck"),
            NoDeals => f.write_str("no deals"),
            RangeLength { found, want } => write!(f, "a range or strategy of {found} numbers for {want} hands"),
            RangeWeight => f.write_str("a range has a weight below 0 or no number"),
            RangeEmpty => f.write_str("an empty range"),
            RangesClash => f.write_str("the two ranges share cards in every pair"),
            TwinsNotAlike => f.write_str("suit twins can be tied only on random deals or suit-symmetric ranges from the full deck"),
            GroupsNeedShortMenu => f.write_str("groups of hands need the two-choice or neighbouring draw menu"),
            NeedsFullDeck => f.write_str("this needs the full deck of 52 cards"),
            RangeTrainingNeeds => f.write_str("range training needs random deals from the full deck and the two-choice menu"),
            TreeTooLarge => f.write_str("the public tree is too large; merge lines, or limit bets or draws"),
            TooManyRows { rows, limit, iterations } => write!(f, "stopped at {rows} rows after {iterations} iterations: over the limit of {limit}"),
            FirstActor(p) => write!(f, "first actor {p}: 0 or 1"),
            NotADecision => f.write_str("not a decision"),
            NoSuchLine => f.write_str("no such line"),
            LineTooLong { step } => write!(f, "the line goes on after the hand ended, at step {step}"),
            IllegalStep { step, action, choices } => write!(f, "action {action} is not one of the {choices} at step {step}"),
            OtherActions(what) => write!(f, "the strategy has an action the tree does not: {what}"),
            HandNotInSolve => f.write_str("hand is not in this solve"),
            StrategyFile => f.write_str("the strategy's file cannot be read"),
            AfterOwnDraw => f.write_str("values are only estimated before the player's first draw"),
            NeverPlayed => f.write_str("the strategy never plays this line"),
        }
    }
}

impl std::error::Error for SolveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SolveError::Rules(e) => Some(e),
            _ => None,
        }
    }
}

impl From<RuleError> for SolveError {
    fn from(e: RuleError) -> Self {
        SolveError::Rules(e)
    }
}
