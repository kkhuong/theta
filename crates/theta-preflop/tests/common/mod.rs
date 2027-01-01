//! Shared by the fixture tests: reading a harness input (see
//! `re/harness/src/.../Harness.java`) into the engine's types.
#![allow(dead_code)]

use theta_preflop::betting::{format_path, Action, ActionKind, AnteType, HandSetup, Position, Rake, RakeType, Straddle};
use theta_preflop::nash::{Bounty, EquityModel};
use theta_preflop::tree::{CheckNode, CheckRules, GeneralRules, SimpleRules, Sizings, TreeRules};
use serde_json::Value;

pub const TOLERANCE: f64 = 1e-9;

pub fn fixture(name: &str) -> Value {
    let path = format!("{}/../../fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let recording = serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap();
    // (Of theta's own or HRC's, it is compared the same way; its difference has to be a known one.)
    theta_runtime::recordings::is_thetas_own(&recording, name);
    recording
}

pub fn ints(v: &Value) -> Vec<i64> {
    v.as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect()
}

/// NaN is written as `null` or `"NaN"` by Gson.
pub fn floats(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

pub fn close(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() <= TOLERANCE
}

/// The hand and equity model of a harness input.
pub fn hand_for(input: &Value) -> (HandSetup, EquityModel) {
    let blinds = ints(&input["blinds"]);
    let mut setup = HandSetup::new(ints(&input["stacks"]), blinds[0], blinds[1], blinds[2]);
    setup.skip_sb = input["skipSb"].as_bool().unwrap_or(false);
    setup.moving_button = input["movingBu"].as_bool().unwrap_or(false);
    setup.ante_type = match input["anteType"].as_i64().unwrap_or(0) {
        0 => AnteType::Regular,
        1 => AnteType::BigBlindAnteFirst,
        _ => AnteType::BigBlindBlindFirst,
    };
    setup.straddle = match input["straddleType"].as_i64().unwrap_or(0) {
        0 => Straddle::Off,
        1 => Straddle::Single,
        2 => Straddle::Double,
        _ => Straddle::Button,
    };
    let eq = &input["eqmodel"];
    let flag = |key: &str| eq[key].as_bool().unwrap_or(false);
    let model = if eq["id"] == "icm" || eq["id"] == "mtticm" || eq["id"] == "fgs" {
        let prizes = eq["structure"]["prizes"].as_object().unwrap();
        let payouts = (1..=prizes.len()).map(|place| prizes[&place.to_string()].as_f64().unwrap()).collect();
        let structure = &eq["structure"];
        let bounty = if structure["bountyType"] == "PKO" {
            Some(Bounty::Progressive {
                bounties: floats(&input["bounties"]),
                factor: structure["progressiveFactor"].as_f64().unwrap_or(0.5),
            })
        } else {
            structure["bounty"].as_f64().filter(|&b| b > 0.0).map(Bounty::Knockout)
        };
        if eq["id"] == "fgs" {
            let next_level = eq.get("nextlevel").map(|l| {
                let to = ints(&l["tolevel"]);
                theta_preflop::fgs::NextLevel {
                    at_depth: l["atdepth"].as_u64().unwrap() as usize,
                    big_blind: to[0],
                    small_blind: to[1],
                    ante: to[2],
                }
            });
            EquityModel::Fgs {
                payouts,
                bounty,
                depth: eq["depth"].as_u64().unwrap() as usize,
                depth_3way: eq["depth3way"].as_u64().unwrap_or(1) as usize,
                next_level,
            }
        } else if eq["id"] == "mtticm" {
            EquityModel::MttIcm {
                payouts,
                other_stacks: floats(&eq["otherstacks"]),
                bounty,
                other_bounty: eq["otheravgbounty"].as_f64().unwrap_or(0.0),
                // HRC's own, which the recordings are of (theta's "auto" takes DE-ICM for a large field).
                method: theta_preflop::mtt_de::MttMethod::Hrc,
            }
        } else {
            EquityModel::Icm { payouts, bounty }
        }
    } else {
        let rake = flag("raked").then(|| Rake {
            fraction: eq["rakepct"].as_f64().unwrap(),
            cap: eq["rakecap"].as_i64().unwrap(),
            kind: if flag("nfnd") {
                RakeType::NoFlopNoDrop
            } else if flag("raketype_ggnetwork") {
                RakeType::GgNetwork
            } else {
                RakeType::Full
            },
        });
        EquityModel::ChipEv { rake }
    };
    (setup, model)
}

/// The check-node policy of each street; fixtures without one were made
/// with HRC's built-in default.
pub fn check_rules(input: &Value) -> CheckRules {
    let Some(list) = input.get("checkNodes").and_then(Value::as_array) else {
        return CheckRules::preflop(CheckNode::FoldTree);
    };
    let mut rules = CheckRules::preflop(CheckNode::Plain);
    for (slot, name) in rules.0.iter_mut().zip(list) {
        *slot = match name.as_str().unwrap() {
            "plain" => CheckNode::Plain,
            "check_down" => CheckNode::CheckDown,
            "fold_tree" => CheckNode::FoldTree,
            "fold" => CheckNode::Fold,
            other => panic!("unknown check node policy {other}"),
        };
    }
    rules
}

/// The harness names tree settings as HRC's scripts do.
pub fn tree_rules(input: &Value) -> TreeRules {
    let Some(tree) = input.get("tree") else { return TreeRules::PushFold };
    let settings = &tree["settings"];
    let sizing = |v: &Value| v.as_str().map(|t| Sizings::parse(t).unwrap());
    let flats = |v: &Value, default: Vec<u32>| match v.as_array() {
        Some(list) => list.iter().map(|x| x.as_u64().unwrap() as u32).collect(),
        None => default,
    };
    if tree["script"] == "simple" {
        let defaults = SimpleRules::default();
        TreeRules::Simple(SimpleRules {
            sizes: match settings["PREFLOP_SIZES"].as_array() {
                Some(list) => list.iter().map(sizing).collect(),
                None => vec![Some(Sizings::parse("all-in").unwrap()); 4],
            },
            allin_threshold: settings["PREFLOP_ALLIN_THRESHOLD"].as_f64().unwrap_or(defaults.allin_threshold),
            flats: flats(&settings["ALLOWED_FLATS_PER_RAISE"], defaults.flats),
            sb_complete: settings["ALLOW_SB_COMPLETE"].as_bool().unwrap_or(defaults.sb_complete),
        })
    } else {
        let mut r = GeneralRules::default();
        let has = |key: &str| settings.get(key).is_some();
        let required = |key: &str, slot: &mut Sizings| {
            if has(key) {
                *slot = sizing(&settings[key]).unwrap();
            }
        };
        required("SIZES_OPEN_OTHERS", &mut r.open_others);
        required("SIZES_OPEN_BU", &mut r.open_bu);
        required("SIZES_OPEN_SB", &mut r.open_sb);
        required("SIZES_OPEN_BB", &mut r.open_bb);
        required("SIZES_OPEN_BB_VS_SB", &mut r.open_bb_vs_sb);
        required("SIZES_3BET_IP", &mut r.threebet_ip);
        required("SIZES_4BET_IP", &mut r.fourbet_ip);
        required("SIZES_4BET_OOP", &mut r.fourbet_oop);
        required("SIZES_5BET_IP", &mut r.fivebet_ip);
        required("SIZES_5BET_OOP", &mut r.fivebet_oop);
        let optional = |key: &str, slot: &mut Option<Sizings>| {
            if has(key) {
                *slot = sizing(&settings[key]);
            }
        };
        optional("SIZES_3BET_OOP", &mut r.threebet_oop);
        optional("SIZES_3BET_BB_VS_SB", &mut r.threebet_bb_vs_sb);
        optional("SIZES_3BET_BB_VS_OTHER", &mut r.threebet_bb_vs_other);
        optional("SIZES_3BET_SB_VS_BB", &mut r.threebet_sb_vs_bb);
        optional("SIZES_3BET_SB_VS_OTHER", &mut r.threebet_sb_vs_other);
        r.allin_threshold = settings["PREFLOP_ALLIN_THRESHOLD"].as_f64().unwrap_or(r.allin_threshold);
        r.add_allin_spr = settings["PREFLOP_ADD_ALLIN_SPR"].as_f64().unwrap_or(r.add_allin_spr);
        r.flats = flats(&settings["ALLOWED_FLATS_PER_RAISE"], r.flats.clone());
        r.cold_calls = settings["ALLOW_COLD_CALLS"].as_bool().unwrap_or(r.cold_calls);
        r.flats_closing_action = settings["ALLOW_FLATS_CLOSING_ACTION"].as_bool().unwrap_or(r.flats_closing_action);
        r.sb_complete = settings["ALLOW_SB_COMPLETE"].as_bool().unwrap_or(r.sb_complete);
        TreeRules::General(r)
    }
}


/// Asserts that the actions `named` after `before` are those HRC recorded as `text`. HRC names an all-in by the whole stack where theta may name
/// what can be called; nothing else may differ.
pub fn is_named(setup: &HandSetup, before: &[Action], named: &[Action], text: &str, what: &str) {
    let recorded: Vec<&str> = text.trim_matches(['[', ']']).split(", ").filter(|t| !t.is_empty()).collect();
    let differs = || format!("{what}: {} against HRC's {text}", format_path(named));
    assert_eq!(recorded.len(), named.len(), "{}", differs());
    let mut pos = before.iter().fold(Position::new(setup), |pos, &action| pos.replay(action).unwrap());
    for (&action, recorded) in named.iter().zip(recorded) {
        let whole_stack = *pos.on_street(action.street).unwrap().all_in_names().end();
        let by_whole_stack = action.kind == ActionKind::Raise && action.all_in && Action { amount: whole_stack, ..action }.to_string() == recorded;
        assert!(action.to_string() == recorded || by_whole_stack, "{}", differs());
        pos = pos.replay(action).unwrap();
    }
}
