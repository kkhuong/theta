//! A call with 3+ players read into the full list of its inputs ([`super::inputs`]): the only place here that knows a default.

use super::amounts::{parts_of_steps, whole};
use super::typed::{Call, Player};
use super::*;
use theta_preflop::positions::{Position, Table};
use theta_study::equity::EquityArgs;
use theta_study::spots::{bets, blinds, caps};
use theta_study::spots::bunching::Seats;
use theta_study::spots::resolved::PutIn;

/// The amounts of chips of a call that the engine keeps in whole units, by name.
pub(super) fn amounts(call: &Call, equity: &EquityArgs) -> Result<Vec<(String, f64)>, String> {
    let mut out = Vec::new();
    let mut add = |name: &str, v: Option<f64>| out.extend(v.map(|x| (name.to_string(), x)));
    add("pot", Some(call.pot));
    add("round_to", call.round_to);
    for (k, list) in [("others", call.others()?), ("table_stacks", call.table_stacks()?)] {
        for (i, x) in list.into_iter().enumerate() {
            add(&format!("{k}[{i}]"), Some(x));
        }
    }
    for (i, p) in call.players.iter().enumerate() {
        add(&format!("players[{i}].stack"), Some(p.stack));
        add(&format!("players[{i}].invested"), p.invested);
    }
    for (i, x) in call.folded_invested.iter().flatten().enumerate() {
        add(&format!("folded_invested[{i}]"), Some(*x));
    }
    if let Some(c) = &call.caps {
        for (k, v) in [("max_bet", c.max_bet), ("max_bet_total", c.max_bet_total), ("bet_increment", c.bet_increment), ("min_bet", c.smallest_bet())] {
            add(&format!("caps.{k}"), v);
        }
    }
    // A rake cap of a million chips is no cap: it does not say how finely the hand is counted.
    add("rake.cap", call.rake.as_ref().and_then(|r| r.cap).filter(|x| *x < 1e6));
    for (name, x) in equity.amounts() {
        add(&name, Some(x).filter(|x| name != "rake.cap" || *x < 1e6));
    }
    // Chips are counted as finely as the blinds need where the next hands are played, and only there.
    if equity.plays_next_hands() {
        let blinds = call.blinds()?;
        out.extend([("big_blind".into(), blinds.big), ("small_blind".into(), blinds.small)]);
        out.extend(blinds.ante.map(|x| ("ante".into(), x)));
    }
    Ok(out)
}

/// The `equity` of a call at a table of `players` counted in `grain`, by the reader of `nash` and of two players, plus the postflop rake.
pub(super) fn equity_model(equity: EquityArgs, players: usize, grain: Grain) -> Result<(EquityModel, Option<(f64, f64)>), String> {
    Ok(match equity {
        // (The flop is dealt, so every `type` of rake takes from every pot.)
        EquityArgs::ChipEv { rake } => (EquityModel::ChipEv { rake: None }, rake.map(|r| (r.fraction, r.cap))),
        EquityArgs::Continuation { .. } => return Err(super::typed::no_model("continuation")),
        EquityArgs::Satellite { milestone: Some(_), .. } => {
            return Err("a satellite with a target stack (milestone) is not supported with 3 or more players after the flop: solve it with two players, or leave milestone out".into());
        }
        // Nobody at other tables: ICM of this one.
        EquityArgs::Satellite { seats, seat_value, extra, other_stacks, bounty, other_bounty, milestone: None } => {
            let other_stacks = other_stacks.filter(|s| !s.is_empty());
            (EquityArgs::Satellite { seats, seat_value, extra, other_stacks, bounty, other_bounty, milestone: None }.into_model(players, grain)?, None)
        }
        other => (other.into_model(players, grain)?, None),
    })
}

/// Player `i`'s range: text, or a GTO Wizard range as postflop_solve takes it.
pub(super) fn range_of(p: &Player, i: usize) -> Result<Vec<f32>, String> {
    match &p.range {
        Value::String(t) => {
            let refused = |e: String| {
                let part = theta_preflop::range_warn::unread(t);
                theta_runtime::fault::said::range_text(&name_of(p, i), &format!("players.{i}.range"), part.as_deref().unwrap_or(t)).text(format!("players[{i}].range: {e}"))
            };
            Ok(Range::parse(t).map_err(refused)?.0)
        }
        Value::Object(v) if v.len() == 1 && v.contains_key("gtow") => {
            let src: theta_study::gtow::Source = theta_runtime::objects::held(&v["gtow"]).map_err(|e| format!("range: gtow: {e}"))?;
            Ok(theta_study::gtow::weights(&src)?.into_iter().map(|w| w as f32).collect())
        }
        _ => Err("each player needs 'range' (text, or {\"gtow\": {..}})".into()),
    }
}

