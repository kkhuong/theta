//! Saved hands as input: a hand's `settings.json` (the one inside a `.hrcz`
//! or `.hrcv`, or HRC's "Hand Config" `.json`) to and from the arguments of
//! the `nash` operation.
//!
//! HRC does this in its wizard: `StartHandFromSaveFileCommand` and
//! `StarthandfromcalculationHandler` hand the settings to
//! `HandSetupWizard.a(JsonObject, ..)`, whose pages fill themselves from
//! `handdata`, `eqmodel`, `engine` and `treeconfig` (`TreeConfigPage.a(JsonObject,
//! JsonObject)`: the configuration named by `id` evaluates its script and then
//! `NAME = value;` for every entry of `settings`); `TreeConfigPage.a()` writes
//! `treeconfig` back from the same configurations (`SimplePreflopConfig`,
//! `GeneralPreflopConfig`, `PostflopSimpleConfig`, `PostflopGeneralConfig`).

use super::treeschema::{postflop_schema, variant};
use super::{tree_schema, NashArgs};
use crate::Output;
use theta_preflop::betting::{ActionKind, AnteType, HandSetup, Position, RakeType, Straddle};
use theta_preflop::grain::Grain;
use theta_preflop::jmath;
use theta_preflop::nash::{Bounty, EquityModel};
use theta_preflop::tree::notation::Unit;
use theta_preflop::tree::{BasicPostflop, GeneralPostflop, GeneralRules, PostflopCommon, PostflopRules, PostflopSizings, SimpleRules, Sizings, TreeRules};
use theta_library::jfmt::{double_to_string, DecimalFormat};
use serde::Deserialize;
use serde_json::{json, Map, Value};

/// HRC's message for a hand whose tree was built by a script.
const SCRIPTED: &str = "The selected hand was built with a script.\n\nThe bet sizing setup can not be restored from this \
                        file, please manually configure bet sizing.";
/// ... and for a file without `treeconfig`.
const OLDER: &str = "The selected hand was initially created with an older version of HRC.\n\nThe bet sizing setup can \
                     not be restored from this file, please manually configure bet sizing. Other settings will be restored.";

// ---------------------------------------------------------------------------
// Sizing notation as HRC's pages write it
// ---------------------------------------------------------------------------

/// `Math.round(x * 10000.0) / 10000.0`, as `Double.toString` prints it.
fn four_places(x: f64) -> String {
    double_to_string(jmath::round(x * 10000.0) as f64 / 10000.0)
}

/// `new DecimalFormat("#.###")`.
fn three_places(x: f64) -> String {
    DecimalFormat::new("0.###").format(x)
}

/// `SizingNotation.a(String)` (`qw`): the text HRC's preflop pages keep for a
/// sizing, e.g. `"2.5bb + 1.0bb, all-in"`.
pub(crate) fn preflop_notation(sizings: &Sizings) -> String {
    let term = |&(unit, x): &(Unit, f64)| match unit {
        Unit::BigBlinds => format!("{}bb", four_places(x)),
        Unit::Times => format!("{}x", four_places(x)),
        Unit::Pot => format!("{}%", double_to_string(jmath::round(x * 1000.0) as f64 / 10.0)),
        _ => "all-in".to_string(),
    };
    let sizes: Vec<String> = sizings.terms().iter().map(|s| s.iter().map(term).collect::<Vec<_>>().join(" + ")).collect();
    sizes.join(", ")
}

/// `SizingNotation.b(String)`: the same for a postflop sizing; `-` for none.
pub(crate) fn postflop_notation(sizings: &PostflopSizings) -> String {
    let text = sizings.text().trim();
    if text.is_empty() || text == "-" || text == "none" {
        return "-".to_string();
    }
    let term = |&(unit, x): &(Unit, f64)| match unit {
        Unit::GeometricHint => format!("{}g", three_places(x * 100.0)),
        Unit::Pot => format!("{}%", three_places(x * 100.0)),
        Unit::Geometric => format!("{}e", x as i64),
        Unit::Times => format!("{}x", four_places(x)),
        Unit::BigBlinds => format!("{}bb", four_places(x)),
        Unit::AllIn => "all-in".to_string(),
    };
    sizings.terms().iter().map(term).collect::<Vec<_>>().join(", ")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizingArgs {
    #[serde(default)]
    preflop: Option<Vec<String>>,
    #[serde(default)]
    postflop: Option<Vec<String>>,
}

pub fn sizing_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "preflop": {"type": "array", "items": {"type": "string"}, "description": "Texts in preflop sizing notation (\"2.5bb + 1bb, 3x, 90%, all-in\")."},
            "postflop": {"type": "array", "items": {"type": "string"}, "description": "Texts in postflop sizing notation (\"66%, 50g, 2e, 2.5x, 3bb, all-in\", \"-\")."}
        }
    })
}

