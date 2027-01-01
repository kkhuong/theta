//! `settings.json`: the hand as HRC's setup wizard describes it.
//!
//! ```json
//! { "handdata":   { "stacks": [..], "blinds": [bb, sb, ante], "skipSb": false, "movingBu": false,
//!                   "bounties": [..], "anteType": "REGULAR", "straddleType": "OFF" },
//!   "eqmodel":    { "id": "chipev" | "icm" | "mtticm" | "fgs", .. },
//!   "treeconfig": { "mode": "basic" | "ui" | "scripted", .. },
//!   "engine":     { "type": "montecarlo" | "enumerated", "maxactive": 3,
//!                   "configuration": { "abstractions": [..] } } }
//! ```
//!
//! Chips are in hundredths, as everywhere in the engine. The same object,
//! on its own in a `.json` file, is HRC's "hand config" export.
//!
//! A postflop calculation (one that starts on the flop, turn or river) has
//! the hand it was taken from in `handdata` and besides
//!
//! ```json
//!   "subtree": { "street": 1, "board": "As9c7h",
//!                "sequence": [{"player": 0, "type": "R", "amount": 25000, "street": 0}, ..],
//!                "players": {"0": {"active": true, "range": "AhKh, QdQc:0.5"}, ..} }
//! ```
//!
//! and in `engine.configuration.abstractions` the abstraction of each street
//! by kind, with the bucket counts HRC found (see
//! [`theta_preflop::abstraction::build`]).

use serde_json::{json, Map, Value};
use theta_preflop::abstraction::{
    AbstractionConfig, AbstractionSet, PlayerConfig, RiverSuits, StreetConfig, SubtreeConfig,
};
use theta_preflop::betting::{Action, ActionKind, AnteType, HandSetup, Position, Rake, RakeType, Straddle};
use theta_preflop::cards::{parse_card_hrc, Board};
use theta_preflop::grain::Grain;
use theta_preflop::fgs::NextLevel;
use theta_preflop::mc::{mask_range, Subtree};
use theta_preflop::mtt_de::{MttMethod, HRC_APPROXIMATES_FROM};
use theta_preflop::nash::{Bounty, EquityModel};
use theta_preflop::range::parse_combo_range_checked;
use theta_save::groups::Groups;
use theta_save::inputs::{Engine, FlopValues, From, Inputs, Net, Nets, Parts};

/// Theta's own settings of a tournament ICM hand beside HRC's: how it is computed, and whether "auto" gave that or somebody chose it ("by_hand").
/// (An automatic one is not written in HRC mode, whose files are HRC's.)
const MTT_METHOD: &str = "thetamethod";
const MTT_CHOSEN: &str = "method_chosen";

const ANTE_TYPES: [(&str, AnteType); 3] = [
    ("REGULAR", AnteType::Regular),
    ("BB_ANTE_ANTE_FIRST", AnteType::BigBlindAnteFirst),
    ("BB_ANTE_BLIND_FIRST", AnteType::BigBlindBlindFirst),
];

const STRADDLES: [(&str, Straddle); 4] = [
    ("OFF", Straddle::Off),
    ("SINGLE", Straddle::Single),
    ("DOUBLE", Straddle::Double),
    ("BUTTON", Straddle::Button),
];

fn field<'a>(object: &'a Value, key: &str, of: &str) -> Result<&'a Value, String> {
    object
        .get(key)
        .filter(|v| !v.is_null())
        .ok_or_else(|| format!("{of} has no \"{key}\""))
}

fn integers(value: &Value, what: &str) -> Result<Vec<i64>, String> {
    let list = value
        .as_array()
        .ok_or_else(|| format!("{what} is not a list"))?;
    list.iter()
        .map(|v| {
            v.as_i64()
                .ok_or_else(|| format!("{what} has a value that is not a whole number"))
        })
        .collect()
}

fn numbers(value: &Value, what: &str) -> Result<Vec<f64>, String> {
    let list = value
        .as_array()
        .ok_or_else(|| format!("{what} is not a list"))?;
    list.iter()
        .map(|v| {
            v.as_f64()
                .ok_or_else(|| format!("{what} has a value that is not a number"))
        })
        .collect()
}

/// Refuses an ante, now or at the raised level, that the file does not say who posts: it is never guessed.
fn payer_named(hand: &Value, ante: i64) -> Result<(), String> {
    if ante > 0 && hand["anteType"].is_null() {
        return Err("handdata.anteType is not given, and there is an ante: REGULAR (every player), BB_ANTE_BLIND_FIRST or BB_ANTE_ANTE_FIRST".into());
    }
    Ok(())
}

fn named<T: Copy>(table: &[(&str, T)], value: Option<&Value>, what: &str) -> Result<T, String> {
    match value {
        None | Some(Value::Null) => Ok(table[0].1),
        Some(value) => table
            .iter()
            .find(|(name, _)| value == *name)
            .map(|&(_, v)| v)
            .ok_or_else(|| format!("unknown {what} {value}")),
    }
}

