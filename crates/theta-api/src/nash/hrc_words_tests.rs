//! F16's deciding test (docs/design/one_hand_in_the_file_2027-01.md): are HRC's words of a hand, made from what the hand is built from (`Inputs`), the words the
//! file keeps today?

use super::{caps, handconfig, NashArgs};
use serde_json::{json, Value};
use theta_hrc::settings;
use theta_preflop::abstraction::Registry;
use theta_preflop::tree::TreeRules;
use theta_save::inputs::{Engine, FlopValues, Inputs};

/// HRC's words from `hand` alone.
fn made_of(hand: &Inputs) -> Result<Value, String> {
    let (setup, model) = hand.hand()?;
    let (handdata, eqmodel) = settings::hand_settings(&setup, &model);
    let tree = match hand.rules(None) {
        // (HRC counts push or fold only, so its words for raises that were counted are a script's.)
        Ok(rules)
            if hand.engine()? != Engine::MonteCarlo && rules.before != TreeRules::PushFold =>
        {
            json!({"mode": "scripted"})
        }
        Ok(rules) if hand.starts_later() => {
            handconfig::treeconfig_subtree(&rules.before, &rules.after)
        }
        Ok(rules) => handconfig::treeconfig(&rules.before, &rules.after),
        // (A script's rules are not in the file, and HRC's words say only that it was one.)
        Err(_) => json!({"mode": "scripted"}),
    };
    let mut words = json!({"handdata": handdata, "eqmodel": eqmodel, "treeconfig": caps::with_caps(tree, &setup.caps, setup.grain)});
    words["engine"] = match hand.engine()? {
        Engine::MonteCarlo => json!({"type": "montecarlo", "maxactive": hand.players_in_a_pot()}),
        Engine::Enumerated(..) => json!({"type": "enumerated", "maxactive": 3}),
    };
    if let Some(start) = &hand.start {
        let (board, line) = (
            theta_preflop::cards::Board::given(&start.board).map_err(|_| "no board")?,
            hand.line()?,
        );
        let active = theta_save::line::still_to_act(&setup, &line)?;
        let range = |hands: &Option<Vec<(f64, String)>>| {
            let hands = hands.iter().flatten().flat_map(|(weight, names)| {
                names.split(' ').map(move |name| {
                    if *weight == 1.0 {
                        name.to_string()
                    } else {
                        format!("{name}:{weight}")
                    }
                })
            });
            hands.collect::<Vec<_>>().join(", ")
        };
        let players: Vec<(bool, String)> = active
            .into_iter()
            .zip(start.hands.iter().map(range))
            .collect();
        words["subtree"] = settings::subtree_settings(&board, &line, &players);
        let engine = words
            .as_object_mut()
            .unwrap()
            .shift_remove("engine")
            .unwrap();
        words["engine"] = engine;
        let set = hand.groups()?.ok_or("no groups")?;
        let streets = hand.card_groups.as_ref().unwrap().by_street.iter().enumerate().map(|(at, street)| match street.made_by.as_str() {
            "off" => json!({"street": at + 1, "buckets": 0, "id": theta_preflop::abstraction::StreetConfig::off().id}),
            "table" => json!({"street": at + 1, "buckets": 0, "id": street.table}),
            rule => json!({"street": at + 1, "buckets": 0, "id": rule}),
        });
        let list: Vec<Value> = std::iter::once(json!({"street": 0, "buckets": 169}))
            .chain(streets)
            .collect();
        words["engine"]["configuration"] = json!({"abstractions": list});
        settings::write_bucket_counts(&mut words, &set, setup.players());
    } else if let Some(ids) = hand.tables() {
        let mut streets = vec![json!({"street": 0, "buckets": 169})];
        for (street, id) in (1..).zip(&ids) {
            streets.push(json!({"street": street, "buckets": Registry::global().require(id)?.buckets, "id": id}));
        }
        words["engine"]["configuration"] = json!({"abstractions": streets});
    }
    if hand.engine()? == Engine::MonteCarlo && !hand.starts_later() {
        words["engine"]["flopvalues"] = hand
            .flop_values()
            .map_or(Ok(json!({"type": "off"})), flop_values)?;
    }
    Ok(words)
}

