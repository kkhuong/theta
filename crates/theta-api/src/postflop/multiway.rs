//! `postflop_solve_multiway`'s JSON: arguments -> theta-postflop's 3-player mode (`theta_postflop::multiway`)
//! -> result. `solve(args) -> Result<Value, String>`; the arguments are documented in
//! docs/reference/multiway.md. Was theta-multiway's `json.rs` (refactor phase 2). The hand-end valuation
//! (chip EV, ICM, MTT ICM, satellites, FGS, bounties) is theta-preflop's `Valuation`, handed to the engine as
//! an `EndValue` ([`PreflopValue`]).

use serde_json::{json, Map, Value};
use std::sync::Arc;
use theta_postflop::bunching::Bunching;
use theta_postflop::cards::{combo_cards, combo_str, parse_board};
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
use theta_postflop::gpu_multiway_route as route;
use theta_postflop::multiway::run;
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::{Algorithm, Game};
use theta_postflop::multiway::tree::{fmt_units, walk, Caps, StreetMenu, TreeConfig};
use theta_postflop::multiway::twins;
use theta_postflop::range::Range;
use theta_preflop::betting::{EndState, HandSetup};
use theta_preflop::grain::Grain;
use theta_preflop::nash::{Bounty, EquityModel, Valuation};

/// theta-preflop's hand-end valuation as the postflop engine's [`EndValue`].
pub struct PreflopValue {
    pub setup: HandSetup,
    pub valuation: Valuation,
}

impl EndValue for PreflopValue {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String> {
        let state = EndState { stacks: end.stacks.clone(), split: end.split, busted_by: end.busted_by.clone(), contestants: end.contestants };
        let mut values = self.valuation.end(&self.setup, &state)?;
        // Chip EV in the caller's chips, whatever the grain the hand is counted in.
        if self.chip_ev() {
            values.iter_mut().for_each(|v| *v = self.setup.grain.value(*v));
        }
        Ok(values)
    }
    fn chip_ev(&self) -> bool {
        matches!(self.valuation.model, EquityModel::ChipEv { .. })
    }
}

/// As `nash`'s `finer_than_hundredths`, for a call of this operation.
pub(crate) fn finer_than_hundredths(args: &Value) -> bool {
    amounts(args).is_ok_and(|a| a.iter().any(|(_, x)| x.is_finite() && Grain::ONE.rounded(*x).is_some()))
}

/// The amounts of chips of a call that the engine keeps in whole units, by name.
fn amounts(args: &Value) -> Result<Vec<(String, f64)>, String> {
    let mut out = Vec::new();
    let mut add = |name: &str, v: Option<f64>| out.extend(v.map(|x| (name.to_string(), x)));
    for k in ["pot", "round_to"] {
        add(k, num(args, k)?);
    }
    for k in ["others", "table_stacks"] {
        for (i, x) in nums(args, k)?.into_iter().enumerate() {
            add(&format!("{k}[{i}]"), Some(x));
        }
    }
    for (i, p) in args.get("players").and_then(Value::as_array).into_iter().flatten().enumerate() {
        for k in ["stack", "invested"] {
            add(&format!("players[{i}].{k}"), num(p, k)?);
        }
    }
    let equity = &args["equity"];
    let parts = [
        ("caps", &args["caps"], &["max_bet", "max_bet_total", "bet_increment", "min_bet"][..]),
        ("blinds", &args["blinds"], &["big_blind", "small_blind", "ante"]),
        ("next_level", &equity["next_level"], &["big_blind", "small_blind", "ante"]),
        ("rake", &args["rake"], &["cap"]),
        ("rake", &equity["rake"], &["cap"]),
    ];
    for (part, v, keys) in parts {
        for k in keys {
            // A rake cap of a million chips is no cap: it does not say how finely the hand is counted.
            add(&format!("{part}.{k}"), num(v, k)?.filter(|x| part != "rake" || *x < 1e6));
        }
    }
    Ok(out)
}

fn num(v: &Value, key: &str) -> Result<Option<f64>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x.as_f64().map(Some).ok_or(format!("'{key}' must be a number")),
    }
}

fn nums(v: &Value, key: &str) -> Result<Vec<f64>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => a.iter().map(|x| x.as_f64().ok_or(format!("'{key}' must hold numbers"))).collect(),
        Some(x) => x.as_f64().map(|x| vec![x]).ok_or(format!("'{key}' must be a list of numbers")),
    }
}

