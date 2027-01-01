//! A call with 3+ players by its names: every one it may have, at every depth, and what kind of value each takes. A name that is not here is refused by
//! name, and so is a number or a word of another kind (seat 1.9, a cap of -1), as two players' are (theta-study's `spots`, whose readers of the equity
//! model, the rake and the caps these are). Nothing is rounded or passed over.

use theta_runtime::error::Error;
use super::*;
use theta_postflop::support;
use theta_study::spots::blinds::Blinds;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap as Map;
use theta_study::equity::EquityArgs;
use theta_study::spots::{CapsArgs, RakeArgs};

/// Written, it is the `spot` of a file: every setting, null where nothing was typed, and nothing of what is about one call on one machine.
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub board: String,
    pub pot: f64,
    #[serde(deserialize_with = "theta_runtime::objects::list")]
    pub players: Vec<Player>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub bets: Option<Bets>,
    #[serde(default)]
    pub cap: Option<u32>,
    #[serde(default)]
    pub allin_threshold: Option<f64>,
    #[serde(default)]
    pub round_to: Option<f64>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub caps: Option<CapsArgs>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub rake: Option<RakeArgs>,
    /// [`Call::equity`].
    #[serde(default)]
    pub equity: Option<Value>,
    /// Numbers ([`nums`]).
    #[serde(default)]
    pub others: Value,
    #[serde(default)]
    pub table_stacks: Value,
    #[serde(default)]
    pub moving_button: Option<bool>,
    /// How finely the chips are counted, where the call says it (a file's list has it).
    #[serde(default, deserialize_with = "theta_study::equity::parts_given", skip_serializing)]
    pub parts_of_a_chip: Option<theta_preflop::grain::Grain>,
    /// `theta_study::spots::blinds`.
    #[serde(default)]
    pub small_blind: Option<f64>,
    #[serde(default)]
    pub big_blind: Option<f64>,
    #[serde(default)]
    pub ante: Option<f64>,
    #[serde(default)]
    pub ante_type: Option<theta_study::equity::AnteKind>,
    /// `crate::postflop::read_call`.
    #[serde(default)]
    pub cash: Option<String>,
    #[serde(default)]
    pub bunching: Option<Value>,
    #[serde(default)]
    pub seats: Option<theta_study::spots::bunching::Seats>,
    /// What players who folded put in before the board (`super::put_in::Said::others`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folded_invested: Option<Vec<f64>>,
    /// How it is solved and shown (`super::solve_with`).
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe_list", skip_serializing)]
    pub locks: Option<Vec<Lock>>,
    #[serde(default)]
    pub iterations: Option<u32>,
    #[serde(default)]
    pub target_exploitability: Option<f64>,
    #[serde(default)]
    pub check_every: Option<u32>,
    #[serde(default)]
    pub algorithm: Option<CfrVariant>,
    #[serde(default)]
    pub low_memory: Option<bool>,
    #[serde(default)]
    pub spike_guard: Option<bool>,
    #[serde(default)]
    pub spike_grace: Option<f64>,
    #[serde(default)]
    pub mccfr_samples: Option<usize>,
    #[serde(default)]
    pub evaluator: Option<Kind>,
    #[serde(default)]
    pub isomorphism: Option<bool>,
    #[serde(default)]
    pub compress: Option<Compress>,
    #[serde(default, skip_serializing)]
    pub device: Option<theta_postflop::gpu_multiway_route::Device>,
    #[serde(default, skip_serializing)]
    pub threads: Option<usize>,
    #[serde(default, alias = "max_memory_mb", skip_serializing)]
    pub memory_limit_mb: Option<f64>,
    #[serde(default, skip_serializing)]
    pub estimate_only: Option<bool>,
    #[serde(default)]
    pub detail_depth: Option<usize>,
    #[serde(default)]
    pub lines: Option<Vec<String>>,
    #[serde(default)]
    pub hand_evs: Option<bool>,
    #[serde(default, skip_serializing)]
    pub save: Option<String>,
    #[serde(default, skip_serializing)]
    pub save_precision: Option<theta_runtime::stored::Precision>,
    #[serde(default, skip_serializing)]
    pub save_settings: Value,
    #[serde(default, skip_serializing)]
    pub load: Value,
    /// Of the solve cache and the server.
    #[serde(default, skip_serializing)]
    pub cache: Value,
    #[serde(default, skip_serializing)]
    pub cache_pin: Value,
    #[serde(default, skip_serializing)]
    pub refresh: Value,
    #[serde(default, skip_serializing)]
    pub progress: Value,
}

