//! What a hand before the flop is built from, with everything filled in: [`Inputs`]. A new solve makes the list ([`Inputs::of`]) and is built from it; a
//! `.theta` file holds it (`settings.inputs`) and opens from it; solving the hand again starts from it. Nothing here asks a default of the program: what a
//! call left out was filled in before [`Inputs::of`], so a file is the hand that was solved, whatever the program fills in by then.
//!
//! Every field is needed, null where there is nothing: one left out, or one this program does not know, is an error by its name. Amounts are the user's
//! chips, lists of players are by seat in the order they act before the flop. Every field with its unit: docs/reference/theta-format.md.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use crate::{groups, line};
use serde::{Deserialize, Deserializer, Serialize};
use theta_runtime::gains::Rule;
use serde_json::Value;
use theta_preflop::abstraction::{sha256::Sha256, AbstractionSet};
use theta_preflop::betting::{Action, AnteType, Compat, HandSetup, Rake as Raked, RakeType, Straddle};
use theta_preflop::bunching::Bunching;
use theta_preflop::cards::Board;
use theta_preflop::continuation::Options;
use theta_preflop::fgs;
use theta_preflop::grain::Grain;
use theta_preflop::hands::{combo_index, combos, NUM_COMBOS};
use theta_preflop::mc::Subtree;
use theta_preflop::mtt_de::MttMethod;
use theta_preflop::nash::{AlgorithmKind, Bounty as Prize, EquityModel};
use theta_preflop::mc::Accuracy;
use theta_preflop::rare::RarePass;
use theta_preflop::tree::caps::{BetCaps, StreetCaps};
use theta_preflop::tree::{
    BasicPostflop, CheckNode, CheckRules, GeneralPostflop, GeneralRules, PostflopCommon, PostflopRules, PostflopSizings, SeatSizes, SimpleRules, Sizings, TreeRules,
};
use theta_runtime::fault::said;

/// The version of the list, apart from the file around it. It changes only when a field's meaning does; a new field is known by its name.
const VERSION: u32 = 1;

/// The key of the list among a hand's settings.
pub(crate) const KEY: &str = "inputs";
/// The key of [`crate::fingerprint`] of the hand as it was built.
pub(crate) const FINGERPRINT: &str = "fingerprint";
/// The key of how the hand was dealt ([`theta_preflop::mc::McSolver::method`]).
pub(crate) const METHOD: &str = "method";
/// The key of why the players' EVs (`state.eqpost`) are not those of the strategies (`McSolver::stale`).
pub(crate) const STALE: &str = "stale";
/// The key of the last pass over the hand's rare spots (`McSolver::rare_pass`).
pub(crate) const RARE_PASS: &str = "rare_spots";
/// The key of what was measured of the strategies (`McSolver::accuracy`).
pub(crate) const ACCURACY: &str = "accuracy";
/// The keys among a hand's settings that are not HRC's.
const OURS: [&str; 6] = [KEY, FINGERPRINT, METHOD, STALE, RARE_PASS, ACCURACY];

/// An option that has to be there: null, not left out.
pub(crate) fn named<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

/// An ante is a number of chips, 0 for none: null is no ante of 0.
fn said_ante<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Option::deserialize(d)?.ok_or_else(|| serde::de::Error::custom("table.ante is null: a hand before the flop says its ante, 0 for none"))
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    pub version: u32,
    /// The cards (`theta_runtime::poker`): "holdem". And how bets are made: "no_limit". A file of another game is refused by its name.
    pub poker_game: String,
    pub betting: String,
    /// "fixed", or "hrc": HRC's own bugs reproduced.
    pub rules: String,
    /// "monte_carlo" (what files hold), "fictitious_play" or "cfr_plus" (every deal enumerated).
    pub algorithm: String,
    pub table: Table,
    pub payoffs: Payoffs,
    pub tree: Tree,
    /// Null: from the deal on.
    #[serde(deserialize_with = "named")]
    pub start: Option<Start>,
    /// Null: the 169 hands before the flop on every street.
    #[serde(deserialize_with = "named")]
    pub card_groups: Option<groups::Groups>,
    /// The cards of who folded: "dealt" (everybody has some), "drawn" from the folding ranges, "in_the_deck" (HRC's).
    pub folded_cards: String,
    /// Null: a flop is worth what the tree plays, checked down where it has no bets.
    #[serde(deserialize_with = "named")]
    pub flop_values: Option<FlopValues>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Table {
    /// Before blinds and antes.
    pub stacks: Vec<f64>,
    pub big_blind: f64,
    pub small_blind: f64,
    #[serde(deserialize_with = "said_ante")]
    pub ante: f64,
    /// Null where there is no ante, now or at a raised level.
    #[serde(deserialize_with = "named")]
    pub ante_type: Option<String>,
    pub straddle: String,
    /// Dead money in the pot before the deal.
    pub splash: f64,
    pub dead_small_blind: bool,
    pub moving_button: bool,
    /// Parts of a chip that are counted: 100, 10,000 or 1,000,000.
    pub parts_of_a_chip: i64,
    /// Before the flop, after it.
    pub bet_caps: [Caps; 2],
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Caps {
    #[serde(deserialize_with = "named")]
    pub max_bet: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub max_bet_total: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub max_raises: Option<u32>,
    #[serde(deserialize_with = "named")]
    pub bet_increment: Option<f64>,
    #[serde(deserialize_with = "named")]
    pub min_bet: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "name", rename_all = "snake_case", deny_unknown_fields)]
