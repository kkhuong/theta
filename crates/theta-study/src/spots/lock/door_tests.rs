//! Random calls through the door: after each, the tree and what the spot knows of it say the same, and undo gives back what was there.

use super::*;
use theta_runtime::split_mix::SplitMix64;

/// What a spot has nodelocked, by the tree and by its own list.
#[derive(Clone, PartialEq, Debug)]
struct Seen {
    /// Every decision with a lock in the tree: its rows and hands.
    tree: std::collections::BTreeMap<String, NodeLockBits>,
    list: std::collections::BTreeMap<String, String>,
    bonuses: std::collections::BTreeMap<String, Vec<u32>>,
}

/// A lock's play to the bit, hand by hand (a hand that is not nodelocked: none).
type NodeLockBits = Vec<Option<Vec<u64>>>;

fn one_of<'a>(random: &mut SplitMix64, all: &[&'a str]) -> &'a str {
    all[random.below(all.len())]
}

fn with(handle: &str) -> Arc<Mutex<Spot>> {
    get(handle).unwrap()
}

fn seen(handle: &str) -> Seen {
    let spot = with(handle);
    let spot = spot.lock().unwrap();
    let mut tree = std::collections::BTreeMap::new();
    for path in spot.engine.locked_paths().unwrap() {
        let Some((rows, hands)) = spot.engine.lock_at(&path).unwrap() else {
            // (Pio's algorithms: nodelocked by Pio's own commands.)
            tree.insert(path, Vec::new());
            continue;
        };
        let play = |combo: usize| {
            hands[combo].then(|| rows.iter().map(|action| action[combo].to_bits()).collect())
        };
        tree.insert(path, (0..NUM_COMBOS).map(play).collect());
    }
    let list = spot.kept.nodelocks.locked().into_iter().map(|path| {
        let asked = format!("{:?}", spot.kept.nodelocks.at(&path).unwrap().asked);
        (path, asked)
    });
    let bonuses = spot
        .engine
        .with_game(|g| g.incentives_set())
        .unwrap()
        .into_iter()
        .map(|path| {
            let bonus = spot.engine.incentives_at(&path).unwrap().unwrap();
            (path, bonus.into_iter().map(f32::to_bits).collect())
        });
    Seen {
        tree,
        list: list.collect(),
        bonuses: bonuses.collect(),
    }
}

/// The list and the tree name the same decisions and hands, and the same bonuses; a decision that only the tree has is the player model's.
fn in_step(handle: &str, after: &str) {
    let now = seen(handle);
    let spot = with(handle);
    let mut spot = spot.lock().unwrap();
    for path in now.list.keys() {
        assert!(
            now.tree.contains_key(path),
            "{after}: {path} is on the list and not nodelocked"
        );
        let Some((_, hands)) = spot.engine.lock_at(path).unwrap() else {
            assert!(!spot.fast, "{after}: {path}");
            continue;
        };
        let NodeKind::Decision { player, .. } = spot.node(path).unwrap() else {
            panic!("{path}")
        };
        let dealt = spot.engine.dealt_hands(path, player).unwrap();
        if let Some(named) = spot.kept.nodelocks.named(path) {
            let free = dealt.iter().find(|&&combo| named[combo] && !hands[combo]);
            assert_eq!(free, None, "{after}: {path}: a hand that was named is free");
        }
    }
    let modelled = modelled_player(&spot);
    for path in now.tree.keys().filter(|path| !now.list.contains_key(*path)) {
        let NodeKind::Decision { player, .. } = spot.node(path).unwrap() else {
            panic!("{path}")
        };
        assert_eq!(
            Some(player),
            modelled,
            "{after}: {path} is nodelocked and on no list"
        );
    }
    let mut listed = spot.nodelocks.incentives.clone();
    listed.sort();
    assert_eq!(
        listed,
        now.bonuses.keys().cloned().collect::<Vec<_>>(),
        "{after}: the bonuses"
    );
}

const LINES: [&str; 5] = [
    "",
    "check",
    "check, bet 50",
    "check, check, 2h",
    "check, check, 2h, check",
];

/// Every hand plays one action of its decision: the last, or the first.
fn one_action(handle: &str, line: &str, last: bool) -> Value {
    let spot = with(handle);
    let mut spot = spot.lock().unwrap();
    let path = resolve(&mut spot, line).unwrap().0;
    let count = spot.children(&path).unwrap().len();
    let at = if last { count - 1 } else { 0 };
    json!({ "all": (0..count).map(|action| u8::from(action == at)).collect::<Vec<_>>() })
}

