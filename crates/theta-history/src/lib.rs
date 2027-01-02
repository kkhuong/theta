//! Hand-history import: tournament hands of about twenty formats read into
//! one model, and turned into a solver setup.
//!
//! Ported from HRC's parsers (`C_mS_` and its subclasses `C_nI_`, `C_nh`, ...,
//! one per format, in [`sites`]), its hand model (`C_mQ_`, `C_mO_`, `C_mR_`,
//! in [`model`]), the parser registry `C_pV_` and the import wizard's worker
//! `C_kk` ([`import`]). The parsers are regular expressions driven through
//! Java library classes whose quirks decide what is accepted, so those are
//! reproduced too: [`jregex`], [`jtext`], [`jdate`], [`xml`].
//!
//! The port is checked against HRC itself: `re/harness/history.sh` runs
//! HRC's own classes on the sample files in `tests/data/history/`, and
//! `tests/history_fixtures.rs` compares every field, including which hands
//! are rejected. Where HRC misreads a hand, the port reads what the text says
//! (docs/reference/hrc-differences.md, "Hand histories").
//!
//! Like HRC, the import only knows no-limit hold'em tournaments, and what it
//! keeps of a hand is what a preflop calculation needs: stacks in action
//! order, blinds and ante, the hero and his cards, and the actions.
//!
//! The review of the hero's decisions against Nash ranges that HRC's import
//! window offers (`C_bW_`) is [`theta_preflop::fgs::review`]; its filters are here
//! as [`Hand::effective_stack`] and [`Hand::is_push_fold`].
//!
//! Not ported: ICU's character-set detection ([`decode`]).

theta_runtime::as_text!(HandError, writer::WriteError);

mod antes;
pub mod ending;
mod hand_error;
pub mod jdate;
pub mod jregex;
pub mod jtext;
pub mod model;
pub mod sites;
pub mod tracker;
pub mod vault;
pub mod view;
pub mod writer;
pub mod xml;
#[rustfmt::skip] // generated tables, one row per line (re/harness/gen_zones.py)
mod zones;

pub use hand_error::HandError;
pub use model::{Event, Hand, PlayerAction, Seat, Tournament};
pub use sites::{Abort, Item, State};

use jtext::{utf16_len, utf16_truncate};
use sites::Parser;
use std::sync::OnceLock;

/// The format a hand was read from, one per HRC parser class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Site {
    /// `C_nI_`.
    PokerStars,
    /// `C_nh`.
    FullTilt,
    /// `C_nH_`: "Tourney Texas Holdem Game Table (NL)".
    PartyPokerTourney,
    /// `C_nF_`: "NL Texas Hold'em .. Trny:".
    PartyPoker,
    /// `C_nk`.
    GgPoker,
    /// `C_nz`.
    Ongame,
    /// `C_nl`: iPoker's XML files.
    IPokerXml,
    /// `C_nd` (site inferred, see [`sites::cake`]).
    Cake,
    /// `C_nu`: Merge's XML files.
    Merge,
    /// `C_mY_`: 888poker.
    Pacific,
    /// `C_nL_`.
    Winamax,
    /// `C_na`: Bovada, Ignition, Bodog.
    Bovada,
    /// `C_nO_`: Winning Poker Network, "Game Hand #".
    Winning,
    /// `C_nR_`: Winning Poker Network, "Game started at:".
    WinningLegacy,
    /// `C_nU_`: "Winning Poker Network Game #".
    WinningNetwork,
    /// `C_nC_`.
    Pkr,
    /// `C_nr`: iPoker as text, "GAME #.. Texas Hold'em .. Tournament".
    IPoker,
    /// `C_nJ_` (site inferred, see [`sites::coinpoker`]).
    CoinPoker,
    /// `C_ng`: the PokerStars format without a blind level in the header.
    StarsFormat,
}

