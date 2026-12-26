//! Which leaf net values the flops of a preflop hand (`postflop: {"type": "leafnet"}`), and what an answer says of it
//! (docs/reference/leafnet.md, "The tournament net").
//!
//! Under payouts the tournament net is taken unless the call says `icm: false` (the owner, 2026-12-26: until then a call that said nothing got
//! the chip net, 31 % of the pot's prize money off in satellites, without a word), or prize money is linear in chips (`linear`). The file of a hand names its net, so a hand opened again
//! gives the same warnings as the solve did.

use serde_json::{json, Value};
use theta_preflop::nash::EquityModel;
use theta_preflop::realize::{leafnet, leafnet3, Settings};
use theta_save::inputs::{FlopValues, Net, Nets};

/// The prizes and how many players are left for them, where ICM alone values the stacks (no bounties, next hands or stack to reach).
fn plain_icm(model: &EquityModel, players: usize) -> Option<(&[f64], usize)> {
    match model {
        EquityModel::Icm { payouts, bounty: None } => Some((payouts, players)),
        EquityModel::MttIcm { payouts, other_stacks, bounty: None, .. } => Some((payouts, players + other_stacks.len())),
        _ => None,
    }
}

/// Whether prize money is linear in chips for the `players` of the table: only first place wins more than the rest get anyway (two players
/// left, or one prize). The hand is then the chip EV hand, which the chip net prices as it is and the tournament net only disturbs.
fn linear(model: &EquityModel, players: usize) -> bool {
    let Some((payouts, left)) = plain_icm(model, players) else { return matches!(model, EquityModel::ChipEv { .. }) };
    let prize = |place: usize| payouts.get(place).copied().unwrap_or(0.0);
    (2..left).all(|place| prize(place) == prize(1))
}

/// The net that prices payouts (true) or the chip net (false) for a table of `players`: `asked` is the call's `icm`.
pub(super) fn for_payouts(asked: Option<bool>, model: &EquityModel, players: usize) -> Result<bool, String> {
    if matches!(model, EquityModel::ChipEv { .. }) {
        return match asked {
            Some(true) => Err("the tournament leaf net (postflop leafnet icm: true) needs a tournament equity model (icm, mtt_icm, fgs, ...)".into()),
            _ => Ok(false),
        };
    }
    // The tournament net serves every tournament model (fed each end's value curve); without one, the ICM net serves plain ICM only.
    let served = leafnet::shipped_tour()?.is_some() || matches!(model, EquityModel::Icm { bounty: None, .. });
    match asked {
        Some(true) if !served => Err("the ICM leaf net (postflop leafnet icm: true) needs ICM payouts without bounties (equity model icm); other tournament models need the tournament net (THETA_LEAFNET_TOUR)".into()),
        Some(asked) => Ok(asked),
        None => Ok(served && !linear(model, players)),
    }
}

/// What a file says of the nets behind its flop values: the name, and the net itself by its fingerprint. None: no net values them.
pub(super) fn nets(settings: &Settings) -> Result<Option<Nets>, String> {
    let nets = Nets {
        of_two: settings.leafnet.then(|| named(settings)).transpose()?,
        // (Only a pot of three on the flop asks for the net: a hand that has none is solved and saved without a net file.)
        of_three: settings.leafnet3.then(leafnet3::shipped3).and_then(|n| n.ok()).map(|n| Net { name: "chip".into(), fingerprint: n.fingerprint() }),
    };
    Ok(Some(nets).filter(|n| n.of_two.is_some() || n.of_three.is_some()))
}

fn named(settings: &Settings) -> Result<Net, String> {
    let (name, net) = match settings.leafnet_icm {
        false => ("chip", leafnet::shipped()?),
        true => match leafnet::shipped_tour()? {
            Some(net) => ("tournament", net),
            None => ("icm", leafnet::shipped_icm()?),
        },
    };
    Ok(Net { name: name.into(), fingerprint: net.fingerprint() })
}