/// The prize of every paid place from a structure's `prizes` (`oL.createStructure`): a key is
/// the first place that gets the prize, which holds up to the next key, and a last prize of 0
/// marks the first unpaid place. HRC's wizard writes the steps only (`{"1": 60, "2": 10, "5": 0}`).
pub fn payouts_of(prizes: &Map<String, Value>) -> Result<Vec<f64>, String> {
    let mut steps = std::collections::BTreeMap::new();
    for (place, prize) in prizes {
        let place: i64 = place
            .trim()
            .parse()
            .map_err(|_| format!("\"{place}\" is not a place"))?;
        steps.insert(
            place,
            prize
                .as_f64()
                .ok_or(format!("the prize for place {place} is not a number"))?,
        );
    }
    let paid = match steps.iter().next_back() {
        None => 0,
        Some((&place, &prize)) if prize <= 0.0 => place - 1,
        Some((&place, _)) => place,
    };
    (1..=paid)
        .map(|place| {
            steps
                .range(..=place)
                .next_back()
                .map(|(_, &prize)| prize)
                .ok_or(format!("no prize for place {place}"))
        })
        .collect()
}

/// The bet caps of a live cash game (port only, not in HRC), kept among the
/// settings of the betting setup pages: `MAX_BET`, `MAX_BET_TOTAL`,
/// `MAX_RAISES_PER_STREET`, `BET_INCREMENT`, `MIN_BET` in chips (the caller's, whatever the hand's grain) and counts, the same with `POSTFLOP_`
/// in the postflop settings.
fn caps_of(settings: &Value, grain: Grain) -> Result<theta_preflop::tree::caps::BetCaps, String> {
    use theta_preflop::tree::caps::{BetCaps, StreetCaps};
    let street = |part: &str, prefix: &str| -> Result<StreetCaps, String> {
        let given = &settings["treeconfig"][part]["settings"];
        let amount = |name: &str| -> Result<Option<i64>, String> {
            let key = format!("{prefix}{name}");
            match &given[&key] {
                Value::Null => Ok(None),
                v => match v.as_f64() {
                    Some(x) if x.is_finite() && x > 0.0 => Ok(Some(grain.units(x))),
                    _ => Err(format!("{key} must be a positive number of chips")),
                },
            }
        };
        let key = format!("{prefix}MAX_RAISES_PER_STREET");
        let max_raises = match &given[&key] {
            Value::Null => None,
            v => Some(
                v.as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| format!("{key} must be a count"))?,
            ),
        };
        Ok(StreetCaps {
            max_bet: amount("MAX_BET")?,
            max_bet_total: amount("MAX_BET_TOTAL")?,
            max_raises,
            bet_increment: amount("BET_INCREMENT")?,
            min_bet: amount("MIN_BET")?,
        })
    };
    Ok(BetCaps {
        preflop: street("preflop", "")?,
        postflop: street("postflop", "POSTFLOP_")?,
    })
}

/// The hand and the equity model of a hand's settings: from what it is built from ([`Inputs`]), or from HRC's words where there are no others (an `.hrcz`,
/// a hand config).
pub fn hand_of(settings: &Value) -> Result<(HandSetup, EquityModel), String> {
    match Inputs::among(settings)? {
        Some(list) => list.hand().map_err(String::from),
        None => hrc_hand(settings),
    }
}

/// What a hand of HRC's file is built from, for a `.theta` file. The rules are the program's; how HRC grew the tree is not known in Theta's words.
pub(crate) fn inputs_of(settings: &Value) -> Result<Inputs, String> {
    let (setup, model) = hrc_hand(settings)?;
    let n = setup.players();
    let subtree = subtree_of(settings, n)?;
    let line = match &subtree {
        Some(_) => start_of(&setup, &settings["subtree"])?,
        None => vec![],
    };
    let set = card_groups(settings)?;
    let groups = match (&subtree, abstraction_config(settings)?) {
        (Some(start), Some(config)) => {
            let set = set.as_ref().ok_or("the file does not name its abstractions")?;
            Some(Groups::of(&config.streets, set, start, &theta_save::line::still_to_act(&setup, &line)?)?)
        }
        (None, Some(config)) => {
            let id = |s: usize| config.streets.get(s).and_then(|c| c.id.as_deref()).ok_or("the file does not name its abstractions");
            Some(Groups::tables([id(1)?, id(2)?, id(3)?]))
        }
        _ => None,
    };
    let values = &settings["engine"]["flopvalues"];
    let flop_values = match values["type"].as_str() {
        None | Some("off") => None,
        Some(_) => {
            let rounds = serde_json::from_value(values["settings"].clone()).map_err(|e| format!("flopvalues: {e}"))?;
            let said = |k: &str| values[k].as_str().map(String::from);
            let nets = Nets { of_two: said("net").zip(said("net_fingerprint")).map(|(name, fingerprint)| Net { name, fingerprint }), of_three: said("net_of_three").zip(said("net_of_three_fingerprint")).map(|(name, fingerprint)| Net { name, fingerprint }) };
            let nets = Some(nets).filter(|n| n.of_two.is_some() || n.of_three.is_some());
            Some(FlopValues::of(&rounds, values["rounds"].as_u64().unwrap_or(0) as usize, None, values["nodelocks_in_rounds"] == true, nets))
        }
    };
    let board = subtree.as_ref().map(|s| Board { streets: s.boards.clone() });
    Inputs::of(Parts {
        setup: &setup,
        model: &model,
        rules: None,
        players_in_a_pot: settings["engine"]["maxactive"].as_u64().map_or(n, |m| m as usize),
        engine: Engine::MonteCarlo,
        start: subtree.as_ref().zip(board.as_ref()).map(|(s, board)| From { board, line: &line, ranges: &s.ranges }),
        groups,
        flop_values,
        typed: &[],
    }).map_err(String::from)
}

