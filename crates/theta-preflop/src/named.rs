//! A hand, its table and its prizes in words, for the files (docs/reference/saves.md): everything by its name and as it was used, amounts in
//! the caller's chips. Nothing opens or solves by these words.

use crate::betting::{AnteType, HandSetup, Straddle};
use crate::compat::Compat;
use crate::nash::{Bounty, EquityModel};
use crate::positions::{hrc_names, names, seat_names};
use serde_json::{json, Value};

/// The players as a person reads them, in charts, tables and exports, in the order they act before the flop: our names (U9 .. BTN SB BB; U10 and on before
/// them), in HRC's compatibility mode HRC's. What a caller names seats by is [`seat_names`].
pub fn shown_names(players: usize, skip_sb: bool, compat: Compat) -> Vec<String> {
    let named = if compat == Compat::Hrc { hrc_names(players, skip_sb) } else { our_names(players, skip_sb) };
    named.unwrap_or_else(|| (0..players).map(|p| format!("P{p}")).collect())
}

fn our_names(players: usize, skip_sb: bool) -> Option<Vec<String>> {
    // Without a small blind the seats before it move up: the same table with one player more, but for its small blind.
    let seats = players + usize::from(skip_sb);
    let mut all: Vec<String> = (10..=seats).rev().map(|n| format!("U{n}")).chain(names(seats).iter().map(|s| s.to_string())).collect();
    if skip_sb {
        all.retain(|s| s != "SB");
    }
    (all.len() == players).then_some(all)
}

/// Who posts an ante, as every file names it: a hand before the flop and a spot after it.
pub fn ante_type(t: AnteType) -> &'static str {
    match t {
        AnteType::Regular => "every_player",
        AnteType::BigBlindAnteFirst => "big_blind_ante_first",
        AnteType::BigBlindBlindFirst => "big_blind_blind_first",
    }
}

fn bounty(b: &Option<Bounty>) -> Value {
    match b {
        None => json!("none"),
        Some(Bounty::Knockout(amount)) => json!({"type": "knockout", "each": amount}),
        Some(Bounty::Progressive { bounties, factor }) => json!({"type": "progressive", "by_seat": bounties, "share_paid_out": factor}),
    }
}

/// Who posts the ante, by its name in a file; null where nothing is posted, now or at FGS's next level, and nobody named the big blind for it: that every
/// player would is only what the engine has there.
pub fn payer(setup: &HandSetup, model: &EquityModel) -> Value {
    let raised = matches!(model, EquityModel::Fgs { next_level: Some(l), .. } if l.ante > 0);
    if setup.ante > 0 || raised || setup.ante_type != AnteType::Regular { ante_type(setup.ante_type).into() } else { Value::Null }
}

fn stacks(setup: &HandSetup) -> Vec<f64> {
    setup.stacks.iter().map(|&s| setup.grain.chips(s)).collect()
}

/// The table: stacks before the blinds, blinds, ante.
pub fn table(setup: &HandSetup, model: &EquityModel) -> Value {
    let c = |u: i64| setup.grain.chips(u);
    json!({
        "players": setup.stacks.len(),
        "stacks": stacks(setup),
        "seats": "in the order they act before the flop", "positions": seat_names(setup.stacks.len(), setup.skip_sb),
        "small_blind": if setup.skip_sb { 0.0 } else { c(setup.small_blind) }, "big_blind": c(setup.big_blind),
        "ante": c(setup.ante), "ante_type": payer(setup, model),
        "straddle": match setup.straddle {
            Straddle::Off => "none",
            Straddle::Single => "the first seat, two big blinds",
            Straddle::Double => "the first seat two big blinds, the second four",
            Straddle::Button => "the button, two big blinds",
        },
        "dead_small_blind": setup.skip_sb, "moving_button": setup.moving_button, "splash_pot": c(setup.splash),
        "bet_caps": if setup.caps.is_off() { json!("none") } else { json!(format!("{:?}", setup.caps)) },
        "mode": if setup.compat.is_hrc() { "hrc" } else { "fixed" },
        "smallest_amount": setup.grain.smallest(),
    })
}

/// How plain ICM valued the stacks, where they were too many for its exact tables (`theta_payout::equity::icm`); None: the tables, or a model
/// that names its own method (mtt_icm) or needs none.
pub fn icm_method(setup: &HandSetup, model: &EquityModel) -> Option<&'static str> {
    match model {
        EquityModel::ChipEv { .. } | EquityModel::MttIcm { .. } => None,
        _ => crate::equity::icm_method(setup.players()),
    }
}

/// The payoff model with every number it was solved with.
pub fn payoff(setup: &HandSetup, model: &EquityModel) -> Value {
    let mut words = payoff_words(setup, model);
    if let Some(method) = icm_method(setup, model) {
        words["icm_method"] = json!(method);
    }
    words
}