/// Whether the numbers are kept in 16 bits; "auto": where f32 does not fit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(untagged, expecting = "compress: true, false or \"auto\"")]
pub enum Compress {
    Said(bool),
    By(Auto),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Auto {
    Auto,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Player {
    #[serde(default)]
    pub name: Option<String>,
    pub stack: f64,
    /// `range_of`.
    #[serde(default)]
    pub range: Value,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub bets: Option<Bets>,
    #[serde(default)]
    pub invested: Option<f64>,
    #[serde(default)]
    pub seat: Option<usize>,
    #[serde(default)]
    pub sit_out: Option<bool>,
}

/// `{"bet": [..], "raise": [..], "allin": b}` for every street, or `{"flop": {..}, "turn": {..}, "river": {..}}`.
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Bets {
    #[serde(default)]
    bet: Value,
    #[serde(default)]
    raise: Value,
    #[serde(default)]
    allin: Option<bool>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub flop: Option<Street>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub turn: Option<Street>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    pub river: Option<Street>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Street {
    #[serde(default)]
    bet: Value,
    #[serde(default)]
    raise: Value,
    #[serde(default)]
    allin: Option<bool>,
}

/// A nodelock, of a call and in a file (every field there: `theta_runtime::words`).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    #[serde(default)]
    pub line: String,
    pub player: Who,
    /// By the action's token.
    pub strategy: Map<String, Weights>,
    #[serde(default)]
    pub combos: Option<Weights>,
    #[serde(default)]
    pub until_iteration: Option<u32>,
}

/// A player of a pot: by number in a file, by name too in a call.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(untagged, expecting = "a player is a name or an index")]
pub enum Who {
    At(usize),
    Named(String),
}

impl Who {
    /// By name, where no other player has it.
    pub fn name_it(&mut self, players: &[Player]) {
        let names: Vec<String> = players.iter().enumerate().map(|(i, p)| super::name_of(p, i)).collect();
        if let Who::At(i) = *self {
            if let Some(name) = names.get(i).filter(|n| names.iter().filter(|m| m == n).count() == 1) {
                *self = Who::Named(name.clone());
            }
        }
    }
}

impl Lock {
    pub fn at(&self, names: &[String]) -> Result<usize, String> {
        match &self.player {
            Who::At(i) if *i < names.len() => Ok(*i),
            Who::At(i) => Err(format!("locks: no player {i} (0 to {}: {})", names.len() - 1, names.join(", "))),
            Who::Named(s) => names.iter().position(|n| n == s).ok_or(format!("locks: no player '{s}' ({})", names.join(", "))),
        }
    }
}

/// A range given as text (either syntax) or as an array of 1326 weights.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(untagged, expecting = "a range is text or an array of 1326 weights")]
pub enum Weights {
    Text(String),
    Each(Vec<f64>),
}

impl Weights {
    pub fn each(&self) -> Result<Vec<f32>, String> {
        match self {
            Weights::Text(s) => Ok(Range::parse(s)?.0),
            Weights::Each(w) if w.len() == 1326 => Ok(w.iter().map(|x| *x as f32).collect()),
            Weights::Each(_) => Err("a range is text or an array of 1326 weights".into()),
        }
    }
}

/// The equity models of three and more players after the flop.
const MODELS: [&str; 5] = ["chip_ev", "icm", "mtt_icm", "satellite", "fgs"];

pub(super) fn no_model(name: &str) -> String {
    format!("equity: unknown equity model {name} with 3 or more players after the flop ({})", MODELS.join(", "))
}

impl Call {
    pub fn read(args: &Value) -> Result<Call, Error> {
        let call: Call = theta_runtime::words::arguments(args)?;
        call.algorithm.map(|rule| support::named(support::Solver::ManyCpu, rule)).transpose().map_err(|e| e.context("algorithm"))?;
        Ok(call)
    }

    pub fn equity(&self) -> Result<EquityArgs, String> {
        let Some(e) = &self.equity else { return Ok(EquityArgs::default()) };
        match e["model"].as_str() {
            Some(m) if !MODELS.contains(&m) => Err(no_model(m)),
            _ => EquityArgs::read(e),
        }
    }

    pub fn blinds(&self) -> Result<Blinds, String> {
        Blinds::of(&json!({"small_blind": self.small_blind, "big_blind": self.big_blind, "ante": self.ante, "ante_type": self.ante_type, "cash": self.cash}))
    }

    /// The settings as a call would give them, for an answer; `locks`: a file's.
    pub fn said(&self) -> Value {
        fn typed(v: &mut Value) {
            match v {
                Value::Object(m) => {
                    m.retain(|_, v| !v.is_null());
                    m.values_mut().for_each(typed);
                }
                Value::Array(l) => l.iter_mut().for_each(typed),
                _ => (),
            }
        }
        let mut v = json!(self);
        v["locks"] = json!(self.locks);
        typed(&mut v);
        v
    }

    /// The game's and the solve's settings, for a file. The FGS depth is the number it is solved with.
    pub fn kept(&self) -> Call {
        let mut call = Call {
            equity: theta_study::equity::with_fgs_depth(&self.equity, ("table_stacks", json!(self.table_stacks))),
            board: theta_postflop::cards::board_as_written(&self.board),
            ..self.clone()
        };
        let values = call.players.iter_mut().map(|p| &mut p.range).chain([&mut call.bunching, &mut call.equity].into_iter().flatten());
        values.for_each(theta_study::inputs::without_paths);
        call
    }

    /// Refuses a word that stands for one of a few, and a size, that no solve could read: of a file, whose game is not built from these.
    pub fn check_words(&self) -> Result<(), String> {
        let above = |k: &str, x: Option<f64>| if x.is_none_or(|x| x.is_finite() && x >= 0.0) { Ok(()) } else { Err(format!("{k}: {} is below 0", x.unwrap_or_default())) };
        parse_board(&self.board).map_err(|e| format!("board: {e}"))?;
        for (k, x) in [("pot", Some(self.pot)), ("target_exploitability", self.target_exploitability), ("spike_grace", self.spike_grace), ("allin_threshold", self.allin_threshold), ("round_to", self.round_to)] {
            above(k, x)?;
        }
        let sizes = |b: Option<&Bets>| menus(b, &Default::default()).and_then(|m| m.iter().flat_map(|m| m.bet.iter().chain(&m.raise)).try_for_each(|x| above("bet, raise", Some(*x))));
        sizes(self.bets.as_ref()).map_err(|e| format!("bets: {e}"))?;
        self.folded_invested.iter().flatten().try_for_each(|x| above("folded_invested", Some(*x)))?;
        for (i, p) in self.players.iter().enumerate() {
            sizes(p.bets.as_ref()).and_then(|()| above("stack", Some(p.stack))).and_then(|()| above("invested", p.invested)).map_err(|e| format!("players[{i}].{e}"))?;
            range_of(p, i)?;
        }
        self.blinds().map_err(|e| format!("small_blind, big_blind, ante: {e}"))?;
        self.equity.as_ref().map_or(Ok(()), EquityArgs::check).map_err(|e| format!("equity.{e}"))?;
        self.equity()?;
        self.others()?;
        self.table_stacks()?;
        self.bunching.as_ref().map_or(Ok(()), crate::postflop_bunching::check).map_err(|e| format!("bunching: {e}"))
    }

    /// `super::order::WhoSits::check` of the call.
    pub fn check_seats(&self) -> Result<(), Error> {
        let players = self.players.iter().map(|p| super::order::Person { name: p.name.clone(), seat: p.seat }).collect();
        let table_stacks = self.table_stacks()?.into_iter().map(Value::from).collect();
        super::order::WhoSits { players, seats: self.seats.clone(), table_stacks: Some(table_stacks), bunching: self.bunching.clone() }.check()
    }

    /// The rake's cap, by either name.
    pub fn capped_at(&self) -> Option<f64> {
        match &self.rake {
            Some(r) => r.cap,
            None => theta_study::equity::rake_of(self.equity.as_ref()?)?.cap,
        }
    }

    pub fn others(&self) -> Result<Vec<f64>, String> {
        nums(&self.others, "others")
    }

    pub fn table_stacks(&self) -> Result<Vec<f64>, String> {
        nums(&self.table_stacks, "table_stacks")
    }
}

/// A list of numbers, or one number.
fn nums(v: &Value, name: &str) -> Result<Vec<f64>, String> {
    match v {
        Value::Null => Ok(vec![]),
        Value::Array(a) => a.iter().map(|x| x.as_f64().ok_or(format!("'{name}' must hold numbers"))).collect(),
        x => x.as_f64().map(|x| vec![x]).ok_or(format!("'{name}' must be a list of numbers")),
    }
}

fn menu(bet: &Value, raise: &Value, allin: Option<bool>) -> Result<StreetMenu, String> {
    let (bet, allin_bet) = theta_study::spots::sizes_of(bet, "bets.bet")?;
    let (raise, allin_raise) = theta_study::spots::sizes_of(raise, "bets.raise")?;
    Ok(StreetMenu { bet, raise, allin: allin.unwrap_or(false) || allin_bet || allin_raise })
}

/// The menus of the flop, the turn and the river; a street not given: `default`'s.
pub(super) fn menus(bets: Option<&Bets>, default: &[StreetMenu; 3]) -> Result<[StreetMenu; 3], String> {
    let Some(b) = bets else { return Ok(default.clone()) };
    let streets = [&b.flop, &b.turn, &b.river];
    let every = !b.bet.is_null() || !b.raise.is_null() || b.allin.is_some();
    if streets.iter().all(|s| s.is_none()) {
        let m = menu(&b.bet, &b.raise, b.allin)?;
        return Ok([m.clone(), m.clone(), m]);
    }
    if every {
        return Err("bets: one menu for every street (bet, raise, allin) or one for each (flop, turn, river), not both".into());
    }
    let mut out = default.clone();
    for (m, s) in out.iter_mut().zip(streets) {
        if let Some(s) = s {
            *m = menu(&s.bet, &s.raise, s.allin)?;
        }
    }
    Ok(out)
}