/// The check and the rewriting HRC's betting setup pages apply to a sizing
/// field (`qw`): whether the text is a sizing, and the notation the page
/// keeps for it.
pub fn sizing(a: SizingArgs) -> Result<Output, String> {
    if a.preflop.is_none() && a.postflop.is_none() {
        return Err("missing field: give `preflop` and/or `postflop`".into());
    }
    let mut text = String::new();
    let mut check = |texts: &[String], notation: &dyn Fn(&str) -> (Option<String>, bool)| -> Vec<Value> {
        texts
            .iter()
            .map(|t| {
                let (notation, valid) = notation(t);
                text.push_str(&format!("{t:?} -> {}\n", notation.as_deref().unwrap_or("not a sizing")));
                json!({"text": t, "notation": notation, "valid": valid})
            })
            .collect()
    };
    let mut value = Map::new();
    if let Some(texts) = &a.preflop {
        let list = check(texts, &|t| {
            let parsed = Sizings::parse(t).ok();
            // The page's validator refuses an empty field; the notation of one is all-in, and
            // that of blanks no size at all (which no tree of the port can be built with).
            if !t.is_empty() && t.trim().is_empty() {
                return (Some(String::new()), false);
            }
            (parsed.as_ref().map(preflop_notation), parsed.is_some() && !t.trim().is_empty())
        });
        value.insert("preflop".into(), Value::Array(list));
    }
    if let Some(texts) = &a.postflop {
        let list = check(texts, &|t| {
            let trimmed = t.trim();
            let valid = !trimmed.is_empty() && PostflopSizings::parse(t).is_ok();
            (PostflopSizings::parse(trimmed).ok().map(|s| postflop_notation(&s)), valid)
        });
        value.insert("postflop".into(), Value::Array(list));
    }
    Ok(Output { json: Value::Object(value), text: text.trim_end().to_string() })
}

// ---------------------------------------------------------------------------
// Rules to `treeconfig`
// ---------------------------------------------------------------------------

/// A sizing that may be null in HRC's script.
fn size(sizings: &Sizings) -> Value {
    if sizings.is_null() {
        Value::Null
    } else {
        json!(preflop_notation(sizings))
    }
}

fn optional_size(sizings: &Option<Sizings>) -> Value {
    sizings.as_ref().map_or(Value::Null, size)
}

/// An object as Gson writes a map: members that are null are left out.
fn object(members: Vec<(&str, Value)>) -> Value {
    Value::Object(members.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.to_string(), v)).collect())
}

fn simple_settings(r: &SimpleRules) -> Value {
    object(vec![
        ("ALLOWED_FLATS_PER_RAISE", json!(r.flats)),
        ("ALLOW_SB_COMPLETE", json!(r.sb_complete)),
        ("PREFLOP_ALLIN_THRESHOLD", json!(r.allin_threshold)),
        ("PREFLOP_SIZES", Value::Array(r.sizes.iter().map(optional_size).collect())),
    ])
}

fn general_settings(r: &GeneralRules) -> Value {
    object(vec![
        ("ALLOWED_FLATS_PER_RAISE", json!(r.flats)),
        ("ALLOW_COLD_CALLS", json!(r.cold_calls)),
        ("ALLOW_FLATS_CLOSING_ACTION", json!(r.flats_closing_action)),
        ("ALLOW_SB_COMPLETE", json!(r.sb_complete)),
        ("PREFLOP_ADD_ALLIN_SPR", json!(r.add_allin_spr)),
        ("PREFLOP_ALLIN_THRESHOLD", json!(r.allin_threshold)),
        ("SIZES_3BET_BB_VS_OTHER", optional_size(&r.threebet_bb_vs_other)),
        ("SIZES_3BET_BB_VS_SB", optional_size(&r.threebet_bb_vs_sb)),
        ("SIZES_3BET_IP", size(&r.threebet_ip)),
        ("SIZES_3BET_OOP", optional_size(&r.threebet_oop)),
        ("SIZES_3BET_SB_VS_BB", optional_size(&r.threebet_sb_vs_bb)),
        ("SIZES_3BET_SB_VS_OTHER", optional_size(&r.threebet_sb_vs_other)),
        ("SIZES_4BET_IP", size(&r.fourbet_ip)),
        ("SIZES_4BET_OOP", size(&r.fourbet_oop)),
        ("SIZES_5BET_IP", size(&r.fivebet_ip)),
        ("SIZES_5BET_OOP", size(&r.fivebet_oop)),
        ("SIZES_OPEN_BB", size(&r.open_bb)),
        ("SIZES_OPEN_BB_VS_SB", size(&r.open_bb_vs_sb)),
        ("SIZES_OPEN_BU", size(&r.open_bu)),
        ("SIZES_OPEN_OTHERS", size(&r.open_others)),
        ("SIZES_OPEN_SB", size(&r.open_sb)),
    ])
}