fn nodelock_call(random: &mut SplitMix64, handle: &str) -> Value {
    let line = one_of(random, &LINES);
    let runouts = line.contains("2h") && random.below(3) == 0;
    let mut call = match random.below(7) {
        0 => json!({"strategy": one_action(handle, line, random.below(2) == 0)}),
        1 => {
            // (Shares that are no round numbers: what is put back has to be the same to the bit.)
            let count = one_action(handle, line, true)["all"]
                .as_array()
                .unwrap()
                .len();
            let mut shares = || (0..count).map(|_| random.unit()).collect::<Vec<_>>();
            let classes = [
                "KK", "77", "A7", "QJs", "JT", "AK", "QQ", "JJ", "T9s", "86s",
            ];
            json!({"strategy": classes.iter().map(|class| (class.to_string(), json!(shares()))).collect::<Map<_, _>>()})
        }
        2 => {
            let mut some = one_action(handle, line, true);
            let every = some["all"].take();
            json!({"strategy": {one_of(random, &["KK", "QQ", "JJ"]): every}, "partial": true})
        }
        3 => {
            json!({"frequency": {"action": one_of(random, &["check", "bet 50"]), "frequency": 0.4}})
        }
        4 => json!({"strategy": one_action(handle, line, true), "earlier": "line"}),
        _ => json!({"unlock": true}),
    };
    (call["line"], call["all_runouts"]) = (json!(line), json!(runouts));
    call
}

fn model(handle: &str, player: &str) -> Value {
    let value = |value: f64| json!({"value": value, "evidence": "estimated"});
    json!({"handle": handle, "player": player, "max_iterations": 0,
           "model": {"name": "folder", "description": "", "kind": "custom", "preflop": {},
                     "postflop": {"any": {"fold_to_bet": value(0.7), "raise_vs_bet": value(0.0), "stab": value(0.2)}}}})
}

