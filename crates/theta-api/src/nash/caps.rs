//! Bet caps of live cash games as arguments (port only, not in HRC; see
//! [`theta_preflop::tree::caps`]): `max_bet`, `max_bet_total`,
//! `max_raises_per_street`, `bet_increment` and `min_bet` in `tree`
//! (preflop), the same with a `postflop_`
//! prefix in `postflop` (or in a `script` tree, which has no `postflop`).
//!
//! In a hand's settings they are kept, in the caller's chips, with the other settings of HRC's
//! betting setup pages, in upper case (`MAX_BET`, `POSTFLOP_MAX_BET`, ..).
//! HRC hands each setting to the configuration's script as `NAME = value;`
//! (`ScriptConfigBase.a(JsonObject)`, `ScriptSources.a(JsonObject)`), where
//! a name the script does not use changes nothing, and writes back only its
//! own settings: HRC opens such a file without the caps.

use super::{PostflopArgs, TreeArgs};
use theta_preflop::grain::Grain;
use theta_preflop::tree::caps::{BetCaps, StreetCaps};
use serde_json::{json, Value};

/// The names of the settings, preflop and postflop.
pub(crate) const KEYS: [&str; 10] = [
    "max_bet",
    "max_bet_total",
    "max_raises_per_street",
    "bet_increment",
    "min_bet",
    "postflop_max_bet",
    "postflop_max_bet_total",
    "postflop_max_raises_per_street",
    "postflop_bet_increment",
    "postflop_min_bet",
];

/// The settings of one kind of street, as given: max bet, max total, max raises, increment, min bet.
type Given = (Option<f64>, Option<f64>, Option<u32>, Option<f64>, Option<f64>);

fn street((max_bet, total, raises, increment, min_bet): Given, prefix: &str, grain: Grain) -> Result<StreetCaps, String> {
    let amount = |x: Option<f64>, name: &str| -> Result<Option<i64>, String> {
        match x {
            Some(x) if !(x.is_finite() && x > 0.0) => Err(format!("{prefix}{name} must be a positive number of chips")),
            Some(x) if grain.units(x) == 0 => Err(format!("{prefix}{name}: {x} is less than {} of a chip, the smallest amount this hand can hold", grain.smallest())),
            x => Ok(x.map(|x| grain.units(x))),
        }
    };
    Ok(StreetCaps {
        max_bet: amount(max_bet, "max_bet")?,
        max_bet_total: amount(total, "max_bet_total")?,
        max_raises: raises,
        bet_increment: amount(increment, "bet_increment")?,
        min_bet: amount(min_bet, "min_bet")?,
    })
}