/// The settings of both postflop configurations, sorted by name with `own`.
fn postflop_settings(mut own: Vec<(&'static str, Value)>, c: &PostflopCommon) -> Value {
    own.extend([
        ("POSTFLOP_ADD_ALLIN_SPR", json!(c.add_allin_spr)),
        ("POSTFLOP_ALLOW_DONK", json!(c.allow_donk)),
        ("POSTFLOP_ALLOW_DONK_PREV_AGGRESSION", json!(c.allow_donk_prev_aggression)),
        ("POSTFLOP_FORCE_CHECKDOWN_AFTER", json!(c.force_checkdown_after)),
        ("POSTFLOP_MAX_BETS_PER_STREET", json!(c.max_bets_per_street)),
    ]);
    // A `TreeMap`: by name.
    own.sort_by(|a, b| a.0.cmp(b.0));
    object(own)
}

fn basic_settings(r: &BasicPostflop) -> Value {
    postflop_settings(
        vec![
            ("POSTFLOP_GEO", json!(r.geo)),
            ("POSTFLOP_ADD_FLOP_BET_POT", json!(r.flop_bet_pot)),
            ("POSTFLOP_ADD_FLOP_RAISE_POT", json!(r.flop_raise_pot)),
            ("POSTFLOP_ADD_FLOP_CBET_POT", json!(r.flop_cbet_pot)),
            ("POSTFLOP_ADD_FLOP_DONK_POT", json!(r.flop_donk_pot)),
        ],
        &r.common,
    )
}

fn general_postflop_settings(r: &GeneralPostflop) -> Value {
    let pair = |p: &[Option<PostflopSizings>; 2]| -> Value {
        Value::Array(p.iter().map(|s| s.as_ref().map_or(Value::Null, |s| json!(postflop_notation(s)))).collect())
    };
    postflop_settings(
        vec![
            ("POSTFLOP_FLOP_BET", pair(&r.flop_bet)),
            ("POSTFLOP_FLOP_RAISE", pair(&r.flop_raise)),
            ("POSTFLOP_FLOP_DONK", pair(&r.flop_donk)),
            ("POSTFLOP_TURN_BET", pair(&r.turn_bet)),
            ("POSTFLOP_TURN_RAISE", pair(&r.turn_raise)),
            ("POSTFLOP_TURN_DONK", pair(&r.turn_donk)),
            ("POSTFLOP_RIVER_BET", pair(&r.river_bet)),
            ("POSTFLOP_RIVER_RAISE", pair(&r.river_raise)),
            ("POSTFLOP_RIVER_DONK", pair(&r.river_donk)),
            ("POSTFLOP_LOW_SPR_THRESHOLD", json!(r.low_spr_threshold)),
            ("POSTFLOP_LOW_SPR_BET", pair(&r.low_spr_bet)),
            ("POSTFLOP_LOW_SPR_RAISE", pair(&r.low_spr_raise)),
        ],
        &r.common,
    )
}

/// `treeconfig` as `TreeConfigPage.a()` writes it: `basic` for a push-or-fold
/// tree, `ui` with the two configurations and their settings, `scripted` for
/// everything HRC's pages cannot describe (a script; push or fold with
/// betting after the flop).
pub(crate) fn treeconfig(rules: &TreeRules, postflop: &PostflopRules) -> Value {
    let preflop = match rules {
        TreeRules::PushFold if *postflop == PostflopRules::Off => return json!({"mode": "basic"}),
        TreeRules::Simple(r) => json!({"settings": simple_settings(r), "id": "preflop.settings.simple"}),
        TreeRules::General(r) => json!({"settings": general_settings(r), "id": "preflop.settings.general"}),
        _ => return json!({"mode": "scripted"}),
    };
    let postflop = match postflop {
        PostflopRules::Off => json!({"id": "postflop.settings.off"}),
        PostflopRules::Basic(r) => json!({"settings": basic_settings(r), "id": "postflop.settings.simple"}),
        PostflopRules::General(r) => json!({"settings": general_postflop_settings(r), "id": "postflop.settings.general"}),
        PostflopRules::Custom(_) => return json!({"mode": "scripted"}),
    };
    json!({"mode": "ui", "preflop": preflop, "postflop": postflop})
}

/// `treeconfig` of a postflop calculation. Its wizard (`PostflopSetupWizard`)
/// has no preflop tab and writes whatever preflop configuration the page
/// class last had; here a calculation without preflop rules gets HRC's
/// "Simple" configuration at its defaults (every size all-in), which nothing reads.
pub(crate) fn treeconfig_subtree(rules: &TreeRules, postflop: &PostflopRules) -> Value {
    match rules {
        TreeRules::PushFold => treeconfig(&TreeRules::Simple(SimpleRules::default()), postflop),
        rules => treeconfig(rules, postflop),
    }
}

// ---------------------------------------------------------------------------
// `treeconfig` to arguments
// ---------------------------------------------------------------------------

/// A preflop sizing as HRC's page shows it after loading (`qw.a(String)` on
/// the script's value): the notation of what the text parses to.
fn normalised(value: &Value, key: &str) -> Result<Value, String> {
    match value {
        Value::Null => Ok(Value::Null),
        Value::String(text) => Ok(json!(preflop_notation(&Sizings::parse(text).map_err(|e| format!("{key}: {e}"))?))),
        Value::Array(list) => Ok(Value::Array(list.iter().map(|v| normalised(v, key)).collect::<Result<_, _>>()?)),
        other => Err(format!("{key}: {other} is not a sizing")),
    }
}

/// The arguments of one configuration: the type and every setting of its
/// schema, from `settings` (names in upper case) or else the default, which
/// is what HRC's script leaves it at.
fn configuration(properties: &Map<String, Value>, kind: &str, settings: Option<&Value>) -> Result<Value, String> {
    let mut out = Map::new();
    out.insert("type".into(), json!(kind));
    for (key, property) in properties.iter().filter(|(key, _)| *key != "type") {
        let given = settings.and_then(|s| s.get(key.to_uppercase()));
        // The bet caps (port only) are left out where the file has none.
        if given.is_none() && super::caps::KEYS.contains(&key.as_str()) {
            continue;
        }
        let value = given.unwrap_or(&property["default"]);
        let sizing = key.starts_with("sizes_") || key == "preflop_sizes";
        out.insert(key.clone(), if sizing { normalised(value, key)? } else { value.clone() });
    }
    Ok(Value::Object(out))
}

/// `tree` and `postflop` of the `nash` operation from a `treeconfig`, and
/// what could not be restored (HRC's messages).
fn tree_arguments(settings: &Value, monte_carlo: bool, out: &mut Map<String, Value>, notes: &mut Vec<String>) -> Result<bool, String> {
    let Some(config) = settings.get("treeconfig").filter(|c| !c.is_null()) else {
        notes.push(OLDER.to_string());
        return Ok(false);
    };
    match config["mode"].as_str() {
        Some("basic") => {
            out.insert("tree".into(), json!({"type": "push_fold"}));
            return Ok(true);
        }
        Some("ui") => {}
        Some("scripted") => {
            notes.push(SCRIPTED.to_string());
            return Ok(false);
        }
        other => return Err(format!("treeconfig has the unknown mode {other:?}")),
    }
    let (tree, postflop) = (tree_schema(), postflop_schema());
    if let Some(preflop) = config.get("preflop").filter(|p| !p.is_null()) {
        let kind = match preflop["id"].as_str() {
            Some("preflop.settings.simple") => Some("simple"),
            Some("preflop.settings.general") => Some("general"),
            // HRC keeps the configuration its page had.
            _ => None,
        };
        match kind {
            Some(kind) => {
                let properties = variant(&tree, kind).expect("a tree variant");
                out.insert("tree".into(), configuration(properties, kind, preflop.get("settings"))?);
            }
            None => notes.push(format!("unknown preflop configuration {}; the tree is left at its default", preflop["id"])),
        }
    }
    if let Some(after) = config.get("postflop").filter(|p| !p.is_null()) {
        let kind = match after["id"].as_str() {
            Some("postflop.settings.off") => Some("off"),
            Some("postflop.settings.simple") => Some("basic"),
            Some("postflop.settings.general") => Some("general"),
            _ => None,
        };
        match kind {
            // HRC's file names a postflop configuration for hands of the enumerated engine too
            // (the one its page last had); that engine has no betting after the flop.
            Some(kind) if kind != "off" && !monte_carlo => {
                notes.push(format!("the file's postflop configuration ({kind}) is left out: the enumerated engine stops at the flop"));
            }
            Some("off") => {
                out.insert("postflop".into(), json!({"type": "off"}));
            }
            Some(kind) => {
                let properties = variant(&postflop, kind).expect("a postflop variant");
                out.insert("postflop".into(), configuration(properties, kind, after.get("settings"))?);
            }
            None => notes.push(format!("unknown postflop configuration {}; postflop is left at its default", after["id"])),
        }
    }
    Ok(true)
}

fn bounty_arguments(bounty: &Option<Bounty>, out: &mut Map<String, Value>) {
    match bounty {
        None => {}
        Some(Bounty::Knockout(amount)) => {
            out.insert("bounty".into(), json!({"type": "knockout", "amount": amount}));
        }
        Some(Bounty::Progressive { bounties, factor }) => {
            out.insert("bounty".into(), json!({"type": "progressive", "bounties": bounties, "factor": factor}));
        }
    }
}

fn equity_arguments(model: &EquityModel, grain: Grain) -> Value {
    let chips = |units: i64| json!(grain.chips(units));
    let mut out = Map::new();
    match model {
        EquityModel::ChipEv { rake } => {
            out.insert("model".into(), json!("chip_ev"));
            if let Some(rake) = rake {
                let kind = match rake.kind {
                    RakeType::NoFlopNoDrop => "no_flop_no_drop",
                    RakeType::GgNetwork => "gg_network",
                    RakeType::Full => "full",
                };
                out.insert("rake".into(), json!({"fraction": rake.fraction, "cap": chips(rake.cap), "type": kind}));
            }
        }
        EquityModel::Milestone { seats, seat_value, extra, target } => {
            out.insert("model".into(), json!("satellite"));
            out.insert("seats".into(), json!(seats));
            out.insert("seat_value".into(), json!(seat_value));
            out.insert("extra".into(), json!(extra));
            out.insert("milestone".into(), json!({"target": grain.outer(*target)}));
        }
        EquityModel::Continuation { payouts, options, .. } => {
            out.insert("model".into(), json!("continuation"));
            out.insert("payouts".into(), json!(payouts));
            for (k, v) in [("players", options.players), ("steps", options.steps), ("max_active", options.max_active)] {
                if v != 0 {
                    out.insert(k.into(), json!(v));
                }
            }
        }
        EquityModel::Icm { payouts, bounty } => {
            out.insert("model".into(), json!("icm"));
            out.insert("payouts".into(), json!(payouts));
            bounty_arguments(bounty, &mut out);
        }
        EquityModel::MttIcm { payouts, other_stacks, bounty, other_bounty, method } => {
            out.insert("model".into(), json!("mtt_icm"));
            match method {
                theta_preflop::mtt_de::MttMethod::Auto => {}
                theta_preflop::mtt_de::MttMethod::Hrc => {
                    out.insert("method".into(), json!("hrc"));
                }
                theta_preflop::mtt_de::MttMethod::De => {
                    out.insert("method".into(), json!("de"));
                }
            }
            out.insert("payouts".into(), json!(payouts));
            out.insert("other_stacks".into(), json!(other_stacks.iter().map(|&s| grain.outer(s)).collect::<Vec<_>>()));
            bounty_arguments(bounty, &mut out);
            out.insert("other_bounty".into(), json!(other_bounty));
        }
        EquityModel::Fgs { payouts, bounty, depth, depth_3way, next_level } => {
            out.insert("model".into(), json!("fgs"));
            out.insert("payouts".into(), json!(payouts));
            out.insert("depth".into(), json!(depth));
            out.insert("depth_3way".into(), json!(depth_3way));
            if let Some(level) = next_level {
                out.insert(
                    "next_level".into(),
                    json!({
                        "at_depth": level.at_depth,
                        "big_blind": chips(level.big_blind),
                        "small_blind": chips(level.small_blind),
                        "ante": chips(level.ante),
                    }),
                );
            }
            bounty_arguments(bounty, &mut out);
        }
    }
    Value::Object(out)
}

/// The `subtree` argument of a postflop calculation's settings: its board,
/// the actions before it as `start` takes them (forced calls and street
/// changes are implied there) and each player's range.
fn subtree_arguments(setup: &HandSetup, subtree: &Value) -> Result<Value, String> {
    let board = subtree["board"].as_str().ok_or("the subtree has no board")?;
    let sequence = subtree["sequence"].as_array().ok_or("the subtree has no sequence")?;
    let mut pos = Position::new(setup);
    let mut tokens = Vec::new();
    while pos.actions.len() < sequence.len() {
        // What `start` plays by itself.
        loop {
            match pos.actor {
                None if pos.state.street < 3 => pos = pos.next_street(),
                Some(actor) if pos.state.is_all_in(actor) => pos = pos.call(),
                _ => break,
            }
        }
        if pos.actions.len() >= sequence.len() {
            break;
        }
        let entry = &sequence[pos.actions.len()];
        let actor = pos.actor.ok_or("the subtree's sequence goes on after the hand is over")?;
        if entry["player"].as_u64() != Some(actor as u64) {
            return Err(format!("the subtree's sequence has player {} act where seat {actor} is to act", entry["player"]));
        }
        let before = pos.actions.len();
        pos = match entry["type"].as_str() {
            Some("F") => pos.fold(),
            Some("X") if pos.can_check() => pos.check(),
            Some("C") => pos.call(),
            Some("R") if pos.may_have_raised() => pos.raise_as_given(entry["amount"].as_i64().ok_or("a raise of the subtree's sequence has no amount")?),
            other => return Err(format!("the subtree's sequence has the action {other:?} where it is not possible")),
        };
        let done = pos.actions[before];
        tokens.push(match done.kind {
            ActionKind::Fold => "F".to_string(),
            ActionKind::Check => "X".to_string(),
            ActionKind::Call => "C".to_string(),
            ActionKind::Raise => done.to_string(),
        });
    }
    let ranges: Vec<Value> =
        (0..setup.players()).map(|p| subtree["players"][p.to_string()]["range"].as_str().map_or(Value::Null, |r| json!(r))).collect();
    Ok(json!({"board": board, "start": tokens.join(", "), "ranges": ranges}))
}

/// The `abstraction` argument that names the abstractions of the settings.
fn abstraction_argument(settings: &Value) -> Option<String> {
    let list = settings["engine"]["configuration"]["abstractions"].as_array()?;
    let subtree = settings.get("subtree").is_some_and(|s| !s.is_null());
    let mut names = Vec::new();
    for street in 1..=3 {
        let entry = list.iter().find(|e| e["street"] == street)?;
        let buckets = entry["buckets"].as_i64()?;
        names.push(if !subtree {
            buckets.to_string()
        } else if buckets == 0 {
            "off".to_string()
        } else if buckets > 0 {
            "ir".to_string()
        } else {
            entry["id"].as_str()?.to_string()
        });
    }
    Some(names.join(","))
}

/// The arguments of `nash` that set up the hand of a `settings.json`, and
/// notes on what the file does not say. `restored` is false when the bet
/// sizing could not be taken over (HRC then says so and leaves its pages as
/// they are).
pub(crate) fn arguments_of(settings: &Value) -> Result<(Value, Vec<String>, bool), String> {
    if settings.get("handdata").is_none() {
        // StartHandFromSaveFileCommand's test of a `.json`.
        return Err(theta_runtime::fault::said::file_unreadable("This file").text("The selected file is not a valid hand configuration."));
    }
    let (setup, mut model) = theta_hrc::settings::hand_of(settings)?;
    // A new hand from a file that names no method of tournament ICM takes today's automatic one.
    if let EquityModel::MttIcm { method, .. } = &mut model {
        if !theta_hrc::settings::names_mtt_method(settings) {
            *method = theta_preflop::mtt_de::MttMethod::Auto;
        }
    }
    let chips = |units: i64| json!(setup.grain.chips(units));
    let mut out = Map::new();
    let mut notes = Vec::new();
    out.insert("stacks".into(), Value::Array(setup.stacks.iter().map(|&s| chips(s)).collect()));
    out.insert("big_blind".into(), chips(setup.big_blind));
    out.insert("small_blind".into(), chips(setup.small_blind));
    out.insert("ante".into(), chips(setup.ante));
    let ante_type = match setup.ante_type {
        AnteType::Regular => "regular",
        AnteType::BigBlindAnteFirst => "bb_ante_first",
        AnteType::BigBlindBlindFirst => "bb_blind_first",
    };
    out.insert("ante_type".into(), json!(ante_type));
    let straddle = match setup.straddle {
        Straddle::Off => "off",
        Straddle::Single => "single",
        Straddle::Double => "double",
        Straddle::Button => "button",
    };
    out.insert("straddle".into(), json!(straddle));
    if setup.splash != 0 {
        out.insert("splash".into(), chips(setup.splash));
    }
    out.insert("skip_sb".into(), json!(setup.skip_sb));
    out.insert("moving_button".into(), json!(setup.moving_button));
    out.insert("equity".into(), equity_arguments(&model, setup.grain));
    // `TreeMode.a(JsonObject)`: anything but "montecarlo" is the enumerated engine, three to a pot.
    let engine = &settings["engine"];
    let monte_carlo = engine["type"] == "montecarlo";
    out.insert("engine".into(), json!(if monte_carlo { "monte_carlo" } else { "enumerated" }));
    if monte_carlo {
        if let Some(max) = engine["maxactive"].as_u64() {
            out.insert("max_active".into(), json!(max));
        }
    }
    let restored = tree_arguments(settings, monte_carlo, &mut out, &mut notes)?;
    let subtree = settings.get("subtree").filter(|s| !s.is_null());
    let postflop_on = out.get("postflop").is_some_and(|p| p["type"] != "off");
    if monte_carlo && (postflop_on || subtree.is_some()) {
        if let Some(abstraction) = abstraction_argument(settings) {
            out.insert("abstraction".into(), json!(abstraction));
        }
    }
    if let Some(subtree) = subtree {
        match subtree_arguments(&setup, subtree) {
            Ok(arguments) => {
                out.insert("subtree".into(), arguments);
                notes.push(
                    "a postflop calculation: \"subtree\" has its board, the actions before it and the ranges (HRC's wizard \
                     starts a new whole hand from such a file and drops them)"
                        .to_string(),
                );
            }
            Err(e) => notes.push(format!("the postflop calculation's start could not be taken over: {e}")),
        }
    }
    Ok((Value::Object(out), notes, restored))
}

// ---------------------------------------------------------------------------
// Arguments to settings
// ---------------------------------------------------------------------------

/// The hand of `nash` arguments, counted as finely as its amounts need ([`super::amounts`]).
pub(crate) fn hand_of_arguments(a: &NashArgs) -> Result<HandSetup, String> {
    let grain = super::amounts::grain(a)?;
    if a.stacks.len() < 2 {
        return Err(theta_runtime::fault::said::players().text("Enter two or more stacks"));
    }
    let units = |chips: f64| grain.units(chips);
    let mut setup = HandSetup::new(a.stacks.iter().map(|&s| units(s)).collect(), units(a.big_blind), units(a.small_blind), units(a.ante))
        .with_compat(theta_preflop::compat::mode())
        .with_grain(grain);
    setup.skip_sb = a.skip_sb;
    setup.moving_button = a.moving_button;
    setup.ante_type = a.ante_type.into();
    setup.straddle = match a.straddle {
        super::StraddleKind::Off => Straddle::Off,
        super::StraddleKind::Single => Straddle::Single,
        super::StraddleKind::Double => Straddle::Double,
        super::StraddleKind::Button => Straddle::Button,
    };
    super::check_straddle(&setup)?;
    setup.splash = units(a.splash);
    setup.caps = super::caps::of_arguments(&a.tree, &a.postflop, grain)?;
    Ok(setup)
}

/// The settings HRC's wizard would store for these `nash` arguments:
/// `handdata`, `eqmodel`, `treeconfig` and `engine`. This is HRC's "Hand
/// Config" file. Arguments that are not part of a hand's setup (iterations,
/// locks, save, ..) are checked and otherwise ignored.
pub(crate) fn settings_of(arguments: &Value) -> Result<Value, String> {
    let a: NashArgs = NashArgs::deserialize(arguments).map_err(|e| format!("invalid nash arguments: {e}"))?;
    let setup = hand_of_arguments(&a)?;
    let players = setup.players();
    let model = a.equity.into_model(players, setup.grain)?;
    let monte_carlo = a.engine == super::EngineArg::MonteCarlo;
    let (rules, postflop) = if matches!(a.tree, super::TreeArgs::Script { .. }) {
        // Only that a script built the tree is kept (HRC keeps the script's path in memory, not in the file).
        (TreeRules::Custom(theta_preflop::tree::custom::Custom::new(std::rc::Rc::new(NoRules))), PostflopRules::Off)
    } else {
        (a.tree.into_rules()?, a.postflop.into_rules()?)
    };
    if !monte_carlo && postflop != PostflopRules::Off {
        return Err("betting after the flop needs the monte_carlo engine".into());
    }
    let (handdata, eqmodel) = theta_hrc::settings::hand_settings(&setup, &model);
    let mut settings = json!({
        "handdata": handdata,
        "eqmodel": eqmodel,
        "treeconfig": super::caps::with_caps(treeconfig(&rules, &postflop), &setup.caps, setup.grain),
    });
    settings["engine"] = if monte_carlo {
        let mut engine = json!({"type": "montecarlo", "maxactive": a.max_active.unwrap_or(players)});
        if postflop != PostflopRules::Off && a.subtree.is_none() {
            let (_, configuration) = super::abstraction_for(&a.abstraction)?;
            if let Some(configuration) = configuration {
                engine["configuration"] = configuration;
            }
        }
        engine
    } else {
        json!({"type": "enumerated", "maxactive": 3})
    };
    Ok(settings)
}

/// Stands for a script whose text the settings do not keep.
struct NoRules;

impl theta_preflop::tree::custom::CustomRules for NoRules {
    fn sizings_preflop(&self, _: &Position) -> Vec<i64> {
        Vec::new()
    }
    fn can_flat_preflop(&self, _: &Position) -> bool {
        false
    }
    fn sizings_postflop(&self, _: &Position) -> Vec<i64> {
        Vec::new()
    }
    fn can_flat_postflop(&self, _: &Position) -> bool {
        false
    }
    fn has_next_street(&self, _: &Position) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// The operation
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandConfigArgs {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    settings: Option<Value>,
    #[serde(default)]
    nash: Option<Value>,
    #[serde(default)]
    save: Option<String>,
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "path": {
                "type": "string",
                "description": "A saved hand (.hrcz, .hrcv) or a hand config (.json): its settings are turned into nash arguments."
            },
            "settings": {
                "type": "object",
                "description": "The same from a settings object itself (the content of settings.json: handdata, eqmodel, treeconfig, engine)."
            },
            "nash": {
                "type": "object",
                "description": "The other direction: arguments of the nash operation, turned into the settings HRC's wizard would store for them."
            },
            "save": {
                "type": "string",
                "description": "Write the settings to this file as HRC's \"Hand Config\" (.json), which HRC's \"Start Hand from Save File\" and its default hand config preference read."
            }
        }
    })
}