impl Site {
    /// All formats in the order HRC tries them (`C_pV_.a_mW_Arr`).
    pub const ALL: [Site; 19] = [
        Site::PokerStars,
        Site::FullTilt,
        Site::PartyPokerTourney,
        Site::PartyPoker,
        Site::GgPoker,
        Site::Ongame,
        Site::IPokerXml,
        Site::Cake,
        Site::Merge,
        Site::Pacific,
        Site::Winamax,
        Site::Bovada,
        Site::Winning,
        Site::WinningLegacy,
        Site::WinningNetwork,
        Site::Pkr,
        Site::IPoker,
        Site::CoinPoker,
        Site::StarsFormat,
    ];

    /// Identifier used in the API.
    pub fn id(self) -> &'static str {
        match self {
            Site::PokerStars => "pokerstars",
            Site::FullTilt => "fulltilt",
            Site::PartyPokerTourney => "partypoker_tourney",
            Site::PartyPoker => "partypoker",
            Site::GgPoker => "ggpoker",
            Site::Ongame => "ongame",
            Site::IPokerXml => "ipoker_xml",
            Site::Cake => "cake",
            Site::Merge => "merge",
            Site::Pacific => "888",
            Site::Winamax => "winamax",
            Site::Bovada => "bovada",
            Site::Winning => "winning",
            Site::WinningLegacy => "winning_legacy",
            Site::WinningNetwork => "winning_network",
            Site::Pkr => "pkr",
            Site::IPoker => "ipoker",
            Site::CoinPoker => "coinpoker",
            Site::StarsFormat => "stars_format",
        }
    }

    /// The obfuscated HRC class of the parser.
    pub fn hrc_class(self) -> &'static str {
        match self {
            Site::PokerStars => "nI",
            Site::FullTilt => "nh",
            Site::PartyPokerTourney => "nH",
            Site::PartyPoker => "nF",
            Site::GgPoker => "nk",
            Site::Ongame => "nz",
            Site::IPokerXml => "nl",
            Site::Cake => "nd",
            Site::Merge => "nu",
            Site::Pacific => "mY",
            Site::Winamax => "nL",
            Site::Bovada => "na",
            Site::Winning => "nO",
            Site::WinningLegacy => "nR",
            Site::WinningNetwork => "nU",
            Site::Pkr => "nC",
            Site::IPoker => "nr",
            Site::CoinPoker => "nJ",
            Site::StarsFormat => "ng",
        }
    }

    pub fn from_id(id: &str) -> Option<Site> {
        Site::ALL.into_iter().find(|s| s.id() == id)
    }
}

/// HRC's own list of what it imports (`C_pV_.m2188_a`).
pub const SUPPORTED_SITES: &str =
    "PokerStars, Fulltilt, PartyPoker, iPoker, Ongame, Cake, Merge, 888, Winamax, Bovada, Winning, PKR, GG, CoinPoker";

fn parsers() -> &'static [(Site, Box<dyn Parser>)] {
    static PARSERS: OnceLock<Vec<(Site, Box<dyn Parser>)>> = OnceLock::new();
    PARSERS.get_or_init(|| {
        Site::ALL
            .into_iter()
            .map(|site| {
                let parser: Box<dyn Parser> = match site {
                    Site::PokerStars => Box::new(sites::stars::Stars::new()),
                    Site::FullTilt => Box::new(sites::fulltilt::FullTilt::new()),
                    Site::PartyPokerTourney => Box::new(sites::party::PartyTourney::new()),
                    Site::PartyPoker => Box::new(sites::party::Party::new()),
                    Site::GgPoker => Box::new(sites::gg::Gg::new()),
                    Site::Ongame => Box::new(sites::ongame::Ongame::new()),
                    Site::IPokerXml => Box::new(sites::ipoker::IPokerXml::new()),
                    Site::Cake => Box::new(sites::cake::Cake::new()),
                    Site::Merge => Box::new(sites::merge::Merge::new()),
                    Site::Pacific => Box::new(sites::pacific::Pacific::new()),
                    Site::Winamax => Box::new(sites::winamax::Winamax::new()),
                    Site::Bovada => Box::new(sites::bovada::Bovada::new()),
                    Site::Winning => Box::new(sites::winning::GameHand::new()),
                    Site::WinningLegacy => Box::new(sites::winning::Legacy::new()),
                    Site::WinningNetwork => Box::new(sites::winning::Network::new()),
                    Site::Pkr => Box::new(sites::pkr::Pkr::new()),
                    Site::IPoker => Box::new(sites::ipoker::IPokerText::new()),
                    Site::CoinPoker => Box::new(sites::coinpoker::CoinPoker::new()),
                    Site::StarsFormat => Box::new(sites::stars::Stars::without_level()),
                };
                (site, parser)
            })
            .collect()
    })
}