/// The actions before a postflop calculation, from HRC's `subtree`.
fn start_of(setup: &HandSetup, subtree: &Value) -> Result<Vec<Action>, String> {
    let mut pos = Position::new(setup);
    for entry in subtree["sequence"].as_array().ok_or("the subtree has no sequence")? {
        let street = entry["street"].as_u64().map_or(pos.state.street, |s| s as u8);
        while pos.actor.is_none() && pos.state.street < street.min(3) {
            pos = pos.next_street();
        }
        let actor = pos.actor.ok_or("the subtree's sequence goes on after the hand is over")?;
        if entry["player"].as_u64() != Some(actor as u64) || pos.state.street != street {
            return Err(format!("the subtree's sequence has player {} act where seat {actor} is to act", entry["player"]));
        }
        pos = match entry["type"].as_str() {
            Some("F") => pos.fold(),
            Some("X") if pos.can_check() => pos.check(),
            Some("C") => pos.call(),
            Some("R") if pos.may_have_raised() => pos.raise_as_given(entry["amount"].as_i64().ok_or("a raise of the subtree's sequence has no amount")?),
            other => return Err(format!("the subtree's sequence has the action {other:?} where it is not possible")),
        };
    }
    Ok(pos.actions)
}

/// The line before a postflop calculation as a file writes it; None: a hand from the deal on.
pub fn line_of(settings: &Value) -> Result<Option<String>, String> {
    let (setup, _) = hand_of(settings)?;
    let Some(start) = subtree_of(settings, setup.players())? else { return Ok(None) };
    let line = match Inputs::among(settings)? {
        Some(list) => list.line()?,
        None => start_of(&setup, &settings["subtree"])?,
    };
    theta_save::line::to_file(&setup, &line, &Board { streets: start.boards }).map(Some).map_err(String::from)
}

/// The card groups a saved hand was solved with; None: the 169 hands on every street. Refused where this Theta has others.
pub fn card_groups(settings: &Value) -> Result<Option<AbstractionSet>, String> {
    if let Some(list) = Inputs::among(settings)? {
        return list.groups().map_err(String::from);
    }
    let Some(config) = abstraction_config(settings)? else {
        return match settings.get("subtree").is_some_and(|s| !s.is_null()) {
            true => Err("the file does not name its abstractions".into()),
            false => Ok(None),
        };
    };
    if config.subtree.is_none() && (1..4).any(|s| config.streets.get(s).is_none_or(|c| c.id.is_none())) {
        return Err("the file does not name its abstractions".into());
    }
    theta_preflop::abstraction::build(&config, theta_preflop::abstraction::Registry::global()).map(Some)
}

/// Whether a saved hand is a calculation from a later street on.
pub fn starts_later(settings: &Value) -> Result<bool, String> {
    Ok(Inputs::among(settings)?.map_or_else(|| settings.get("subtree").is_some_and(|s| !s.is_null()), |l| l.starts_later()))
}

/// Whether a saved hand has card groups, without making them.
pub fn has_card_groups(settings: &Value) -> Result<bool, String> {
    Ok(Inputs::among(settings)?.map_or_else(|| !settings["engine"]["configuration"].is_null(), |l| l.has_groups()))
}

pub fn players_in_a_pot(settings: &Value) -> Result<Option<usize>, String> {
    Ok(Inputs::among(settings)?.map(|l| l.players_in_a_pot()).or_else(|| settings["engine"]["maxactive"].as_u64().map(|m| m as usize)))
}