/// Whether a solve with the same settings now uses the nets the file names.
pub(super) fn are_these(values: &FlopValues) -> bool {
    let now = Settings { leafnet: values.kind == "leafnet", leafnet_icm: values.icm, leafnet3: values.three_way, ..Default::default() };
    nets(&now).is_ok_and(|n| n == values.nets)
}

/// The net that valued a hand's flops, from its file's `engine.flopvalues`: None where no net did. Files from before 2026-12-26 do not name it:
/// `leafnet_icm` tells.
fn net_of(flopvalues: &Value) -> Option<&str> {
    if flopvalues["type"] != "leafnet" || flopvalues["rounds"] == 0 {
        return None;
    }
    let by_setting = if flopvalues["settings"]["leafnet_icm"] == true { "tournament" } else { "chip" };
    Some(flopvalues["net"].as_str().unwrap_or(by_setting))
}

/// The payouts as the stored tests group them.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    FinalTable,
    Bubble,
    Satellite,
    WinnerTakesAll,
    Fgs,
}

fn kind_of(model: &EquityModel, players: usize) -> Kind {
    let (payouts, left) = match model {
        EquityModel::ChipEv { .. } => return Kind::FinalTable,
        EquityModel::Milestone { .. } => return Kind::Satellite,
        EquityModel::MttIcm { payouts, other_stacks, .. } => (payouts, players + other_stacks.len()),
        EquityModel::Icm { payouts, .. } | EquityModel::Fgs { payouts, .. } | EquityModel::Continuation { payouts, .. } => (payouts, players),
    };
    let paid: Vec<f64> = payouts.iter().copied().take(left).filter(|&x| x > 0.0).collect();
    match paid[..] {
        [first, second, ..] if first == second => Kind::Satellite,
        _ if matches!(model, EquityModel::Fgs { .. }) => Kind::Fgs,
        [_] => Kind::WinnerTakesAll,
        _ if paid.len() < left => Kind::Bubble,
        _ => Kind::FinalTable,
    }
}

impl Kind {
    fn in_words(self) -> &'static str {
        match self {
            Kind::FinalTable => "with every player left paid",
            Kind::Bubble => "on the bubble",
            Kind::Satellite => "in satellites",
            Kind::WinnerTakesAll => "with one prize",
            Kind::Fgs => "under FGS",
        }
    }
}

/// How far each net is off exact flop solves, % of what the pot is worth in prize money (whole range, RMS), on spots made after the
/// nets: results/leafnet_fgs_2026-12-20/README.md, 24 ICM spots by kind and 22 FGS ends (the chip net's FGS figure: the 28 ends before those).
/// They belong to the nets theta ships: a net trained again brings its own.
fn error_pct(net: &str, kind: Kind) -> f64 {
    let [final_table, bubble, satellite, winner, fgs] = match net {
        "tournament" => [1.9, 2.5, 6.4, 3.1, 3.7],
        "icm" => [4.1, 4.9, 14.7, 3.0, 8.4],
        _ => [13.2, 14.8, 31.0, 3.5, 19.4],
    };
    match kind {
        Kind::FinalTable => final_table,
        Kind::Bubble => bubble,
        Kind::Satellite => satellite,
        Kind::WinnerTakesAll => winner,
        Kind::Fgs => fgs,
    }
}

/// Whether the file's net is the one the figures were measured with. (A file that does not name it was solved with a shipped one, or says nothing.)
fn measured(net: &str, flopvalues: &Value) -> bool {
    let Some(file) = flopvalues["net_fingerprint"].as_str() else { return true };
    leafnet::compiled_in(net).is_some_and(|shipped| shipped == file)
}