fn parser(site: Site) -> &'static dyn Parser {
    parsers()
        .iter()
        .find(|p| p.0 == site)
        .expect("every site has a parser")
        .1
        .as_ref()
}

/// `C_mS_.m1891_a`: whether a format's hand header occurs in the first 1000 characters.
pub fn recognizes(site: Site, text: &str) -> bool {
    parser(site).head().is_found(utf16_truncate(text, 1000))
}

/// `C_pV_.m2192_a`: the first format that recognizes the text.
pub fn detect(text: &str) -> Option<Site> {
    Site::ALL.into_iter().find(|&s| recognizes(s, text))
}

/// `C_mW_.m1889_a`: all hands one format finds in a text, each either parsed
/// or rejected with a reason. `Err` is an exception HRC does not catch (only
/// the iPoker XML parser has those).
pub fn parse_with(site: Site, text: &str, state: &mut State) -> Result<Vec<Item>, Abort> {
    parser(site).hands(text, state, usize::MAX)
}

/// What happened to one piece of an imported text.
#[derive(Debug, Clone, PartialEq)]
pub struct Chunk {
    /// Length in UTF-16 units, as HRC counts it.
    pub length: usize,
    /// The parser that took the piece; `None` if it was too short (under 20
    /// characters) or no format recognized it.
    pub site: Option<Site>,
    /// One entry per hand the parser found: `None` if it was imported, else why not.
    pub rejected: Vec<Option<HandError>>,
}

/// Result of [`import`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Import {
    /// The imported hands in the order of the text.
    pub hands: Vec<Hand>,
    pub chunks: Vec<Chunk>,
}

/// The cash hands of a text, by their headers: a hand of a room's own numbering with its blinds in money and no tournament. None of them is read.
pub fn cash_hands(text: &str) -> usize {
    let header = |line: &&str| {
        let l = line.to_lowercase();
        ["hand #", "game #", "hand-", "#game no"].iter().any(|h| l.contains(h)) && ["$", "€", "£"].iter().any(|m| l.contains(&format!("({m}"))) && !["tournament", "tourney", "sit & go", "sit&go"].iter().any(|t| l.contains(t))
    };
    text.lines().filter(header).count()
}

/// HRC's file import (`C_kk.call`, the worker of the import wizard), from the
/// decoded text on: the text is split at blank lines (`"\n\n"`), pieces
/// shorter than 20 characters are dropped, and each piece goes to the parser
/// that took the previous one or, if that finds nothing, to the first format
/// that recognizes it.
///
/// `Err` is an uncaught exception in HRC, where the file then yields nothing.
pub fn import(text: &str) -> Result<Import, Abort> {
    let mut state = State::default();
    let mut out = Import::default();
    let mut current: Option<Site> = None;
    for piece in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        let mut chunk = Chunk {
            length: utf16_len(piece),
            site: None,
            rejected: Vec::new(),
        };
        if chunk.length >= 20 {
            let mut items = None;
            if let Some(site) = current {
                items = Some(parse_with(site, piece, &mut state)?);
            }
            if items.as_ref().is_none_or(Vec::is_empty) {
                if let Some(site) = detect(piece) {
                    items = Some(parse_with(site, piece, &mut state)?);
                    current = Some(site);
                }
            }
            if let Some(items) = items {
                chunk.site = current;
                for item in items {
                    match item {
                        Ok(hand) => {
                            out.hands.push(hand);
                            chunk.rejected.push(None);
                        }
                        Err(reason) => chunk.rejected.push(Some(reason)),
                    }
                }
            }
        }
        out.chunks.push(chunk);
    }
    Ok(out)
}