fn hrc_hand(settings: &Value) -> Result<(HandSetup, EquityModel), String> {
    let hand = field(settings, "handdata", "the settings")?;
    let blinds = integers(field(hand, "blinds", "handdata")?, "blinds")?;
    let [big_blind, small_blind, ante] = blinds[..] else {
        return Err("blinds must be [big blind, small blind, ante]".into());
    };
    let mut setup = HandSetup::new(
        integers(field(hand, "stacks", "handdata")?, "stacks")?,
        big_blind,
        small_blind,
        ante,
    )
    .with_compat(theta_preflop::compat::mode());
    setup.skip_sb = hand["skipSb"].as_bool().unwrap_or(false);
    setup.moving_button = hand["movingBu"].as_bool().unwrap_or(false);
    payer_named(hand, ante)?;
    setup.ante_type = named(&ANTE_TYPES, hand.get("anteType"), "ante type")?;
    setup.straddle = named(&STRADDLES, hand.get("straddleType"), "straddle type")?;
    // theta only: HRC has no splash pot and writes no such key.
    setup.splash = match &hand["splash"] {
        Value::Null => 0,
        v => match v.as_i64() {
            Some(x) if x >= 0 => x,
            _ => {
                return Err(
                    "splash must be a whole number of hundredths of a chip, 0 or more".into(),
                )
            }
        },
    };
    setup.grain = theta_save::grain_of(settings)?;
    setup.caps = caps_of(settings, setup.grain)?;

    let eq = field(settings, "eqmodel", "the settings")?;
    let flag = |key: &str| eq[key].as_bool().unwrap_or(false);
    let id = eq["id"].as_str().unwrap_or("");
    let model = match id {
        "thetamilestone" => {
            let num = |k: &str| eq[k].as_f64().ok_or(format!("{k} is not a number"));
            EquityModel::Milestone {
                seats: num("seats")? as usize,
                seat_value: num("seatValue")?,
                extra: eq["extra"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|v| v.as_f64()).collect())
                    .unwrap_or_default(),
                target: num("target")?,
            }
        }
        "chipev" => EquityModel::ChipEv {
            rake: if flag("raked") {
                Some(Rake {
                    fraction: field(eq, "rakepct", "eqmodel")?
                        .as_f64()
                        .ok_or("rakepct is not a number")?,
                    cap: field(eq, "rakecap", "eqmodel")?
                        .as_f64()
                        .ok_or("rakecap is not a number")?
                        .round() as i64,
                    kind: if flag("nfnd") {
                        RakeType::NoFlopNoDrop
                    } else if flag("raketype_ggnetwork") {
                        RakeType::GgNetwork
                    } else {
                        RakeType::Full
                    },
                })
            } else {
                None
            },
        },
        "icm" | "mtticm" | "fgs" | "thetacontinuation" => {
            let structure = field(eq, "structure", "eqmodel")?;
            let prizes = field(structure, "prizes", "the structure")?
                .as_object()
                .ok_or("prizes is not an object")?;
            let payouts = payouts_of(prizes)?;
            let bounty = match structure["bountyType"].as_str() {
                Some("PKO") => Some(Bounty::Progressive {
                    bounties: numbers(field(hand, "bounties", "handdata")?, "bounties")?,
                    factor: structure["progressiveFactor"].as_f64().unwrap_or(0.5),
                }),
                Some("NONE") => None,
                _ => structure["bounty"]
                    .as_f64()
                    .filter(|&b| b > 0.0)
                    .map(Bounty::Knockout),
            };
            match id {
                "icm" => EquityModel::Icm { payouts, bounty },
                "thetacontinuation" => {
                    let n = |k: &str| eq[k].as_u64().unwrap_or(0) as usize;
                    EquityModel::Continuation {
                        payouts,
                        options: theta_preflop::continuation::Options {
                            players: n("players"),
                            steps: n("steps"),
                            max_active: n("maxActive"),
                        },
                        table: Default::default(),
                    }
                }
                "mtticm" => {
                    let other_stacks = numbers(field(eq, "otherstacks", "eqmodel")?, "otherstacks")?;
                    let method = match (eq[MTT_METHOD].as_str(), eq[MTT_CHOSEN].as_str()) {
                        // (Until 2026-12-26 a file named it only where it was chosen by hand.)
                        (Some(method), chosen) => MttMethod::named(method, chosen.unwrap_or("by_hand"))?,
                        (None, Some("auto")) => MttMethod::Auto,
                        (None, Some(chosen)) => return Err(format!("method_chosen {chosen}, and no method of tournament ICM")),
                        (None, None) if setup.compat.is_hrc() => MttMethod::Auto,
                        // HRC's file, or Theta's from before 2026-12-26: what "automatic" was then.
                        (None, None) if other_stacks.len() >= HRC_APPROXIMATES_FROM => MttMethod::AutoDe,
                        (None, None) => MttMethod::AutoHrc,
                    };
                    EquityModel::MttIcm { payouts, other_stacks, bounty, other_bounty: eq["otheravgbounty"].as_f64().unwrap_or(0.0), method }
                }
                _ => {
                    let next_level = match eq.get("nextlevel").filter(|v| !v.is_null()) {
                        None => None,
                        Some(level) => {
                            let to = integers(field(level, "tolevel", "nextlevel")?, "tolevel")?;
                            let [big_blind, small_blind, ante] = to[..] else {
                                return Err("tolevel must be [big blind, small blind, ante]".into());
                            };
                            payer_named(hand, ante)?;
                            let at_depth = field(level, "atdepth", "nextlevel")?
                                .as_u64()
                                .ok_or("atdepth is not a number")?;
                            Some(NextLevel {
                                at_depth: at_depth as usize,
                                big_blind,
                                small_blind,
                                ante,
                            })
                        }
                    };
                    EquityModel::Fgs {
                        payouts,
                        bounty,
                        depth: field(eq, "depth", "eqmodel")?
                            .as_u64()
                            .ok_or("depth is not a number")?
                            as usize,
                        depth_3way: eq["depth3way"].as_u64().unwrap_or(1) as usize,
                        next_level,
                    }
                }
            }
        }
        other => return Err(format!("unknown equity model \"{other}\"")),
    };
    Ok((setup, model))
}