/// What an answer warns of when a leaf net valued the hand's flops: how far the net is off, and what it was never tested with.
fn warnings(net: &str, flopvalues: &Value, model: &EquityModel, players: usize) -> Vec<Value> {
    let said = |code: &str, message: String| json!({"code": code, "message": message});
    if let EquityModel::ChipEv { rake } = model {
        let raked = rake.as_ref().is_some_and(|r| r.fraction > 0.0 && r.cap > 0);
        return raked.then(|| said("leafnet_unraked", "The leaf net was trained without rake: rake after the flop is not counted.".into())).into_iter().collect();
    }
    // The tables of its training spots.
    let few = if players < 3 { " It was trained on tables of 3 to 9 players." } else { "" };
    if linear(model, players) {
        // The chip net is right here, and there is nothing to say.
        let text = format!("Prize money is worth the same as chips here (two players left, or one prize): the leaf net for chips fits, the net for payouts only adds its own error.{few} Solve again with the default net.");
        return (net != "chip").then(|| said("leafnet_linear", text)).into_iter().collect();
    }
    let kind = kind_of(model, players);
    let off = |net| format!("{} % of the pot's prize money off", error_pct(net, kind));
    let known = measured(net, flopvalues);
    let mut out = vec![];
    if net == "chip" {
        let text = match known {
            true => format!("typically {} {} against exact solves, the net for payouts {} %.", off("chip"), kind.in_words(), error_pct("tournament", kind)),
            false => "how far this one is off was not measured.".into(),
        };
        return vec![said("leafnet_chip_under_payouts", format!("The flops were valued by a leaf net for chips, which does not know the payouts: {text} Solve again with the net for payouts (the default)."))];
    }
    out.push(said("leafnet_error", match (known, kind) {
        (false, _) => "The flops were valued by a leaf net for payouts that is not the one Theta ships: how far it is off was not measured.".into(),
        (true, Kind::Satellite) => format!(
            "The flops were valued by the leaf net for payouts. Satellites are what it knows least: typically {} against exact solves, {} to {} % with other payouts.",
            off(net), error_pct(net, Kind::FinalTable), error_pct(net, Kind::Bubble)
        ),
        (true, _) => format!("The flops were valued by the leaf net for payouts: typically {} {} against exact solves.", off(net), kind.in_words()),
    }));
    let bounties = matches!(model, EquityModel::Icm { bounty: Some(_), .. } | EquityModel::MttIcm { bounty: Some(_), .. } | EquityModel::Fgs { bounty: Some(_), .. });
    let unchecked: Vec<&str> = [
        (matches!(model, EquityModel::MttIcm { .. }), "other tables"),
        (matches!(model, EquityModel::Milestone { .. }), "satellites that end at a stack"),
        (matches!(model, EquityModel::Continuation { .. }), "continuation values"),
        (bounties, "bounties"),
        (players < 3, "two players"),
    ].into_iter().filter(|x| x.0).map(|x| x.1).collect();
    if !unchecked.is_empty() {
        out.push(said("leafnet_unchecked", format!("Tournament leaf net: not yet checked against exact solves with {}.{few}", unchecked.join(" and "))));
    }
    out
}