impl Import {
    /// What the import wizard does with the list (`C_kl.run`): hands of the
    /// same tournament (same id) share the record of the first of them, and
    /// that record spans the dates of all its hands.
    pub fn merge_tournaments(&mut self) {
        let mut records: Vec<Tournament> = Vec::new();
        for hand in &self.hands {
            let Some(t) = &hand.tournament else { continue };
            let record = match records.iter_mut().find(|r| r.id == t.id) {
                Some(r) => r,
                None => {
                    records.push(t.clone());
                    records.last_mut().unwrap()
                }
            };
            record.last_hand = record.last_hand.max(t.last_hand);
            record.first_hand = match (record.first_hand, t.first_hand) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
        }
        for hand in &mut self.hands {
            if let Some(t) = &mut hand.tournament {
                if let Some(record) = records.iter().find(|r| r.id == t.id) {
                    *t = record.clone();
                }
            }
        }
    }

    /// Indices of the hands as the import window lists them: newest first,
    /// hands of the same second in the order of the text (`C_km`).
    pub fn newest_first(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.hands.len()).collect();
        order.sort_by(|&a, &b| self.hands[b].date.cmp(&self.hands[a].date));
        order
    }
}

/// The clipboard import of HRC's hand setup wizard (`C_pV_.m2191_a` as
/// `C_jJ_` uses it): the first hand of the first format that finds one in the
/// text. `Ok(None)` if no format does; the hand is `Err` if that first hand
/// is rejected (HRC then reports that there is no valid hand, without trying
/// other formats).
pub fn first_hand(text: &str) -> Result<Option<Item>, Abort> {
    let mut state = State::default();
    for (_, parser) in parsers() {
        let mut items = parser.hands(text, &mut state, 1)?;
        if !items.is_empty() {
            return Ok(Some(items.swap_remove(0)));
        }
    }
    Ok(None)
}

/// A hand-history file as text. HRC lets ICU guess the character set; here
/// UTF-8 is tried first, UTF-16 is taken on its byte order mark, and anything
/// else is read as Windows-1252.
pub fn decode(bytes: &[u8]) -> String {
    let utf16 = |big_endian: bool| {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|b| {
                if big_endian {
                    u16::from_be_bytes([b[0], b[1]])
                } else {
                    u16::from_le_bytes([b[0], b[1]])
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return utf16(false);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return utf16(true);
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    }
}

fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{81}', '\u{201A}', '\u{192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{2C6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8D}', '\u{17D}',
        '\u{8F}', '\u{90}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}',
        '\u{2014}', '\u{2DC}', '\u{2122}', '\u{161}', '\u{203A}', '\u{153}', '\u{9D}', '\u{17E}',
        '\u{178}',
    ];
    match byte {
        0x80..=0x9F => HIGH[(byte - 0x80) as usize],
        _ => byte as char,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_patterns_compile() {
        assert_eq!(parsers().len(), 19);
    }

    #[test]
    fn cash_hands_are_told_from_tournaments() {
        let cash = "PokerStars Hand #1:  Hold'em No Limit ($1/$2 USD) - 2026/01/02 03:04:05 ET\nSeat 1: a ($200 in chips)\n\nPokerStars Hand #2: Tournament #5, $10+$1 USD Hold'em No Limit - Level I (10/20)\n";
        assert_eq!(cash_hands(cash), 1);
        assert!(import(cash).unwrap().hands.is_empty());
        assert_eq!(cash_hands("a shopping list ($3)"), 0);
    }

    #[test]
    fn garbage_is_not_a_hand() {
        for text in [
            "",
            "\n\n\n",
            "hello world, this is not a hand history at all",
            "Seat 1: x (100 in chips)\n\nSeat",
        ] {
            let result = import(text).unwrap();
            assert!(result.hands.is_empty());
            assert_eq!(detect(text), None);
            assert_eq!(first_hand(text), Ok(None));
        }
    }

    #[test]
    fn decoding() {
        assert_eq!(decode("a€".as_bytes()), "a€");
        assert_eq!(decode(&[b'a', 0x80, 0xE9]), "a€é");
        assert_eq!(decode(&[0xFF, 0xFE, b'a', 0, 0xAC, 0x20]), "\u{FEFF}a€");
    }
}