/// The part of the settings that says which card abstractions the hand was
/// solved with (`engine.configuration.abstractions` and `subtree`, HRC's words), as
/// [`theta_preflop::abstraction::build`] takes it. `None` when the settings name
/// no abstractions.
pub fn abstraction_config(settings: &Value) -> Result<Option<AbstractionConfig>, String> {
    let Some(list) = settings["engine"]["configuration"]["abstractions"].as_array() else {
        return Ok(None);
    };
    let street = |a: &Value| StreetConfig {
        buckets: a["buckets"].as_i64().map(|b| b as i32),
        id: a["id"].as_str().map(str::to_string),
        effective: a["effective"]
            .as_array()
            .map(|e| e.iter().map(|x| x.as_i64().unwrap_or(-1) as i32).collect()),
    };
    let subtree = match settings.get("subtree").filter(|s| !s.is_null()) {
        None => None,
        Some(s) => {
            let players = s["players"]
                .as_object()
                .ok_or("the subtree has no players")?;
            let player = |i: usize| -> Result<PlayerConfig, String> {
                let p = players
                    .get(&i.to_string())
                    .ok_or(format!("the subtree has no player {i}"))?;
                Ok(PlayerConfig {
                    active: p["active"]
                        .as_bool()
                        .ok_or(format!("player {i} of the subtree has no \"active\""))?,
                    range: p["range"].as_str().unwrap_or_default().to_string(),
                })
            };
            Some(SubtreeConfig {
                street: s["street"].as_u64().ok_or("the subtree has no street")? as usize,
                // (Theta's own way from here on; one that is not read is refused by its text.)
                board: s["board"]
                    .as_str()
                    .map(|text| board_of_file(text).map_or(text.to_string(), |b| b.to_string_by_street()))
                    .ok_or("the subtree has no board")?,
                players: (0..players.len()).map(player).collect::<Result<_, _>>()?,
                river_suits: match s[RIVER_SUITS_KEY].as_str() {
                    Some("canonical") => RiverSuits::Canonical,
                    Some(FEWER) => RiverSuits::Fewer,
                    _ => RiverSuits::AsDealt,
                },
            })
        }
    };
    Ok(Some(AbstractionConfig {
        streets: list.iter().map(street).collect(),
        subtree,
    }))
}

/// A board as HRC's files have it, read as HRC reads it: commas between the cards or not, suits in lower case only, a card twice counts once.
pub fn board_of_file(text: &str) -> Option<Board> {
    let chars: Vec<char> = text.chars().filter(|c| *c != ' ' && *c != ',').collect();
    let cards: Option<Vec<u8>> = chars.chunks(2).map(|card| parse_card_hrc(&String::from_iter(card))).collect();
    Board::of(&cards?)
}