fn menu(v: &Value) -> Result<StreetMenu, String> {
    Ok(StreetMenu {
        bet: nums(v, "bet")?,
        raise: nums(v, "raise")?,
        allin: v.get("allin").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// `{"bet":[..],"raise":[..],"allin":b}` for every street, or `{"flop":{..},"turn":{..},"river":{..}}`.
fn menus(v: Option<&Value>, default: &[StreetMenu; 3]) -> Result<[StreetMenu; 3], String> {
    let Some(v) = v else { return Ok(default.clone()) };
    if v.get("flop").is_some() || v.get("turn").is_some() || v.get("river").is_some() {
        let mut out = default.clone();
        for (i, k) in ["flop", "turn", "river"].iter().enumerate() {
            if let Some(m) = v.get(*k) {
                out[i] = menu(m)?;
            }
        }
        Ok(out)
    } else {
        let m = menu(v)?;
        Ok([m.clone(), m.clone(), m])
    }
}

fn bounty(v: Option<&Value>) -> Result<Option<Bounty>, String> {
    let Some(b) = v.filter(|b| !b.is_null()) else { return Ok(None) };
    match b.get("type").and_then(Value::as_str) {
        Some("knockout") => Ok(Some(Bounty::Knockout(num(b, "amount")?.ok_or("knockout needs 'amount'")?))),
        Some("progressive") => Ok(Some(Bounty::Progressive {
            bounties: nums(b, "bounties")?,
            factor: num(b, "factor")?.unwrap_or(0.5),
        })),
        _ => Err("bounty.type must be 'knockout' or 'progressive'".into()),
    }
}

/// The `equity` object of the `nash` operation (theta-api) at a table of `players` counted in `grain`, plus the postflop rake.
fn equity_model(v: Option<&Value>, players: usize, grain: Grain) -> Result<(EquityModel, Option<(f64, f64)>), String> {
    let units = |chips: f64| grain.units(chips);
    let default = json!({"model": "chip_ev"});
    let v = v.filter(|v| !v.is_null()).unwrap_or(&default);
    let payouts = || -> Result<Vec<f64>, String> {
        let p = nums(v, "payouts")?;
        if p.is_empty() || p.iter().any(|x| !x.is_finite() || *x < 0.0) {
            return Err(theta_runtime::fault::said::payouts("equity.payouts").text("payouts must be a non-empty list of prizes"));
        }
        Ok(p)
    };
    Ok(match v.get("model").and_then(Value::as_str) {
        Some("chip_ev") => {
            let rake = match v.get("rake").filter(|r| !r.is_null()) {
                Some(r) => Some((num(r, "fraction")?.unwrap_or(0.0), num(r, "cap")?.unwrap_or(f64::INFINITY))),
                None => None,
            };
            (EquityModel::ChipEv { rake: None }, rake)
        }
        Some("icm") => (EquityModel::Icm { payouts: payouts()?, bounty: bounty(v.get("bounty"))? }, None),
        Some("mtt_icm") => {
            let method = match v.get("method").and_then(Value::as_str).unwrap_or("auto") {
                "auto" => theta_preflop::mtt_de::MttMethod::Auto,
                "hrc" => theta_preflop::mtt_de::MttMethod::Hrc,
                "de" => theta_preflop::mtt_de::MttMethod::De,
                m => return Err(format!("unknown mtt_icm method '{m}'")),
            };
            (
                EquityModel::MttIcm {
                    payouts: payouts()?,
                    other_stacks: nums(v, "other_stacks")?.into_iter().map(|s| grain.inner(s)).collect(),
                    bounty: bounty(v.get("bounty"))?,
                    other_bounty: num(v, "other_bounty")?.unwrap_or(0.0),
                    method,
                },
                None,
            )
        }
        Some("satellite") => {
            // As the `nash` operation: flat seat prizes, ICM of the table or (with other_stacks) the field.
            if v.get("milestone").is_some_and(|m| !m.is_null()) {
                return Err("milestone satellites: coming (model not wired yet)".into());
            }
            let seats = num(v, "seats")?.unwrap_or(0.0) as usize;
            let seat_value = num(v, "seat_value")?.unwrap_or(0.0);
            if seats == 0 || !(seat_value.is_finite() && seat_value > 0.0) {
                return Err("a satellite needs at least one seat and a positive seat_value".into());
            }
            let payouts = theta_preflop::satellite::payouts(seats, seat_value, &nums(v, "extra")?);
            let other_stacks = nums(v, "other_stacks")?;
            let bounty = bounty(v.get("bounty"))?;
            if other_stacks.is_empty() {
                (EquityModel::Icm { payouts, bounty }, None)
            } else {
                if other_stacks.iter().any(|s| !s.is_finite() || *s <= 0.0) {
                    return Err("other_stacks must be positive numbers".into());
                }
                (
                    EquityModel::MttIcm {
                        payouts,
                        other_stacks: other_stacks.into_iter().map(|s| grain.inner(s)).collect(),
                        bounty,
                        other_bounty: num(v, "other_bounty")?.unwrap_or(0.0),
                        method: theta_preflop::mtt_de::MttMethod::Auto,
                    },
                    None,
                )
            }
        }
        Some("fgs") => {
            let next_level = match v.get("next_level").filter(|x| !x.is_null()) {
                Some(l) => Some(theta_preflop::fgs::NextLevel {
                    at_depth: num(l, "at_depth")?.ok_or("next_level.at_depth")? as usize,
                    big_blind: units(num(l, "big_blind")?.ok_or("next_level.big_blind")?),
                    small_blind: units(num(l, "small_blind")?.ok_or("next_level.small_blind")?),
                    ante: units(num(l, "ante")?.unwrap_or(0.0)),
                }),
                None => None,
            };
            let depth = match num(v, "depth")? {
                Some(d) if d < 0.0 || d.fract() != 0.0 => return Err(format!("the FGS depth must be a whole number from 0 to 20, not {d}")),
                d => d.map(|d| d as usize),
            };
            let rules = match v.get("depth_rules").filter(|r| !r.is_null()) {
                Some(r) => Some(r.as_str().ok_or("'depth_rules' must be a text (\"auto\" or \"min players,max players,depth;..\")")?),
                None => None,
            };
            (
                EquityModel::Fgs {
                    payouts: payouts()?,
                    bounty: bounty(v.get("bounty"))?,
                    depth: theta_study::equity::fgs_depth(depth, rules, players)?,
                    depth_3way: num(v, "depth_3way")?.unwrap_or(1.0) as usize,
                    next_level,
                },
                None,
            )
        }
        m => return Err(format!("unknown equity model {m:?} (chip_ev, icm, mtt_icm, satellite, fgs)")),
    })
}

pub struct Parsed {
    pub cfg: TreeConfig,
    pub ranges: Vec<Vec<f32>>,
    pub names: Vec<String>,
    pub payoff: PayoffModel,
    pub chip_ev: bool,
    /// Amounts that no grain holds, for the answer.
    pub warnings: Vec<Value>,
}

/// Every player's range of a spot's arguments (1326 weights each).
pub fn ranges(args: &Value) -> Result<Vec<Vec<f32>>, String> {
    args["players"].as_array().into_iter().flatten().enumerate().map(|(i, p)| range_of(p, i)).collect()
}

fn name_of(p: &Value, i: usize) -> String {
    p.get("name").and_then(Value::as_str).map_or(format!("P{i}"), String::from)
}

/// Player `i`'s range: text, or a GTO Wizard range as postflop_solve takes it.
fn range_of(p: &Value, i: usize) -> Result<Vec<f32>, String> {
    match p.get("range") {
        Some(Value::String(t)) => {
            let refused = |e: String| {
                let part = theta_preflop::range_warn::unread(t, theta_preflop::compat::Compat::Fixed);
                theta_runtime::fault::said::range_text(&name_of(p, i), &format!("players.{i}.range"), part.as_deref().unwrap_or(t)).text(format!("players[{i}].range: {e}"))
            };
            Ok(Range::parse(t).map_err(refused)?.0)
        }
        Some(v) if v.get("gtow").is_some() => {
            let src: theta_study::gtow::Source = serde_json::from_value(v["gtow"].clone()).map_err(|e| format!("range: gtow: {e}"))?;
            Ok(theta_study::gtow::weights(&src)?.into_iter().map(|w| w as f32).collect())
        }
        _ => Err("each player needs 'range' (text, or {\"gtow\": {..}})".into()),
    }
}

pub fn parse(args: &Value) -> Result<Parsed, String> {
    let board = parse_board(args.get("board").and_then(Value::as_str).ok_or("'board' is required")?)
        .map_err(|e| theta_runtime::fault::said::board("The board cannot be read, or has a card twice.").text(e))?;
    let pot = num(args, "pot")?.ok_or("'pot' is required (chips)")?;
    if pot < 0.0 {
        return Err(theta_runtime::fault::said::pot().text("the pot can't be negative"));
    }
    let players = args.get("players").and_then(Value::as_array).ok_or("'players' is required (action order)")?;
    let given = amounts(args)?;
    let grain = theta_study::equity::grain_of(&given, theta_preflop::compat::mode());
    for (name, x) in &given {
        if *x > 0.0 && grain.units(*x) == 0 {
            return Err(format!("{name}: {x} is less than {} of a chip, the smallest amount this hand can hold", grain.smallest()));
        }
    }
    let warnings = theta_study::equity::rounding_warnings(&given, grain);
    let units = |chips: f64| grain.units(chips);
    let n = players.len();
    if !(2..=4).contains(&n) {
        return Err("2 to 4 players".into());
    }
    let default_menus = menus(args.get("bets"), &Default::default())?;
    let mut stacks = vec![];
    let mut ranges = vec![];
    let mut names = vec![];
    let mut player_menus = vec![];
    let mut sit_out = vec![];
    let mut invested = vec![];
    let mut seats = vec![];
    for (i, p) in players.iter().enumerate() {
        names.push(name_of(p, i));
        let st = num(p, "stack")?.ok_or("each player needs 'stack' (chips behind)")?;
        if st < 0.0 {
            return Err(theta_runtime::fault::said::seat_stacks().text("stacks can't be negative"));
        }
        stacks.push(units(st));
        ranges.push(range_of(p, i)?);
        player_menus.push(menus(p.get("bets"), &default_menus)?);
        sit_out.push(p.get("sit_out").and_then(Value::as_bool).unwrap_or(false));
        let put_in = num(p, "invested")?.unwrap_or(0.0);
        if put_in < 0.0 {
            return Err("'invested' can't be negative".into());
        }
        invested.push(units(put_in));
        seats.push(num(p, "seat")?.map(|s| s as usize));
    }
    let caps_v = args.get("caps").cloned().unwrap_or(json!({}));
    let caps = Caps {
        max_bet: num(&caps_v, "max_bet")?.map(units),
        max_bet_total: num(&caps_v, "max_bet_total")?.map(units),
        max_raises: num(&caps_v, "max_raises_per_street")?.or(num(&caps_v, "max_raises")?).map(|x| x as u32),
        bet_increment: num(&caps_v, "bet_increment")?.map(units),
        min_bet: num(&caps_v, "min_bet")?.map(units),
    };
    let cfg = TreeConfig {
        board,
        pot: units(pot),
        stacks: stacks.clone(),
        menus: player_menus,
        cap: num(args, "cap")?.unwrap_or(4.0) as u32,
        allin_threshold: num(args, "allin_threshold")?.unwrap_or(0.0),
        caps,
        round_to: units(num(args, "round_to")?.unwrap_or(1.0)).max(1),
        chip: grain.per_chip(),
        sit_out,
        // Suit isomorphism: on unless asked off, or with node locks / MCCFR (which need every card).
        iso_swaps: [args.get("isomorphism").and_then(Value::as_bool).unwrap_or(true)
            && args.get("locks").and_then(Value::as_array).is_none_or(|l| l.is_empty())
            && args.get("algorithm").and_then(Value::as_str) != Some("mccfr"); 6],
    };
    // Table: the players in the hand, then the other seats (`others`: chips), unless seats are given.
    let others = nums(args, "others")?;
    let table_stacks = nums(args, "table_stacks")?;
    let (behind, seat): (Vec<i64>, Vec<usize>) = if !table_stacks.is_empty() {
        let seat: Vec<usize> = seats.iter().map(|s| s.ok_or("with 'table_stacks', each player needs 'seat'")).collect::<Result<_, _>>()?;
        let mut behind: Vec<i64> = table_stacks.iter().map(|&x| units(x)).collect();
        for (p, &s) in seat.iter().enumerate() {
            if s >= behind.len() {
                return Err("seat out of range".into());
            }
            // Two players in one seat would share its stack and its winnings.
            if seat[..p].contains(&s) {
                return Err(format!("seat {s} is given to two players: each player needs a seat of its own"));
            }
            behind[s] = stacks[p];
        }
        (behind, seat)
    } else {
        // FGS plays the next hands from this seating (the button moves; the last seat is the big blind). Players in
        // action order then `others` is no seating: it put the first to act on the button of a 3-handed table.
        if args.get("equity").and_then(|e| e.get("model")).and_then(Value::as_str) == Some("fgs") {
            return Err(theta_runtime::fault::said::seating().text(
                "the fgs model needs the seating: give 'table_stacks' (preflop order, the big blind last) and each player's 'seat'",
            ));
        }
        let mut behind = stacks.clone();
        behind.extend(others.iter().map(|&x| units(x)));
        (behind, (0..n).collect())
    };
    let mut start = behind.clone();
    for (p, &s) in seat.iter().enumerate() {
        start[s] += invested[p];
    }
    if start.iter().any(|&s| s <= 0) {
        return Err(theta_runtime::fault::said::seat_stacks().text("every seat needs chips at the start of the hand (give 'invested' for a player all-in preflop)"));
    }
    let (model, eq_rake) = equity_model(args.get("equity"), start.len(), grain)?;
    let chip_ev = matches!(model, EquityModel::ChipEv { .. });
    let rake = match args.get("rake").filter(|r| !r.is_null()) {
        Some(r) => Some((num(r, "fraction")?.unwrap_or(0.0), num(r, "cap")?.unwrap_or(f64::INFINITY))),
        None => eq_rake,
    };
    let rake = match rake {
        Some((f, c)) => {
            if !(0.0..=1.0).contains(&f) || c < 0.0 {
                return Err(theta_runtime::fault::said::rake().text("rake needs a fraction between 0 and 1 and a cap of at least 0"));
            }
            Some(RakeRule { fraction: f, cap: if c.is_finite() { units(c) } else { i64::MAX / 4 } })
        }
        None => None,
    };
    let blinds = args.get("blinds").cloned().unwrap_or(json!({}));
    let bb = units(num(&blinds, "big_blind")?.unwrap_or(1.0));
    let sb = units(num(&blinds, "small_blind")?.unwrap_or(grain.chips(bb) / 2.0));
    let ante = units(num(&blinds, "ante")?.unwrap_or(0.0));
    if bb <= 0 || sb < 0 || ante < 0 {
        return Err(theta_runtime::fault::said::blinds("blinds").text("blinds: a big blind above 0, a small blind and an ante of at least 0"));
    }
    // How the next hands go on from the seating (FGS): who posts the ante, and the button rule after a bust-out. A dead
    // small blind in this hand changes nothing afterwards: the next blinds follow from this hand's big blind.
    let mut setup = HandSetup::new(start, bb, sb, ante).with_compat(theta_preflop::compat::mode()).with_grain(grain);
    if let Some(kind) = blinds.get("ante_type").filter(|k| !k.is_null()) {
        let kind: theta_study::equity::AnteKind = serde_json::from_value(kind.clone()).map_err(|e| format!("blinds.ante_type: {e}"))?;
        setup.ante_type = kind.into();
    }
    setup.moving_button = match args.get("moving_button").filter(|b| !b.is_null()) {
        Some(b) => b.as_bool().ok_or("'moving_button' is true or false")?,
        None => false,
    };
    let valuation = Valuation::new(model, &setup)?;
    // Every model's payoffs are net of a baseline taken off in f64; the engine adds it back to the EVs it reports.
    let payoff = PayoffModel::new(Arc::new(PreflopValue { setup, valuation }), seat, behind, units(pot), rake, grain.per_chip())?;
    Ok(Parsed { cfg, ranges, names, payoff, chip_ev, warnings })
}

struct LockArg {
    line: String,
    player: usize,
    strategy: Vec<(String, Vec<f32>)>,
    combos: Option<Vec<f32>>,
    until: Option<u32>,
}

/// A range given as text (either syntax) or as an array of 1326 weights.
fn weights(v: &Value) -> Result<Vec<f32>, String> {
    match v {
        Value::String(s) => Ok(Range::parse(s)?.0),
        Value::Array(a) if a.len() == 1326 => a.iter().map(|x| x.as_f64().map(|x| x as f32).ok_or("weights must be numbers".to_string())).collect(),
        _ => Err("a range is text or an array of 1326 weights".into()),
    }
}

fn locks(args: &Value, names: &[String]) -> Result<Vec<LockArg>, String> {
    let Some(list) = args.get("locks").and_then(Value::as_array) else { return Ok(vec![]) };
    list.iter()
        .map(|l| {
            let line = l.get("line").and_then(Value::as_str).unwrap_or("").to_string();
            let player = match l.get("player") {
                Some(Value::String(s)) => names.iter().position(|n| n == s).ok_or(format!("no player '{s}'"))?,
                Some(x) => x.as_u64().ok_or("lock.player is a name or an index")? as usize,
                None => return Err("lock.player is required".into()),
            };
            let strategy = l
                .get("strategy")
                .and_then(Value::as_object)
                .ok_or("lock.strategy: {action token: range text or 1326 weights}")?
                .iter()
                .map(|(k, v)| Ok((k.clone(), weights(v)?)))
                .collect::<Result<Vec<_>, String>>()?;
            let combos = match l.get("combos").filter(|c| !c.is_null()) {
                Some(c) => Some(weights(c)?),
                None => None,
            };
            let until = l.get("until_iteration").and_then(Value::as_u64).map(|x| x as u32);
            Ok(LockArg { line, player, strategy, combos, until })
        })
        .collect()
}

pub fn solve(args: Value) -> Result<Value, String> {
    solve_with(args, None)
}

fn save_precision(args: &Value) -> Result<theta_postflop::multiway::save::Precision, String> {
    theta_postflop::multiway::save::Precision::parse(args.get("save_precision").and_then(Value::as_str).unwrap_or("f32"))
}

/// What an answer says whose suit twins do not play alike (`Game::left_out_walks`).
const TWINS_APART: &str = "Matching hands (the same cards in other suits) were played differently in this solve, which should not happen. The EVs and \
    gains given are right: they were measured with every suit written out. Solve again with \"isomorphism\": false for an answer that treats the suits one by one.";

/// An entry of the answer's `warnings`.
fn said_of(code: &str, message: String) -> Value {
    json!({"code": code, "message": message})
}

/// Solves nobody has tested with cards left out of the tree (`multiway::twins::tested`) get the tree with every suit written out, and a warning that says so.
/// Where that does not fit in `max_memory` and the reduced one does, the reduced one stays, and the warning says that (whether it should is a question
/// for the owner: results/twin_check_multiway_2026-12-25). A save (`load`) opens as it was solved.
fn suits_written_out(parsed: &mut Parsed, ask: &twins::Ask, max_memory: usize, load: Option<&str>) -> Result<(), String> {
    use theta_postflop::multiway::solver::{estimate, range_swaps};
    let Err(what) = twins::tested(ask) else { return Ok(()) };
    let swaps = theta_postflop::tree::board_pairs(&parsed.cfg.board, &range_swaps(&parsed.cfg, &parsed.ranges));
    if parsed.cfg.board.len() == 5 || !swaps.contains(&true) {
        return Ok(());
    }
    if let Some(path) = load {
        let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| format!("{path}: {e}"))?);
        if theta_postflop::multiway::save::Index::read(&mut file)?.meta["isomorphic"] == true {
            return Ok(());
        }
    }
    let mut full = parsed.cfg.clone();
    full.iso_swaps = [false; 6];
    let need = estimate(&full, &parsed.ranges, &parsed.payoff)?;
    // As `Game::new_with` chooses and refuses.
    let need = if ask.packed.unwrap_or(need.bytes > max_memory) { need.bytes_packed } else { need.bytes };
    let said = format!("Solving alike suits once has not been tested with {what}");
    if need > max_memory {
        parsed.warnings.push(said_of("suits_untested", format!(
            "{said}. The tree with every suit written out needs {:.0} MB of memory and the limit is {:.0} MB, so suits were solved once all the same. The EVs and gains given are checked for it.",
            need as f64 / 1048576.0,
            max_memory as f64 / 1048576.0
        )));
    } else {
        parsed.warnings.push(said_of("suits_written_out", format!("{said}, so every suit was solved on its own: a larger tree and a slower solve.")));
        parsed.cfg = full;
    }
    Ok(())
}

/// `solve` with the folded players' cards (`bunching`) out of the deck.
pub fn solve_with(args: Value, bunching: Option<&Bunching>) -> Result<Value, String> {
    let t0 = std::time::Instant::now();
    let mut parsed = parse(&args)?;
    // What is wrong with the save is said before the solve, not after it.
    if let Some(path) = args.get("save").and_then(Value::as_str) {
        save_precision(&args)?;
        theta_runtime::files::check_writable(std::path::Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    }
    let names: Vec<&str> = parsed.names.iter().map(String::as_str).collect();
    let ranges: Vec<&[f32]> = parsed.ranges.iter().map(Vec::as_slice).collect();
    theta_postflop::deals::check(&names, &ranges, &parsed.cfg.board, bunching)?;
    let kind = match args.get("evaluator").and_then(Value::as_str).unwrap_or("fast") {
        "fast" => Kind::Fast,
        "general" => Kind::General,
        "brute" => Kind::Brute,
        k => return Err(format!("unknown evaluator '{k}'")),
    };
    let max_mem = match num(&args, "memory_limit_mb")?.or(num(&args, "max_memory_mb")?) {
        Some(mb) => (mb * 1048576.0) as usize,
        None => theta_postflop::multiway::solver::default_memory_limit(),
    };
    let iterations = num(&args, "iterations")?.unwrap_or(1000.0) as u32;
    let target = num(&args, "target_exploitability")?.unwrap_or(0.3);
    let every = (num(&args, "check_every")?.unwrap_or(25.0) as u32).max(1);
    let detail = num(&args, "detail_depth")?.unwrap_or(1.0) as usize;
    // 0 or absent: theta's thread setting (THETA_THREADS, else every core).
    let threads = theta_preflop::resources::resolve_threads_for(theta_preflop::tuning::Workload::Multiway, num(&args, "threads")?.unwrap_or(0.0).max(0.0) as usize);
    // 16-bit storage by default (half the memory, same convergence on the benchmarks); MCCFR
    // needs f32, so it keeps "auto" (f32 unless only 16-bit fits).
    let mccfr = args.get("algorithm").and_then(Value::as_str) == Some("mccfr");
    let compress = match args.get("compress") {
        None | Some(Value::Null) => (!mccfr).then_some(true),
        Some(Value::Bool(b)) => Some(*b),
        Some(Value::String(x)) if x == "auto" => None,
        _ => return Err("compress: true, false or \"auto\"".into()),
    };
    let device = route::Device::parse(args.get("device").and_then(Value::as_str).unwrap_or("cpu"))?;
    let algorithm = Algorithm::parse(args.get("algorithm").and_then(Value::as_str).unwrap_or("dcfr"))?;
    let low_memory = args.get("low_memory").and_then(Value::as_bool).unwrap_or(false);
    let ask = twins::Ask {
        players: parsed.ranges.len(),
        kind,
        algorithm,
        packed: compress,
        low_memory,
        payoff: if !parsed.chip_ev {
            twins::Payoff::Tournament
        } else if parsed.payoff.rake.is_some() {
            twins::Payoff::Rake
        } else {
            twins::Payoff::Chips
        },
        bunching: bunching.is_some(),
    };
    suits_written_out(&mut parsed, &ask, max_mem, args.get("load").and_then(Value::as_str))?;
    let parsed = parsed;
    if args.get("estimate_only").and_then(Value::as_bool).unwrap_or(false) {
        let e = theta_postflop::multiway::solver::estimate(&parsed.cfg, &parsed.ranges, &parsed.payoff)?;
        let cores = threads as f64;
        // Each exploitability check costs about two iterations.
        let iters = iterations as f64 * (1.0 + 2.0 / every as f64);
        let speedup = if e.work > 1e6 { (0.75 * cores).max(1.0) } else { 1.0 };
        // This machine's one-thread postflop speed against the M3 Pro the model was fitted on (`theta tune`, measured
        // on first use; 1 untuned), as the heads-up estimate (theta-study spots) does since 2026-12-18.
        let tuned = theta_preflop::tuning::speed("postflop_estimate_scale").map(|x| x.clamp(0.25, 4.0));
        let scale = tuned.unwrap_or(1.0);
        let mut out = json!({
            "action_nodes": e.action_nodes,
            "terminals": e.terminals,
            "nodes": e.action_nodes + e.terminals,
            "rivers": e.rivers,
            "bytes": e.bytes,
            "memory_mb": e.bytes as f64 / 1048576.0,
            "memory_mb_compressed": e.bytes_packed as f64 / 1048576.0,
            "memory_limit_mb": max_mem as f64 / 1048576.0,
            "fits_in_memory": e.bytes <= max_mem || (compress != Some(false) && e.bytes_packed <= max_mem),
            "compressed": compress.unwrap_or(e.bytes > max_mem && e.bytes_packed <= max_mem),
            "est_cpu_seconds_per_iteration": e.cpu_seconds_per_iteration * scale,
            "est_seconds": e.cpu_seconds_per_iteration * scale * iters / speedup,
            "est_model": "work units per iteration (terminal evaluations by evaluator kind, decisions, chance deals) x 2.9e-9 CPU s (M3 Pro, the 2026-12-16 kernels) x speed_scale (this machine's one-thread postflop speed against the M3 Pro's, theta tune; 1 untuned), / (0.75 x cores) above 1e6 units; error about +-25% on the standard spots, more on a loaded machine",
        });
        if let Some(x) = tuned {
            out["speed_scale"] = json!(x);
        }
        return Ok(out);
    }
    // The game as the arguments give it (setup, locks, a save): built once, and again only when the GPU fails during
    // the solve (`route::solve` then solves it from the start on the CPU).
    // The game, its timed unlocks and the save it was loaded from.
    type Built = (Game, Vec<(u32, String)>, Option<theta_postflop::multiway::save::Index>);
    let make = || -> Result<Built, String> {
        // A save is opened in the storage it was solved in where that fits (docs/reference/saves.md), else as the arguments say.
        let saved = match args.get("load").and_then(Value::as_str) {
            Some(path) if args.get("compress").is_none_or(|c| c.is_null() || c == "auto") => theta_postflop::multiway::save::Index::read_file(path)?.meta["compressed"].as_bool(),
            _ => None,
        };
        let new = |compress| Game::new_with(parsed.cfg.clone(), &parsed.ranges, &parsed.payoff, kind, max_mem, compress);
        let build = || match saved.map(|c| new(Some(c))) {
            Some(Ok(g)) => Ok(g),
            _ => new(compress),
        };
        let mut g = if low_memory && algorithm != Algorithm::Mccfr { theta_postflop::multiway::solver::build_without_sums(build)? } else { build()? };
        if g.packed && algorithm == Algorithm::Mccfr {
            return Err("MCCFR needs f32 storage: set \"compress\": false and a larger memory_limit_mb".into());
        }
        g.algorithm = algorithm;
        if low_memory {
            if algorithm == Algorithm::Mccfr {
                return Err("low_memory needs a full-width algorithm (not mccfr)".into());
            }
            g.set_last_iterate();
        }
        if let Some(b) = bunching {
            g.set_bunching(b.folded(), &|m| b.rho_mask(m))?;
        }
        let mut unlock_at: Vec<(u32, String)> = vec![];
        for l in locks(&args, &parsed.names)? {
            let a = theta_postflop::multiway::tree::find_mut(&mut g.root, &l.line, parsed.cfg.chip)?;
            let tokens = a.tokens(parsed.cfg.chip);
            let mut strategy = vec![vec![0f32; 1326]; tokens.len()];
            for (tok, w) in &l.strategy {
                let i = tokens.iter().position(|t| t == tok).ok_or(format!("line '{}' has no action '{tok}' ({})", l.line, tokens.join(" ")))?;
                strategy[i] = w.clone();
            }
            let mask = match &l.combos {
                Some(m) => m.iter().map(|&x| x > 0.0).collect::<Vec<bool>>(),
                None => (0..1326).map(|c| strategy.iter().any(|s| s[c] > 0.0)).collect(),
            };
            g.lock(&l.line, l.player, &strategy, &mask)?;
            if let Some(u) = l.until {
                unlock_at.push((u, l.line.clone()));
            }
        }
        // A save of this game (`save::save`): its regrets, strategy sums, locks and iteration count.
        let loaded = match args.get("load").and_then(Value::as_str) {
            Some(path) => Some(theta_postflop::multiway::save::install_file(&mut g, path)?),
            None => None,
        };
        Ok((g, unlock_at, loaded))
    };
    let run = || -> Result<Value, String> {
        let (mut g, unlock_at, loaded) = make()?;
        let build_s = t0.elapsed().as_secs_f64();
        let pot = parsed.cfg.pot as f64 / parsed.cfg.chip as f64;
        let log = std::cell::RefCell::new(vec![]);
        // The spike guard (theta-study spike_guard; on for the low-memory last iterate). Under a tournament model the
        // gains are not chips, so only its relative tests apply.
        let (spike_guard, spike_grace) = theta_study::spike_guard::args_of(&args);
        let mut guard = theta_study::spike_guard::config(low_memory, spike_guard, spike_grace)?;
        if !parsed.chip_ev {
            guard.detector.min_rise_pct = 0.0;
        }
        let plan = run::Plan {
            iterations,
            every,
            target_pct: target,
            stop_at_target: parsed.chip_ev,
            pot,
            mccfr_samples: num(&args, "mccfr_samples")?.unwrap_or(10000.0) as usize,
            unlock_at,
            guard,
        };
        let mut restart = || {
            log.borrow_mut().clear();
            make().map(|(g, _, _)| g)
        };
        let routed = route::solve(&mut g, &plan, device, &mut restart, &mut |c| {
            let mut entry = json!({"iteration": c.iteration, "seconds": t0.elapsed().as_secs_f64(), "max_gain": c.max_gain});
            if parsed.chip_ev {
                entry["max_gain_pct_pot"] = json!(c.max_gain_pct_pot);
            }
            entry["cpu_seconds"] = json!(theta_runtime::sysinfo::process_cpu_seconds());
            log.borrow_mut().push(entry);
        })?;
        let run::Outcome { ev, gain, guard, root_values } = routed.outcome;
        let mut save_error = None;
        let saved = match args.get("save").and_then(Value::as_str) {
            Some(path) => {
                let precision = save_precision(&args)?;
                let settings = settings_of(&args);
                let options = theta_postflop::multiway::save::Options { precision, ..Default::default() };
                let started = std::time::Instant::now();
                // A file that cannot be written after all (a full disk) must not take the solve's answer with it.
                match theta_postflop::multiway::save::save_file(&g, &settings, path, options) {
                    Ok(bytes) => json!({"file": path, "format": "theta", "kind": "multiway", "precision": precision.name(), "bytes": bytes,
                                        "ms": started.elapsed().as_millis() as u64}),
                    // Nothing solved in this call ("Save as" of an open spot): it was only to write the file.
                    Err(e) if loaded.as_ref().is_some_and(|i| i.iteration() as u64 == g.iterations as u64) => return Err(e),
                    Err(e) => {
                        save_error = Some(e);
                        Value::Null
                    }
                }
            }
            None => Value::Null,
        };
        let players: Vec<Value> = (0..g.ctx.n)
            .map(|p| {
                let mut o = json!({
                    "name": parsed.names[p],
                    "ev": ev[p],
                    "best_response_gain": gain[p],
                    "combos": g.ctx.init[p].iter().map(|&x| x as f64).sum::<f64>(),
                });
                if parsed.chip_ev {
                    o["best_response_gain_pct_pot"] = json!(100.0 * gain[p] / pot);
                }
                if args.get("hand_evs").and_then(Value::as_bool).unwrap_or(false) {
                    // The last check's root values (the game has not changed since): no extra walk.
                    let evs = match root_values.get(p) {
                        Some(v) => g.hand_evs_from(p, v),
                        None => g.hand_evs(p),
                    };
                    let m: Map<String, Value> = g.ctx.hands[p]
                        .iter()
                        .zip(evs)
                        .map(|(&c, e)| (combo_str(combo_cards(c as usize)), json!(e)))
                        .collect();
                    o["hand_evs"] = Value::Object(m);
                }
                o
            })
            .collect();
        // Strategies on the first street (until the first card is dealt), and any `lines` asked for.
        let mut paths: Vec<(String, bool)> = vec![];
        let mut path = vec![];
        walk(&g.root, parsed.cfg.chip, &mut path, &mut |path, _| {
            if !path.iter().any(|t| t.starts_with('/')) {
                paths.push((path.join("-"), path.len() < detail));
            }
        });
        let mut nodes = vec![];
        for (line, full) in &paths {
            nodes.push(report(&g, &parsed.names, line, *full)?);
        }
        let mut lines = vec![];
        if let Some(list) = args.get("lines").and_then(Value::as_array) {
            for l in list {
                let line = l.as_str().ok_or("lines: a list of action paths")?;
                lines.push(report(&g, &parsed.names, line, true)?);
            }
        }
        let mut out = json!({
            "players": players,
            "units": if parsed.chip_ev { "chips (net: final stack - stack at the flop; sum = pot - rake)" } else { "equity model value ($)" },
            "iterations": g.iterations,
            "seconds": t0.elapsed().as_secs_f64(),
            "build_seconds": build_s,
            "memory_mb": g.memory_bytes as f64 / 1048576.0,
            "compressed": g.packed,
            "action_nodes": g.action_nodes,
            "terminals": g.terminals,
            "evaluator": format!("{kind:?}").to_lowercase(),
            "algorithm": format!("{algorithm:?}").to_lowercase(),
            "cpu_seconds": theta_runtime::sysinfo::process_cpu_seconds(),
            "convergence": log.into_inner(),
            "nodes": nodes,
            "lines": lines,
        });
        let mut warnings = parsed.warnings.clone();
        if g.left_out_walks() > 0 {
            warnings.push(said_of("suits_apart", TWINS_APART.into()));
        }
        if !warnings.is_empty() {
            out["warnings"] = json!(warnings);
        }
        if !saved.is_null() {
            out["saved"] = saved;
        }
        if let (Some(e), Some(m)) = (save_error, out.as_object_mut()) {
            theta_runtime::unsaved::mark(m, &e, "", |w| json!(w));
        }
        if args.get("device").is_some_and(|d| !d.is_null()) {
            out["run"] = json!({"device": if routed.backend == "cpu" { "cpu" } else { "gpu" }, "device_note": routed.note});
            if routed.backend != "cpu" {
                out["run"]["gpu_kernel"] = json!(routed.backend);
            }
            if let Some(why) = &routed.gpu_failure {
                out["run"]["gpu_failure"] = json!({"device": device.name(), "error": why});
            }
        }
        if let Some(x) = theta_study::spike_guard::extension_json(&guard) {
            out["spike_guard"] = x;
        }
        if let Some(w) = &guard.warning {
            out["accuracy_warning"] = theta_study::spike_guard::warning_json(w);
        }
        if let Some(index) = loaded {
            out["loaded"] = json!({"file": args["load"], "iteration": index.iteration(), "precision": index.meta["precision"]});
        }
        Ok(out)
    };
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
    // A GPU failure injected by a test on this thread (theta-postflop `gpu_fault`, thread-local) goes with the solve
    // into the pool's thread, and what is left of it comes back.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    {
        use theta_postflop::gpu_fault::inject;
        let carried = inject(None);
        let (r, left) = pool.install(|| {
            inject(carried);
            let r = run();
            (r, inject(None))
        });
        inject(left);
        r
    }
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    pool.install(run)
}

/// The arguments a save keeps (what rebuilds the game): `save_settings` when the caller gives
/// them (theta-api keeps its own keys, e.g. bunching), else `args` without the file keys and the
/// `device` (another machine may open the file).
///
/// Arguments that are about one call on one machine, not about the game: not in a file, which may be opened on another person's computer
/// (docs/reference/saves.md), and not read from an older one.
pub(crate) const OF_THE_CALL: [&str; 14] = [
    "save", "save_precision", "save_settings", "load", "estimate_only", "device", "threads", "memory_limit_mb", "max_memory_mb", "progress", "cache", "cache_pin", "refresh", "handle",
];

/// `settings` without [`OF_THE_CALL`].
pub(crate) fn without_the_call(settings: &mut Value) {
    if let Some(m) = settings.as_object_mut() {
        OF_THE_CALL.iter().for_each(|k| drop(m.shift_remove(*k)));
    }
}

/// The FGS depth is kept as the number it was solved with.
pub fn settings_of(args: &Value) -> Value {
    let mut s = match args.get("save_settings").filter(|s| s.is_object()) {
        Some(s) => s.clone(),
        None => {
            let mut s = args.clone();
            without_the_call(&mut s);
            s
        }
    };
    theta_study::equity::name_fgs_depth(&mut s);
    theta_study::inputs::without_paths(&mut s);
    s
}

/// One decision: who acts, the actions, frequencies weighted by the acting player's reach (its range
/// at this node), each player's range size here, and with `full` the per-combo and per-class strategy.
pub fn report(g: &Game, names: &[String], line: &str, full: bool) -> Result<Value, String> {
    use theta_postflop::multiway::tree::Node;
    let chip = g.ctx.cfg.chip;
    let n = g.ctx.n;
    let mut reach: Vec<Vec<f64>> = g.ctx.init.iter().map(|v| v.iter().map(|&x| x as f64).collect()).collect();
    let mut node = &g.root;
    let mut board: Vec<String> = vec![];
    for tok in line.split('-').map(str::trim).filter(|t| !t.is_empty()) {
        node = match node {
            Node::Action(a) => {
                let i = a.actions.iter().position(|x| x.token(chip) == tok).ok_or_else(|| {
                    format!("no action '{tok}' in line '{line}' (actions: {})", a.tokens(chip).join(" "))
                })?;
                let nh = g.ctx.hands[a.player].len();
                let avg = a.average_strategy(nh);
                for h in 0..nh {
                    reach[a.player][h] *= avg[i * nh + h] as f64;
                }
                &a.children[i]
            }
            Node::Chance(c) => {
                let card = tok.trim_start_matches('/');
                let i = c.cards.iter().position(|&x| theta_postflop::cards::card_str(x) == card).ok_or_else(|| theta_postflop::multiway::tree::iso_error(c, card, line))?;
                for p in 0..n {
                    for &h in &g.ctx.card_hands[p][c.cards[i] as usize] {
                        reach[p][h as usize] = 0.0;
                    }
                }
                board.push(card.to_string());
                &c.children[i]
            }
            Node::Terminal(_) => return Err(format!("line '{line}' goes past the end of the hand")),
        };
    }
    // Each player's EV at this node (average strategies from here on).
    let mut board_mask = g.ctx.board_mask;
    for c in &board {
        board_mask |= 1u64 << theta_postflop::cards::parse_card(c).unwrap_or(0);
    }
    let reach32: Vec<Vec<f32>> = reach.iter().map(|v| v.iter().map(|&x| x as f32).collect()).collect();
    // Costs a traversal of the subtree per player: only for full reports.
    let evs: Vec<(Vec<f64>, f64)> = if full && reach.iter().all(|r| r.iter().any(|&x| x > 0.0)) {
        (0..n).map(|q| g.node_ev(node, &reach32, board_mask, q)).collect()
    } else {
        vec![(vec![], 0.0); n]
    };
    let a = match node {
        Node::Action(a) => a,
        Node::Chance(c) => {
            return Ok(json!({"path": line, "chance": true, "cards": c.cards.iter().map(|&x| theta_postflop::cards::card_str(x)).collect::<Vec<_>>()}))
        }
        Node::Terminal(_) => return Ok(json!({"path": line, "terminal": true})),
    };
    let p = a.player;
    let nh = g.ctx.hands[p].len();
    let na = a.actions.len();
    let avg = a.average_strategy(nh);
    let w: f64 = reach[p].iter().sum();
    let freq: Vec<f64> = (0..na)
        .map(|i| if w > 0.0 { (0..nh).map(|h| avg[i * nh + h] as f64 * reach[p][h]).sum::<f64>() / w } else { 0.0 })
        .collect();
    let mut o = json!({
        "path": line,
        "player": names[p],
        "pot": fmt_units(a.pot, chip),
        "actions": a.tokens(chip),
        "frequencies": freq,
        "range_combos": (0..n).map(|q| (reach[q].iter().sum::<f64>() * 1e3).round() / 1e3).collect::<Vec<_>>(),
    });
    if full {
        o["ev"] = json!(evs.iter().map(|e| (e.1 * 1e4).round() / 1e4).collect::<Vec<_>>());
    }
    if !board.is_empty() {
        o["cards_dealt"] = json!(board);
    }
    if full {
        let m: Map<String, Value> = (0..nh)
            .filter(|&h| reach[p][h] > 0.0)
            .map(|h| {
                let c = g.ctx.hands[p][h] as usize;
                (combo_str(combo_cards(c)), json!((0..na).map(|i| (avg[i * nh + h] * 1e4).round() / 1e4).collect::<Vec<_>>()))
            })
            .collect();
        o["strategy"] = Value::Object(m);
        let hev = &evs[p].0;
        if !hev.is_empty() {
            let m: Map<String, Value> = (0..nh)
                .filter(|&h| reach[p][h] > 0.0)
                .map(|h| (combo_str(combo_cards(g.ctx.hands[p][h] as usize)), json!((hev[h] * 1e4).round() / 1e4)))
                .collect();
            o["hand_ev"] = Value::Object(m);
        }
        let mut grid_ev = vec![0f64; 169];
        let mut grid = vec![(0f64, vec![0f64; na]); 169];
        for h in 0..nh {
            let c = g.ctx.hands[p][h] as usize;
            let gi = theta_postflop::range::grid_index(combo_cards(c));
            let r = reach[p][h];
            grid[gi].0 += r;
            if !hev.is_empty() {
                grid_ev[gi] += r * hev[h];
            }
            for i in 0..na {
                grid[gi].1[i] += r * avg[i * nh + h] as f64;
            }
        }
        let classes: Map<String, Value> = grid
            .iter()
            .enumerate()
            .filter(|(_, (w, _))| *w > 0.0)
            .map(|(gi, (w, f))| {
                (
                    theta_postflop::range::grid_class_name(gi / 13, gi % 13),
                    json!({"combos": (w * 1e3).round() / 1e3, "strategy": f.iter().map(|x| (x / w * 1e4).round() / 1e4).collect::<Vec<_>>(),
                           "ev": (grid_ev[gi] / w * 1e4).round() / 1e4}),
                )
            })
            .collect();
        o["classes"] = Value::Object(classes);
    }
    Ok(o)
}


/// JSON Schema of `solve`'s arguments (for MCP / HTTP tool definitions). docs/reference/multiway.md has the prose.
pub fn schema() -> Value {
    let menu = json!({
        "type": "object",
        "properties": {
            "bet": {"type": "array", "items": {"type": "number"}, "description": "bet sizes, % of the pot"},
            "raise": {"type": "array", "items": {"type": "number"}, "description": "raise sizes, % of the pot after calling"},
            "allin": {"type": "boolean", "description": "always offer an all-in"}
        }
    });
    let bets = json!({
        "description": "one menu for every street, or {flop, turn, river}",
        "oneOf": [menu.clone(), {"type": "object", "properties": {"flop": menu.clone(), "turn": menu.clone(), "river": menu.clone()}}]
    });
    let range = json!({"description": "range text (AA,KK:0.5,AhKh, HRC or Pio syntax) or 1326 weights",
                       "oneOf": [{"type": "string"}, {"type": "array", "items": {"type": "number"}, "minItems": 1326, "maxItems": 1326}]});
    json!({
        "type": "object",
        "required": ["board", "pot", "players"],
        "properties": {
            "board": {"type": "string", "description": "3, 4 or 5 cards, e.g. \"Ks8d4c\""},
            "pot": {"type": "number", "description": "chips in the pot at the start (contested by every player)"},
            "players": {
                "type": "array", "minItems": 2, "maxItems": 4,
                "description": "postflop action order: the first acts first",
                "items": {
                    "type": "object", "required": ["stack", "range"],
                    "properties": {
                        "name": {"type": "string"},
                        "stack": {"type": "number", "description": "chips behind"},
                        "range": {"type": "string", "description": "range text or 1326 weights (space/comma separated)"},
                        "bets": bets.clone(),
                        "invested": {"type": "number", "description": "chips put in preflop (bust-out accounting)"},
                        "seat": {"type": "integer", "description": "seat at the table, with table_stacks"},
                        "sit_out": {"type": "boolean"}
                    }
                }
            },
            "bets": bets,
            "cap": {"type": "integer", "default": 4},
            "allin_threshold": {"type": "number", "default": 0},
            "round_to": {"type": "number", "default": 1, "description": "bet totals rounded to this many chips"},
            "caps": {"type": "object", "properties": {
                "max_bet": {"type": "number"}, "max_bet_total": {"type": "number"},
                "max_raises_per_street": {"type": "integer"}, "bet_increment": {"type": "number"}, "min_bet": {"type": "number"}}},
            "rake": {"type": "object", "properties": {"fraction": {"type": "number"}, "cap": {"type": "number"}}},
            "equity": {"type": "object", "description": "as the nash operation: {model: chip_ev | icm | mtt_icm | satellite | fgs, payouts, bounty, other_stacks, seats, seat_value, depth, ...}"},
            "others": {"type": "array", "items": {"type": "number"}, "description": "stacks of the seats not in the hand"},
            "table_stacks": {"type": "array", "items": {"type": "number"}, "description": "every seat's chips behind in preflop order, the big blind last, with seat on each player (needed by fgs)"},
            "blinds": {"type": "object", "description": "of the next hands (fgs)", "properties": {"big_blind": {"type": "number"}, "small_blind": {"type": "number"}, "ante": {"type": "number"},
                "ante_type": {"enum": ["regular", "bb_ante_first", "bb_blind_first"], "description": "who posts the ante, as in nash; left out: every player"}}},
            "moving_button": {"type": "boolean", "description": "how the blinds move after a bust-out (fgs), as in nash; left out: the dead button rule"},
            "locks": {"type": "array", "items": {"type": "object", "required": ["player", "strategy"], "properties": {
                "line": {"type": "string"}, "player": {"description": "name or index"},
                "strategy": {"type": "object", "additionalProperties": range.clone(), "description": "action token -> range"},
                "combos": range, "until_iteration": {"type": "integer"}}}},
            "iterations": {"type": "integer", "default": 1000},
            "target_exploitability": {"type": "number", "default": 0.3, "description": "stop when every player's gain is below this % of the pot (chip EV)"},
            "check_every": {"type": "integer", "default": 25},
            "algorithm": {"enum": Algorithm::NAMES, "default": "dcfr", "description": "dcfr is the default and the best measured (results/multiway_2026-12-14.md, results/experiments_2026-12-14.md); dcfr+, sapcfr+, apcfr+, apdcfr+ (E2) are opt-in variants"},
            "device": {"type": "string", "enum": ["cpu", "gpu", "gpu_only", "auto"], "description": "where the solve iterates (absent: the CPU). gpu: the Apple GPU (a theta built with --features gpu, macOS) or an NVIDIA one (--features gpu-cubecl-cuda), for 3 players under any equity model (chip EV, ICM, bounties, FGS) with the fast evaluator, dcfr-family algorithms, any storage and bunching, nodelocks and timed unlocks included; mccfr, other player counts and builds without the kernel solve on the CPU with the reason in run.device_note. gpu_only: an error instead of that fallback. auto: the GPU for chip-EV tree sizes it measured faster on (tournament payoffs and nodelocked games stay on the CPU). The answer's run.device says where it ran"},
            "low_memory": {"type": "boolean", "default": false, "description": "keep no strategy sums (about half the solver state): the answer is the last iterate, the regret match of the regrets (experiment E3, results/experiments_2026-12-14.md): DCFR's last iterate needs about 1.25x its iterations to 0.3 % pot on the 3-way river; never allocated"},
            "spike_guard": {"type": "boolean", "description": "on by default with low_memory: when 'iterations' arrives while the largest gain spikes (the last iterate), go on for spike_grace x iterations more (checks twice as often) until a check is back near the recent best or at the target; if the grace runs out, stop anyway with accuracy_warning. true: on for any algorithm; false: off"},
            "spike_grace": {"type": "number", "default": 0.25, "description": "with the spike guard: extra iterations as a share of 'iterations' (0: detect and flag only)"},
            "mccfr_samples": {"type": "integer", "default": 10000},
            "evaluator": {"enum": ["fast", "general", "brute"], "default": "fast"},
            "memory_limit_mb": {"type": "number", "description": "default: THETA_MEMORY_MB, else the memory available"},
            "estimate_only": {"type": "boolean", "default": false},
            "compress": {"description": "16-bit regrets and strategy sums: true (default), false or \"auto\" (only when f32 does not fit; the default with mccfr)"},
            "threads": {"type": "integer", "description": "0 or absent: THETA_THREADS, else every core"},
            "detail_depth": {"type": "integer", "default": 1},
            "lines": {"type": "array", "items": {"type": "string"}},
            "isomorphism": {"type": "boolean", "default": true, "description": "solve suit-isomorphic cards once (off with locks or mccfr, and with an evaluator other than fast where the whole tree fits in memory: not tested with it, and warnings says so)"},
            "hand_evs": {"type": "boolean", "default": false},
            "save": {"type": "string", "description": "after solving, write theta's native save (.theta, kind multiway) to this file: these arguments, every regret and strategy sum, locks"},
            "save_precision": {"enum": ["f32", "strategy16"], "default": "f32", "description": "f32: exact, can be solved further; strategy16: average strategies in 16 bits, for viewing"},
            "save_settings": {"type": "object", "description": "the arguments stored in the save (default: these arguments without the file keys)"},
            "load": {"type": "string", "description": "a multiway .theta saved from these same arguments: its numbers are installed after building, then iterations continue up to 'iterations' (total)"}
        }
    })
}