#[test]
fn the_list_and_the_tree_stay_in_step_whatever_is_called() {
    let (mut done, mut undone) = (std::collections::BTreeMap::new(), 0);
    // How the spot keeps its numbers: 12 seeds the usual way, 4 each of the others. (16bit takes no nodelock, Pio's algorithms no undo, bonus or model.)
    let ways = [
        json!({}),
        json!({}),
        json!({}),
        json!({"low_memory": true}),
        json!({"storage": "compact_avg"}),
        json!({"storage": "16bit"}),
        json!({"algorithm": "pio_cfr"}),
    ];
    for seed in 0..4 * ways.len() as u64 {
        let way = &ways[seed as usize / 4];
        let mut args = json!({"board": "Kh7d2c5s", "pot": 10, "ante": 0, "stack": 20, "oop_range": "KK,77,A7,QJs,JT", "ip_range": "AK,QQ,JJ,T9s,86s",
                          "bets": {"turn": {"bet": "50"}, "river": {"bet": "50"}}, "threads": 1, "device": "cpu", "accuracy": 1.0, "max_iterations": 60});
        args.as_object_mut()
            .unwrap()
            .extend(way.as_object().unwrap().clone());
        let solved = build_and_solve(&crate::parse(&args).unwrap(), None)
            .unwrap()
            .0;
        let handle = register(None, solved);
        let mut random = SplitMix64::new(seed);
        let nothing = seen(&handle);
        assert!(nothing.tree.is_empty());
        let mut bonus_by_upi = false;
        for step in 0..30 {
            let before = seen(&handle);
            let edits = with(&handle).lock().unwrap().nodelocks.edits.len();
            let mut edit_of = None;
            let (name, result) = match random.below(12) {
                0..=6 => {
                    let mut call = nodelock_call(&mut random, &handle);
                    // (Solved on after one in four: what is held next is another play.)
                    let iterations = if random.below(4) == 0 { 15 } else { 0 };
                    (call["handle"], call["max_iterations"]) = (json!(handle), json!(iterations));
                    edit_of = Some(());
                    (format!("lock {call}"), lock(&call))
                }
                7 => {
                    let line = one_of(&mut random, &LINES);
                    let count = one_action(&handle, line, true)["all"]
                        .as_array()
                        .unwrap()
                        .len();
                    let mut call = json!({"handle": handle, "line": line});
                    match random.below(3) {
                        0 => call["clear"] = json!(true),
                        _ => {
                            call["incentives"] =
                                json!((0..count).map(|a| a as f64 + 0.5).collect::<Vec<_>>())
                        }
                    }
                    edit_of = Some(());
                    (format!("bonus {call}"), incentives(&call))
                }
                8 => {
                    let mut call = json!({"handle": handle, one_of(&mut random, &["undo", "undo", "undo_all", "unlock_all"]): true, "max_iterations": 0});
                    if call["undo"] == true && random.below(2) == 0 {
                        call["line"] = json!(one_of(&mut random, &LINES));
                    } else if call["undo"].is_null() {
                        call.as_object_mut().unwrap().remove("undo");
                    }
                    (format!("lock {call}"), lock(&call))
                }
                9 => {
                    let player = one_of(&mut random, &["oop", "ip"]);
                    let call = model(&handle, player);
                    (
                        format!("model on {player}"),
                        crate::spots::as_model::run(&call),
                    )
                }
                10 => {
                    let call = json!({"handle": handle, "off": true, "max_iterations": 0});
                    ("model off".to_string(), crate::spots::as_model::run(&call))
                }
                _ => {
                    let commands = one_of(
                        &mut random,
                        &[
                            "unlock_all",
                            "unlock_node r:0:c",
                            "set_incentives_node r:0:c 0.5 1",
                            "clear_incentives",
                            "rebuild_tree",
                            "lock_node r:0:c\nunlock_node r:0:c",
                        ],
                    );
                    bonus_by_upi |= commands.contains("set_incentives");
                    let call = json!({"handle": handle, "commands": commands});
                    (format!("upi {commands}"), crate::spots::upi::upi(&call))
                }
            };
            let after = format!("seed {seed} {way}, step {step}, {name}");
            in_step(&handle, &after);
            let kind = name.split(' ').next().unwrap().to_string();
            match result {
                Ok(_) => *done.entry(kind.clone()).or_insert(0) += 1,
                Err(error) => {
                    // ("No edit to undo", "no model": refused, and nothing has changed.)
                    assert_eq!(
                        seen(&handle),
                        before,
                        "{after}: refused ({error}), and yet changed"
                    );
                    *done.entry("refused".to_string()).or_insert(0) += 1;
                    continue;
                }
            }
            if kind == "model" {
                // The user's nodelock wins, whichever came first.
                let now = seen(&handle);
                assert_eq!(now.list, before.list, "{after}");
                for path in now.list.keys() {
                    assert!(
                        now.tree[path] == before.tree[path],
                        "{after}: {path}: the model plays over the user's nodelock"
                    );
                }
            }
            // What the call did, undone, is what was there.
            let more = with(&handle).lock().unwrap().nodelocks.edits.len() > edits;
            if edit_of.is_some() && more && random.below(3) == 0 {
                lock(&json!({"handle": handle, "undo": true, "max_iterations": 0})).unwrap();
                in_step(&handle, &format!("{after}, undone"));
                assert_eq!(seen(&handle), before, "{after}, undone");
                undone += 1;
            }
        }
        let _ = crate::spots::as_model::run(
            &json!({"handle": handle, "off": true, "max_iterations": 0}),
        );
        let all_off = if way["algorithm"].is_null() {
            "undo_all"
        } else {
            "unlock_all"
        };
        let _ = lock(&json!({"handle": handle, all_off: true, "max_iterations": 0}));
        if bonus_by_upi {
            // (No edit of ours: undo leaves it.)
            let _ = incentives(&json!({"handle": handle, "clear": true}));
            let _ =
                crate::spots::upi::upi(&json!({"handle": handle, "commands": "clear_incentives"}));
        }
        in_step(&handle, "all undone");
        assert_eq!(seen(&handle), nothing, "seed {seed} {way}: all undone");
        spots().remove(&handle);
    }
    eprintln!("{done:?}, {undone} undone at once");
    for kind in ["lock", "bonus", "model", "upi"] {
        assert!(
            done.get(kind).is_some_and(|count| *count > 10),
            "{done:?}: the test hardly calls {kind}"
        );
    }
    assert!(undone > 20, "{undone}");
}