/// Names the net in an answer (`leaf_net`) and adds its warnings; `settings`: the hand's file's.
pub(super) fn describe(settings: &Value, model: &EquityModel, players: usize, value: &mut Value, text: &mut String) {
    // A .theta file's own list; HRC's words where there is no list.
    let listed = theta_save::inputs::Inputs::among(settings).ok().flatten().map(|l| l.flop_values().map_or(Value::Null, |v| {
        let two = v.nets.as_ref().and_then(|n| n.of_two.as_ref());
        json!({"type": v.kind, "rounds": v.rounds, "settings": {"leafnet_icm": v.icm}, "net": two.map(|n| &n.name), "net_fingerprint": two.map(|n| &n.fingerprint)})
    }));
    let flopvalues = listed.as_ref().unwrap_or(&settings["engine"]["flopvalues"]);
    let Some(net) = net_of(flopvalues) else { return };
    value["leaf_net"] = json!(net);
    let said = warnings(net, flopvalues, model, players);
    for w in &said {
        text.push_str(&format!("warning: {}\n", w["message"].as_str().unwrap_or_default()));
    }
    match value["warnings"].as_array_mut() {
        Some(list) => list.extend(said),
        None if said.is_empty() => {}
        None => value["warnings"] = json!(said),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icm(payouts: &[f64]) -> EquityModel {
        EquityModel::Icm { payouts: payouts.to_vec(), bounty: None }
    }

    #[test]
    fn payouts_by_kind() {
        assert_eq!(kind_of(&icm(&[50.0, 30.0, 20.0]), 3), Kind::FinalTable);
        assert_eq!(kind_of(&icm(&[50.0, 30.0, 20.0]), 4), Kind::Bubble);
        assert_eq!(kind_of(&icm(&[1.0, 1.0, 0.5]), 5), Kind::Satellite);
        assert_eq!(kind_of(&icm(&[100.0, 0.0]), 3), Kind::WinnerTakesAll);
        assert_eq!(kind_of(&EquityModel::Milestone { seats: 2, seat_value: 1.0, extra: vec![], target: 100.0 }, 4), Kind::Satellite);
    }

    /// Prize money is chips by another name when only first place wins more than the others get anyway.
    #[test]
    fn payouts_linear_in_chips() {
        let field = |payouts: &[f64], others: usize| EquityModel::MttIcm {
            payouts: payouts.to_vec(), other_stacks: vec![20.0; others], bounty: None, other_bounty: 0.0, method: Default::default(),
        };
        for (model, players, yes) in [
            (icm(&[60.0, 40.0]), 2, true),
            (icm(&[60.0, 30.0, 10.0]), 2, true),
            (icm(&[100.0]), 6, true),
            (icm(&[50.0, 25.0, 25.0]), 3, true),
            (icm(&[60.0, 40.0]), 3, false),
            (icm(&[50.0, 50.0]), 3, false),
            (field(&[60.0, 40.0], 3), 2, false),
            (field(&[100.0], 3), 2, true),
            (EquityModel::Icm { payouts: vec![60.0, 40.0], bounty: Some(theta_preflop::nash::Bounty::Knockout(5.0)) }, 2, false),
            (EquityModel::Milestone { seats: 1, seat_value: 1.0, extra: vec![], target: 100.0 }, 2, false),
        ] {
            assert_eq!(linear(&model, players), yes, "{model:?}, {players}");
            assert_eq!(for_payouts(None, &model, players), Ok(!yes), "{model:?}, {players}");
        }
    }

    /// Files from before the net was named: their setting tells, and no rounds is no net.
    #[test]
    fn old_files_tell_their_net() {
        let file = |settings: Value, rounds: u32| json!({"type": "leafnet", "rounds": rounds, "settings": settings});
        assert_eq!(net_of(&file(json!({"leafnet": true}), 2)), Some("chip"));
        assert_eq!(net_of(&file(json!({"leafnet": true, "leafnet_icm": true}), 2)), Some("tournament"));
        assert_eq!(net_of(&file(json!({"leafnet": true}), 0)), None);
        assert_eq!(net_of(&json!({"type": "realization", "rounds": 2})), None);
        assert_eq!(net_of(&Value::Null), None);
    }

    /// The figures are the shipped nets': another net in the file has none.
    #[test]
    fn another_net_has_no_figures() {
        let say = |net: &str, print: Value| warnings(net, &json!({"net_fingerprint": print}), &icm(&[50.0, 50.0]), 3)[0]["message"].as_str().unwrap().to_string();
        for net in ["tournament", "icm", "chip"] {
            assert!(say(net, json!(leafnet::compiled_in(net).unwrap())).contains(&format!("{} %", error_pct(net, Kind::Satellite))), "{net}");
            assert!(say(net, json!("other")).contains("not measured"), "{net}");
        }
    }
}
