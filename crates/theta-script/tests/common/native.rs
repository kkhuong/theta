//! The native rules of `theta-preflop` for a case of `re/harness/compare_script.py`
//! that uses HRC's own scripts: the settings carry the scripts' names.

use serde_json::Value;
use theta_preflop::tree::{
    BasicPostflop, GeneralPostflop, GeneralRules, PostflopRules, PostflopSizings, SimpleRules,
    Sizings, TreeRules,
};

pub fn tree_rules(input: &Value) -> TreeRules {
    let s = &input["preflopSettings"];
    let sizes = |v: &Value| Sizings::parse(v.as_str().unwrap()).unwrap();
    let flats = |v: &Value| -> Vec<u32> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u32)
            .collect()
    };
    match input["preflop"].as_str() {
        None => TreeRules::PushFold,
        Some("bundled:simple") => {
            let mut r = SimpleRules::default();
            if let Some(v) = s.get("PREFLOP_SIZES") {
                r.sizes = v
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| (!x.is_null()).then(|| sizes(x)))
                    .collect();
            }
            if let Some(v) = s.get("PREFLOP_ALLIN_THRESHOLD") {
                r.allin_threshold = v.as_f64().unwrap();
            }
            if let Some(v) = s.get("ALLOWED_FLATS_PER_RAISE") {
                r.flats = flats(v);
            }
            if let Some(v) = s.get("ALLOW_SB_COMPLETE") {
                r.sb_complete = v.as_bool().unwrap();
            }
            TreeRules::Simple(r)
        }
        Some("bundled:general") => {
            let mut r = GeneralRules::default();
            let set = |key: &str, field: &mut Sizings| {
                if let Some(v) = s.get(key) {
                    *field = if v.is_null() {
                        Sizings::null()
                    } else {
                        sizes(v)
                    };
                }
            };
            set("SIZES_OPEN_OTHERS", &mut r.open_others);
            set("SIZES_OPEN_BU", &mut r.open_bu);
            set("SIZES_OPEN_SB", &mut r.open_sb);
            set("SIZES_OPEN_BB", &mut r.open_bb);
            set("SIZES_OPEN_BB_VS_SB", &mut r.open_bb_vs_sb);
            set("SIZES_3BET_IP", &mut r.threebet_ip);
            set("SIZES_4BET_IP", &mut r.fourbet_ip);
            set("SIZES_4BET_OOP", &mut r.fourbet_oop);
            set("SIZES_5BET_IP", &mut r.fivebet_ip);
            set("SIZES_5BET_OOP", &mut r.fivebet_oop);
            let optional = |key: &str, field: &mut Option<Sizings>| {
                if let Some(v) = s.get(key) {
                    *field = v.as_str().map(|t| Sizings::parse(t).unwrap());
                }
            };
            optional("SIZES_3BET_OOP", &mut r.threebet_oop);
            optional("SIZES_3BET_BB_VS_SB", &mut r.threebet_bb_vs_sb);
            optional("SIZES_3BET_BB_VS_OTHER", &mut r.threebet_bb_vs_other);
            optional("SIZES_3BET_SB_VS_BB", &mut r.threebet_sb_vs_bb);
            optional("SIZES_3BET_SB_VS_OTHER", &mut r.threebet_sb_vs_other);
            if let Some(v) = s.get("PREFLOP_ALLIN_THRESHOLD") {
                r.allin_threshold = v.as_f64().unwrap();
            }
            if let Some(v) = s.get("PREFLOP_ADD_ALLIN_SPR") {
                r.add_allin_spr = v.as_f64().unwrap();
            }
            if let Some(v) = s.get("ALLOWED_FLATS_PER_RAISE") {
                r.flats = flats(v);
            }
            let flag = |key: &str, field: &mut bool| {
                if let Some(v) = s.get(key) {
                    *field = v.as_bool().unwrap();
                }
            };
            flag("ALLOW_COLD_CALLS", &mut r.cold_calls);
            flag("ALLOW_FLATS_CLOSING_ACTION", &mut r.flats_closing_action);
            flag("ALLOW_SB_COMPLETE", &mut r.sb_complete);
            TreeRules::General(r)
        }
        Some(other) => panic!("no native rules for {other}"),
    }
}

