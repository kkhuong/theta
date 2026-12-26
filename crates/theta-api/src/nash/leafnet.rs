//! Which leaf net values the flops of a preflop hand (`postflop: {"type": "leafnet"}`), and what an answer says of it
//! (docs/reference/leafnet.md, "The tournament net").
//!
//! Under payouts the tournament net is taken unless the call says `icm: false` (the owner, 2026-12-26: until then a call that said nothing got
//! the chip net, 31 % of the pot's prize money off in satellites, without a word). The file of a hand names its net, so a hand opened again
//! gives the same warnings as the solve did.

use serde_json::{json, Value};
use theta_preflop::nash::EquityModel;
use theta_preflop::realize::{leafnet, Settings};

/// The net that prices payouts (true) or the chip net (false): `asked` is the call's `icm`.
pub(super) fn for_payouts(asked: Option<bool>, model: &EquityModel) -> Result<bool, String> {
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
        None => Ok(served),
    }
}

/// What a file says of the net behind its flop values: its name, and the net itself by its fingerprint.
pub(super) fn named(settings: &Settings) -> Result<Value, String> {
    let (name, net) = match settings.leafnet_icm {
        false => ("chip", leafnet::shipped()?),
        true => match leafnet::shipped_tour()? {
            Some(net) => ("tournament", net),
            None => ("icm", leafnet::shipped_icm()?),
        },
    };
    Ok(json!({"net": name, "net_fingerprint": net.fingerprint()}))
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
    Ordinary,
    Satellite,
    WinnerTakesAll,
    Fgs,
}

fn kind_of(model: &EquityModel) -> Kind {
    let payouts = match model {
        EquityModel::ChipEv { .. } => return Kind::Ordinary,
        EquityModel::Milestone { .. } => return Kind::Satellite,
        EquityModel::Icm { payouts, .. } | EquityModel::MttIcm { payouts, .. } | EquityModel::Fgs { payouts, .. } | EquityModel::Continuation { payouts, .. } => payouts,
    };
    let paid: Vec<f64> = payouts.iter().copied().filter(|&x| x > 0.0).collect();
    match paid[..] {
        [_] => Kind::WinnerTakesAll,
        [first, second, ..] if first == second => Kind::Satellite,
        _ if matches!(model, EquityModel::Fgs { .. }) => Kind::Fgs,
        _ => Kind::Ordinary,
    }
}

/// How far each net is off exact flop solves, % of what the pot is worth in prize money (whole range, RMS), on spots made after the
/// nets: results/leafnet_fgs_2026-12-20/README.md, 24 ICM spots by kind and 22 FGS ends (the chip net's FGS figure: the 28 ends before those).
/// They belong to the nets theta ships: a net trained again brings its own.
fn error_pct(net: &str, kind: Kind) -> f64 {
    match (net, kind) {
        ("tournament", Kind::Ordinary) => 3.6,
        ("tournament", Kind::Satellite) => 6.4,
        ("tournament", Kind::WinnerTakesAll) => 3.1,
        ("tournament", Kind::Fgs) => 3.7,
        ("icm", Kind::Ordinary) => 7.7,
        ("icm", Kind::Satellite) => 14.7,
        ("icm", Kind::WinnerTakesAll) => 3.0,
        ("icm", Kind::Fgs) => 8.4,
        (_, Kind::Ordinary) => 18.0,
        (_, Kind::Satellite) => 31.0,
        (_, Kind::WinnerTakesAll) => 3.5,
        (_, Kind::Fgs) => 19.4,
    }
}

/// Whether the file's net is the one the figures were measured with. (A file that does not name it was solved with a shipped one, or says nothing.)
fn measured(net: &str, flopvalues: &Value) -> bool {
    let Some(file) = flopvalues["net_fingerprint"].as_str() else { return true };
    leafnet::compiled_in(net).is_some_and(|shipped| shipped == file)
}

