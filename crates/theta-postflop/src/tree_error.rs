//! Settings no tree can be built from: of two players and of more, typed or read from a file.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

/// The smallest unit of bets: names of bets have six decimals (`crate::line`), and bets this far apart are never one to them.
pub const LEAST_UNIT: f64 = 0.0001;

/// `rule`: the place of a runout rule, from 0.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeError {
    Amounts { pot: f64, stack: f64, chip_unit: f64 },
    UnitTooFine(f64),
    Stacks(usize),
    /// Lists by player that are not of as many players.
    ByPlayer { stacks: usize, menus: usize, sits_out: usize },
    /// Somebody sits out, or a chip is counted in other parts than the tree of two players counts.
    NotForTwo,
    /// Runout rules, which the builder for three and more players does not know.
    RulesForMany,
    StackNoNumber(f64, f64),
    /// In % of the pot.
    Size(f64),
    Cap { name: &'static str, value: f64 },
    AllinThreshold(f64),
    AllinCommit([f64; 3]),
    /// By a street's or a card's name, as a file has them.
    RuleStreetName(String),
    RuleCardName(String),
    /// `street`: 1 = turn, 2 = river.
    RuleStreet { rule: usize, street: usize, board: usize },
    RuleCards { rule: usize, cards: usize, dealt: usize },
    RuleCardsAndSpr { rule: usize },
    RuleSpr { rule: usize, low: f64, high: f64 },
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use TreeError::*;
        match self {
            Amounts { pot, stack, chip_unit } => write!(f, "pot {pot}, stack {stack}, chip_unit {chip_unit}: the pot has to be above 0, the others 0 or more"),
            UnitTooFine(unit) => write!(f, "chip_unit {unit}: {LEAST_UNIT} of a chip or more"),
            Stacks(n) => write!(f, "stacks: {n} of them for two players"),
            ByPlayer { stacks, menus, sits_out } => write!(f, "{stacks} stacks, {menus} menus of bets, {sits_out} of who sits out: one of each per player, in every runout rule too"),
            NotForTwo => write!(f, "sits_out, parts_of_a_chip: of two players nobody sits out, and a chip has {} parts", crate::inputs::PARTS_FOR_TWO),
            RulesForMany => write!(f, "runout_rules: bets by the cards that come are for two players in this Theta"),
            StackNoNumber(a, b) => write!(f, "stacks: {a} and {b}, which cannot be"),
            Size(x) => write!(f, "bets and raises: {x} % of the pot; a size is above 0"),
            Cap { name, value } => write!(f, "caps.{name}: {value}; an amount is above 0"),
            AllinThreshold(x) => write!(f, "allin_threshold {x}: 0 or more"),
            AllinCommit(x) => write!(f, "allin_commit {x:?}: each from 0 to 1"),
            RuleStreetName(name) => write!(f, "runout_rules: no street {name:?} ({})", crate::inputs::STREETS.join(", ")),
            RuleCardName(name) => write!(f, "runout_rules: no card {name:?}"),
            RuleStreet { rule, street, board } => write!(f, "runout rule {rule}: street {street} is not dealt after a {board}-card board (1 = turn, 2 = river)"),
            RuleCards { rule, cards, dealt } => write!(f, "runout rule {rule}: {cards} cards for a street with {dealt} dealt after the board"),
            RuleCardsAndSpr { rule } => write!(f, "runout rule {rule}: a rule with an SPR range names no cards"),
            RuleSpr { rule, low, high } => write!(f, "runout rule {rule}: SPR range [{low}, {high}) is empty or negative"),
        }
    }
}

impl std::error::Error for TreeError {}

impl Case for TreeError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
