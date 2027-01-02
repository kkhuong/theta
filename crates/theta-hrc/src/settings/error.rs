//! What a hand's settings lack, or say in a way that is no hand. The names are the file's own.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsError {
    /// `of`: the object that has no `key`.
    Missing {
        of: &'static str,
        key: &'static str,
    },
    NoList(&'static str),
    NoWholeNumber(&'static str),
    /// Of a list.
    NoNumberIn(&'static str),
    /// Of one value.
    NoNumber(&'static str),
    /// One of HRC's words that is none of them, as the file has it.
    UnknownWord {
        what: &'static str,
        value: String,
    },
    /// There is an ante, and not who posts it.
    AntePayer,
    Blinds,
    LevelBlinds,
    Splash,
    CapAmount(String),
    CapCount(String),
    // Prizes.
    PrizesNoObject,
    NoPlace(String),
    PrizeNoNumber(i64),
    PrizeMissing(i64),
    // The equity model.
    UnknownModel(String),
    /// The method was chosen, and is not named.
    MethodMissing {
        chosen: String,
    },
    // Card groups, and a hand from a later street on.
    AbstractionsUnnamed,
    SubtreeLacks(&'static str),
    SubtreePlayer(usize),
    SubtreeActive(usize),
    Board(String),
    SequenceAfterTheEnd,
    SequencePlayer {
        player: String,
        seat: usize,
    },
    SequenceAmount,
    SequenceAction(Option<String>),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use SettingsError::*;
        match self {
            Missing { of, key } => write!(f, "{of} has no \"{key}\""),
            NoList(what) => write!(f, "{what} is not a list"),
            NoWholeNumber(what) => write!(f, "{what} has a value that is not a whole number"),
            NoNumberIn(what) => write!(f, "{what} has a value that is not a number"),
            NoNumber(what) => write!(f, "{what} is not a number"),
            UnknownWord { what, value } => write!(f, "unknown {what} {value}"),
            AntePayer => f.write_str(
                "handdata.anteType is not given, and there is an ante: REGULAR (every player), BB_ANTE_BLIND_FIRST or BB_ANTE_ANTE_FIRST",
            ),
            Blinds => f.write_str("blinds must be [big blind, small blind, ante]"),
            LevelBlinds => f.write_str("tolevel must be [big blind, small blind, ante]"),
            Splash => f.write_str("splash must be a whole number of hundredths of a chip, 0 or more"),
            CapAmount(key) => write!(f, "{key} must be a positive number of chips"),
            CapCount(key) => write!(f, "{key} must be a count"),
            PrizesNoObject => f.write_str("prizes is not an object"),
            NoPlace(text) => write!(f, "\"{text}\" is not a place"),
            PrizeNoNumber(place) => write!(f, "the prize for place {place} is not a number"),
            PrizeMissing(place) => write!(f, "no prize for place {place}"),
            UnknownModel(id) => write!(f, "unknown equity model \"{id}\""),
            MethodMissing { chosen } => write!(f, "method_chosen {chosen}, and no method of tournament ICM"),
            AbstractionsUnnamed => f.write_str("the file does not name its abstractions"),
            SubtreeLacks(what) => write!(f, "the subtree has no {what}"),
            SubtreePlayer(player) => write!(f, "the subtree has no player {player}"),
            SubtreeActive(player) => write!(f, "player {player} of the subtree has no \"active\""),
            Board(text) => write!(f, "cannot read the board {text:?}"),
            SequenceAfterTheEnd => f.write_str("the subtree's sequence goes on after the hand is over"),
            SequencePlayer { player, seat } => {
                write!(f, "the subtree's sequence has player {player} act where seat {seat} is to act")
            }
            SequenceAmount => f.write_str("a raise of the subtree's sequence has no amount"),
            SequenceAction(action) => {
                write!(f, "the subtree's sequence has the action {action:?} where it is not possible")
            }
        }
    }
}

impl std::error::Error for SettingsError {}

impl Case for SettingsError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}
