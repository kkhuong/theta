//! A call with 3+ players by its names: every one it may have, at every depth, and what kind of value each takes. A name that is not here is refused by
//! name, and so is a number or a word of another kind (seat 1.9, a cap of -1), as two players' are (theta-study's `spots`, whose readers of the equity
//! model, the rake and the caps these are). Nothing is rounded or passed over.

use super::*;
use serde::Deserialize;
use theta_study::equity::EquityArgs;
use theta_study::spots::{CapsArgs, RakeArgs};

/// Fields under `allow` are read elsewhere, by name: here they are held to their kind.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
pub(super) struct Call {
    pub board: String,
    pub pot: f64,
    #[serde(deserialize_with = "theta_study::objects::list")]
    pub players: Vec<Player>,
    #[serde(default, deserialize_with = "theta_study::objects::maybe")]
    pub bets: Option<Bets>,
    #[serde(default)]
    pub cap: Option<u32>,
    #[serde(default)]
    pub allin_threshold: Option<f64>,
    #[serde(default)]
    pub round_to: Option<f64>,
    #[serde(default, deserialize_with = "theta_study::objects::maybe")]
    pub caps: Option<CapsArgs>,
    #[serde(default, deserialize_with = "theta_study::objects::maybe")]
    pub rake: Option<RakeArgs>,
    /// [`Call::equity`].
    #[serde(default)]
    equity: Option<Value>,
    /// Numbers ([`nums`]).
    #[serde(default)]
    others: Value,
    #[serde(default)]
    table_stacks: Value,
    #[serde(default)]
    pub moving_button: Option<bool>,
    /// This program's, or the call is refused.
    #[serde(default, deserialize_with = "theta_study::rules::held_to")]
    rules: (),
    /// `theta_study::spots::blinds`.
    #[serde(default)]
    small_blind: Value,
    #[serde(default)]
    big_blind: Value,
    #[serde(default)]
    ante: Value,
    #[serde(default)]
    ante_type: Value,
    /// `crate::postflop::read_call`.
    #[serde(default)]
    cash: Option<String>,
    #[serde(default)]
    bunching: Value,
    #[serde(default)]
    seats: Value,
    /// How it is solved and shown (`super::solve_with`).
    #[serde(default, deserialize_with = "theta_study::objects::maybe_list")]
    locks: Option<Vec<Lock>>,
    #[serde(default)]
    iterations: Option<u32>,
    #[serde(default)]
    target_exploitability: Option<f64>,
    #[serde(default)]
    check_every: Option<u32>,
    #[serde(default)]
    algorithm: Option<String>,
    #[serde(default)]
    low_memory: Option<bool>,
    #[serde(default)]
    spike_guard: Option<bool>,
    #[serde(default)]
    spike_grace: Option<f64>,
    #[serde(default)]
    mccfr_samples: Option<usize>,
    #[serde(default)]
    evaluator: Option<String>,
    #[serde(default)]
    isomorphism: Option<bool>,
    #[serde(default)]
    compress: Value,
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    threads: Option<usize>,
    #[serde(default, alias = "max_memory_mb")]
    memory_limit_mb: Option<f64>,
    #[serde(default)]
    estimate_only: Option<bool>,
    #[serde(default)]
    detail_depth: Option<usize>,
    #[serde(default)]
    lines: Option<Vec<String>>,
    #[serde(default)]
    hand_evs: Option<bool>,
    #[serde(default)]
    save: Option<String>,
    #[serde(default)]
    save_precision: Option<String>,
    #[serde(default)]
    save_settings: Value,
    #[serde(default)]
    load: Value,
    /// Of the solve cache and the server.
    #[serde(default)]
    cache: Value,
    #[serde(default)]
    cache_pin: Value,
    #[serde(default)]
    refresh: Value,
    #[serde(default)]
    progress: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
pub(super) struct Player {
    #[serde(default)]
    name: Option<String>,
    pub stack: f64,
    /// `range_of`.
    #[serde(default)]
    range: Value,
    #[serde(default, deserialize_with = "theta_study::objects::maybe")]
    pub bets: Option<Bets>,
    #[serde(default)]
    pub invested: Option<f64>,
    #[serde(default)]
    pub seat: Option<usize>,
    #[serde(default)]
    pub sit_out: Option<bool>,
}

/// `{"bet": [..], "raise": [..], "allin": b}` for every street, or `{"flop": {..}, "turn": {..}, "river": {..}}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bets {
    #[serde(default)]
    bet: Value,
    #[serde(default)]
    raise: Value,
    #[serde(default)]
    allin: Option<bool>,
    #[serde(default, deserialize_with = "theta_study::objects::maybe")]
    flop: Option<Street>,
    #[serde(default, deserialize_with = "theta_study::objects::maybe")]
    turn: Option<Street>,
    #[serde(default, deserialize_with = "theta_study::objects::maybe")]
    river: Option<Street>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Street {
    #[serde(default)]
    bet: Value,
    #[serde(default)]
    raise: Value,
    #[serde(default)]
    allin: Option<bool>,
}

/// As `super::locks` reads it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Lock {
    #[serde(default)]
    line: Option<String>,
    #[serde(default)]
    player: Value,
    #[serde(default)]
    strategy: Value,
    #[serde(default)]
    combos: Value,
    #[serde(default)]
    until_iteration: Option<u32>,
}

/// The equity models of three and more players after the flop.
const MODELS: [&str; 5] = ["chip_ev", "icm", "mtt_icm", "satellite", "fgs"];

pub(super) fn no_model(name: &str) -> String {
    format!("equity: unknown equity model {name} with 3 or more players after the flop ({})", MODELS.join(", "))
}

impl Call {
    pub fn read(args: &Value) -> Result<Call, String> {
        crate::parse(args)
    }

    pub fn equity(&self) -> Result<EquityArgs, String> {
        let Some(e) = &self.equity else { return Ok(EquityArgs::default()) };
        match e["model"].as_str() {
            Some(m) if !MODELS.contains(&m) => Err(no_model(m)),
            _ => EquityArgs::read(e),
        }
    }

    /// The rake's cap, by either name.
    pub fn capped_at(&self) -> Option<f64> {
        self.rake.as_ref().map_or_else(|| self.equity.as_ref()?["rake"]["cap"].as_f64(), |r| r.cap)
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
    Ok(StreetMenu { bet: nums(bet, "bet")?, raise: nums(raise, "raise")?, allin: allin.unwrap_or(false) })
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
