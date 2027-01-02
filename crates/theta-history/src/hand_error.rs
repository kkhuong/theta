//! Why a hand of a text is not read: what the import says of each hand it leaves out.

use crate::xml::Stop;
use std::fmt;
use theta_runtime::error::Case;

/// Where Java throws an exception, and where a hand lacks what it cannot do without.
#[derive(Clone, Debug, PartialEq)]
pub enum HandError {
    /// Something looked for is not there.
    CutOff,
    NoHandStart,
    /// By its name: "button", "amount".
    Missing(&'static str),
    NoGameElement,
    BlindsNotRecognized,
    /// Not a tournament hand, or one without a known hero.
    NoKnownHero,
    NoKnownHeroOrMalformed,
    /// A hand of a session whose other hands are read.
    Skipped(Box<HandError>),
    // Texts of numbers, dates and cards.
    Date(String),
    DateWithoutTime,
    NumberTooLarge(String),
    NoNumber(String),
    /// As Java says it of an integer or a double.
    InputString(String),
    SplitCharacter,
    AmountTooLarge,
    NotCards(String),
    EmptyCard,
    HoleCardAtTheEnd,
    ShortBoard,
    // Seats and players.
    SeatIndex(i64),
    SeatOutside,
    PlayerOutside,
    PlayerIndex(i32),
    NoButton,
    NoBigBlind,
    /// A name in an action that sits at no seat.
    NotSeated(String),
    UnknownPlayer(Option<String>),
    PlayerWithoutName,
    CardsWithoutPlayer,
    CardsForEmptySeat,
    HeroCardsWithoutHero,
    // Merge's and iPoker's files.
    ShortData,
    ShortRoundId,
    Xml(Box<Stop>),
}

impl fmt::Display for HandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use HandError::*;
        match self {
            CutOff => {
                f.write_str("the hand is cut off, or a line of it is missing or unlike the others")
            }
            NoHandStart => f.write_str("Hand Start not recognized."),
            Missing(what) => write!(f, "{what} missing"),
            NoGameElement => f.write_str("no <game> element"),
            BlindsNotRecognized => f.write_str("blinds not recognized"),
            NoKnownHero => f.write_str("not a tournament hand with a known hero"),
            NoKnownHeroOrMalformed => {
                f.write_str("not a tournament hand with a known hero, or malformed XML")
            }
            Skipped(why) => write!(f, "unexpected hand, skipped: {why}"),
            Date(text) => write!(f, "date \"{text}\""),
            DateWithoutTime => f.write_str("the date has no time"),
            NumberTooLarge(digits) => write!(f, "number too large: {digits}"),
            NoNumber(text) => write!(f, "Unparseable number: \"{text}\""),
            InputString(text) => write!(f, "For input string: \"{text}\""),
            SplitCharacter => f.write_str("substring splits a character"),
            AmountTooLarge => f.write_str("amount too large"),
            NotCards(text) => write!(f, "not a list of cards: \"{text}\""),
            EmptyCard => f.write_str("empty card"),
            HoleCardAtTheEnd => f.write_str("hole card at the end of the hand"),
            ShortBoard => f.write_str("short board"),
            SeatIndex(index) => write!(f, "seat index {index} out of bounds"),
            SeatOutside => f.write_str("seat out of bounds"),
            PlayerOutside => f.write_str("player out of bounds"),
            PlayerIndex(index) => write!(f, "Invalid player index: {index}"),
            NoButton => f.write_str("No BU found."),
            NoBigBlind => f.write_str("no big blind was posted"),
            NotSeated(name) => write!(f, "Player '{name}'not found."),
            UnknownPlayer(name) => write!(f, "unknown player {name:?}"),
            PlayerWithoutName => f.write_str("player without a name"),
            CardsWithoutPlayer => f.write_str("cards without a player"),
            CardsForEmptySeat => f.write_str("cards for an empty seat"),
            HeroCardsWithoutHero => f.write_str("hero cards without a hero"),
            ShortData => f.write_str("short data"),
            ShortRoundId => f.write_str("short round id"),
            Xml(stop) => match &**stop {
                Stop::Malformed(why) => write!(f, "its XML is damaged: {why}"),
                Stop::Thrown(why) => why.fmt(f),
            },
        }
    }
}

impl std::error::Error for HandError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            HandError::Skipped(why) => Some(&**why),
            _ => None,
        }
    }
}

impl Case for HandError {}