/// The caps of each kind of street as the arguments give them, and the prefix of their names.
fn given(tree: &TreeArgs, postflop: &PostflopArgs) -> [(Given, &'static str); 2] {
    let mut out: [(Given, &'static str); 2] = [(Given::default(), ""), (Given::default(), "postflop_")];
    match tree {
        TreeArgs::PushFold => {}
        TreeArgs::Script {
            max_bet,
            max_bet_total,
            max_raises_per_street,
            bet_increment,
            min_bet,
            postflop_max_bet,
            postflop_max_bet_total,
            postflop_max_raises_per_street,
            postflop_bet_increment,
            postflop_min_bet,
            ..
        } => {
            out[0].0 = (*max_bet, *max_bet_total, *max_raises_per_street, *bet_increment, *min_bet);
            out[1].0 = (*postflop_max_bet, *postflop_max_bet_total, *postflop_max_raises_per_street, *postflop_bet_increment, *postflop_min_bet);
        }
        TreeArgs::Simple { max_bet, max_bet_total, max_raises_per_street, bet_increment, min_bet, .. }
        | TreeArgs::General { max_bet, max_bet_total, max_raises_per_street, bet_increment, min_bet, .. } => {
            out[0].0 = (*max_bet, *max_bet_total, *max_raises_per_street, *bet_increment, *min_bet);
        }
    }
    match postflop {
        PostflopArgs::Off | PostflopArgs::Realization { .. } | PostflopArgs::Leafnet { .. } => {}
        PostflopArgs::Basic { common: c, .. } | PostflopArgs::General { common: c, .. } => {
            out[1].0 =
                (c.postflop_max_bet, c.postflop_max_bet_total, c.postflop_max_raises_per_street, c.postflop_bet_increment, c.postflop_min_bet);
        }
    }
    out
}

/// The caps' amounts of chips, by name.
pub(crate) fn amounts(tree: &TreeArgs, postflop: &PostflopArgs) -> Vec<(String, f64)> {
    given(tree, postflop)
        .into_iter()
        .flat_map(|((bet, total, _, increment, min), prefix)| {
            [("max_bet", bet), ("max_bet_total", total), ("bet_increment", increment), ("min_bet", min)]
                .into_iter()
                .filter_map(move |(name, x)| Some((format!("{prefix}{name}"), x?)))
        })
        .collect()
}

/// The caps the `tree` and `postflop` arguments give, for a hand counted in `grain`.
pub(crate) fn of_arguments(tree: &TreeArgs, postflop: &PostflopArgs, grain: Grain) -> Result<BetCaps, String> {
    let [(preflop, a), (after, b)] = given(tree, postflop);
    Ok(BetCaps { preflop: street(preflop, a, grain)?, postflop: street(after, b, grain)? })
}

/// `treeconfig` with the caps among the settings of its configurations
/// (nothing is added without caps, or where HRC's pages cannot describe the tree).
pub(crate) fn with_caps(mut treeconfig: Value, caps: &BetCaps, grain: Grain) -> Value {
    let chips = |units: i64| json!(grain.chips(units));
    if caps.is_off() || treeconfig["mode"] != "ui" {
        return treeconfig;
    }
    for (part, prefix, c) in [("preflop", "", &caps.preflop), ("postflop", "POSTFLOP_", &caps.postflop)] {
        let Some(settings) = treeconfig.get_mut(part).and_then(|p| p.get_mut("settings")).and_then(Value::as_object_mut) else {
            continue;
        };
        if let Some(x) = c.max_bet {
            settings.insert(format!("{prefix}MAX_BET"), chips(x));
        }
        if let Some(x) = c.max_bet_total {
            settings.insert(format!("{prefix}MAX_BET_TOTAL"), chips(x));
        }
        if let Some(x) = c.max_raises {
            settings.insert(format!("{prefix}MAX_RAISES_PER_STREET"), json!(x));
        }
        if let Some(x) = c.bet_increment {
            settings.insert(format!("{prefix}BET_INCREMENT"), chips(x));
        }
        if let Some(x) = c.min_bet {
            settings.insert(format!("{prefix}MIN_BET"), chips(x));
        }
    }
    treeconfig
}

/// The schema of the settings of one kind of street.
pub(crate) fn schema(prefix: &str, street: &str) -> Vec<(String, Value)> {
    vec![
        (
            format!("{prefix}max_bet"),
            json!({
                "type": ["number", "null"], "exclusiveMinimum": 0, "default": null,
                "title": "Max bet (raise by)",
                "description": format!("Port only, not in HRC: the largest single bet {street}, in chips; a raise adds at \
                    most this much to the largest bet so far (a $300 cap: bet 300, raise to 600, re-raise to 900). Larger \
                    sizes become this one, and all-in is offered only when the stack is within it. null: no cap."),
            }),
        ),
        (
            format!("{prefix}max_bet_total"),
            json!({
                "type": ["number", "null"], "exclusiveMinimum": 0, "default": null,
                "title": "Max bet (raise to)",
                "description": format!("Port only, not in HRC: the most a player may put in on one street {street}, in \
                    chips (preflop with the blinds posted). With max_bet too, the tighter one applies. null: no cap."),
            }),
        ),
        (
            format!("{prefix}max_raises_per_street"),
            json!({
                "type": ["integer", "null"], "minimum": 0, "default": null,
                "title": "Max raises per street",
                "description": format!("Port only, not in HRC: raises allowed after the opening bet {street}; then only \
                    calls and folds. Preflop the blinds (and a straddle) are the opening bet, so 3 allows open, 3-bet and \
                    4-bet (Washington's \"bet and three raises\"). Every raise counts, an all-in for less too. null: no limit."),
            }),
        ),
        (
            format!("{prefix}bet_increment"),
            json!({
                "type": ["number", "null"], "exclusiveMinimum": 0, "default": null,
                "title": "Bet increment",
                "description": format!("Port only, not in HRC: bets and raises {street} go in steps of this many chips:                     every total bet or raised to is the nearest multiple, at least the smallest legal raise and at most                     the cap. An all-in for the exact stack stays. null: any amount."),
            }),
        ),
        (
            format!("{prefix}min_bet"),
            json!({
                "type": ["number", "null"], "exclusiveMinimum": 0, "default": null,
                "title": "Min bet",
                "description": format!("Port only, not in HRC: the smallest bet {street}, and the smallest raise over                     the largest bet so far, in chips, where it is more than the usual minimum (the largest blind or                     straddle, a full raise). null: the usual minimum."),
            }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_and_settings() {
        let tree: TreeArgs = serde_json::from_value(json!({"type": "simple", "max_bet": 300, "max_raises_per_street": 3})).unwrap();
        let postflop: PostflopArgs =
            serde_json::from_value(json!({"type": "basic", "postflop_max_bet": 300, "postflop_max_bet_total": 1000})).unwrap();
        let caps = of_arguments(&tree, &postflop, Grain::ONE).unwrap();
        assert_eq!(caps.preflop, StreetCaps { max_bet: Some(30_000), max_bet_total: None, max_raises: Some(3), ..StreetCaps::default() });
        assert_eq!(caps.postflop, StreetCaps { max_bet: Some(30_000), max_bet_total: Some(100_000), max_raises: None, ..StreetCaps::default() });
        let config = with_caps(json!({"mode": "ui", "preflop": {"settings": {}}, "postflop": {"settings": {}}}), &caps, Grain::ONE);
        assert_eq!(config["preflop"]["settings"], json!({"MAX_BET": 300.0, "MAX_RAISES_PER_STREET": 3}));
        assert_eq!(config["postflop"]["settings"], json!({"POSTFLOP_MAX_BET": 300.0, "POSTFLOP_MAX_BET_TOTAL": 1000.0}));
        let bad: TreeArgs = serde_json::from_value(json!({"type": "general", "max_bet": -1})).unwrap();
        assert!(of_arguments(&bad, &PostflopArgs::Off, Grain::ONE).unwrap_err().contains("max_bet"));
        assert!(of_arguments(&TreeArgs::PushFold, &PostflopArgs::Off, Grain::ONE).unwrap().is_off());
    }

    /// Arguments to a hand config and back keep the caps; without caps nothing is added.
    #[test]
    fn hand_config_both_directions() {
        let nash = json!({
            "stacks": [900, 900, 900], "big_blind": 3, "small_blind": 1, "ante": 0, "parts_of_a_chip": 100, "engine": "monte_carlo", "abstraction": "classes",
            "tree": {"type": "general", "max_bet": 300, "max_raises_per_street": 3},
            "postflop": {"type": "basic", "postflop_max_bet_total": 1000},
        });
        let settings = crate::call("hand_config", &json!({"nash": nash})).unwrap().json["settings"].clone();
        let tree = &settings["treeconfig"];
        assert_eq!(tree["preflop"]["settings"]["MAX_BET"], json!(300.0));
        assert_eq!(tree["preflop"]["settings"]["MAX_RAISES_PER_STREET"], json!(3));
        assert_eq!(tree["postflop"]["settings"]["POSTFLOP_MAX_BET_TOTAL"], json!(1000.0));
        assert!(tree["postflop"]["settings"].get("POSTFLOP_MAX_BET").is_none());
        let (setup, _) = theta_hrc::settings::hand_of(&settings).unwrap();
        assert_eq!(setup.caps.preflop, StreetCaps { max_bet: Some(30_000), max_bet_total: None, max_raises: Some(3), ..StreetCaps::default() });
        assert_eq!(setup.caps.postflop.max_bet_total, Some(100_000));
        let back = crate::call("hand_config", &json!({"settings": settings})).unwrap().json["nash"].clone();
        assert_eq!(back["tree"]["max_bet"], json!(300.0));
        assert_eq!(back["tree"]["max_raises_per_street"], json!(3));
        assert_eq!(back["postflop"]["postflop_max_bet_total"], json!(1000.0));
        assert!(back["tree"].get("max_bet_total").is_none() && back["postflop"].get("postflop_max_bet").is_none());

        let mut plain = nash.clone();
        plain["tree"] = json!({"type": "general"});
        plain["postflop"] = json!({"type": "basic"});
        let settings = crate::call("hand_config", &json!({"nash": plain})).unwrap().json["settings"].clone();
        let text = settings.to_string();
        assert!(!text.contains("MAX_BET\"") && !text.contains("MAX_RAISES_PER_STREET"));
        let back = crate::call("hand_config", &json!({"settings": settings})).unwrap().json["nash"].clone();
        assert!(KEYS.iter().all(|k| back["tree"].get(k).is_none() && back["postflop"].get(k).is_none()));
    }
}