/// The board and the ranges of a postflop calculation (`qa.a(JsonObject,
/// HandContext)` returning the ranges, and the board `LoadHandCommand`
/// reads): every player listed under `subtree.players` has a range, whether
/// active or not, without the hands the board blocks. `None` for a hand
/// solved from preflop on.
pub fn subtree_of(settings: &Value, players: usize) -> Result<Option<Subtree>, String> {
    if let Some(list) = Inputs::among(settings)? {
        return list.subtree().map_err(String::from);
    }
    let Some(subtree) = settings.get("subtree").filter(|s| !s.is_null()) else {
        return Ok(None);
    };
    let text = subtree["board"]
        .as_str()
        .ok_or("the subtree has no board")?;
    let board = board_of_file(text)
        .filter(|b| b.streets.len() > 1)
        .ok_or_else(|| format!("cannot read the board {text:?}"))?;
    let dead = board.cards();
    let mut ranges = Vec::with_capacity(players);
    for p in 0..players {
        // A weight that is not a number: HRC's parser throws and the hand does not load.
        let range = match subtree["players"][p.to_string()]["range"].as_str() {
            Some(text) => parse_combo_range_checked(text)
                .map_err(|e| format!("the range of player {p}: {e}"))?,
            None => None,
        };
        ranges.push(range.map(|r| mask_range(&r, dead)));
    }
    Ok(Some(Subtree {
        boards: board.streets,
        ranges,
    }))
}

/// The `subtree` entry of a postflop calculation, as HRC's wizard writes it
/// (`PostflopSetupWizard`): the street and board it starts on, the actions
/// before it, and for each player whether it is still to act in the hand
/// (`active`) and its range.
pub fn subtree_settings(board: &Board, start: &[Action], players: &[(bool, String)]) -> Value {
    let sequence: Vec<Value> = start
        .iter()
        .map(|a| {
            let kind = match a.kind {
                ActionKind::Fold => "F",
                ActionKind::Check => "X",
                ActionKind::Call => "C",
                ActionKind::Raise => "R",
            };
            json!({"player": a.player, "type": kind, "amount": a.amount, "street": a.street})
        })
        .collect();
    let players: Map<String, Value> = players
        .iter()
        .enumerate()
        .map(|(seat, (active, range))| {
            (seat.to_string(), json!({"active": active, "range": range}))
        })
        .collect();
    let mut subtree = json!({
        "street": board.streets.len() - 1,
        "board": board.to_string_by_street(),
        "sequence": sequence,
        "players": players,
    });
    if !theta_preflop::compat::hrc() {
        // Decided when the abstractions are built; see `write_bucket_counts`.
        subtree[RIVER_SUITS_KEY] = json!(FEWER);
    }
    subtree
}

/// Port-only key of `subtree`: `"canonical"` when the "relaxed" river
/// abstraction names the river card's suit in canonical suits (HRC bug
/// fixed, [`theta_preflop::abstraction::Rule::RiverRelaxedCanonical`]). HRC reads
/// the subtree by key and ignores it. A file without it (every file of HRC,
/// and the port's in HRC mode) is solved and continued with HRC's rule,
/// whatever the mode, so that its bucket counts still match. Outside HRC
/// mode a new calculation takes the canonical rule where it gives some
/// player fewer buckets ([`RiverSuits::Fewer`]); HRC then refuses the file
/// on the bucket counts.
pub const RIVER_SUITS_KEY: &str = "pieRiverSuits";

/// The value of [`RIVER_SUITS_KEY`] until the abstractions are built.
const FEWER: &str = "fewer";

/// Writes the bucket counts of the abstractions that were built into
/// `engine.configuration.abstractions`, as HRC does when it creates a
/// postflop calculation (`kq`): `buckets` becomes the count of the street
/// and, where the players are numbered separately, `effective` lists theirs.
///
/// It also settles [`RIVER_SUITS_KEY`]: `"canonical"` if the river was built
/// with the canonical rule, otherwise no key.
pub fn write_bucket_counts(settings: &mut Value, set: &AbstractionSet, players: usize) {
    if let Some(subtree) = settings.get_mut("subtree").and_then(Value::as_object_mut) {
        if set.street(3).is_some_and(|a| a.canonical_river()) {
            subtree.insert(RIVER_SUITS_KEY.into(), json!("canonical"));
        } else {
            subtree.shift_remove(RIVER_SUITS_KEY);
        }
    }
    for street in 1..4 {
        let entry = &mut settings["engine"]["configuration"]["abstractions"][street];
        entry["buckets"] = json!(set.num_buckets(street));
        if set.street(street).is_some_and(|a| !a.is_shared()) {
            entry["effective"] = json!((0..players)
                .map(|p| set.player_buckets(street, p))
                .collect::<Vec<_>>());
        }
    }
}