fn flop_values(values: &FlopValues) -> Result<Value, String> {
    let mut said = json!(values);
    let given = said.as_object_mut().unwrap();
    let take = |given: &mut serde_json::Map<String, Value>, name: &str| {
        given.shift_remove(name).unwrap_or(Value::Null)
    };
    let (kind, rounds, nets, locks) = (
        take(given, "type"),
        take(given, "rounds"),
        take(given, "nets"),
        take(given, "nodelocks_in_rounds"),
    );
    take(given, "round_iterations");
    for (ours, theirs) in [("icm", "leafnet_icm"), ("three_way", "leafnet3")] {
        let value = take(given, ours);
        given.insert(theirs.into(), value);
    }
    given.insert("leafnet".into(), json!(kind == "leafnet"));
    let typed: theta_preflop::realize::Settings =
        serde_json::from_value(said).map_err(|e| e.to_string())?;
    let mut words = json!({"type": kind, "rounds": rounds, "settings": typed});
    for (ours, name) in [("of_two", "net"), ("of_three", "net_of_three")] {
        if !nets[ours].is_null() {
            words[name] = nets[ours]["name"].clone();
            words[format!("{name}_fingerprint")] = nets[ours]["fingerprint"].clone();
        }
    }
    if locks == true {
        words["nodelocks_in_rounds"] = locks;
    }
    Ok(words)
}

/// Every place where two values differ, the order of their keys too.
fn apart(kept: &Value, made: &Value, at: &str, found: &mut Vec<String>) {
    match (kept, made) {
        (Value::Object(one), Value::Object(other)) => {
            if one.keys().ne(other.keys()) {
                found.push(format!(
                    "{at}: keys {:?} / {:?}",
                    one.keys().collect::<Vec<_>>(),
                    other.keys().collect::<Vec<_>>()
                ));
            }
            one.iter()
                .filter_map(|(key, value)| Some((key, value, other.get(key)?)))
                .for_each(|(key, value, made)| apart(value, made, &format!("{at}.{key}"), found));
        }
        (Value::Array(one), Value::Array(other)) if one.len() == other.len() => {
            one.iter()
                .zip(other)
                .enumerate()
                .for_each(|(place, (value, made))| {
                    apart(value, made, &format!("{at}[{place}]"), found)
                });
        }
        _ if kept.to_string() == made.to_string() => {}
        _ => found.push(format!("{at}: {kept} / {made}")),
    }
}

fn with(mut base: Value, more: Value) -> Value {
    more.as_object()
        .unwrap()
        .iter()
        .for_each(|(key, value)| base[key] = value.clone());
    base
}

fn hands() -> Vec<(String, Value)> {
    let three = json!({"stacks": [1500, 1200, 2000], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular"});
    let sampled = with(
        three.clone(),
        json!({"engine": "monte_carlo", "threads": 1, "abstraction": "classes", "tree": {"type": "general"}}),
    );
    let mut list: Vec<(&str, Value)> = vec![
        ("push or fold", three.clone()),
        (
            "counted, raises",
            with(
                three.clone(),
                json!({"tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"]}}),
            ),
        ),
        (
            "sampled, push or fold",
            with(sampled.clone(), json!({"tree": {"type": "push_fold"}})),
        ),
        ("sampled, raises", sampled.clone()),
        (
            "sizes of every kind",
            with(
                sampled.clone(),
                json!({"tree": {"type": "general", "sizes_open_others": "2.3bb + 1bb, all-in", "sizes_3bet_ip": "3x, 60%", "caller_extra": 0.5, "allow_cold_calls": true}}),
            ),
        ),
        (
            "two in a pot",
            with(sampled.clone(), json!({"max_active": 2})),
        ),
        (
            "half chips",
            with(
                sampled.clone(),
                json!({"ante": 12.5, "stacks": [1500.5, 1200, 2000.25]}),
            ),
        ),
        (
            "thousandths of a chip",
            with(sampled.clone(), json!({"ante": 0.0125})),
        ),
        (
            "bet caps",
            with(
                sampled.clone(),
                json!({"tree": {"type": "general", "max_bet": 800, "max_raises_per_street": 3, "min_bet": 100, "bet_increment": 50}}),
            ),
        ),
        (
            "one bet size",
            with(sampled.clone(), json!({"postflop": {"type": "basic"}})),
        ),
        (
            "all bet sizes",
            with(
                sampled.clone(),
                json!({"postflop": {"type": "general", "postflop_flop_bet": ["33%, 75%", "50g"]}}),
            ),
        ),
        (
            "leaf net",
            with(
                sampled.clone(),
                json!({"postflop": {"type": "leafnet", "rounds": 1, "round_iterations": 1000, "cache_dir": ""}}),
            ),
        ),
        (
            "from the flop on",
            with(
                sampled.clone(),
                json!({"stacks": [1500, 900], "ante": 0, "subtree": {"board": "As9c7h", "start": "R250, C", "ranges": ["22+,A2s+:0.7", "TT-22"]}, "postflop": {"type": "basic"}, "abstraction": "strict,strict,relaxed"}),
            ),
        ),
        (
            "from the turn on",
            with(
                sampled.clone(),
                json!({"stacks": [1500, 900], "ante": 0, "subtree": {"board": "As9c7h 3h", "start": "R250, C, X, X", "ranges": ["KsAh, QQ", "AdQd, 99"]}, "postflop": {"type": "basic"}, "abstraction": "strict,strict,relaxed"}),
            ),
        ),
        ("splash", with(sampled.clone(), json!({"splash": 300}))),
        (
            "a script",
            with(
                sampled.clone(),
                json!({"tree": {"type": "script", "source": "function getSizingsPreflop(s) { return [250]; } function canFlatCallPreflop(s) { return true; } function getSizingsPostflop(s) { return []; } function canFlatCallPostflop(s) { return true; } function hasNextStreetBetting(s) { return false; }"}}),
            ),
        ),
    ];
    for ante in ["regular", "bb_ante_first", "bb_blind_first"] {
        list.push((
            "ante",
            with(sampled.clone(), json!({"ante": 100, "ante_type": ante})),
        ));
    }
    for more in [
        json!({"straddle": "single"}),
        json!({"straddle": "button"}),
        json!({"skip_sb": true}),
        json!({"moving_button": true}),
    ] {
        list.push(("blinds", with(sampled.clone(), more)));
    }
    for equity in [
        json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 300, "type": "full"}}),
        json!({"model": "icm", "payouts": [50, 30, 20]}),
        json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 10}}),
        json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 20, 15], "factor": 0.5}}),
        json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10], "other_stacks": [1500, 1800]}),
        json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1}),
        json!({"model": "satellite", "seats": 2, "seat_value": 100}),
    ] {
        list.push(("equity", with(sampled.clone(), json!({"equity": equity}))));
        list.push((
            "equity, counted",
            with(three.clone(), json!({"equity": equity})),
        ));
    }
    list.into_iter()
        .map(|(name, hand)| (name.into(), hand))
        .chain(of_the_goldens())
        .collect()
}