/// What an answer warns of when a leaf net valued the hand's flops: how far the net is off, and what it was never tested with.
fn warnings(net: &str, flopvalues: &Value, model: &EquityModel) -> Vec<Value> {
    let said = |code: &str, message: String| json!({"code": code, "message": message});
    if let EquityModel::ChipEv { rake } = model {
        let raked = rake.as_ref().is_some_and(|r| r.fraction > 0.0 && r.cap > 0);
        return raked.then(|| said("leafnet_unraked", "The leaf net was trained without rake: rake after the flop is not counted.".into())).into_iter().collect();
    }
    let kind = kind_of(model);
    let off = |net| format!("{} %", error_pct(net, kind));
    let with = match kind {
        Kind::Ordinary => "",
        Kind::Satellite => " in satellites",
        Kind::WinnerTakesAll => " when only the winner is paid",
        Kind::Fgs => " under FGS",
    };
    let known = measured(net, flopvalues);
    let mut out = vec![];
    if net == "chip" {
        // Where only the winner is paid prize money is close to chips, and so are the nets.
        let again = if kind == Kind::WinnerTakesAll { "" } else { " Solve again with the net for payouts (the default)." };
        let text = match known {
            true => format!("The flops were valued by the leaf net for chips, which does not know the payouts: typically {} of the pot's prize money off{with} against exact solves, the net for payouts {}.{again}", off("chip"), off("tournament")),
            false => format!("The flops were valued by a leaf net for chips, which does not know the payouts. How far this one is off was not measured.{again}"),
        };
        return vec![said("leafnet_chip_under_payouts", text)];
    }
    out.push(said("leafnet_error", match (known, kind) {
        (false, _) => "The flops were valued by a leaf net for payouts that is not the one Theta ships: how far it is off was not measured.".into(),
        (true, Kind::Satellite) => format!("The flops were valued by the leaf net for payouts. Satellites are what it knows least: typically {} of the pot's prize money off against exact solves, {} % with other payouts.", off(net), error_pct(net, Kind::Ordinary)),
        (true, _) => format!("The flops were valued by the leaf net for payouts: typically {} of the pot's prize money off{with} against exact solves.", off(net)),
    }));
    let bounties = matches!(model, EquityModel::Icm { bounty: Some(_), .. } | EquityModel::MttIcm { bounty: Some(_), .. } | EquityModel::Fgs { bounty: Some(_), .. });
    let unchecked: Vec<&str> = [
        (matches!(model, EquityModel::MttIcm { .. }), "other tables"),
        (matches!(model, EquityModel::Milestone { .. }), "satellites that end at a stack"),
        (matches!(model, EquityModel::Continuation { .. }), "continuation values"),
        (bounties, "bounties"),
    ].into_iter().filter(|x| x.0).map(|x| x.1).collect();
    if !unchecked.is_empty() {
        out.push(said("leafnet_unchecked", format!("Tournament leaf net: not yet checked against exact solves with {}.", unchecked.join(" and "))));
    }
    out
}

/// Names the net in an answer (`leaf_net`) and adds its warnings; `settings`: the hand's file's.
pub(super) fn describe(settings: &Value, model: &EquityModel, value: &mut Value, text: &mut String) {
    let flopvalues = &settings["engine"]["flopvalues"];
    let Some(net) = net_of(flopvalues) else { return };
    value["leaf_net"] = json!(net);
    let said = warnings(net, flopvalues, model);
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
        assert_eq!(kind_of(&icm(&[50.0, 30.0, 20.0])), Kind::Ordinary);
        assert_eq!(kind_of(&icm(&[1.0, 1.0, 0.5])), Kind::Satellite);
        assert_eq!(kind_of(&icm(&[100.0, 0.0])), Kind::WinnerTakesAll);
        assert_eq!(kind_of(&EquityModel::Milestone { seats: 2, seat_value: 1.0, extra: vec![], target: 100.0 }), Kind::Satellite);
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
        let say = |net: &str, print: Value| warnings(net, &json!({"net_fingerprint": print}), &icm(&[50.0, 50.0]))[0]["message"].as_str().unwrap().to_string();
        for net in ["tournament", "icm", "chip"] {
            assert!(say(net, json!(leafnet::compiled_in(net).unwrap())).contains(&format!("{} %", error_pct(net, Kind::Satellite))), "{net}");
            assert!(say(net, json!("other")).contains("not measured"), "{net}");
        }
    }
}