fn name(model: &EquityModel) -> &'static str {
    match model {
        EquityModel::ChipEv { .. } => "chip_ev",
        EquityModel::Icm { .. } => "icm",
        EquityModel::MttIcm { .. } => "mtt_icm",
        EquityModel::Milestone { .. } => "milestone_satellite",
        EquityModel::Fgs { .. } => "fgs",
        EquityModel::Continuation { .. } => "continuation",
    }
}

fn next_level(setup: &HandSetup, level: &Option<crate::fgs::NextLevel>) -> Value {
    let c = |u: i64| setup.grain.chips(u);
    level.as_ref().map_or(json!("none"), |l| json!({
        "after_hands": l.at_depth, "small_blind": c(l.small_blind), "big_blind": c(l.big_blind), "ante": c(l.ante),
    }))
}

fn payoff_words(setup: &HandSetup, model: &EquityModel) -> Value {
    let c = |u: i64| setup.grain.chips(u);
    let name = name(model);
    match model {
        EquityModel::ChipEv { rake: None } => json!({"model": name, "rake": "none"}),
        EquityModel::ChipEv { rake: Some(r) } => json!({"model": name, "rake": {"fraction": r.fraction, "cap_chips": c(r.cap), "kind": format!("{:?}", r.kind)}}),
        EquityModel::Icm { payouts, bounty: b } => json!({"model": name, "payouts": payouts, "bounty": bounty(b)}),
        EquityModel::MttIcm { payouts, other_stacks, bounty: b, other_bounty, method } => json!({
            "model": name, "payouts": payouts, "other_stacks": other_stacks.iter().map(|&s| setup.grain.outer(s)).collect::<Vec<_>>(),
            "bounty": bounty(b), "bounty_of_each_other_player": other_bounty, "method": method.names().0, "method_chosen": method.names().1,
        }),
        EquityModel::Milestone { seats, seat_value, extra, target } => json!({
            "model": name, "seats": seats, "seat_value": seat_value, "extra_prizes": extra, "target_stack": setup.grain.outer(*target),
        }),
        EquityModel::Fgs { payouts, bounty: b, depth, depth_3way, next_level: level } => json!({
            "model": name, "payouts": payouts, "bounty": bounty(b), "depth": depth, "depth_3way": depth_3way,
            "next_level": next_level(setup, level),
        }),
        EquityModel::Continuation { payouts, options, .. } => json!({
            "model": name, "payouts": payouts, "players": options.players, "steps": options.steps, "max_active": options.max_active,
        }),
    }
}

/// The `tournament` block: Null for chips. `automatic_depth`: the FGS depth came from the depth rules. What nothing here says (entries,
/// buy-in) is null, never guessed; `before` (the block of the file it came from) keeps what only that file knows. `in_the_pot`: chips of a
/// pot that nobody's stack counts.
pub fn tournament(setup: &HandSetup, model: &EquityModel, in_the_pot: f64, automatic_depth: bool, before: &Value) -> Value {
    let (prizes, on_heads) = match model {
        EquityModel::ChipEv { .. } => return Value::Null,
        EquityModel::Milestone { seats, seat_value, extra, .. } => (std::iter::repeat_n(*seat_value, *seats).chain(extra.iter().copied()).collect(), &None),
        EquityModel::Continuation { payouts, .. } => (payouts.clone(), &None),
        EquityModel::Icm { payouts, bounty } | EquityModel::MttIcm { payouts, bounty, .. } | EquityModel::Fgs { payouts, bounty, .. } => (payouts.clone(), bounty),
    };
    let others: Vec<f64> = match model {
        EquityModel::MttIcm { other_stacks, .. } => other_stacks.iter().map(|&s| setup.grain.outer(s)).collect(),
        _ => vec![],
    };
    let here = setup.stacks.iter().filter(|&&s| s > 0).count();
    let left = here + others.len();
    let total = setup.grain.chips(setup.stacks.iter().sum()) + others.iter().sum::<f64>() + in_the_pot;
    let average = total / left.max(1) as f64;
    let big_blind = setup.grain.chips(setup.big_blind);
    let mut out = json!({
        "model": name(model),
        "players_left": left, "players_at_the_table": here, "stacks": stacks(setup), "other_stacks": others,
        "total_chips": total, "average_stack_chips": average, "average_stack_bb": average / big_blind,
        "small_blind": setup.grain.chips(setup.small_blind), "big_blind": big_blind, "ante": setup.grain.chips(setup.ante), "ante_type": payer(setup, model),
        "places_paid": prizes.iter().filter(|&&p| p > 0.0).count(), "prizes": prizes, "prize_pool": prizes.iter().sum::<f64>(),
        "prize_unit": "the unit the prizes were given in (money or percent of the pool): equities are in it too",
        "bounty": bounty(on_heads),
        "entries": null, "buy_in": null,
    });
    if let EquityModel::Fgs { depth, depth_3way, next_level: level, .. } = model {
        out["fgs"] = json!({
            "depth": depth, "depth_3way": depth_3way, "next_level": next_level(setup, level),
            "depth_from": if automatic_depth { "the automatic rule (players left)" } else { "given" },
        });
    }
    if !before.is_null() {
        keep(before, &mut out);
    }
    out
}