/// How finely the chips of a call with these amounts are counted: as it says, or as a new hand's.
pub(super) fn counted(call: &Call, given: &[(String, f64)]) -> Result<Grain, String> {
    let new = || Ok(theta_study::equity::grain_of(given, call.blinds()?.big_if_named()));
    call.parts_of_a_chip.map_or_else(new, Ok)
}

/// A call with everything it leaves out filled in: the only place that asks a default. Second: amounts that no grain holds.
pub(super) fn filled_in(call: &Call, folds: Option<&Value>, places: Option<&Seats>) -> Result<(inputs::Inputs, Vec<Warning>), String> {
    let board = parse_board(&call.board)
        .map_err(|e| theta_runtime::fault::said::board("The board cannot be read, or has a card twice.").text(e))?;
    let equity = call.equity()?;
    let pot = call.pot;
    let players = &call.players;
    let given = amounts(call, &equity)?;
    let grain = counted(call, &given)?;
    for (name, x) in &given {
        if *x > 0.0 && grain.units(*x) == 0 {
            return Err(format!("{name}: {x} is less than {} of a chip, the smallest amount this hand can hold", grain.smallest()));
        }
    }
    theta_study::spots::resolved::countable(given.iter().map(|x| x.1.abs()), grain)?;
    let next_hands = equity.plays_next_hands();
    let tournament = !matches!(equity, EquityArgs::ChipEv { .. });
    let steps = [call.round_to, call.caps.as_ref().and_then(|c| c.bet_increment)];
    let parts = if tournament { 1 } else { parts_of_steps(steps, &given, grain) };
    let count = grain.per_chip() * parts;
    // (Of a smallest bet that is the big blind nothing is said: nobody typed it.)
    let big = call.blinds()?.big;
    let unheld: Vec<_> = given.into_iter().filter(|(name, x)| (parts == 1 || !whole(x * count as f64)) && !(name == "caps.min_bet" && *x == big)).collect();
    let mut warnings = theta_study::equity::rounding_warnings(&unheld, grain);
    let units = |chips: f64| if parts == 1 { grain.units(chips) } else { (chips * count as f64).round() as i64 };
    let n = players.len();
    let most = theta_postflop::multiway::tree::MAX_PLAYERS;
    if !(2..=most).contains(&n) {
        return Err(format!("2 to {most} players"));
    }
    let mut stacks = vec![];
    let mut ranges = vec![];
    let mut sit_out = vec![];
    let mut invested = vec![];
    let mut seats = vec![];
    // What each put into the pot counts where a hand's end is worth more than its chips, and where a player is all-in already: who can win which part of it. Not said: equal shares, as with two players (`spots::icm`).
    let all_in = players.iter().any(|p| p.stack == 0.0);
    let counts = tournament || all_in;
    let of_folded = call.folded_invested.as_deref().unwrap_or(&[]);
    if all_in && !of_folded.is_empty() && players.iter().all(|p| p.invested.is_none()) {
        return Err("folded_invested without invested: say what each player in the pot put in too".into());
    }
    let share = match call.players.iter().filter(|p| p.invested.is_some()).count() {
        0 if counts && pot > 0.0 => {
            let decides = if all_in { ". It decides who can win which pot: a player with a stack of 0 wins no side pot of the others, and with equal shares there is none" } else { "" };
            warnings.push(Warning { code: "invested_not_given", message: format!("invested is not given: each of the {n} players is taken to have put in an equal share of the pot, {} chips{decides}", pot / n as f64) });
            Some(pot / n as f64)
        }
        given if counts && given > 0 && given < n => {
            return Err("invested is given for some players and not for others: say what each put into the pot (0: nothing), or leave it out for equal shares".into());
        }
        _ => None,
    };
    for (i, p) in call.players.iter().enumerate() {
        stacks.push(units(p.stack));
        ranges.push(range_of(&players[i], i)?);
        sit_out.push(p.sit_out.unwrap_or(false));
        invested.push(match share {
            Some(x) => units(p.stack + x) - units(p.stack),
            None => units(p.invested.unwrap_or(0.0)),
        });
        seats.push(p.seat);
    }
    let caps_v = call.caps.clone().unwrap_or_default();
    let limits = Caps {
        max_bet: caps_v.max_bet.map(units),
        max_bet_total: caps_v.max_bet_total.map(units),
        max_raises: caps_v.max_raises_per_street,
        bet_increment: caps_v.bet_increment.map(units),
        min_bet: caps_v.smallest_bet().map(units),
    };
    let menus = call.menus()?;
    // (The most that can be called: what the second deepest player has.)
    let mut deepest: Vec<f64> = players.iter().map(|p| p.stack).collect();
    deepest.sort_by(|a, b| b.total_cmp(a));
    let round_to = call.round_to.unwrap_or_else(|| bets::chip_step(&menus, board.len() - 3, pot, deepest[1]));
    let cfg = TreeConfig {
        board,
        pot: units(pot),
        stacks: stacks.clone(),
        menus,
        cap: caps::wagers_a_street(call.cap, call.caps.as_ref()),
        allin_threshold: call.allin_threshold.unwrap_or(0.0),
        allin_commit: caps::allin_commit(call.allin_commit.as_ref())?.unwrap_or_default(),
        caps: limits,
        round_to: units(round_to).max(1),
        chip: count,
        sit_out,
        iso_swaps: [false; 6],
    };
    if let Some(said) = theta_study::spots::min_bet::lifted(caps_v.smallest_bet(), call.blinds()?).filter(|_| theta_postflop::multiway::tree::smallest_bet_matters(&cfg)) {
        warnings.push(Warning { code: "smallest_bet", message: said });
    }
    // Table: the players in the hand, then the other seats (`others`: chips), unless seats are given.
    let others = call.others()?;
    let table_stacks = call.table_stacks()?;
    if !table_stacks.is_empty() && !others.is_empty() {
        return Err("give either table_stacks or others, not both".into());
    }
    if table_stacks.is_empty() && seats.iter().any(Option::is_some) {
        return Err("a player's seat is a place in table_stacks (every player's stack in preflop order, the big blind last): give it too".into());
    }
    let table = places.map_or(Table::default(), Seats::table);
    let named: Vec<Option<Position>> = players.iter().map(|p| table.named(p.name.as_deref()?)).collect();
    let table = match seats.iter().copied().collect::<Option<Vec<usize>>>() {
        Some(at) if !table_stacks.is_empty() => Table::of_places(places.and_then(|s| s.dead_sb), table_stacks.len(), &at, &named),
        _ => table,
    };
    let (behind, seat): (Vec<i64>, Vec<usize>) = if !table_stacks.is_empty() {
        let seat: Vec<usize> = seats.iter().map(|s| s.ok_or("with 'table_stacks', each player needs 'seat'")).collect::<Result<_, _>>()?;
        if let Some(s) = seat.iter().find(|s| **s >= table_stacks.len()) {
            return Err(format!("table: no seat {s} in table_stacks: {} players, seats 0 to {}", table_stacks.len(), table_stacks.len() - 1));
        }
        let mut behind: Vec<i64> = table_stacks.iter().map(|&x| units(x)).collect();
        // Two players in one seat would share its stack and its winnings.
        if let Some(s) = (1..n).find(|&p| seat[..p].contains(&seat[p])).map(|p| seat[p]) {
            return Err(format!("seat {s} is given to two players: each player needs a seat of its own"));
        }
        theta_study::spots::icm::in_order(&seat, table_stacks.len(), table.dead_sb, "players are in the order they act")?;
        for (p, &s) in seat.iter().enumerate() {
            if (table_stacks[s] - call.players[p].stack).abs() > 1e-6 {
                return Err(theta_runtime::fault::said::seat_stacks().text(format!(
                    "{} has {} behind as stack and {} in table_stacks (seat {s}): the chips behind as the spot starts in both", name_of(&players[p], p), call.players[p].stack, table_stacks[s]
                )));
            }
            behind[s] = stacks[p];
        }
        (behind, seat)
    } else {
        // FGS plays the next hands from this seating (the button moves; the last seat is the big blind). Players in
        // action order then `others` is no seating: it put the first to act on the button of a 3-handed table.
        if next_hands {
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
    let raised = equity.raised_ante();
    let (model, eq_rake) = equity_model(equity, start.len(), grain)?;
    let prizes = !matches!(model, EquityModel::ChipEv { .. });
    let typed = call.rake.as_ref().map(|r| (r.fraction, Some(r.cap.unwrap_or(f64::INFINITY))));
    let rake = theta_study::spots::resolved::rake_of(typed, eq_rake.map(|(fraction, cap)| (fraction, Some(cap))), prizes)?
        .map(|(fraction, cap)| RakeRule { fraction, cap: cap.filter(|c| c.is_finite()).map_or(i64::MAX / 4, units) });
    let blinds = call.blinds()?;
    if next_hands && !blinds.named {
        warnings.push(Warning { code: "blinds_not_given", message: blinds::not_named() });
    }
    if next_hands {
        blinds.for_next_hands(raised)?;
    }
    // How the next hands go on from the seating (FGS): who posts the ante, and the button rule after a bust-out. A dead
    // small blind in this hand changes nothing afterwards: the next blinds follow from this hand's big blind.
    let mut setup = HandSetup::new(start, blinds.units(blinds.big, grain, next_hands)?, blinds.units(blinds.small, grain, next_hands)?, blinds.units(blinds.ante.unwrap_or(0.0), grain, next_hands)?).with_grain(grain);
    // (Who pays the ante is the list's to say, by `blinds`: the hand that is valued is made from it.)
    setup.moving_button = call.moving_button.unwrap_or(false);
    model.check_stacks(&setup, &|at| match seat.iter().position(|&s| s == at) {
        Some(p) => (players[p].name.clone().unwrap_or(format!("Player {}", p + 1)), format!("players.{p}.stack")),
        None if table_stacks.is_empty() => (format!("Player {} of the others at the table", at - n + 1), "others".into()),
        None => (format!("Seat {}", at + 1), "table.table_stacks".into()),
    })?;
    let folds = folds.filter(|f| !f.is_null()).map(|f| theta_study::spots::resolved::Folds::of(f, true)).transpose()?;
    // (Equal shares are one pot, whoever paid the ante.)
    let put_in = match share {
        Some(x) => PutIn { by_player: vec![x; n], folded: vec![] },
        None if all_in => {
            let seated = if table_stacks.is_empty() {
                places.and_then(|s| put_in::Table::named(s, &stacks))
            } else {
                Some(put_in::Table { behind: behind.clone(), seat: seat.clone(), dead_sb: table.dead_sb, whole: true })
            };
            let others = call.folded_invested.iter().flatten().map(|&x| units(x)).collect();
            let said = put_in::Said { invested, all_in: stacks.iter().map(|&s| s == 0).collect(), others, pot: units(pot), table: seated, blinds };
            let chips = |u: i64| u as f64 / count as f64;
            let (live, folded, told) = put_in::read(said, &units, &chips, &|p| name_of(&players[p], p))?;
            warnings.extend(told);
            let list = |l: Vec<i64>| l.into_iter().map(chips).collect();
            PutIn { by_player: list(live), folded: list(folded) }
        }
        None => PutIn { by_player: vec![], folded: vec![] },
    };
    // (Of a table, or of the players' names.)
    let by_seat: Option<Vec<Position>> = if table_stacks.is_empty() {
        named.into_iter().collect()
    } else {
        seat.iter().map(|&s| Position::at(s, table_stacks.len(), table.dead_sb)).collect()
    };
    let seats_named = by_seat.map(|seats| seats.into_iter().map(|p| p.name().to_string()).collect());
    let dealt_in = table.dealt_in;
    let read = inputs::Read { cfg, invested: put_in, ranges, setup, model, seats: seat, behind, blinds, rake, folds, names: seats_named, dealt_in };
    Ok((inputs::of(read, call)?, warnings))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Three players on the river, with `more` over it.
    pub fn call(more: Value) -> Value {
        let mut v = json!({"board": "Kh9h5d2d3c", "pot": 12, "ante": 0, "bets": {"bet": [50, "a"], "raise": []}, "cap": 1, "bunching": "none",
            "players": [{"stack": 20, "range": "QQ"}, {"stack": 35, "range": "JJ"}, {"stack": 60, "range": "TT"}]});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    }

    pub fn typed(more: Value) -> Call {
        Call::read(&call(more)).unwrap()
    }

    fn player(range: Value) -> Player {
        serde_json::from_value(json!({"stack": 1, "range": range})).unwrap()
    }

    /// The list of a call, and what the call is told.
    fn list(more: Value) -> (Value, Vec<Warning>) {
        let (list, warnings) = filled_in(&typed(more.clone()), None, None).unwrap_or_else(|e| panic!("{more}: {e}"));
        (json!(list), warnings)
    }

    /// Every amount says how finely the hand is counted; but a rake's cap of a million chips and more, which is no cap.
    #[test]
    fn every_amount_is_looked_at() {
        let finer = |more: Value| {
            let c = typed(more);
            let looked_at = amounts(&c, &c.equity().unwrap()).unwrap();
            theta_study::equity::grain_of(&looked_at, None) != Grain::ONE
        };
        let capped = |cap: f64| json!({"fraction": 0.05, "cap": cap});
        let raised = |big: f64| json!({"equity": {"model": "fgs", "payouts": [5, 3], "next_level": {"at_depth": 1, "big_blind": big, "small_blind": 1, "ante": 1}}});
        for more in [json!({}), json!({"rake": capped(2.0)}), json!({"rake": capped(2e6 + 0.125)}), json!({"equity": {"model": "chip_ev", "rake": capped(2e6 + 0.125)}}), raised(2e6)] {
            assert!(!finer(more.clone()), "{more}");
        }
        for more in [json!({"pot": 12.125}), json!({"round_to": 0.125}), json!({"others": [5.125]}), json!({"table_stacks": [5.125]}), json!({"caps": {"min_bet": 1.125}}), json!({"players": [{"stack": 9.125, "range": "QQ"}]}),
            json!({"rake": capped(2.125)}), json!({"equity": {"model": "chip_ev", "rake": capped(2.125)}}), raised(2e6 + 0.125)] {
            assert!(finer(more.clone()), "{more}");
        }
    }

    /// The step of the bets and the bets a street may have, where the call does not say them, are two players' too.
    #[test]
    fn the_step_and_the_cap_are_two_players() {
        let tree = |more: Value| list(more).0["tree"].clone();
        let sizes = |bet: f64| json!({"bets": {"bet": bet, "raise": ""}});
        // Half of 12 is 6; a third is 3.96, played as 4; 30 % is 3.6, which whole chips would play as 4.
        assert_eq!([50.0, 33.0, 30.0].map(|bet| tree(sizes(bet))["chip_unit"].clone()), [json!(1.0), json!(1.0), json!(0.01)]);
        let wagers = |more: Value| tree(more)["bets_and_raises_per_street"].clone();
        let raises = json!({"max_raises_per_street": 5});
        assert_eq!((wagers(json!({"cap": null})), wagers(json!({"cap": null, "caps": raises})), wagers(json!({"cap": 2, "caps": raises}))), (json!(4), json!(6), json!(2)));
    }

    /// Bets in steps of a third of a chip: counted in a multiple of three parts, a step that is not named is still a chip, and nothing is said of amounts that these parts hold.
    #[test]
    fn thirds_of_a_chip_are_counted_whole() {
        let third = 1.0 / 3.0;
        let (v, said) = list(json!({"caps": {"bet_increment": third}, "pot": 12.0 + third}));
        assert_eq!((v["tree"]["parts_of_a_chip"].as_i64().unwrap() % 3, &v["tree"]["chip_unit"], said), (0, &json!(1.0), vec![]));
        assert_eq!(list(json!({"round_to": third, "pot": 12.0 + 1e-7})).1.len(), 1);
        let built = filled_in(&typed(json!({"round_to": third, "caps": {"min_bet": 2.0 * third}})), None, None).map(|(list, _)| inputs::build(list, true, true)).unwrap().unwrap().cfg;
        let part = built.chip / 3;
        assert_eq!((built.chip % 3, built.pot, built.round_to, built.caps.min_bet, built.stacks), (0, 36 * part, part, Some(2 * part), vec![60 * part, 105 * part, 180 * part]));
    }

    /// What nobody said is filled in as the documents say: equal shares of the pot, no cap of the rake. A satellite's players at other tables count where there are any.
    #[test]
    fn what_is_left_out_is_filled_in() {
        let (v, said) = list(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "others": [7]}));
        assert_eq!((&v["payoffs"]["stacks"], &v["payoffs"]["behind"]), (&json!([24.0, 39.0, 64.0, 7.0]), &json!([20.0, 35.0, 60.0, 7.0])));
        assert_eq!(said[0].code, "invested_not_given");
        assert_eq!(list(json!({"rake": {"fraction": 0.05}})).0["rake"], json!({"fraction": 0.05, "cap": null, "on_folds": true}));
        let seats = |elsewhere: Value| list(json!({"equity": {"model": "satellite", "seats": 2, "seat_value": 100, "other_stacks": elsewhere}})).0["payoffs"]["model"].clone();
        assert_eq!((&seats(json!([500]))["name"], &seats(json!([500]))["other_stacks"]), (&json!("mtt_icm"), &json!([500.0])));
        assert_eq!(seats(json!([]))["name"], "icm");
    }

    /// A range is text or GTO Wizard's, and nothing beside it.
    #[test]
    fn ranges_are_read_or_refused() {
        let mut aces = vec![0.0; 1326];
        aces[theta_postflop::cards::combo_index(48, 49)] = 1.0;
        assert_eq!(range_of(&player(json!({"gtow": {"combos": vec![1.0; 1326]}})), 0).unwrap(), vec![1.0f32; 1326]);
        for bad in [json!({"gtow": {"combos": aces}, "more": 1}), json!({"other": 1}), json!(5)] {
            assert!(range_of(&player(bad), 0).unwrap_err().contains("each player needs 'range'"));
        }
    }
}
