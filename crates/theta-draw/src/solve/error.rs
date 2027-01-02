//! Why a solver refuses a game or a question, and why a strategy is not kept.

use crate::rules::RuleError;
use std::fmt;
use std::sync::Arc;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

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
    /// Someone could be all in, where that is left out.
    StacksCount,
    /// The caller was told to stop (`theta_runtime::control`).
    Stopped,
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
            StacksCount => f.write_str("someone could be all in, which is left out here"),
            Stopped => f.write_str("stopped"),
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

impl Case for SolveError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

impl From<RuleError> for SolveError {
    fn from(e: RuleError) -> Self {
        SolveError::Rules(e)
    }
}

/// Why a strategy or a training is not made, saved or read.
#[derive(Clone, Debug)]
pub enum StoreError {
    Solve(SolveError),
    /// Settings that no file can be kept of.
    Unsuited,
    NotOne,
    /// Made by a later version of this program.
    Newer,
    EndsEarly,
    Damaged,
    OtherGame,
    Misfit,
    File(Arc<std::io::Error>),
    /// The training panicked.
    Fault,
}

impl StoreError {
    pub(super) fn file(e: std::io::Error) -> Self {
        Self::File(Arc::new(e))
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use StoreError::*;
        match self {
            Solve(e) => e.fmt(f),
            Unsuited => f.write_str("a kept strategy needs the full deck, groups of hands, merged lines and the two-choice menu, and plays for every seat"),
            NotOne => f.write_str("not a Badugi strategy or training"),
            Newer => f.write_str("the file was made by a newer version of Theta; update Theta to read it"),
            EndsEarly => f.write_str("the file ends early"),
            Damaged => f.write_str("the file is damaged"),
            OtherGame => f.write_str("the file was made for another game"),
            Misfit => f.write_str("a row of the file does not fit the tree"),
            File(e) => write!(f, "the file: {e}"),
            Fault => f.write_str("training stopped on a fault"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StoreError::Solve(e) => Some(e),
            StoreError::File(e) => Some(&**e),
            _ => None,
        }
    }
}

impl From<SolveError> for StoreError {
    fn from(e: SolveError) -> Self {
        Self::Solve(e)
    }
}