pub enum Payoffs {
    ChipEv { #[serde(deserialize_with = "named")] rake: Option<Rake> },
    Icm { payouts: Vec<f64>, #[serde(deserialize_with = "named")] bounty: Option<BountyForm> },
    MttIcm { payouts: Vec<f64>, other_stacks: Vec<f64>, #[serde(deserialize_with = "named")] bounty: Option<BountyForm>, other_bounty: f64, method: String, method_chosen: String },
    Milestone { seats: usize, seat_value: f64, extra: Vec<f64>, target: f64 },
    Fgs { payouts: Vec<f64>, #[serde(deserialize_with = "named")] bounty: Option<BountyForm>, depth: usize, depth_3way: usize, #[serde(deserialize_with = "named")] next_level: Option<NextLevel> },
    Continuation { payouts: Vec<f64>, players: usize, steps: usize, max_active: usize },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Rake {
    pub fraction: f64,
    pub cap: f64,
    /// "every_pot", "at_a_showdown" (no flop, no drop) or "at_a_showdown_or_after_a_3bet".
    pub taken: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum BountyForm {
    Knockout { amount: f64 },
    Progressive { bounties: Vec<f64>, factor: f64 },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NextLevel {
    pub at_depth: usize,
    pub big_blind: f64,
    pub small_blind: f64,
    pub ante: f64,
}

/// What the tree was grown from. The tree itself is in the file, with what was added to it since, and is what opens.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Tree {
    pub before_the_flop: Before,
    pub after_the_flop: After,
    pub players_in_a_pot: usize,
    /// By street, what a player who may check is offered besides; null: not known (a file of HRC's).
    #[serde(deserialize_with = "named")]
    pub folds_beside_a_check: Option<[String; 4]>,
}

/// Sizes in the call's own notation ("2.3bb + 1bb, all-in"); null as the call has it.
type Size = Option<String>;
/// Two in the pot, more than two.
type Pair<T> = [T; 2];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)] // One of each per hand.
pub enum Before {
    PushFold {},
    Simple { preflop_sizes: Vec<Size>, preflop_allin_threshold: f64, allowed_flats_per_raise: Vec<u32>, allow_sb_complete: bool },
    General {
        #[serde(deserialize_with = "named")] sizes_open_others: Size,
        #[serde(deserialize_with = "named")] sizes_open_bu: Size,
        #[serde(deserialize_with = "named")] sizes_open_sb: Size,
        #[serde(deserialize_with = "named")] sizes_open_bb: Size,
        #[serde(deserialize_with = "named")] sizes_open_bb_vs_sb: Size,
        #[serde(deserialize_with = "named")] sizes_3bet_ip: Size,
        #[serde(deserialize_with = "named")] sizes_3bet_oop: Size,
        #[serde(deserialize_with = "named")] sizes_3bet_bb_vs_sb: Size,
        #[serde(deserialize_with = "named")] sizes_3bet_bb_vs_other: Size,
        #[serde(deserialize_with = "named")] sizes_3bet_sb_vs_bb: Size,
        #[serde(deserialize_with = "named")] sizes_3bet_sb_vs_other: Size,
        #[serde(deserialize_with = "named")] sizes_4bet_ip: Size,
        #[serde(deserialize_with = "named")] sizes_4bet_oop: Size,
        #[serde(deserialize_with = "named")] sizes_5bet_ip: Size,
        #[serde(deserialize_with = "named")] sizes_5bet_oop: Size,
        preflop_allin_threshold: f64,
        preflop_add_allin_spr: f64,
        allowed_flats_per_raise: Vec<u32>,
        allow_cold_calls: bool,
        allow_flats_closing_action: bool,
        allow_sb_complete: bool,
        caller_extra: f64,
        seat_sizes: Vec<Seat>,
    },
    /// A tree script (its text is the user's and not in the file).
    Script {},
    /// HRC's file: its own words for the sizes, where it has any, are in `settings.hrc.treeconfig`.
    Hrc {},
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Seat {
    seat: usize,
    #[serde(deserialize_with = "named")]
    open: Size,
    #[serde(deserialize_with = "named")]
    threebet: Size,
    #[serde(deserialize_with = "named")]
    fourbet: Size,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[allow(clippy::large_enum_variant)] // One of each per hand.
pub enum After {
    Off {},
    Basic {
        postflop_geo: Pair<Vec<f64>>,
        postflop_add_flop_bet_pot: Pair<Vec<f64>>,
        postflop_add_flop_raise_pot: Pair<Vec<f64>>,
        postflop_add_flop_cbet_pot: Pair<Vec<f64>>,
        postflop_add_flop_donk_pot: Pair<Vec<f64>>,
        rules: AfterRules,
    },
    General {
        postflop_flop_bet: Pair<Size>,
        postflop_flop_raise: Pair<Size>,
        postflop_flop_donk: Pair<Size>,
        postflop_turn_bet: Pair<Size>,
        postflop_turn_raise: Pair<Size>,
        postflop_turn_donk: Pair<Size>,
        postflop_river_bet: Pair<Size>,
        postflop_river_raise: Pair<Size>,
        postflop_river_donk: Pair<Size>,
        postflop_low_spr_threshold: Pair<f64>,
        postflop_low_spr_bet: Pair<Size>,
        postflop_low_spr_raise: Pair<Size>,
        rules: AfterRules,
    },
    Script {},
    Hrc {},
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AfterRules {
    postflop_add_allin_spr: Pair<f64>,
    postflop_allow_donk: Pair<bool>,
    postflop_allow_donk_prev_aggression: Pair<bool>,
    postflop_force_checkdown_after: Vec<u8>,
    postflop_max_bets_per_street: Pair<i32>,
}

/// Hands by weight: each weight with the hands that have it, by name. Those that are not there have none.
type Hands = Vec<(f64, String)>;

/// A calculation that starts after the flop.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Start {
    pub board: String,
    /// The actions before the board's last street ([`line`]).
    pub line: String,
    /// By seat, who folded too (their cards leave the deck). Null: any two cards.
    pub hands: Vec<Option<Hands>>,
}

/// Flops valued otherwise than by the tree: solved exactly, or by the leaf nets. The values are not in the file, so it is not dealt on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FlopValues {
    /// "realization" or "leafnet".
    #[serde(rename = "type")]
    pub kind: String,
    pub rounds: usize,
    /// Deals before each round; null: not known (a file of HRC's form).
    #[serde(deserialize_with = "named")]
    pub round_iterations: Option<u64>,
    pub nodelocks_in_rounds: bool,
    pub flops: usize,
    pub bets: FlopBets,
    /// The smallest bet of the flop solves and with it no-limit's smallest raise, big blinds. Neither, as in every file from before the rule (2026-12-30):
    /// it is not written, and those versions of Theta open the file then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_bet: Option<f64>,
    pub target_pct: f64,
    /// As in a postflop file's `target`. By the mean, the rule of every file from before it (2026-12-28), it is not written: those versions of Theta
    /// open the file then, and read what it is.
    #[serde(default = "before", skip_serializing_if = "is_before")]
    pub accuracy_of: Rule,
    pub max_iterations: u32,
    pub min_frequency: f64,
    pub floor: f64,
    pub damping: f64,
    pub max_spots: usize,
    pub smooth: f64,
    pub average: bool,
    pub icm: bool,
    pub tournament: bool,
    pub three_way: bool,
    /// The leaf nets; null: none used.
    #[serde(deserialize_with = "named")]
    pub nets: Option<Nets>,
}

fn before() -> Rule {
    Rule::BEFORE
}

fn is_before(rule: &Rule) -> bool {
    *rule == Rule::BEFORE
}

/// The leaf nets behind the flop values.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Nets {
    /// Of the flops two players see.
    #[serde(deserialize_with = "named")]
    pub of_two: Option<Net>,
    /// Of the flops three see.
    #[serde(deserialize_with = "named")]
    pub of_three: Option<Net>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Net {
    /// Of two: "chip", "tournament" or "icm"; of three: "chip".
    pub name: String,
    pub fingerprint: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FlopBets {
    pub flop: Vec<f64>,
    pub turn: Vec<f64>,
    pub river: Vec<f64>,
    pub raise: Vec<f64>,
    pub donk: Vec<f64>,
    pub allin: bool,
    pub cap: u32,
}

impl FlopValues {
    /// `s` taken apart by name: a setting added to the rounds does not compile until the file has it.
    pub fn of(s: &theta_preflop::realize::Settings, rounds: usize, round_iterations: Option<u64>, nodelocks_in_rounds: bool, nets: Option<Nets>) -> FlopValues {
        let theta_preflop::realize::Settings {
            flops, bets, min_bet, target_pct, accuracy_of, max_iterations, min_frequency, floor, damping, max_spots, smooth, average, leafnet, leafnet_icm, tournament, leafnet3,
        } = s.clone();
        let theta_preflop::realize::Bets { flop, turn, river, raise, donk, allin, cap } = bets;
        FlopValues {
            kind: if leafnet { "leafnet" } else { "realization" }.into(),
            rounds, round_iterations, nodelocks_in_rounds, flops,
            bets: FlopBets { flop, turn, river, raise, donk, allin, cap },
            min_bet, target_pct, accuracy_of, max_iterations, min_frequency, floor, damping, max_spots, smooth, average,
            icm: leafnet_icm, tournament, three_way: leafnet3, nets,
        }
    }
}

// ---------------------------------------------------------------- names

const ANTES: [(&str, AnteType); 3] = [("every_player", AnteType::Regular), ("big_blind_ante_first", AnteType::BigBlindAnteFirst), ("big_blind_blind_first", AnteType::BigBlindBlindFirst)];
const STRADDLES: [(&str, Straddle); 4] = [("none", Straddle::Off), ("single", Straddle::Single), ("double", Straddle::Double), ("button", Straddle::Button)];
const RAKES: [(&str, RakeType); 3] = [("every_pot", RakeType::Full), ("at_a_showdown", RakeType::NoFlopNoDrop), ("at_a_showdown_or_after_a_3bet", RakeType::GgNetwork)];
const CHECKS: [(&str, CheckNode); 4] = [("none", CheckNode::Plain), ("fold_then_checked_down", CheckNode::CheckDown), ("fold_once", CheckNode::FoldTree), ("fold", CheckNode::Fold)];
const RULES: [(&str, Compat); 2] = [("fixed", Compat::Fixed), ("hrc", Compat::Hrc)];

fn name_of<T: PartialEq>(list: &[(&'static str, T)], value: &T, what: &str) -> Result<String, Error> {
    list.iter().find(|x| x.1 == *value).map(|x| x.0.into()).ok_or_else(|| err!("{what} without a name"))
}

fn by_name<T: Copy>(list: &[(&str, T)], name: &str, what: &str) -> Result<T, Error> {
    list.iter().find(|x| x.0 == name).map(|x| x.1).ok_or_else(|| err!("{what}: this Theta does not know {name:?}"))
}

// ---------------------------------------------------------------- hands

fn hands_of(weights: &[f64]) -> Hands {
    let mut out: Vec<(f64, Vec<String>)> = vec![];
    for (i, &w) in weights.iter().enumerate().filter(|(_, w)| **w != 0.0) {
        let name = theta_preflop::cards::cards_to_string(combos().cards[i]);
        match out.iter_mut().find(|x| x.0 == w) {
            Some(x) => x.1.push(name),
            None => out.push((w, vec![name])),
        }
    }
    out.into_iter().map(|(w, names)| (w, names.join(" "))).collect()
}

fn weights_of(hands: &Hands) -> Result<Vec<f64>, Error> {
    let mut out = vec![0.0; NUM_COMBOS];
    for (w, names) in hands {
        if !(w.is_finite() && *w > 0.0) {
            return Err(err!("hands: a hand with the weight {w}"));
        }
        for name in names.split_whitespace() {
            let card = |s: Option<&str>| s.and_then(theta_preflop::cards::parse_card);
            let (a, b) = card(name.get(..2)).zip(card(name.get(2..))).filter(|(a, b)| a != b).ok_or_else(|| err!("hands: no hand {name}"))?;
            if std::mem::replace(&mut out[combo_index(a, b)], *w) != 0.0 {
                return Err(err!("hands: {name} is there twice"));
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- the table

fn caps_of(c: &StreetCaps, g: Grain) -> Caps {
    let StreetCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet } = *c;
    let chips = |x: Option<i64>| x.map(|x| g.chips(x));
    Caps { max_bet: chips(max_bet), max_bet_total: chips(max_bet_total), max_raises, bet_increment: chips(bet_increment), min_bet: chips(min_bet) }
}

fn street_caps(c: &Caps, units: &dyn Fn(&str, f64) -> Result<i64, Error>) -> Result<StreetCaps, Error> {
    let amount = |name: &str, x: Option<f64>| x.map(|x| units(name, x)).transpose();
    Ok(StreetCaps {
        max_bet: amount("max_bet", c.max_bet)?,
        max_bet_total: amount("max_bet_total", c.max_bet_total)?,
        max_raises: c.max_raises,
        bet_increment: amount("bet_increment", c.bet_increment)?,
        min_bet: amount("min_bet", c.min_bet)?,
    })
}

fn table_of(setup: &HandSetup) -> Result<Table, Error> {
    // (Taken apart by name: a setting added to the hand does not compile until it is saved.)
    let HandSetup { stacks, big_blind, small_blind, ante, ante_type, straddle, splash, skip_sb, moving_button, caps, compat: _, grain } = setup;
    let chips = |u: i64| grain.chips(u);
    Ok(Table {
        stacks: stacks.iter().map(|&u| chips(u)).collect(),
        big_blind: chips(*big_blind),
        small_blind: chips(*small_blind),
        ante: chips(*ante),
        ante_type: Some(name_of(&ANTES, ante_type, "an ante")?),
        straddle: name_of(&STRADDLES, straddle, "a straddle")?,
        splash: chips(*splash),
        dead_small_blind: *skip_sb,
        moving_button: *moving_button,
        parts_of_a_chip: grain.per_chip(),
        bet_caps: [caps_of(&caps.preflop, *grain), caps_of(&caps.postflop, *grain)],
    })
}

fn setup_of(t: &Table, rules: Compat) -> Result<HandSetup, Error> {
    let grain = Grain::of_parts(t.parts_of_a_chip).ok_or_else(|| err!("parts_of_a_chip: 100, 10000 or 1000000, not {}", t.parts_of_a_chip))?;
    // (The user's own numbers, a third of a chip too: played as the nearest whole part of a chip.)
    let any = |what: &str, x: f64| if x.is_finite() && x >= 0.0 { Ok(grain.units(x)) } else { Err(err!("{what}: {x} chips cannot be")) };
    let units = |what: &str, x: f64| any(what, x).and_then(|u| if x < theta_preflop::grain::MOST_CHIPS { Ok(u) } else { Err(err!("{what}: {x} chips are too many")) });
    let stacks = t.stacks.iter().map(|&x| units("stacks", x)).collect::<Result<Vec<_>, _>>()?;
    let mut setup = HandSetup::new(stacks, units("big_blind", t.big_blind)?, units("small_blind", t.small_blind)?, units("ante", t.ante)?).with_compat(rules).with_grain(grain);
    setup.ante_type = t.ante_type.as_ref().map_or(Ok(AnteType::Regular), |k| by_name(&ANTES, k, "ante_type"))?;
    setup.straddle = by_name(&STRADDLES, &t.straddle, "straddle")?;
    setup.splash = units("splash", t.splash)?;
    setup.skip_sb = t.dead_small_blind;
    setup.moving_button = t.moving_button;
    setup.caps = BetCaps { preflop: street_caps(&t.bet_caps[0], &any)?, postflop: street_caps(&t.bet_caps[1], &any)? };
    Ok(setup)
}

// ---------------------------------------------------------------- payoffs

fn bounty_of(b: &Option<Prize>) -> Option<BountyForm> {
    b.as_ref().map(|b| match b {
        Prize::Knockout(x) => BountyForm::Knockout { amount: *x },
        Prize::Progressive { bounties, factor } => BountyForm::Progressive { bounties: bounties.clone(), factor: *factor },
    })
}

fn prize(b: &Option<BountyForm>, players: usize) -> Result<Option<Prize>, Error> {
    Ok(match b {
        None => None,
        Some(BountyForm::Knockout { amount }) => Some(Prize::Knockout(*amount)),
        Some(BountyForm::Progressive { bounties, .. }) if bounties.len() != players => return Err(err!("bounties: {} for {players} players; one per player", bounties.len())),
        Some(BountyForm::Progressive { bounties, factor }) => Some(Prize::Progressive { bounties: bounties.clone(), factor: *factor }),
    })
}

fn payoffs_of(model: &EquityModel, setup: &HandSetup) -> Result<Payoffs, Error> {
    let g = setup.grain;
    // (As it is used: "auto" alone says nothing to another program.)
    Ok(match &model.clone().with_method(setup) {
        EquityModel::ChipEv { rake } => Payoffs::ChipEv {
            rake: rake.as_ref().map(|r| Ok::<_, Error>(Rake { fraction: r.fraction, cap: g.chips(r.cap), taken: name_of(&RAKES, &r.kind, "a rake")? })).transpose()?,
        },
        EquityModel::Icm { payouts, bounty } => Payoffs::Icm { payouts: payouts.clone(), bounty: bounty_of(bounty) },
        EquityModel::MttIcm { payouts, other_stacks, bounty, other_bounty, method } => Payoffs::MttIcm {
            payouts: payouts.clone(),
            other_stacks: other_stacks.iter().map(|&x| g.outer(x)).collect(),
            bounty: bounty_of(bounty),
            other_bounty: *other_bounty,
            method: method.names().0.into(),
            method_chosen: method.names().1.into(),
        },
        EquityModel::Milestone { seats, seat_value, extra, target } => Payoffs::Milestone { seats: *seats, seat_value: *seat_value, extra: extra.clone(), target: g.outer(*target) },
        EquityModel::Fgs { payouts, bounty, depth, depth_3way, next_level } => Payoffs::Fgs {
            payouts: payouts.clone(),
            bounty: bounty_of(bounty),
            depth: *depth,
            depth_3way: *depth_3way,
            next_level: next_level.as_ref().map(|l| NextLevel { at_depth: l.at_depth, big_blind: g.chips(l.big_blind), small_blind: g.chips(l.small_blind), ante: g.chips(l.ante) }),
        },
        EquityModel::Continuation { payouts, options, .. } => {
            let (players, steps, max_active) = options.filled(setup.players());
            Payoffs::Continuation { payouts: payouts.clone(), players, steps, max_active }
        }
    })
}

fn model_of(p: &Payoffs, setup: &HandSetup) -> Result<EquityModel, Error> {
    let (g, n) = (setup.grain, setup.players());
    Ok(match p {
        Payoffs::ChipEv { rake } => EquityModel::ChipEv {
            rake: rake.as_ref().map(|r| Ok::<_, Error>(Raked { fraction: r.fraction, cap: g.units(r.cap), kind: by_name(&RAKES, &r.taken, "taken")? })).transpose()?,
        },
        Payoffs::Icm { payouts, bounty } => EquityModel::Icm { payouts: payouts.clone(), bounty: prize(bounty, n)? },
        Payoffs::MttIcm { payouts, other_stacks, bounty, other_bounty, method, method_chosen } => EquityModel::MttIcm {
            payouts: payouts.clone(),
            other_stacks: other_stacks.iter().map(|&x| g.inner(x)).collect(),
            bounty: prize(bounty, n)?,
            other_bounty: *other_bounty,
            method: MttMethod::named(method, method_chosen)?,
        },
        Payoffs::Milestone { seats, seat_value, extra, target } => EquityModel::Milestone { seats: *seats, seat_value: *seat_value, extra: extra.clone(), target: g.inner(*target) },
        Payoffs::Fgs { payouts, bounty, depth, depth_3way, next_level } => EquityModel::Fgs {
            payouts: payouts.clone(),
            bounty: prize(bounty, n)?,
            depth: *depth,
            depth_3way: *depth_3way,
            next_level: next_level.as_ref().map(|l| fgs::NextLevel { at_depth: l.at_depth, big_blind: g.units(l.big_blind), small_blind: g.units(l.small_blind), ante: g.units(l.ante) }),
        },
        Payoffs::Continuation { payouts, players, steps, max_active } => EquityModel::Continuation {
            payouts: payouts.clone(),
            options: Options { players: *players, steps: *steps, max_active: *max_active },
            table: Default::default(),
        },
    })
}

// ---------------------------------------------------------------- the tree's rules

/// A size that is null in HRC's script ([`Sizings::null`]) is null here.
fn text(s: &Sizings) -> Size {
    (!s.is_null()).then(|| s.text().into())
}

fn text_of(s: &Option<Sizings>) -> Size {
    s.as_ref().and_then(text)
}

fn sizing(s: &Size) -> Result<Option<Sizings>, Error> {
    Ok(s.as_ref().map(|t| Sizings::parse(t)).transpose()?)
}

fn needed(s: &Size) -> Result<Sizings, Error> {
    Ok(sizing(s)?.unwrap_or_else(Sizings::null))
}

fn before_of(r: &TreeRules) -> Before {
    match r {
        TreeRules::PushFold => Before::PushFold {},
        TreeRules::Custom(_) => Before::Script {},
        TreeRules::Simple(r) => {
            let SimpleRules { sizes, allin_threshold, flats, sb_complete } = r;
            Before::Simple { preflop_sizes: sizes.iter().map(text_of).collect(), preflop_allin_threshold: *allin_threshold, allowed_flats_per_raise: flats.clone(), allow_sb_complete: *sb_complete }
        }
        TreeRules::General(r) => {
            let GeneralRules {
                open_others, open_bu, open_sb, open_bb, open_bb_vs_sb, threebet_ip, threebet_oop, threebet_bb_vs_sb, threebet_bb_vs_other, threebet_sb_vs_bb,
                threebet_sb_vs_other, fourbet_ip, fourbet_oop, fivebet_ip, fivebet_oop, allin_threshold, add_allin_spr, flats, cold_calls, flats_closing_action,
                sb_complete, caller_extra, seat_sizes,
            } = r;
            Before::General {
                sizes_open_others: text(open_others), sizes_open_bu: text(open_bu), sizes_open_sb: text(open_sb), sizes_open_bb: text(open_bb),
                sizes_open_bb_vs_sb: text(open_bb_vs_sb), sizes_3bet_ip: text(threebet_ip), sizes_3bet_oop: text_of(threebet_oop),
                sizes_3bet_bb_vs_sb: text_of(threebet_bb_vs_sb), sizes_3bet_bb_vs_other: text_of(threebet_bb_vs_other), sizes_3bet_sb_vs_bb: text_of(threebet_sb_vs_bb),
                sizes_3bet_sb_vs_other: text_of(threebet_sb_vs_other), sizes_4bet_ip: text(fourbet_ip), sizes_4bet_oop: text(fourbet_oop), sizes_5bet_ip: text(fivebet_ip),
                sizes_5bet_oop: text(fivebet_oop), preflop_allin_threshold: *allin_threshold, preflop_add_allin_spr: *add_allin_spr, allowed_flats_per_raise: flats.clone(),
                allow_cold_calls: *cold_calls, allow_flats_closing_action: *flats_closing_action, allow_sb_complete: *sb_complete, caller_extra: *caller_extra,
                seat_sizes: seat_sizes.iter().map(|SeatSizes { seat, open, threebet, fourbet }| Seat { seat: *seat, open: text_of(open), threebet: text_of(threebet), fourbet: text_of(fourbet) }).collect(),
            }
        }
    }
}

/// None: rules that are not in the list (a script's, a file of HRC's).
fn tree_rules(b: &Before) -> Result<Option<TreeRules>, Error> {
    Ok(Some(match b {
        Before::Script {} | Before::Hrc {} => return Ok(None),
        Before::PushFold {} => TreeRules::PushFold,
        Before::Simple { preflop_sizes, preflop_allin_threshold, allowed_flats_per_raise, allow_sb_complete } => TreeRules::Simple(SimpleRules {
            sizes: preflop_sizes.iter().map(sizing).collect::<Result<_, _>>()?,
            allin_threshold: *preflop_allin_threshold,
            flats: allowed_flats_per_raise.clone(),
            sb_complete: *allow_sb_complete,
        }),
        Before::General {
            sizes_open_others, sizes_open_bu, sizes_open_sb, sizes_open_bb, sizes_open_bb_vs_sb, sizes_3bet_ip, sizes_3bet_oop, sizes_3bet_bb_vs_sb, sizes_3bet_bb_vs_other,
            sizes_3bet_sb_vs_bb, sizes_3bet_sb_vs_other, sizes_4bet_ip, sizes_4bet_oop, sizes_5bet_ip, sizes_5bet_oop, preflop_allin_threshold, preflop_add_allin_spr,
            allowed_flats_per_raise, allow_cold_calls, allow_flats_closing_action, allow_sb_complete, caller_extra, seat_sizes,
        } => TreeRules::General(GeneralRules {
            open_others: needed(sizes_open_others)?, open_bu: needed(sizes_open_bu)?, open_sb: needed(sizes_open_sb)?, open_bb: needed(sizes_open_bb)?,
            open_bb_vs_sb: needed(sizes_open_bb_vs_sb)?, threebet_ip: needed(sizes_3bet_ip)?, threebet_oop: sizing(sizes_3bet_oop)?,
            threebet_bb_vs_sb: sizing(sizes_3bet_bb_vs_sb)?, threebet_bb_vs_other: sizing(sizes_3bet_bb_vs_other)?, threebet_sb_vs_bb: sizing(sizes_3bet_sb_vs_bb)?,
            threebet_sb_vs_other: sizing(sizes_3bet_sb_vs_other)?, fourbet_ip: needed(sizes_4bet_ip)?, fourbet_oop: needed(sizes_4bet_oop)?, fivebet_ip: needed(sizes_5bet_ip)?,
            fivebet_oop: needed(sizes_5bet_oop)?, allin_threshold: *preflop_allin_threshold, add_allin_spr: *preflop_add_allin_spr, flats: allowed_flats_per_raise.clone(),
            cold_calls: *allow_cold_calls, flats_closing_action: *allow_flats_closing_action, sb_complete: *allow_sb_complete, caller_extra: *caller_extra,
            seat_sizes: seat_sizes.iter().map(|s| Ok(SeatSizes { seat: s.seat, open: sizing(&s.open)?, threebet: sizing(&s.threebet)?, fourbet: sizing(&s.fourbet)? })).collect::<Result<_, Error>>()?,
        }),
    }))
}

fn after_rules_of(c: &PostflopCommon) -> AfterRules {
    let PostflopCommon { add_allin_spr, allow_donk, allow_donk_prev_aggression, force_checkdown_after, max_bets_per_street } = c.clone();
    AfterRules {
        postflop_add_allin_spr: add_allin_spr, postflop_allow_donk: allow_donk, postflop_allow_donk_prev_aggression: allow_donk_prev_aggression,
        postflop_force_checkdown_after: force_checkdown_after, postflop_max_bets_per_street: max_bets_per_street,
    }
}

fn common(r: &AfterRules) -> PostflopCommon {
    let AfterRules { postflop_add_allin_spr, postflop_allow_donk, postflop_allow_donk_prev_aggression, postflop_force_checkdown_after, postflop_max_bets_per_street } = r.clone();
    PostflopCommon {
        add_allin_spr: postflop_add_allin_spr, allow_donk: postflop_allow_donk, allow_donk_prev_aggression: postflop_allow_donk_prev_aggression,
        force_checkdown_after: postflop_force_checkdown_after, max_bets_per_street: postflop_max_bets_per_street,
    }
}

fn after_of(r: &PostflopRules) -> After {
    let two = |p: &[Option<PostflopSizings>; 2]| [0, 1].map(|i| p[i].as_ref().map(|s| s.text().to_string()));
    match r {
        PostflopRules::Off => After::Off {},
        PostflopRules::Custom(_) => After::Script {},
        PostflopRules::Basic(r) => {
            let BasicPostflop { geo, flop_bet_pot, flop_raise_pot, flop_cbet_pot, flop_donk_pot, common } = r.clone();
            After::Basic {
                postflop_geo: geo, postflop_add_flop_bet_pot: flop_bet_pot, postflop_add_flop_raise_pot: flop_raise_pot, postflop_add_flop_cbet_pot: flop_cbet_pot,
                postflop_add_flop_donk_pot: flop_donk_pot, rules: after_rules_of(&common),
            }
        }
        PostflopRules::General(r) => {
            let GeneralPostflop { flop_bet, flop_raise, flop_donk, turn_bet, turn_raise, turn_donk, river_bet, river_raise, river_donk, low_spr_threshold, low_spr_bet, low_spr_raise, common } = r;
            After::General {
                postflop_flop_bet: two(flop_bet), postflop_flop_raise: two(flop_raise), postflop_flop_donk: two(flop_donk), postflop_turn_bet: two(turn_bet),
                postflop_turn_raise: two(turn_raise), postflop_turn_donk: two(turn_donk), postflop_river_bet: two(river_bet), postflop_river_raise: two(river_raise),
                postflop_river_donk: two(river_donk), postflop_low_spr_threshold: *low_spr_threshold, postflop_low_spr_bet: two(low_spr_bet),
                postflop_low_spr_raise: two(low_spr_raise), rules: after_rules_of(common),
            }
        }
    }
}

fn postflop_rules(a: &After) -> Result<Option<PostflopRules>, Error> {
    let two = |p: &Pair<Size>| -> Result<[Option<PostflopSizings>; 2], Error> {
        let one = |s: &Size| s.as_ref().map(|t| PostflopSizings::parse(t)).transpose();
        Ok([one(&p[0])?, one(&p[1])?])
    };
    Ok(Some(match a {
        After::Script {} | After::Hrc {} => return Ok(None),
        After::Off {} => PostflopRules::Off,
        After::Basic { postflop_geo, postflop_add_flop_bet_pot, postflop_add_flop_raise_pot, postflop_add_flop_cbet_pot, postflop_add_flop_donk_pot, rules } => PostflopRules::Basic(BasicPostflop {
            geo: postflop_geo.clone(), flop_bet_pot: postflop_add_flop_bet_pot.clone(), flop_raise_pot: postflop_add_flop_raise_pot.clone(),
            flop_cbet_pot: postflop_add_flop_cbet_pot.clone(), flop_donk_pot: postflop_add_flop_donk_pot.clone(), common: common(rules),
        }),
        After::General {
            postflop_flop_bet, postflop_flop_raise, postflop_flop_donk, postflop_turn_bet, postflop_turn_raise, postflop_turn_donk, postflop_river_bet, postflop_river_raise,
            postflop_river_donk, postflop_low_spr_threshold, postflop_low_spr_bet, postflop_low_spr_raise, rules,
        } => PostflopRules::General(GeneralPostflop {
            flop_bet: two(postflop_flop_bet)?, flop_raise: two(postflop_flop_raise)?, flop_donk: two(postflop_flop_donk)?, turn_bet: two(postflop_turn_bet)?,
            turn_raise: two(postflop_turn_raise)?, turn_donk: two(postflop_turn_donk)?, river_bet: two(postflop_river_bet)?, river_raise: two(postflop_river_raise)?,
            river_donk: two(postflop_river_donk)?, low_spr_threshold: *postflop_low_spr_threshold, low_spr_bet: two(postflop_low_spr_bet)?,
            low_spr_raise: two(postflop_low_spr_raise)?, common: common(rules),
        }),
    }))
}

// ---------------------------------------------------------------- all of it

/// How the tree grows: the call's rules, everything filled in.
#[derive(Clone)]
pub struct Rules {
    pub before: TreeRules,
    pub after: PostflopRules,
    pub players_in_a_pot: usize,
    pub check: CheckRules,
}

/// Who solves the hand.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Engine {
    MonteCarlo,
    Enumerated(AlgorithmKind, Bunching),
}

/// A calculation from a later street on: the board, the actions before it and every seat's weights.
pub struct From<'a> {
    pub board: &'a Board,
    pub line: &'a [Action],
    pub ranges: &'a [Option<Vec<f64>>],
}

/// Everything a hand is built from, as the engine has it. `rules` None: a file of HRC's, whose tree is given.
pub struct Parts<'a> {
    pub setup: &'a HandSetup,
    pub model: &'a EquityModel,
    pub rules: Option<&'a Rules>,
    pub players_in_a_pot: usize,
    pub engine: Engine,
    pub start: Option<From<'a>>,
    pub groups: Option<groups::Groups>,
    pub flop_values: Option<FlopValues>,
    /// The user's own numbers of chips by the call's names for them ("ante", "stacks[0]", "next_level.ante"): written down in full where the engine counts a
    /// number between two parts of a chip as the nearest.
    pub typed: &'a [(String, f64)],
}

/// Puts the user's own numbers in the place of the counted ones they became.
fn in_full(made: &mut Inputs, typed: &[(String, f64)], g: Grain) {
    let full = |name: &str, x: &mut f64| {
        if let Some((_, t)) = typed.iter().find(|(n, t)| n == name && g.units(*t) == g.units(*x)) {
            *x = *t;
        }
    };
    let t = &mut made.table;
    t.stacks.iter_mut().enumerate().for_each(|(i, x)| full(&format!("stacks[{i}]"), x));
    for (name, x) in [("big_blind", &mut t.big_blind), ("small_blind", &mut t.small_blind), ("ante", &mut t.ante), ("splash", &mut t.splash)] {
        full(name, x);
    }
    for (prefix, c) in ["", "postflop_"].into_iter().zip(&mut t.bet_caps) {
        for (name, x) in [("max_bet", &mut c.max_bet), ("max_bet_total", &mut c.max_bet_total), ("bet_increment", &mut c.bet_increment), ("min_bet", &mut c.min_bet)] {
            x.iter_mut().for_each(|x| full(&format!("{prefix}{name}"), x));
        }
    }
    match &mut made.payoffs {
        Payoffs::ChipEv { rake: Some(r) } => full("rake.cap", &mut r.cap),
        Payoffs::Fgs { next_level: Some(l), .. } => {
            for (name, x) in [("next_level.big_blind", &mut l.big_blind), ("next_level.small_blind", &mut l.small_blind), ("next_level.ante", &mut l.ante)] {
                full(name, x);
            }
        }
        _ => {}
    }
}

impl Inputs {
    /// The list of a hand. What it is made from comes back from it to the bit ([`Inputs::hand`], [`Inputs::rules`]), or this is an error.
    pub fn of(p: Parts) -> Result<Inputs, Error> {
        let algorithm = match p.engine {
            Engine::MonteCarlo => "monte_carlo",
            Engine::Enumerated(AlgorithmKind::FictitiousPlay, _) => "fictitious_play",
            Engine::Enumerated(AlgorithmKind::CfrPlus { .. }, _) => "cfr_plus",
        };
        let folded = match p.engine {
            Engine::MonteCarlo => "dealt",
            Engine::Enumerated(_, Bunching::Folded) => "drawn",
            Engine::Enumerated(_, Bunching::None) => "in_the_deck",
        };
        let tree = match p.rules {
            Some(r) => Tree {
                before_the_flop: before_of(&r.before),
                after_the_flop: after_of(&r.after),
                players_in_a_pot: r.players_in_a_pot,
                folds_beside_a_check: Some([0, 1, 2, 3].map(|s| CHECKS.iter().find(|c| c.1 == r.check.0[s]).map_or("", |c| c.0).to_string())),
            },
            None => Tree { before_the_flop: Before::Hrc {}, after_the_flop: After::Hrc {}, players_in_a_pot: p.players_in_a_pot, folds_beside_a_check: None },
        };
        let start = p.start.map(|f| {
            Ok::<_, Error>(Start {
                board: f.board.to_string_by_street(),
                line: line::to_file(p.setup, f.line, f.board)?,
                hands: f.ranges.iter().map(|r| r.as_ref().map(|r| hands_of(r))).collect(),
            })
        });
        let mut tree = tree;
        // (More than sit at the table is all of them: the same tree.)
        tree.players_in_a_pot = tree.players_in_a_pot.min(p.setup.players());
        let mut made = Inputs {
            version: VERSION,
            poker_game: theta_runtime::poker::GAME.into(),
            betting: theta_runtime::poker::BETTING.into(),
            rules: name_of(&RULES, &p.setup.compat, "rules")?,
            algorithm: algorithm.into(),
            table: table_of(p.setup)?,
            payoffs: payoffs_of(p.model, p.setup)?,
            tree,
            start: start.transpose()?,
            card_groups: p.groups,
            folded_cards: folded.into(),
            flop_values: p.flop_values,
        };
        let counted = made.payoffs.clone();
        in_full(&mut made, p.typed, p.setup.grain);
        // (Nobody posts anything: that every player would is only what the engine has there.)
        if !made.posts_an_ante() && p.setup.ante_type == AnteType::Regular {
            made.table.ante_type = None;
        }
        let (setup, model) = made.hand()?;
        if setup != *p.setup || payoffs_of(&model, &setup)? != counted {
            return Err("the hand cannot be saved: read back from its settings it would have other stacks, blinds or prizes".into());
        }
        Ok(made)
    }

    /// The list among a hand's settings; None: settings of HRC's (an `.hrcz`, a hand config).
    pub fn among(settings: &Value) -> Result<Option<Inputs>, Error> {
        settings.get(KEY).filter(|v| !v.is_null()).map(Inputs::parse).transpose()
    }

    pub fn parse(v: &Value) -> Result<Inputs, Error> {
        // The version first: a newer list may hold fields this one has no name for.
        if let Some(n) = v["version"].as_u64().filter(|n| *n != u64::from(VERSION)) {
            return Err(said::file_version(Some(n > u64::from(VERSION))).error(format!("what the hand is built from is of version {n}, this Theta knows version {VERSION}: update Theta")));
        }
        theta_runtime::poker::solved(v)?;
        let list = theta_runtime::words::part::<Inputs>(v).map_err(|e| said::file_unreadable("This file").error(format!("what the hand is built from: {e}")).caused_by(e))?;
        list.check().map_err(|e| said::file_unreadable("This file").error(format!("what the hand is built from: {e}")).caused_by(e))?;
        Ok(list)
    }

    /// There is an ante, now or at FGS's next level.
    fn posts_an_ante(&self) -> bool {
        self.table.ante > 0.0 || matches!(&self.payoffs, Payoffs::Fgs { next_level: Some(l), .. } if l.ante > 0.0)
    }

    /// What no field says by itself.
    fn check(&self) -> Result<(), Error> {
        if self.table.ante_type.is_none() && self.posts_an_ante() {
            return Err("table.ante_type is null: an ante says who posts it".into());
        }
        let (setup, _) = self.hand()?;
        self.engine()?;
        self.grown()?;
        let n = setup.players();
        if !(2..=10).contains(&n) {
            return Err(err!("stacks: {n} players; this Theta plays 2 to 10"));
        }
        if !(2..=n).contains(&self.tree.players_in_a_pot) {
            return Err(err!("tree.players_in_a_pot: {}; it must be 2 to {n}, the players of the hand (table.stacks)", self.tree.players_in_a_pot));
        }
        if let Some(c) = &self.tree.folds_beside_a_check {
            c.iter().try_for_each(|c| by_name(&CHECKS, c, "folds_beside_a_check").map(drop))?;
        }
        if let Some(s) = &self.start {
            if s.hands.len() != n {
                return Err(err!("start.hands: {} for {n} players", s.hands.len()));
            }
            self.subtree()?;
            let board = self.board()?.ok_or("start.board: missing")?;
            if line::to_file(&setup, &self.line()?, &board)? != s.line {
                return Err(err!("start: the line {} is not one of the board {}", s.line, s.board));
            }
        }
        Ok(())
    }

    pub fn to_value(&self) -> Result<Value, Error> {
        Ok(serde_json::to_value(self)?)
    }

    /// The table and the payoffs, for the engine.
    pub fn hand(&self) -> Result<(HandSetup, EquityModel), Error> {
        let setup = setup_of(&self.table, by_name(&RULES, &self.rules, "rules")?)?;
        let model = model_of(&self.payoffs, &setup)?;
        Ok((setup, model))
    }

    /// The tree's rules before and after the flop; None: they are not in the list (a script's, a file of HRC's).
    fn grown(&self) -> Result<Option<(TreeRules, PostflopRules)>, Error> {
        Ok(tree_rules(&self.tree.before_the_flop)?.zip(postflop_rules(&self.tree.after_the_flop)?))
    }

    /// What the tree grows by. `script`: the call's rules, where they are a script's.
    pub fn rules(&self, script: Option<&Rules>) -> Result<Rules, Error> {
        let (before, after) = match (self.grown()?, script) {
            (Some(r), _) => r,
            (None, Some(s)) => (s.before.clone(), s.after.clone()),
            (None, None) => return Err("the tree of this hand was made by a script or by HRC: its rules are not in the file".into()),
        };
        let check = self.tree.folds_beside_a_check.as_ref().ok_or("folds_beside_a_check: not known")?;
        let mut policy = [CheckNode::Plain; 4];
        for (p, name) in policy.iter_mut().zip(check) {
            *p = by_name(&CHECKS, name, "folds_beside_a_check")?;
        }
        Ok(Rules { before, after, players_in_a_pot: self.tree.players_in_a_pot, check: CheckRules(policy) })
    }

    pub fn players_in_a_pot(&self) -> usize {
        self.tree.players_in_a_pot
    }

    /// Who solves it. The seed of `cfr_plus` is the call's.
    pub fn engine(&self) -> Result<Engine, Error> {
        let folded = match self.folded_cards.as_str() {
            "drawn" => Some(Bunching::Folded),
            "in_the_deck" => Some(Bunching::None),
            "dealt" => None,
            other => return Err(err!("folded_cards: this Theta does not know {other:?}")),
        };
        match (self.algorithm.as_str(), folded) {
            ("monte_carlo", None) => Ok(Engine::MonteCarlo),
            ("fictitious_play", Some(b)) => Ok(Engine::Enumerated(AlgorithmKind::FictitiousPlay, b)),
            ("cfr_plus", Some(b)) => Ok(Engine::Enumerated(AlgorithmKind::CfrPlus { seed: 0 }, b)),
            (a, _) => Err(err!("algorithm and folded_cards: {a:?} with {:?}", self.folded_cards)),
        }
    }

    /// The board and the ranges of a calculation that starts after the flop.
    pub fn subtree(&self) -> Result<Option<Subtree>, Error> {
        let Some(s) = &self.start else { return Ok(None) };
        let board = self.board()?.ok_or("start.board: missing")?;
        Ok(Some(Subtree { boards: board.streets, ranges: s.hands.iter().map(|h| h.as_ref().map(weights_of).transpose()).collect::<Result<_, _>>()? }))
    }

    fn board(&self) -> Result<Option<Board>, Error> {
        let Some(s) = &self.start else { return Ok(None) };
        Board::parse(&s.board).filter(|b| b.streets.len() > 1).map(Some).ok_or_else(|| err!("start.board: {:?} is no board", s.board))
    }

    /// The actions before the first decision (none: from the deal on).
    pub fn line(&self) -> Result<Vec<Action>, Error> {
        match &self.start {
            None => Ok(vec![]),
            Some(s) => line::from_file(&self.hand()?.0, &s.line),
        }
    }

    /// The card groups after the flop; None: the 169 hands. Refused where this Theta's are others than those the hand was solved with.
    pub fn groups(&self) -> Result<Option<AbstractionSet>, Error> {
        self.card_groups.as_ref().map(|g| g.build(self.subtree()?.as_ref(), &self.active()?)).transpose()
    }

    /// Whether the hand has card groups, without making them.
    pub fn has_groups(&self) -> bool {
        self.card_groups.is_some()
    }

    /// Who can still act where the calculation starts.
    fn active(&self) -> Result<Vec<bool>, Error> {
        let (setup, _) = self.hand()?;
        line::still_to_act(&setup, &self.line()?)
    }

    /// Another choice of card groups for a whole hand (HRC's "Change Postflop Abstraction").
    pub fn set_tables(&mut self, ids: [&str; 3]) {
        self.card_groups = Some(groups::Groups::tables(ids));
    }

    /// The tables of a whole hand's flop, turn and river, by name.
    pub fn tables(&self) -> Option<[String; 3]> {
        self.card_groups.as_ref()?.table_names()
    }

    /// The hand starts on a later street.
    pub fn starts_later(&self) -> bool {
        self.start.is_some()
    }

    pub fn flop_values(&self) -> Option<&FlopValues> {
        self.flop_values.as_ref()
    }
}

/// How a hand is dealt on unless a call says otherwise; not part of the game.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Method {
    /// "plain", "explore" or "pruned".
    pub sampling: String,
    /// Boards a showdown is averaged over.
    pub boards_per_showdown: u32,
    /// Of the call that made the hand: what it is dealt on with, mixed with `updates`, unless a call names another.
    pub seed: u64,
    /// Updates of all its decisions so far, so that going on deals other hands than before.
    pub updates: u64,
}

impl Method {
    pub fn of(solver: &theta_preflop::mc::McSolver) -> Method {
        Method { sampling: solver.sampling_in_words(), boards_per_showdown: solver.runouts(), seed: solver.seed, updates: solver.updates_for_a_file() }
    }

    /// Of a hand whose file does not say it (HRC's), dealt so far by `updates`: a new hand's.
    pub fn of_a_new_hand(updates: u64) -> Method {
        Method { sampling: "pruned".into(), boards_per_showdown: 8, seed: 1, updates }
    }

    /// Among a hand's settings; None: HRC's, or a hand of the enumerated engine.
    pub fn among(settings: &Value) -> Result<Option<Method>, Error> {
        settings.get(METHOD).filter(|m| !m.is_null()).map(|m| Method::deserialize(m).context("method")).transpose()
    }
}

/// What a `.theta` file says in its `settings`: every field there, null where there is nothing, and no other. In memory they are among HRC's words
/// ([`OURS`]), which the readers of HRC's files share.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct InAFile {
    inputs: Value,
    fingerprint: String,
    /// Null: a hand of the enumerated engine (`crate::enumerated` has its own words).
    #[serde(deserialize_with = "named")]
    method: Option<Method>,
    #[serde(deserialize_with = "named")]
    stale: Option<String>,
    /// Null: no pass over the rare spots.
    #[serde(deserialize_with = "named")]
    rare_spots: Option<RarePass>,
    /// Left out: not measured (files of before 2027-01-01 never say it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    accuracy: Option<Accuracy>,
    /// HRC's own words of the hand with the names somebody typed there (a payout structure's): the hand an `.hrcz` made from it has, and the app's form.
    hrc: serde_json::Map<String, Value>,
    /// Of `inputs`, `hrc`, the file's `state` and `accuracy` where it is there ([`sum`]): one hand said twice, what it is worth and how good it is belong together.
    sha256: String,
}

fn sum(inputs: &Value, hrc: &serde_json::Map<String, Value>, state: &Value, accuracy: &Option<Accuracy>) -> String {
    let mut sum = Sha256::new();
    let measured = accuracy.as_ref().map(|a| serde_json::json!(a));
    [inputs, &hrc.clone().into(), state].into_iter().chain(&measured).for_each(|v| sum.update(&theta_runtime::answers::in_bytes(v)));
    sum.finish_hex()
}

/// What a file of today's says among its settings, and one of an earlier Theta does not.
pub(crate) fn of_an_earlier_theta(settings: &Value) -> bool {
    settings.get(KEY).is_some() && ["sha256", STALE, RARE_PASS].iter().any(|k| settings.get(k).is_none())
}

impl InAFile {
    fn checked(self) -> Result<InAFile, Error> {
        if let Some(m) = &self.method {
            let known = ["plain", "explore", "pruned"].contains(&m.sampling.as_str());
            if !known {
                return Err(err!("method.sampling: \"{}\": plain, explore or pruned", m.sampling));
            }
            if m.boards_per_showdown == 0 {
                return Err("method.boards_per_showdown: 0; at least 1".into());
            }
        }
        if self.method.is_none() && self.inputs["algorithm"] == "monte_carlo" {
            return Err("the settings do not say how the hand was dealt (method)".into());
        }
        Ok(self)
    }
}

pub(crate) fn to_file(settings: &Value, state: &Value) -> Result<Value, Error> {
    let without = "the hand's settings are HRC's alone: a .theta file needs what the hand is built from (theta_hrc::files::for_theta)";
    let (inputs, hrc) = (Inputs::among(settings)?.ok_or(without)?.to_value()?, without_ours(settings).as_object().cloned().ok_or(without)?);
    let accuracy = accuracy(settings)?;
    let said = InAFile {
        sha256: sum(&inputs, &hrc, state, &accuracy),
        inputs,
        fingerprint: settings[FINGERPRINT].as_str().ok_or(without)?.into(),
        method: Method::among(settings)?,
        stale: settings[STALE].as_str().map(String::from),
        rare_spots: rare_pass(settings)?,
        accuracy,
        hrc,
    };
    Ok(serde_json::to_value(said.checked()?)?)
}

/// The settings and the `state` of a file's meta, for the memory. Refused: a file from before the list, and what this Theta does not know.
pub(crate) fn from_file(meta: &mut Value) -> Result<(Value, Value), Error> {
    let mut said = meta.get_mut("settings").map(Value::take).unwrap_or(Value::Null);
    let Some(m) = said.as_object_mut().filter(|m| m.contains_key(KEY)) else {
        return Err(said::file_version(Some(false)).error("saved by a Theta from before the first release: solve the spot again (or damaged: there is no settings.inputs)"));
    };
    let new: Vec<String> = m.keys().filter(|k| !["hrc", "sha256"].contains(&k.as_str()) && !OURS.contains(&k.as_str())).cloned().collect();
    for name in new {
        theta_runtime::file_notes::unknown_setting(meta, &name)?;
        m.shift_remove(&name);
    }
    let list = Inputs::parse(&m[KEY])?;
    let InAFile { fingerprint, method, stale, rare_spots, accuracy, hrc, inputs, sha256 } =
        theta_runtime::words::read::<InAFile>(&said).and_then(|(s, _)| s.checked()).map_err(|e| said::file_unreadable("This file").error(format!("the settings: {e}")).caused_by(e))?;
    let state = state_of_a_file(meta, list.table.stacks.len())?;
    if sha256 != sum(&inputs, &hrc, &state, &accuracy) {
        return Err(said::file_unreadable("This file").error("damaged, or changed by hand: settings.sha256 is another over settings.inputs, settings.hrc (HRC's words of the same hand), state (eqpre, eqpost) and settings.accuracy"));
    }
    let mut settings = Value::Object(hrc);
    (settings[KEY], settings[FINGERPRINT]) = (list.to_value()?, fingerprint.into());
    if let Some(method) = method {
        settings[METHOD] = serde_json::to_value(method)?;
    }
    if let Some(why) = stale {
        settings[STALE] = why.into();
    }
    put_rare_pass(&mut settings, rare_spots);
    put_accuracy(&mut settings, accuracy);
    Ok((settings, state))
}

/// The players' equities by seat, before the hand and by the last deals (null: nothing dealt).
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    eqpre: Vec<f64>,
    eqpost: Vec<Option<f64>>,
}

/// The `state` of a file's meta, one of each for every player of its hand.
fn state_of_a_file(meta: &mut Value, players: usize) -> Result<Value, Error> {
    let state = meta.get_mut("state").map(Value::take).unwrap_or(Value::Null);
    let whole = theta_runtime::words::read::<State>(&state).and_then(|(s, _)| match (s.eqpre.len() == players, s.eqpost.len() == players) {
        (true, true) => Ok(()),
        (pre, _) => Err(err!("{}: {players} players", if pre { "eqpost" } else { "eqpre" })),
    });
    whole.map_err(|e| said::file_unreadable("This file").error(format!("state: {e}")).caused_by(e))?;
    Ok(state)
}

// What a hand's settings in memory say beside HRC's words. Nobody outside this crate knows by which names.

/// Whether they have what the hand is built from (an `.hrcz`'s have not).
pub fn listed(settings: &Value) -> bool {
    settings.get(KEY).is_some_and(|v| !v.is_null())
}

pub fn put_list(settings: &mut Value, list: &Inputs) -> Result<(), Error> {
    settings[KEY] = list.to_value()?;
    Ok(())
}

/// The fingerprint of the hand as it was built.
pub fn built_as(settings: &Value) -> Option<&str> {
    settings.get(FINGERPRINT).and_then(Value::as_str)
}

/// None: to be made again when it is saved.
pub fn put_built_as(settings: &mut Value, fingerprint: Option<String>) {
    settings[FINGERPRINT] = fingerprint.into();
}

pub fn put_method(settings: &mut Value, method: &Method) -> Result<(), Error> {
    settings[METHOD] = serde_json::to_value(method)?;
    Ok(())
}

/// Why the players' EVs are not those of the strategies.
pub fn stale(settings: &Value) -> Option<&str> {
    settings.get(STALE).and_then(Value::as_str)
}

pub fn put_stale(settings: &mut Value, why: &str) {
    settings[STALE] = why.into();
}

/// The last pass over the hand's rare spots; None: none.
pub fn rare_pass(settings: &Value) -> Result<Option<RarePass>, Error> {
    let said = settings.get(RARE_PASS).filter(|p| !p.is_null());
    said.map(|p| RarePass::deserialize(p).map_err(|e| theta_runtime::err!("{RARE_PASS}: {e}"))).transpose()
}

pub fn put_rare_pass(settings: &mut Value, pass: Option<RarePass>) {
    match pass {
        Some(pass) => settings[RARE_PASS] = serde_json::json!(pass),
        None => drop(settings.as_object_mut().and_then(|s| s.shift_remove(RARE_PASS))),
    }
}

/// What was measured of the strategies; None: nothing.
pub fn accuracy(settings: &Value) -> Result<Option<Accuracy>, Error> {
    let said = settings.get(ACCURACY).filter(|a| !a.is_null());
    said.map(|a| Accuracy::deserialize(a).map_err(|e| theta_runtime::err!("{ACCURACY}: {e}"))).transpose()
}

pub fn put_accuracy(settings: &mut Value, accuracy: Option<Accuracy>) {
    match accuracy {
        Some(a) => settings[ACCURACY] = serde_json::json!(a),
        None => drop(settings.as_object_mut().and_then(|s| s.shift_remove(ACCURACY))),
    }
}

/// `settings` as HRC has them, for its files and for answers: without what is Theta's own.
pub fn without_ours(settings: &Value) -> Value {
    let mut s = settings.clone();
    s.as_object_mut().into_iter().for_each(|m| OURS.iter().for_each(|k| drop(m.shift_remove(*k))));
    s
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    fn rules() -> Rules {
        Rules { before: TreeRules::PushFold, after: PostflopRules::Off, players_in_a_pot: 2, check: CheckRules::app(false) }
    }

    fn list(setup: &HandSetup, model: &EquityModel, rules: &Rules) -> Inputs {
        Inputs::of(Parts { setup, model, rules: Some(rules), players_in_a_pot: 2, engine: Engine::MonteCarlo, start: None, groups: None, flop_values: None, typed: &[] }).unwrap()
    }

    /// `more` with a hand of two players, as a hand's settings are in memory.
    pub(crate) fn settings(mut more: Value) -> Value {
        if more.get(FINGERPRINT).is_none() {
            more[FINGERPRINT] = json!("ab12");
        }
        more[METHOD] = json!(Method::of_a_new_hand(0));
        more[KEY] = list(&HandSetup::new(vec![100_000; 2], 10_000, 5_000, 0), &EquityModel::ChipEv { rake: None }, &rules()).to_value().unwrap();
        more
    }

    /// What was measured of the strategies comes back; a file without it, from before it too, opens as not measured; a Theta from before it meets a name
    /// it does not know and refuses the file in plain words.
    #[test]
    fn what_was_measured_is_kept_and_an_older_theta_refuses_it() {
        let gains = vec![theta_preflop::mc::Gain { at_least: 0.1, error: 0.02, at_most: 0.3 }; 2];
        let measured = Accuracy { learnt_from: 5_000_000, deals_each: 5_000, gains, decisions: vec![] };
        let state = json!({"eqpre": [1.0, 2.0], "eqpost": [1.5, null]});
        for accuracy_of_it in [Some(measured), None] {
            let mut before = settings(json!({}));
            put_accuracy(&mut before, accuracy_of_it.clone());
            let file = json!({"settings": to_file(&before, &state).unwrap(), "state": state});
            let (read, _) = from_file(&mut file.clone()).unwrap();
            assert_eq!(accuracy(&read).unwrap(), accuracy_of_it);
            assert_eq!(file["settings"].get(ACCURACY).is_some(), accuracy_of_it.is_some(), "an older Theta sees the name");
            let e = theta_runtime::file_notes::unknown_setting(&file, ACCURACY).unwrap_err();
            assert_eq!(e.to_string(), "the file has a setting this Theta does not know (accuracy): a newer version made it, update Theta");
            // A measure that is changed or taken away alone is damage.
            let mut without = file.clone();
            let had = without["settings"].as_object_mut().unwrap().shift_remove(ACCURACY).is_some();
            assert_eq!(from_file(&mut without).is_err(), had);
        }
    }

    /// Flop solves by the mean name no rule: Theta from before the setting (2026-12-28), which refuses a name it does not know, opens the file.
    #[test]
    fn flop_values_name_their_rule_only_where_it_is_new() {
        for rule in [Rule::Average, Rule::Worst] {
            let settings = theta_preflop::realize::Settings { accuracy_of: rule, ..Default::default() };
            let values = FlopValues::of(&settings, 2, Some(100), false, None);
            let written = serde_json::to_value(&values).unwrap();
            assert_eq!(written.get(Rule::KEY), (rule == Rule::Worst).then(|| json!("largest gain")).as_ref());
            assert_eq!(serde_json::from_value::<FlopValues>(written).unwrap(), values);
        }
    }

    /// Every kind of table, payoffs and rules comes back from the list, through its text, as it went in: to the bit.
    #[test]
    fn a_hand_comes_back_from_the_list() {
        let s = |t: &str| Sizings::parse(t).unwrap();
        let caps = StreetCaps { max_bet: Some(1234), max_bet_total: None, max_raises: Some(3), bet_increment: Some(500), min_bet: None };
        let mut setup = HandSetup::new(vec![1_500_012_345, 900_000_001, 77_777], 10_000, 5_000, 1_250);
        setup.caps = BetCaps { preflop: caps, postflop: StreetCaps { min_bet: Some(700), max_bet_total: Some(Grain::ONE.units(1e30)), ..Default::default() } };
        (setup.splash, setup.moving_button) = (40, true);
        let level = || Some(fgs::NextLevel { at_depth: 2, big_blind: 20_001, small_blind: 10_000, ante: 7 });
        let third = 1.0 / 3.0;
        let models = [
            EquityModel::ChipEv { rake: None },
            EquityModel::ChipEv { rake: Some(Raked { fraction: 0.05, cap: 301, kind: RakeType::GgNetwork }) },
            EquityModel::Icm { payouts: vec![50.0, third], bounty: Some(Prize::Knockout(12.5)) },
            EquityModel::MttIcm { payouts: vec![50.0, third], other_stacks: vec![1500.1, 9.0 * third], bounty: Some(Prize::Progressive { bounties: vec![1.0, third, 3.0], factor: 0.25 }), other_bounty: third, method: MttMethod::De },
            EquityModel::Milestone { seats: 2, seat_value: 100.0, extra: vec![third], target: 3000.7 },
            EquityModel::Fgs { payouts: vec![65.0, 35.0], bounty: None, depth: 2, depth_3way: 1, next_level: level() },
            EquityModel::Continuation { payouts: vec![60.0, 40.0], options: Options { players: 3, steps: 60, max_active: 2 }, table: Default::default() },
        ];
        let general = GeneralRules {
            open_bu: s("2.33333bb + 1bb"), open_others: Sizings::null(), caller_extra: third,
            seat_sizes: vec![SeatSizes { seat: 1, open: Some(s("3x, all-in")), threebet: None, fourbet: Some(s("90.12345%")) }], ..Default::default()
        };
        let trees = [
            (TreeRules::PushFold, PostflopRules::Off),
            (TreeRules::Simple(SimpleRules { sizes: vec![None, Some(s("2.5bb"))], ..Default::default() }), PostflopRules::Basic(Default::default())),
            (TreeRules::General(general), PostflopRules::General(Default::default())),
        ];
        for grain in Grain::ALL {
            for compat in [Compat::Fixed, Compat::Hrc] {
                for kind in [AnteType::Regular, AnteType::BigBlindAnteFirst, AnteType::BigBlindBlindFirst] {
                    let mut setup = setup.clone().with_grain(grain).with_compat(compat);
                    setup.ante_type = kind;
                    for (i, model) in models.iter().enumerate() {
                        let (before, after) = trees[i % 3].clone();
                        let rules = Rules { before, after, players_in_a_pot: 3, check: CheckRules([CheckNode::FoldTree, CheckNode::Plain, CheckNode::Fold, CheckNode::CheckDown]) };
                        let made = list(&setup, model, &rules);
                        let text = serde_json::to_string(&made.to_value().unwrap()).unwrap();
                        let back = Inputs::parse(&serde_json::from_str(&text).unwrap()).unwrap();
                        assert_eq!(back, made);
                        assert_eq!(back.hand().unwrap(), (setup.clone(), model.clone()));
                        let r = back.rules(None).unwrap();
                        assert_eq!((r.before, r.after, r.players_in_a_pot, r.check), (rules.before, rules.after, 3, rules.check));
                    }
                }
            }
        }
        // As it is used, not "auto".
        let auto = EquityModel::MttIcm { payouts: vec![1.0], other_stacks: vec![10.0; 120], bounty: None, other_bounty: 0.0, method: MttMethod::Auto };
        for (compat, method) in [(Compat::Fixed, "de"), (Compat::Hrc, "hrc")] {
            let v = list(&setup.clone().with_compat(compat), &auto, &rules()).to_value().unwrap();
            assert_eq!((&v["payoffs"]["method"], &v["payoffs"]["method_chosen"]), (&json!(method), &json!("auto")));
        }
    }

    /// The raised level's amounts stay as they were typed, as the table's do; a hand's weight that cannot be is refused; and the settings of a file are the ones it
    /// was made of, with the fingerprint of what was built, how it is dealt and why its EVs are stale; without one of the first two there is no file.
    #[test]
    fn a_file_keeps_what_was_typed_and_its_fingerprint() {
        let setup = HandSetup::new(vec![100_000; 2], 10_000, 5_000, 0);
        let level = fgs::NextLevel { at_depth: 1, big_blind: 20_000, small_blind: 10_000, ante: 7 };
        let model = EquityModel::Fgs { payouts: vec![65.0, 35.0], bounty: None, depth: 2, depth_3way: 1, next_level: Some(level) };
        let (rules, typed) = (rules(), [("next_level.ante".to_string(), 0.0701)]);
        let made = Inputs::of(Parts { setup: &setup, model: &model, rules: Some(&rules), players_in_a_pot: 2, engine: Engine::MonteCarlo, start: None, groups: None, flop_values: None, typed: &typed }).unwrap();
        assert_eq!(made.to_value().unwrap()["payoffs"]["next_level"]["ante"], json!(0.0701));

        let weights = |w: f64| weights_of(&vec![(w, "AcAd".to_string())]);
        assert!(weights(0.5).is_ok());
        for bad in [0.0, -1.0, f64::INFINITY, f64::NAN] {
            assert!(weights(bad).is_err(), "{bad}");
        }

        let pass = RarePass { seed: 1, deals_each: 2, under_visits: 3, finished: 4, refused: 5, left: 6 };
        for more in [json!({}), json!({STALE: "reset", RARE_PASS: pass, "notes": "of HRC's"})] {
            let before = settings(more);
            let state = json!({"eqpre": [1.0, 2.0], "eqpost": [1.5, null]});
            let file = json!({"settings": to_file(&before, &state).unwrap(), "state": state});
            assert_eq!(from_file(&mut file.clone()).unwrap(), (before.clone(), state.clone()));
            // One word of HRC's, of what the hand is worth, a stack: each belongs to the others.
            for (at, x) in [("/settings/hrc/handdata/stacks/0", json!(7)), ("/settings/hrc/zzz", Value::Null), ("/state/eqpost/0", json!(-1)), ("/settings/inputs/table/stacks/0", json!(7))] {
                let mut other = file.clone();
                match other.pointer_mut(at) {
                    Some(v) => *v = x,
                    None => other["settings"]["hrc"]["zzz"] = json!(1),
                }
                let e = from_file(&mut other).unwrap_err();
                assert!(e.to_string().contains("settings.sha256"), "{at}: {e}");
            }
            for k in [FINGERPRINT, METHOD] {
                let (mut without, mut null) = (before.clone(), file.clone());
                without.as_object_mut().unwrap().remove(k);
                null["settings"][k] = Value::Null;
                assert!(to_file(&without, &state).is_err() && from_file(&mut null).unwrap_err().to_string().contains("the settings"), "{k}");
            }
            for k in [FINGERPRINT, METHOD, STALE, RARE_PASS, "hrc", "sha256"] {
                let mut file = file.clone();
                file["settings"].as_object_mut().unwrap().remove(k);
                assert!(from_file(&mut file).unwrap_err().to_string().contains(k), "{k}");
            }
        }
    }

    #[test]
    fn a_field_left_out_or_unknown_is_named() {
        let whole = settings(json!({}))[KEY].clone();
        fn places(v: &Value, at: &str, out: &mut Vec<String>) {
            for (k, x) in v.as_object().into_iter().flatten() {
                out.push(format!("{at}/{k}"));
                places(x, &format!("{at}/{k}"), out);
            }
        }
        let mut all = vec![];
        places(&whole, "", &mut all);
        assert!(all.len() > 25, "{all:?}");
        for place in all {
            let (parent, name) = place.rsplit_once('/').unwrap();
            let mut v = whole.clone();
            v.pointer_mut(parent).unwrap().as_object_mut().unwrap().remove(name);
            let e = Inputs::parse(&v).unwrap_err();
            assert!(e.to_string().contains(name), "{place}: {e}");
            if whole.pointer(&place).unwrap().is_object() {
                let mut v = whole.clone();
                v.pointer_mut(&place).unwrap()["from_later"] = json!(1);
                let e = Inputs::parse(&v).unwrap_err();
                assert!(e.to_string().contains("from_later"), "{place}: {e}");
            }
        }
        let mut newer = whole.clone();
        newer["version"] = json!(2);
        assert!(Inputs::parse(&newer).unwrap_err().to_string().contains("update Theta"));
        for (place, bad) in [("/table/ante_type", json!("nobody")), ("/table/big_blind", json!(-100)), ("/table/stacks", json!([100.0])), ("/algorithm", json!("fictitious_play")), ("/rules", json!("x"))] {
            let mut v = whole.clone();
            *v.pointer_mut(place).unwrap() = bad;
            assert!(Inputs::parse(&v).is_err(), "{place}");
        }
    }

    /// A net of three has a name as one of two has: a second one can come without older programs refusing the files of the first.
    #[test]
    fn every_leaf_net_is_named() {
        let net = |name: &str| json!({"name": name, "fingerprint": "ab12"});
        let nets = json!({"of_two": net("tournament"), "of_three": net("chip")});
        let read: super::Nets = serde_json::from_value(nets.clone()).unwrap();
        assert_eq!(json!(read), nets);
        for of_three in [json!("ab12"), json!({"fingerprint": "ab12"})] {
            assert!(serde_json::from_value::<super::Nets>(json!({"of_two": null, "of_three": of_three})).is_err());
        }
        assert!(serde_json::from_value::<super::Nets>(json!({"of_two": null})).is_err());
    }
}
