//! A call with 3+ players read into the full list of its inputs ([`super::inputs`]): the only place here that knows a default.

use super::amounts::{parts_of_steps, whole};
use super::*;
use theta_study::spots::blinds::{self, Blinds};

/// The amounts of chips of a call that the engine keeps in whole units, by name.
pub(super) fn amounts(args: &Value) -> Result<Vec<(String, f64)>, String> {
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
    // Chips are counted as finely as the blinds need where the next hands are played, and only there.
    if equity["model"] == "fgs" {
        let blinds = Blinds::of(args)?;
        out.extend([("big_blind".into(), blinds.big), ("small_blind".into(), blinds.small)]);
        out.extend(num(args, "ante")?.map(|x| ("ante".into(), x)));
    }
    Ok(out)
}

pub(super) fn num(v: &Value, key: &str) -> Result<Option<f64>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x.as_f64().map(Some).ok_or(format!("'{key}' must be a number")),
    }
}

pub(super) fn nums(v: &Value, key: &str) -> Result<Vec<f64>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => a.iter().map(|x| x.as_f64().ok_or(format!("'{key}' must hold numbers"))).collect(),
        Some(x) => x.as_f64().map(|x| vec![x]).ok_or(format!("'{key}' must be a list of numbers")),
    }
}

pub(super) fn menu(v: &Value) -> Result<StreetMenu, String> {
    Ok(StreetMenu {
        bet: nums(v, "bet")?,
        raise: nums(v, "raise")?,
        allin: v.get("allin").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// `{"bet":[..],"raise":[..],"allin":b}` for every street, or `{"flop":{..},"turn":{..},"river":{..}}`.
pub(super) fn menus(v: Option<&Value>, default: &[StreetMenu; 3]) -> Result<[StreetMenu; 3], String> {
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

pub(super) fn bounty(v: Option<&Value>) -> Result<Option<Bounty>, String> {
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
pub(super) fn equity_model(v: Option<&Value>, players: usize, grain: Grain) -> Result<(EquityModel, Option<(f64, f64)>), String> {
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
                return Err("a satellite with a target stack (milestone) is not supported with 3 or more players after the flop: solve it with two players, or leave milestone out".into());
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

/// Player `i`'s range: text, or a GTO Wizard range as postflop_solve takes it.
pub(super) fn range_of(p: &Value, i: usize) -> Result<Vec<f32>, String> {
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

/// A call with everything it leaves out filled in: the only place that asks a default. Second: amounts that no grain holds.
pub(super) fn filled_in(args: &Value, folds: Option<&Value>) -> Result<(inputs::Inputs, Vec<Value>), String> {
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
    theta_study::spots::resolved::countable(given.iter().map(|x| x.1.abs()), grain)?;
    let parts = parts_of_steps(args, &given, grain)?;
    let count = grain.per_chip() * parts;
    let unheld: Vec<_> = given.into_iter().filter(|(_, x)| parts == 1 || !whole(x * count as f64)).collect();
    let mut warnings = theta_study::equity::rounding_warnings(&unheld, grain);
    let units = |chips: f64| if parts == 1 { grain.units(chips) } else { (chips * count as f64).round() as i64 };
    let n = players.len();
    if !(2..=4).contains(&n) {
        return Err("2 to 4 players".into());
    }
    let default_menus = menus(args.get("bets"), &Default::default())?;
    let mut stacks = vec![];
    let mut ranges = vec![];
    let mut player_menus = vec![];
    let mut sit_out = vec![];
    let mut invested = vec![];
    let mut seats = vec![];
    for (i, p) in players.iter().enumerate() {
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
        chip: count,
        sit_out,
        iso_swaps: [false; 6],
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
    if args.get("blinds").is_some_and(|b| !b.is_null()) {
        return Err(theta_runtime::fault::said::blinds("blinds").text("blinds: small_blind, big_blind, ante and ante_type are given by themselves, beside pot"));
    }
    let blinds = Blinds::of(args)?;
    let given = num(args, "ante")?;
    let ante = units(given.unwrap_or(0.0));
    if ante < 0 {
        return Err(theta_runtime::fault::said::blinds("ante").text("the ante can't be negative"));
    }
    let next_hands = matches!(model, EquityModel::Fgs { .. });
    if next_hands && !blinds.named {
        warnings.push(json!({"code": "blinds_not_given", "message": blinds::not_named()}));
    }
    if next_hands && given.is_none() {
        warnings.push(json!({"code": "ante_not_given", "message": blinds::NO_ANTE}));
    }
    // How the next hands go on from the seating (FGS): who posts the ante, and the button rule after a bust-out. A dead
    // small blind in this hand changes nothing afterwards: the next blinds follow from this hand's big blind.
    let mut setup = HandSetup::new(start, blinds.units(blinds.big, grain, next_hands)?, blinds.units(blinds.small, grain, next_hands)?, ante).with_compat(theta_preflop::compat::mode()).with_grain(grain);
    if let Some(kind) = args.get("ante_type").filter(|k| !k.is_null()) {
        let kind: theta_study::equity::AnteKind = serde_json::from_value(kind.clone()).map_err(|e| format!("ante_type: {e}"))?;
        setup.ante_type = kind.into();
    }
    setup.moving_button = match args.get("moving_button").filter(|b| !b.is_null()) {
        Some(b) => b.as_bool().ok_or("'moving_button' is true or false")?,
        None => false,
    };
    model.check_stacks(&setup, &|at| match seat.iter().position(|&s| s == at) {
        Some(p) => (players[p].get("name").and_then(Value::as_str).map_or(format!("Player {}", p + 1), str::to_string), format!("players.{p}.stack")),
        None if table_stacks.is_empty() => (format!("Player {} of the others at the table", at - n + 1), "others".into()),
        None => (format!("Seat {}", at + 1), "table.table_stacks".into()),
    })?;
    let folds = folds.filter(|f| !f.is_null()).map(|f| theta_study::spots::resolved::Folds::of(f, true)).transpose()?;
    let read = inputs::Read { cfg, ranges, setup, model, seats: seat, behind, blinds, rake, folds };
    Ok((inputs::Inputs::of(read)?, warnings))
}