/// A tree that UPI builds anew has nothing of what was on the one before it: no nodelock, no model, no bonus, and nothing that undo would put there.
#[test]
fn a_tree_built_anew_by_upi_starts_with_nothing() {
    for on in ["nodelock", "model", "bonus"] {
        let args = json!({"board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "stack": 20, "oop_range": "KK,77,A7,QJs,JT", "ip_range": "AK,QQ,JJ,T9s,86s",
                          "bets": {"river": {"bet": "50"}}, "threads": 1, "device": "cpu", "accuracy": 1.0, "max_iterations": 60});
        let solved = build_and_solve(&crate::parse(&args).unwrap(), None)
            .unwrap()
            .0;
        let handle = register(None, solved);
        match on {
            "nodelock" => lock(&json!({"handle": handle, "line": "check", "strategy": one_action(&handle, "check", true), "max_iterations": 0})),
            "model" => crate::spots::as_model::run(&model(&handle, "ip")),
            _ => incentives(&json!({"handle": handle, "line": "check", "incentives": [0.0, 1.0]})),
        }
        .unwrap();
        crate::spots::upi::upi(&json!({"handle": handle, "commands": "build_tree"})).unwrap();
        in_step(&handle, &format!("a new tree after a {on}"));
        let spot = with(&handle);
        let spot = spot.lock().unwrap();
        assert!(
            spot.kept.model.is_none()
                && crate::spots::as_model::player(&handle).is_none()
                && spot.nodelocks.edits.is_empty(),
            "{on}: {} edits",
            spot.nodelocks.edits.len()
        );
        drop(spot);
        spots().remove(&handle);
    }
}

/// Undo puts a nodelock's play back to the bit, also shares that do not add up to 1 exactly in the tree's numbers.
#[test]
fn undo_gives_the_play_back_to_the_bit() {
    let args = json!({"board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "stack": 20, "oop_range": "22+,A2s+,K9s+,QTs+", "ip_range": "22+,A2s+,K9s+,QTs+",
                      "bets": {"river": {"bet": "50", "raise": "60"}}, "threads": 1, "device": "cpu", "accuracy": 1.0, "max_iterations": 20});
    let solved = build_and_solve(&crate::parse(&args).unwrap(), None)
        .unwrap()
        .0;
    let handle = register(None, solved);
    let mut random = SplitMix64::new(1);
    let nodelock = |strategy: Value| {
        lock(&json!({"handle": handle, "line": "check, bet 50", "strategy": strategy, "max_iterations": 0})).unwrap()
    };
    let ranks = "AKQJT98765432";
    let pairs = ranks.chars().map(|rank| format!("{rank}{rank}"));
    let suited = ranks.chars().skip(1).map(|rank| format!("A{rank}s"));
    let shares = pairs
        .chain(suited)
        .map(|class| (class, json!([random.unit(), random.unit(), random.unit()])));
    nodelock(Value::Object(shares.collect()));
    let before = seen(&handle);
    nodelock(json!({"all": [0, 1, 0]}));
    assert!(seen(&handle) != before);
    lock(&json!({"handle": handle, "undo": true, "max_iterations": 0})).unwrap();
    assert!(
        seen(&handle) == before,
        "undone, and the play is not the one before to the bit"
    );
    spots().remove(&handle);
}

/// A river with a raise, solved a little; its handle.
fn river(more: Value) -> String {
    let mut args = json!({"board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "stack": 20, "oop_range": "KK,77,A7,QJs,JT", "ip_range": "AK,QQ,JJ,T9s,86s",
                      "bets": {"river": {"bet": "50", "raise": "60"}}, "threads": 1, "device": "cpu", "accuracy": 1.0, "max_iterations": 60});
    args.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    register(
        None,
        build_and_solve(&crate::parse(&args).unwrap(), None)
            .unwrap()
            .0,
    )
}