/// `words` ([`tournament`], a table) of a postflop spot, whose `blinds` (small, big; chips) the call `gave`, or the solver filled in: then nothing is stated in
/// big blinds, and a model that plays no next hands, which never uses them, has none. `ante`: as the call gave it, None where it did not. A file does not state as the table's what is a guess.
pub fn blinds(words: &mut Value, model: &EquityModel, [small, big]: [f64; 2], gave: bool, ante: Option<f64>) {
    let next_hands = matches!(model, EquityModel::Fgs { .. } | EquityModel::Continuation { .. });
    let Some(words) = words.as_object_mut() else { return };
    let in_bb = words.get("average_stack_chips").and_then(Value::as_f64).filter(|_| gave).map(|x| x / big);
    let mut say = |k: &str, v: Value| {
        if let Some(x) = words.get_mut(k) {
            *x = v;
        }
    };
    say("average_stack_bb", json!(in_bb));
    if gave || next_hands {
        say("small_blind", json!(small));
        say("big_blind", json!(big));
    } else {
        ["small_blind", "big_blind"].iter().for_each(|k| say(k, Value::Null));
    }
    match ante {
        Some(a) => say("ante", json!(a)),
        None if !next_hands => ["ante", "ante_type"].iter().for_each(|k| say(k, Value::Null)),
        None => {}
    }
}

/// What only the file knows (`said`) into the block built from its settings.
pub fn keep(said: &Value, built: &mut Value) {
    for k in ["entries", "buy_in"] {
        built[k] = said.get(k).cloned().unwrap_or(Value::Null);
    }
    if said["fgs"]["depth"] == built["fgs"]["depth"] && said["fgs"]["depth_from"].is_string() {
        built["fgs"]["depth_from"] = said["fgs"]["depth_from"].clone();
    }
}

/// What a file's tournament block says and the spot built from its settings does not: a note for the answer. The solve goes by the settings.
pub fn differs(said: &Value, built: &Value) -> Option<String> {
    let far = |a: &Value, b: &Value| match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() > 1e-6 * a.abs().max(b.abs()),
        _ => a != b,
    };
    let keys = ["model", "players_left", "total_chips", "average_stack_chips", "places_paid", "prize_pool"];
    let wrong: Vec<String> = keys.iter().filter(|k| said.get(**k).is_some_and(|v| far(v, &built[**k]))).map(|k| format!("{k} {} in the file's words, {} by its stacks and prizes", said[k], built[k])).collect();
    (!wrong.is_empty()).then(|| format!("the file's tournament notes do not match its settings ({}): the solve goes by the settings", wrong.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_reads_our_names_of_the_seats() {
        let shown_names = |players, skip_sb| our_names(players, skip_sb).unwrap();
        assert_eq!(shown_names(2, false), ["SB", "BB"]);
        assert_eq!(shown_names(4, false), ["CO", "BTN", "SB", "BB"]);
        assert_eq!(shown_names(3, true), ["CO", "BTN", "BB"]);
        assert_eq!(shown_names(9, false), crate::positions::names(9));
        assert_eq!(shown_names(10, false)[..2], ["U10", "U9"]);
        assert_eq!(shown_names(9, true)[..2], ["U10", "U9"]);
        assert_eq!(our_names(1, false), None);
    }

    #[test]
    fn a_tournament_in_words() {
        let setup = HandSetup::new(vec![150_000, 90_000, 0], 10_000, 5_000, 1_000);
        let model = EquityModel::MttIcm { payouts: vec![50.0, 30.0, 20.0, 0.0], other_stacks: vec![1500.0, 900.0], bounty: None, other_bounty: 0.0, method: Default::default() };
        let t = tournament(&setup, &model, 0.0, false, &json!({"entries": 100}));
        assert_eq!((&t["players_left"], &t["total_chips"], &t["average_stack_bb"]), (&json!(4), &json!(4800.0), &json!(12.0)));
        assert_eq!((&t["places_paid"], &t["prize_pool"], &t["entries"], &t["buy_in"]), (&json!(3), &json!(100.0), &json!(100), &Value::Null));
        assert_eq!(differs(&t, &t), None);
        let mut other = t.clone();
        other["total_chips"] = json!(5000);
        assert!(differs(&other, &t).unwrap().contains("total_chips"));
        assert!(tournament(&setup, &EquityModel::ChipEv { rake: None }, 0.0, false, &Value::Null).is_null());
        let fgs = EquityModel::Fgs { payouts: vec![1.0], bounty: None, depth: 3, depth_3way: 1, next_level: None };
        let t = tournament(&setup, &fgs, 0.0, true, &Value::Null);
        assert_eq!(t["fgs"]["depth"], 3);
        // What the file said of the depth's origin stays, for that depth.
        assert_eq!(tournament(&setup, &fgs, 0.0, false, &t), t);
    }
}