pub fn postflop_rules(input: &Value) -> PostflopRules {
    let s = &input["postflopSettings"];
    let basic_script = match input["postflop"].as_str() {
        None => return PostflopRules::Off,
        Some("bundled:postflop_basic") => true,
        Some("bundled:postflop_general") => false,
        Some(other) => panic!("no native rules for {other}"),
    };
    let numbers = |v: &Value| -> Vec<f64> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_f64().unwrap())
            .collect()
    };
    let (mut basic, mut general) = (BasicPostflop::default(), GeneralPostflop::default());
    let common = if basic_script {
        &mut basic.common
    } else {
        &mut general.common
    };
    if let Some(v) = s.get("POSTFLOP_ADD_ALLIN_SPR") {
        common.add_allin_spr = [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()];
    }
    if let Some(v) = s.get("POSTFLOP_ALLOW_DONK") {
        common.allow_donk = [v[0].as_bool().unwrap(), v[1].as_bool().unwrap()];
    }
    if let Some(v) = s.get("POSTFLOP_ALLOW_DONK_PREV_AGGRESSION") {
        common.allow_donk_prev_aggression = [v[0].as_bool().unwrap(), v[1].as_bool().unwrap()];
    }
    if let Some(v) = s.get("POSTFLOP_FORCE_CHECKDOWN_AFTER") {
        common.force_checkdown_after = v
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u8)
            .collect();
    }
    if let Some(v) = s.get("POSTFLOP_MAX_BETS_PER_STREET") {
        common.max_bets_per_street = [v[0].as_i64().unwrap() as i32, v[1].as_i64().unwrap() as i32];
    }
    if basic_script {
        let lists = |key: &str, field: &mut [Vec<f64>; 2]| {
            if let Some(v) = s.get(key) {
                *field = [numbers(&v[0]), numbers(&v[1])];
            }
        };
        lists("POSTFLOP_GEO", &mut basic.geo);
        lists("POSTFLOP_ADD_FLOP_BET_POT", &mut basic.flop_bet_pot);
        lists("POSTFLOP_ADD_FLOP_RAISE_POT", &mut basic.flop_raise_pot);
        lists("POSTFLOP_ADD_FLOP_CBET_POT", &mut basic.flop_cbet_pot);
        lists("POSTFLOP_ADD_FLOP_DONK_POT", &mut basic.flop_donk_pot);
        PostflopRules::Basic(basic)
    } else {
        let sizes = |key: &str, field: &mut [Option<PostflopSizings>; 2]| {
            if let Some(v) = s.get(key) {
                *field = [0, 1].map(|i| v[i].as_str().map(|t| PostflopSizings::parse(t).unwrap()));
            }
        };
        sizes("POSTFLOP_FLOP_BET", &mut general.flop_bet);
        sizes("POSTFLOP_FLOP_RAISE", &mut general.flop_raise);
        sizes("POSTFLOP_FLOP_DONK", &mut general.flop_donk);
        sizes("POSTFLOP_TURN_BET", &mut general.turn_bet);
        sizes("POSTFLOP_TURN_RAISE", &mut general.turn_raise);
        sizes("POSTFLOP_TURN_DONK", &mut general.turn_donk);
        sizes("POSTFLOP_RIVER_BET", &mut general.river_bet);
        sizes("POSTFLOP_RIVER_RAISE", &mut general.river_raise);
        sizes("POSTFLOP_RIVER_DONK", &mut general.river_donk);
        sizes("POSTFLOP_LOW_SPR_BET", &mut general.low_spr_bet);
        sizes("POSTFLOP_LOW_SPR_RAISE", &mut general.low_spr_raise);
        if let Some(v) = s.get("POSTFLOP_LOW_SPR_THRESHOLD") {
            general.low_spr_threshold = [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()];
        }
        PostflopRules::General(general)
    }
}