fn name_of<T: PartialEq>(table: &[(&'static str, T)], value: &T) -> &'static str {
    table
        .iter()
        .find(|(_, v)| v == value)
        .map_or(table[0].0, |(name, _)| name)
}

fn structure(payouts: &[f64], bounty: &Option<Bounty>) -> Value {
    let mut out = Map::new();
    match bounty {
        None => {}
        Some(Bounty::Knockout(amount)) => {
            out.insert("bountyType".into(), json!("KO"));
            out.insert("bounty".into(), json!(amount));
        }
        Some(Bounty::Progressive { factor, .. }) => {
            out.insert("bountyType".into(), json!("PKO"));
            out.insert("progressiveFactor".into(), json!(factor));
        }
    }
    let prizes: Map<String, Value> = payouts
        .iter()
        .enumerate()
        .map(|(i, p)| ((i + 1).to_string(), json!(p)))
        .collect();
    out.insert("prizes".into(), Value::Object(prizes));
    Value::Object(out)
}

/// The `handdata` and `eqmodel` of a hand, as HRC writes them.
pub fn hand_settings(setup: &HandSetup, model: &EquityModel) -> (Value, Value) {
    let mut hand = Map::new();
    hand.insert("stacks".into(), json!(setup.stacks));
    hand.insert(
        "blinds".into(),
        json!([setup.big_blind, setup.small_blind, setup.ante]),
    );
    hand.insert("skipSb".into(), json!(setup.skip_sb));
    hand.insert("movingBu".into(), json!(setup.moving_button));
    let bounty = match model {
        EquityModel::ChipEv { .. }
        | EquityModel::Milestone { .. }
        | EquityModel::Continuation { .. } => &None,
        EquityModel::Icm { bounty, .. }
        | EquityModel::MttIcm { bounty, .. }
        | EquityModel::Fgs { bounty, .. } => bounty,
    };
    if let Some(Bounty::Progressive { bounties, .. }) = bounty {
        hand.insert("bounties".into(), json!(bounties));
    }
    hand.insert(
        "anteType".into(),
        json!(name_of(&ANTE_TYPES, &setup.ante_type)),
    );
    hand.insert(
        "straddleType".into(),
        json!(name_of(&STRADDLES, &setup.straddle)),
    );
    if setup.splash != 0 {
        // theta only (a splash pot): HRC does not know it; written only when there is one.
        hand.insert("splash".into(), json!(setup.splash));
    }
    if setup.grain != Grain::ONE {
        // theta only: these amounts are of a hand whose chips are `times` the caller's (theta_preflop::grain).
        hand.insert(theta_save::GRAIN_KEY.into(), json!(setup.grain.times()));
    }

    let eq = match model {
        EquityModel::ChipEv { rake: None } => json!({"id": "chipev", "raked": false}),
        EquityModel::ChipEv { rake: Some(rake) } => json!({
            "id": "chipev",
            "raked": true,
            "rakepct": rake.fraction,
            "rakecap": rake.cap,
            "nfnd": rake.kind == RakeType::NoFlopNoDrop,
            "raketype_ggnetwork": rake.kind == RakeType::GgNetwork,
        }),
        EquityModel::Icm { payouts, bounty } => {
            json!({"id": "icm", "structure": structure(payouts, bounty)})
        }
        // theta only: HRC does not know this model and will not open the file.
        EquityModel::Milestone {
            seats,
            seat_value,
            extra,
            target,
        } => json!({
            "id": "thetamilestone", "seats": seats, "seatValue": seat_value, "extra": extra, "target": target,
        }),
        EquityModel::MttIcm {
            payouts,
            other_stacks,
            bounty,
            other_bounty,
            method,
        } => {
            let mut v = json!({
                "id": "mtticm",
                "structure": structure(payouts, bounty),
                "otherstacks": other_stacks,
                "otheravgbounty": other_bounty,
            });
            // Theta's own (HRC passes over them). Until 2026-12-26 the method was lost, and the hand opened with the automatic one.
            if !(method.is_automatic() && setup.compat.is_hrc()) {
                let (name, chosen) = method.names();
                if *method != MttMethod::Auto {
                    v[MTT_METHOD] = json!(name);
                }
                v[MTT_CHOSEN] = json!(chosen);
            }
            v
        }
        // theta only (experiment E1): HRC does not know this model and will not open the file.
        EquityModel::Continuation {
            payouts, options, ..
        } => json!({
            "id": "thetacontinuation", "structure": structure(payouts, &None),
            "players": options.players, "steps": options.steps, "maxActive": options.max_active,
        }),
        EquityModel::Fgs {
            payouts,
            bounty,
            depth,
            depth_3way,
            next_level,
        } => {
            let mut eq = json!({
                "id": "fgs",
                "structure": structure(payouts, bounty),
                "depth": depth,
                "depth3way": depth_3way,
            });
            if let Some(level) = next_level {
                eq["nextlevel"] = json!({"atdepth": level.at_depth, "tolevel": [level.big_blind, level.small_blind, level.ante]});
            }
            eq
        }
    };
    (Value::Object(hand), eq)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// HRC's files may have commas between the cards of a board; nothing else of Theta's reads them.
    #[test]
    fn a_board_with_commas_is_read_from_an_hrc_file() {
        let of = |board: &str| {
            let player = serde_json::json!({"active": true, "range": "AA"});
            let settings = serde_json::json!({"engine": {"configuration": {"abstractions": []}}, "subtree": {"street": 1, "board": board, "players": {"0": player, "1": player}}});
            (subtree_of(&settings, 2).unwrap().unwrap().boards, abstraction_config(&settings).unwrap().unwrap().subtree.unwrap().parse().unwrap().boards)
        };
        let plain = of("AsKd2c");
        assert_eq!(plain.0, plain.1);
        assert_eq!((of("As, Kd, 2c"), of("As,Kd,2c")), (plain.clone(), plain));
    }

    /// An ante, now or at the raised level, that the file does not say who posts is refused by the field's name; without an ante nothing is missing.
    #[test]
    fn who_posts_an_ante_is_not_guessed() {
        let file = |ante: i64, raised: i64, kind: Value| {
            serde_json::json!({
                "handdata": {"stacks": [150000, 120000, 90000], "blinds": [10000, 5000, ante], "anteType": kind},
                "eqmodel": {"id": "fgs", "structure": {"name": "x", "bountyType": "NONE", "progressiveFactor": 0.5, "chips": 1, "prizes": {"1": 50, "2": 30, "3": 20, "4": 0}},
                    "depth": 1, "depth3way": 1, "nextlevel": {"atdepth": 1, "tolevel": [20000, 10000, raised]}},
            })
        };
        for (ante, raised) in [(1000, 0), (0, 2000)] {
            let e = hrc_hand(&file(ante, raised, Value::Null)).unwrap_err();
            assert!(e.contains("handdata.anteType is not given"), "{e}");
            hrc_hand(&file(ante, raised, "BB_ANTE_BLIND_FIRST".into())).unwrap();
        }
        hrc_hand(&file(0, 0, Value::Null)).unwrap();
    }

    #[test]
    fn hands_round_trip() {
        let mut setup = HandSetup::new(vec![150_000, 90_000, 20_000], 10_000, 5_000, 1_000)
            .with_compat(theta_preflop::compat::mode());
        setup.ante_type = AnteType::BigBlindBlindFirst;
        setup.straddle = Straddle::Button;
        setup.moving_button = true;
        let models = [
            EquityModel::ChipEv { rake: None },
            EquityModel::ChipEv {
                rake: Some(Rake {
                    fraction: 0.05,
                    cap: 30_000,
                    kind: RakeType::GgNetwork,
                }),
            },
            EquityModel::Icm {
                payouts: vec![50.0, 30.0, 20.0],
                bounty: Some(Bounty::Knockout(12.5)),
            },
            EquityModel::MttIcm {
                payouts: vec![50.0, 30.0, 20.0],
                other_stacks: vec![1500.0, 900.0],
                bounty: Some(Bounty::Progressive {
                    bounties: vec![10.0, 20.0, 30.0],
                    factor: 0.5,
                }),
                other_bounty: 15.0,
                method: Default::default(),
            },
            EquityModel::MttIcm {
                payouts: vec![50.0, 30.0, 20.0],
                other_stacks: vec![1500.0, 900.0],
                bounty: Some(Bounty::Progressive {
                    bounties: vec![10.0, 20.0, 30.0],
                    factor: 0.5,
                }),
                other_bounty: 15.0,
                method: theta_preflop::mtt_de::MttMethod::Hrc,
            },
            EquityModel::MttIcm {
                payouts: vec![50.0, 30.0, 20.0],
                other_stacks: vec![1500.0, 900.0],
                bounty: Some(Bounty::Progressive {
                    bounties: vec![10.0, 20.0, 30.0],
                    factor: 0.5,
                }),
                other_bounty: 15.0,
                method: theta_preflop::mtt_de::MttMethod::De,
            },
            EquityModel::Fgs {
                payouts: vec![65.0, 35.0],
                bounty: None,
                depth: 3,
                depth_3way: 1,
                next_level: Some(NextLevel {
                    at_depth: 2,
                    big_blind: 20_000,
                    small_blind: 10_000,
                    ante: 2_000,
                }),
            },
        ];
        for model in models {
            let (handdata, eqmodel) = hand_settings(&setup, &model);
            let (setup_back, model_back) =
                hand_of(&json!({"handdata": handdata, "eqmodel": eqmodel})).unwrap();
            assert_eq!(setup_back, setup);
            assert_eq!(model_back, model);
        }
    }

    /// HRC's wizard writes prize steps, not one prize per place.
    #[test]
    fn stepped_prizes() {
        let settings = json!({
            "handdata": {"stacks": [150000, 150000], "blinds": [10000, 5000, 0]},
            "eqmodel": {"id": "icm", "structure": {"name": "Unnamed", "prizes": {"1": 60.0, "2": 10.0, "5": 0.0}}},
        });
        let (_, model) = hand_of(&settings).unwrap();
        assert_eq!(
            model,
            EquityModel::Icm {
                payouts: vec![60.0, 10.0, 10.0, 10.0],
                bounty: None
            }
        );
    }
}