/// The `settings.json` of a save file, or a hand config file itself.
fn read_settings(path: &str) -> Result<Value, String> {
    let read = |e: std::io::Error| format!("{path}: {e}");
    if path.to_ascii_lowercase().ends_with(".json") {
        let text = std::fs::read_to_string(path).map_err(read)?;
        return serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"));
    }
    // A .hrcz's settings.json, or a .theta file's settings.
    theta_hrc::files::settings_of_file(path).map_err(|e| if e.starts_with(path) { e } else { format!("{path}: {e}") })
}

/// The settings as HRC writes a hand config (`SaveFiles.a(McHandEditorInput, Path)`): pretty-printed JSON.
fn write_settings(path: &str, settings: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))
}

pub fn run(a: HandConfigArgs) -> Result<Output, String> {
    let sources = usize::from(a.path.is_some()) + usize::from(a.settings.is_some()) + usize::from(a.nash.is_some());
    if sources != 1 {
        return Err("missing field: give one of `path`, `settings` or `nash`".into());
    }
    if let Some(arguments) = &a.nash {
        let settings = settings_of(arguments)?;
        let mut value = json!({"settings": settings});
        let rounded = NashArgs::deserialize(arguments).map(|a| super::rounding_warnings(&a)).unwrap_or_default();
        if !rounded.is_empty() {
            value["warnings"] = Value::Array(rounded);
        }
        let mut text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
        if let Some(file) = &a.save {
            write_settings(file, &settings)?;
            value["saved"] = json!(file);
            text = format!("hand config written to {file}");
        }
        return Ok(Output { json: value, text });
    }
    let settings = match (&a.path, a.settings) {
        (Some(path), _) => read_settings(path)?,
        (None, Some(settings)) => settings,
        (None, None) => unreachable!("one source is given"),
    };
    let (arguments, notes, restored) = arguments_of(&settings)?;
    let mut value = json!({"nash": arguments, "tree_restored": restored, "notes": notes, "settings": settings});
    if let Some(path) = &a.path {
        // The wizard's title, "From <file name>".
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        value["name"] = json!(format!("From {name}"));
    }
    if let Some(file) = &a.save {
        write_settings(file, &settings)?;
        value["saved"] = json!(file);
    }
    let mut text = serde_json::to_string_pretty(&value["nash"]).map_err(|e| e.to_string())?;
    for note in &notes {
        text.push_str(&format!("\nnote: {}", note.replace("\n\n", " ")));
    }
    if let Some(file) = &a.save {
        text.push_str(&format!("\nhand config written to {file}"));
    }
    Ok(Output { json: value, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notation() {
        let pre = |t: &str| preflop_notation(&Sizings::parse(t).unwrap());
        assert_eq!(pre("2.5 + 1, 3x+1x, 90%, AI"), "2.5bb + 1.0bb, 3.0x + 1.0x, 90.0%, all-in");
        assert_eq!(pre(""), "all-in");
        assert_eq!(pre("2.33333bb"), "2.3333bb");
        let post = |t: &str| postflop_notation(&PostflopSizings::parse(t).unwrap());
        assert_eq!(post("66, 33.3333g, 2e, 2.5x, 3bb, ai"), "66%, 33.333g, 2e, 2.5x, 3.0bb, all-in");
        assert_eq!(post("0.5%"), "0.5%");
        assert_eq!(post("none"), "-");
        assert_eq!(post(""), "-");
    }

    /// Arguments, to settings, to arguments: the same hand.
    #[test]
    fn round_trip() {
        let arguments = json!({
            "stacks": [3000, 2500.5, 1800], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "bb_ante_first",
            "equity": {"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 5}},
            "engine": "monte_carlo", "max_active": 2, "abstraction": "classes", "iterations": 5,
            "tree": {"type": "general", "sizes_open_bu": "2bb+1", "sizes_3bet_oop": "4x", "allowed_flats_per_raise": [1, 1, 0, 0, 0]},
            "postflop": {"type": "general", "postflop_flop_bet": ["33, 75", "50g"], "postflop_turn_raise": ["ai", null]},
        });
        let settings = settings_of(&arguments).unwrap();
        assert_eq!(settings["treeconfig"]["mode"], "ui");
        assert_eq!(settings["treeconfig"]["preflop"]["settings"]["SIZES_OPEN_BU"], "2.0bb + 1.0bb");
        assert_eq!(settings["treeconfig"]["postflop"]["settings"]["POSTFLOP_FLOP_BET"], json!(["33%, 75%", "50g"]));
        assert_eq!(settings["treeconfig"]["postflop"]["settings"]["POSTFLOP_TURN_RAISE"], json!(["all-in", null]));
        assert_eq!(settings["engine"], json!({"type": "montecarlo", "maxactive": 2}));
        let (back, notes, restored) = arguments_of(&settings).unwrap();
        assert!(restored && notes.is_empty(), "{notes:?}");
        assert_eq!(back["stacks"], json!([3000.0, 2500.5, 1800.0]));
        assert_eq!(back["tree"]["sizes_3bet_oop"], "4.0x");
        assert_eq!(back["tree"]["sizes_3bet_ip"], "2.5x + 1.0x");
        assert_eq!(back["postflop"]["postflop_flop_bet"], json!(["33%, 75%", "50g"]));
        // ... and settings again are the same settings.
        let mut again = back.clone();
        again["abstraction"] = json!("classes");
        assert_eq!(settings_of(&again).unwrap(), settings);
        // What HRC's pages cannot express.
        let scripted = settings_of(&json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "tree": {"type": "script", "source": "x"}})).unwrap();
        assert_eq!(scripted["treeconfig"], json!({"mode": "scripted"}));
        let (_, notes, restored) = arguments_of(&scripted).unwrap();
        assert!(!restored && notes[0].contains("built with a script"));
        assert!(arguments_of(&json!({"eqmodel": {}})).unwrap_err().contains("not a valid hand configuration"));
    }
}