/// A command that leaves the tree alone takes nothing away, whatever its name; one that takes the tree leaves nothing, the iterations too.
#[test]
fn what_goes_with_the_tree_goes_when_the_tree_does() {
    let handle = river(json!({}));
    lock(&json!({"handle": handle, "line": "check", "strategy": one_action(&handle, "check", true), "max_iterations": 0})).unwrap();
    lock(&json!({"handle": handle, "undo": true, "max_iterations": 0})).unwrap();
    incentives(&json!({"handle": handle, "line": "check", "incentives": [0.0, 1.0]})).unwrap();
    let upi = |command: &str| {
        crate::spots::upi::upi(&json!({"handle": handle, "commands": command})).unwrap()
    };
    upi("rebuild_tree");
    assert_eq!(seen(&handle).bonuses.len(), 1);
    lock(&json!({"handle": handle, "undo": true, "max_iterations": 0}))
        .expect("the edit is there still");
    crate::spots::ladder::call("postflop_ladder", &json!({"handle": handle, "line": "check, bet 50", "leak": "overfold", "steps": [10], "keep_trees": false, "max_iterations": 20})).unwrap().unwrap();
    assert_eq!(with(&handle).lock().unwrap().kept.ladders.len(), 1);
    upi("free_tree");
    let spot = with(&handle);
    let spot = spot.lock().unwrap();
    assert_eq!((spot.kept.iterations, spot.kept.ladders.len()), (0, 0));
    drop(spot);
    spots().remove(&handle);
}

/// Stop ends the fit "exploit" within a round, and nothing is nodelocked.
#[test]
fn stop_ends_a_fit_and_nodelocks_nothing() {
    use theta_runtime::control::{under, Control};
    let handle = river(json!({}));
    let control = Control::default();
    control
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let before = with(&handle).lock().unwrap().engine.iteration().unwrap();
    let call = json!({"handle": handle, "line": "check, bet 50", "frequency": {"action": "fold", "frequency": 0.9}, "fit": "exploit", "max_iterations": 5000});
    let error = under(control, || lock(&call))
        .map(|answer| answer.text)
        .unwrap_err();
    assert!(error.contains("cancelled"), "{error}");
    assert_eq!(seen(&handle).tree.len(), 0);
    let code = theta_runtime::fault::of(&error).map(|fault| fault.code);
    assert_eq!(
        code,
        Some(theta_runtime::fault::Code::Stopped),
        "no failure: {error}"
    );
    let spot = with(&handle);
    let mut spot = spot.lock().unwrap();
    let now = spot.engine.iteration().unwrap();
    assert!(
        now > before && now <= before + 10,
        "{before} iterations, {now} after Stop"
    );
    let shown = spot.results.exploitability;
    let is = crate::spots::spot_results(&mut spot)
        .unwrap()
        .exploitability;
    assert_eq!(shown, is, "what is shown is the spot as it is");
    drop(spot);
    spots().remove(&handle);
}

/// Where the storage could not take it back, a model's play is not taken off.
#[test]
fn a_models_play_that_could_not_come_back_stays() {
    let handle = river(json!({"storage": "compact_avg"}));
    crate::spots::as_model::run(&model(&handle, "ip")).unwrap();
    let before = seen(&handle);
    assert!(!before.tree.is_empty());
    let off =
        lock(&json!({"handle": handle, "line": "check", "unlock": true, "max_iterations": 0}));
    assert!(off.is_err());
    assert_eq!(seen(&handle), before);
    crate::spots::as_model::run(&json!({"handle": handle, "off": true, "max_iterations": 0}))
        .unwrap();
    assert!(seen(&handle).tree.is_empty(), "off as a whole it goes");
    spots().remove(&handle);
}

/// A bonus on a decision that the model plays is undone in the compact storage too, which takes no nodelock there: only the bonus changed.
#[test]
fn a_bonus_under_a_model_is_undone_in_every_storage() {
    for storage in ["f32", "compact_avg"] {
        let handle = river(json!({"storage": storage}));
        crate::spots::as_model::run(&model(&handle, "ip")).unwrap();
        let before = seen(&handle);
        incentives(&json!({"handle": handle, "line": "check", "incentives": [0.0, 1.0]})).unwrap();
        lock(&json!({"handle": handle, "undo": true, "max_iterations": 0})).unwrap();
        assert_eq!(seen(&handle), before, "{storage}");
        spots().remove(&handle);
    }
}

/// A bonus of zeros that UPI sets is none.
#[test]
fn a_bonus_of_zeros_is_none() {
    let handle = river(json!({}));
    crate::spots::upi::upi(&json!({"handle": handle, "commands": "set_incentives_node r:0:c 0 0"}))
        .unwrap();
    assert!(with(&handle)
        .lock()
        .unwrap()
        .nodelocks
        .incentives
        .is_empty());
    spots().remove(&handle);
}