/// Every whole hand the recorded answers are of.
fn of_the_goldens() -> Vec<(String, Value)> {
    fn calls(value: &Value, found: &mut Vec<Value>) {
        if value["stacks"].is_array()
            && value["big_blind"].is_number()
            && value["subtree"].is_null()
            && serde_json::from_value::<NashArgs>(value.clone()).is_ok()
        {
            return found.push(value.clone());
        }
        value
            .as_object()
            .into_iter()
            .flat_map(|all| all.values())
            .chain(value.as_array().into_iter().flatten())
            .for_each(|inner| calls(inner, found));
    }
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/cases");
    let mut list = vec![];
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        let mut found = vec![];
        calls(
            &serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap(),
            &mut found,
        );
        list.extend(found.into_iter().map(|call| {
            (
                path.file_stem().unwrap().to_string_lossy().into_owned(),
                call,
            )
        }));
    }
    list
}

#[test]
fn hrcs_words_follow_from_what_the_hand_is_built_from() {
    let dir = theta_runtime::tempdir::TempDir::new("hrc-words");
    let (mut compared, mut refused, mut found) = (
        0,
        vec![],
        std::collections::BTreeMap::<String, Vec<String>>::new(),
    );
    for (at, (name, hand)) in hands().into_iter().enumerate() {
        let file = dir.file(&format!("{at}.theta"));
        let mut call = with(hand, json!({"iterations": 1, "save": file, "cache": false}));
        for name in [
            "estimate_only",
            "save_viewer",
            "json_export",
            "steps",
            "add_branch",
            "solve_branch",
            "rare_spots",
            "target_ci",
            "mode",
            "locks",
            "lock_after",
            "models",
            "nodes",
        ] {
            call.as_object_mut().unwrap().shift_remove(name);
        }
        if let Err(why) = crate::call("nash", &call) {
            refused.push(format!(
                "{name}: {}",
                why.to_string().lines().next().unwrap_or_default()
            ));
            continue;
        }
        let kept = theta_hrc::files::settings_of_file(&file)
            .map_err(String::from)
            .unwrap();
        let list = Inputs::among(&kept).unwrap().unwrap();
        let mut places = vec![];
        match made_of(&list) {
            Ok(made) => {
                let kept = theta_save::inputs::without_ours(&kept);
                apart(&kept, &made, "", &mut places);
                // (A range is a text there: the same hands may be written otherwise.)
                let players = list.hand().unwrap().0.players();
                let hands = |words: &Value| {
                    settings::subtree_of(words, players)
                        .unwrap()
                        .map(|start| start.ranges)
                };
                if hands(&kept) == hands(&made) {
                    places.retain(|place| {
                        !(place.starts_with(".subtree.players") && place.contains(".range: "))
                    });
                    if hands(&kept).is_some() {
                        println!("ranges the same hands: {name}");
                    }
                }
            }
            Err(why) => places.push(why),
        }
        compared += 1;
        places
            .into_iter()
            .for_each(|place| found.entry(place).or_default().push(name.clone()));
    }
    println!("{compared} compared; not solved: {refused:#?}");
    assert!(found.is_empty(), "{found:#?}");
}
