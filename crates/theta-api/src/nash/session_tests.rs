//! Tests of `detail`, `display`, `steps` and the operations on per-hand EVs.

use crate::call;
use serde_json::{json, Value};

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()
}

/// What is read after a strategy was set by hand and no iteration run is that strategy's, the showdowns' bunching tables included: at
/// the end of the steps, for a call's `locks`, and for a best response in the middle of them.
#[test]
fn a_nodelock_read_without_an_iteration_knows_its_folders() {
    use super::{run_nash, Step};
    let mut args = json!({"stacks": [1500, 1200, 2500, 1800], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 20});
    let prepared = |args: &Value| match crate::nash::prepare(crate::parse(args).unwrap()).unwrap() {
        crate::nash::Prepared::Enumerated(hand) => hand.solver,
        crate::nash::Prepared::Done(_) => unreachable!(),
    };
    let steps = |v: Value| -> Vec<Step> { serde_json::from_value(v).unwrap() };
    // The first player pushes every ace and pair and folds the rest.
    let lock = json!({"node": 0, "action": 1, "range": "22+,A2s+,A2o+"});
    let evs = |s: &theta_preflop::nash::Solver| (0..4).map(|p| s.ev(p).unwrap().to_bits()).collect::<Vec<_>>();
    for bunching in ["folded", "none"] {
        args["bunching"] = json!(bunching);
        let mut s = prepared(&args);
        s.iterate(20).unwrap();
        let step = json!({"lock": lock});
        let read = |steps: &[Step]| {
            let mut s = s.clone();
            assert!(!run_nash(steps, &mut s, 1, 1.0, &mut super::Heard::default()).unwrap());
            s
        };
        let locked = read(&steps(json!([step])));
        let mut fresh = locked.clone();
        fresh.iterate(0).unwrap();
        assert_eq!(evs(&locked), evs(&fresh), "{bunching}");
        // The lock alone, as the engine leaves it: other numbers with folders, the same without.
        let mut bare = s.clone();
        let target: Vec<f64> = theta_preflop::range::parse_whole("22+,A2s+,A2o+").unwrap().iter().map(|&x| f64::from(x)).collect();
        bare.lock(0, 1, &target).unwrap();
        assert_eq!(evs(&bare) != evs(&locked), bunching == "folded");
        // A best response in the middle of the steps is that to the strategies as they are.
        let second = s.nodes[0].decision().unwrap().children[0];
        let node = (0..s.nodes.len()).filter(|&i| s.nodes[i].decision().is_some()).position(|i| i == second).unwrap();
        let best = json!({"best_response": {"node": node, "action": 1}});
        let (once, twice) = (read(&steps(json!([step, best]))), {
            let mut s = locked.clone();
            run_nash(&steps(json!([best])), &mut s, 1, 1.0, &mut super::Heard::default()).unwrap();
            s
        });
        assert_eq!(evs(&once), evs(&twice), "{bunching}");
    }
}

/// The opt-in fields of `detail` and `display`, and a session of the enumerated engine.
#[test]
fn detail_display_and_steps() {
    let base = json!({"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 30,
                      "equity": {"model": "icm", "payouts": [50, 30, 20]}});
    let with = |extra: Value| {
        let mut args = base.clone();
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        call("nash", &args)
    };
    // Without the arguments the result is as before.
    let plain = with(json!({})).unwrap().json;
    assert!(plain.get("unit").is_none() && plain["nodes"][0].get("reach").is_none());
    assert!(plain["nodes"][0]["actions"][1].get("ev").is_none());

    let out = with(json!({"detail": ["evs", "reach", "locks"], "full": true})).unwrap().json;
    let root = &out["nodes"][0];
    assert_eq!(floats(&root["reach"]), vec![1.0; 169]);
    let (fold, push) = (&root["actions"][0], &root["actions"][1]);
    // Against the first action the first action is worth nothing, and the two modes mirror each other with two actions.
    assert!(floats(&fold["ev"]).iter().all(|&x| x == 0.0));
    let (ev, best) = (floats(&push["ev"]), floats(&push["ev_vs_best"]));
    assert_eq!(ev, best);
    assert_eq!(floats(&fold["ev_vs_best"]), ev.iter().map(|x| -x).collect::<Vec<_>>());
    assert!(ev[168] > 0.0, "aces gain by pushing");
    let combos = fold["combos"].as_f64().unwrap() + push["combos"].as_f64().unwrap();
    assert!((combos - 1326.0).abs() < 1e-9);
    assert_eq!(push["locked"], false);
    // Below the push the next player has not acted: every hand is there.
    let below = out["nodes"].as_array().unwrap().iter().find(|n| n["path"] == "[R1200]").unwrap();
    assert_eq!(below["seat"], "SB");
    assert_eq!(floats(&below["reach"]), vec![1.0; 169]);

    // Display units: table equity is percent of the players' equity before the hand.
    let shown = with(json!({"display": "table_equity", "detail": ["evs"]})).unwrap().json;
    assert_eq!(shown["unit"]["kind"], "table_equity");
    assert_eq!(shown["unit"]["columns"]["pre"], "EQPre%");
    assert_eq!(shown["unit"]["base"]["kind"], "dollars");
    let total: f64 = floats(&shown["start_equity"]).iter().sum();
    assert!((total - 100.0).abs() < 1e-9);
    assert_eq!(shown["stack_info"][2]["blinds"], 4.9);
    assert!(with(json!({"display": "furlongs"})).unwrap_err().contains("display"));
    let chips = call("nash", &json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "display": "table_equity"})).unwrap().json;
    assert_eq!((&chips["unit"]["kind"], &chips["unit"]["symbol"]), (&json!("big_blinds"), &json!("BB")));
    let ev = floats(&chips["ev"]);
    assert!((ev[0] + ev[1] - 20.0).abs() < 1e-9);

    // A session: lock, go on without a reset, best response, release, another algorithm.
    let steps = json!([
        {"lock": {"node": 0, "action": 1, "range": "AA"}},
        {"iterate": {"iterations": 10}},
        {"best_response": {"node": "R1200", "action": 1}},
        {"unlock": {"node": 0, "action": 1}},
        {"set_strategy": {"node": 0, "ranges": [null, "TT+"], "lock": false}},
        {"iterate": {"iterations": 5, "reset": true, "algorithm": "cfr_plus"}},
    ]);
    let session = with(json!({"steps": steps, "detail": ["locks"]})).unwrap().json;
    assert_eq!(session["iterations"], 45);
    assert_eq!(session["nodes"][0]["actions"][1]["locked"], false);
    let caller = session["nodes"].as_array().unwrap().iter().find(|n| n["path"] == "[R1200]").unwrap();
    assert_eq!(caller["actions"][1]["locked"], true);
    let locked = with(json!({"steps": [{"lock": {"node": 0, "action": 1, "range": "AA"}}], "detail": ["locks"]})).unwrap().json;
    assert_eq!((&locked["nodes"][0]["actions"][1]["range"], &locked["nodes"][0]["actions"][1]["locked"]), (&json!("AA"), &json!(true)));
    assert!(with(json!({"steps": [{"best_response": {"node": 0, "action": 0}}]})).unwrap_err().contains("first action"));
    assert!(with(json!({"steps": [{"prune": {"node": 0, "action": 0}}]})).unwrap_err().contains("monte_carlo"));
}

/// The Monte Carlo steps: resets, locks and the two prune commands.
#[test]
fn monte_carlo_steps() {
    let base = json!({"stacks": [2000, 1500, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo",
                      "threads": 1, "iterations": 2000, "rng_state": [1, 2, 3, 4], "detail": ["evs", "reach", "locks"],
                      "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "all-in"], "allowed_flats_per_raise": [0, 1]}});
    let with = |extra: Value| {
        let mut args = base.clone();
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        call("nash", &args)
    };
    let decisions = |out: &Value| out["nodes"].as_array().unwrap().iter().filter(|n| n["type"] == "decision").count();
    let before = with(json!({})).unwrap().json;
    let find = |out: &Value, path: &str| out["nodes"].as_array().unwrap().iter().find(|n| n["path"] == path).cloned();
    let facing = find(&before, "[R220]").unwrap();
    assert_eq!(facing["actions"].as_array().unwrap().len(), 3);
    assert_eq!(facing["actions"][1]["ev"].as_array().unwrap().len(), 169);
    // Three actions: the pruned one goes, the decision starts over.
    let pruned = with(json!({"steps": [{"prune": {"node": "R220", "action": "C170"}}]})).unwrap().json;
    let facing = find(&pruned, "[R220]").unwrap();
    assert_eq!(facing["actions"].as_array().unwrap().len(), 2);
    assert_eq!(facing["visits"], 0);
    assert!(decisions(&pruned) < decisions(&before));
    // Two actions left: pruning one more removes the decision, and the other action's node takes its place.
    let twice = with(json!({"steps": [{"prune": {"node": "R220", "action": "C170"}}, {"prune": {"node": "R220", "action": 0}}]})).unwrap().json;
    assert!(find(&twice, "[R220]").is_none());
    assert_eq!(twice["nodes"][0]["actions"][1]["action"], "R220, R1500");
    // At the root the other action's node becomes the root.
    let rooted = with(json!({"steps": [{"prune": {"node": 0, "action": 0}}]})).unwrap().json;
    assert_eq!(rooted["nodes"][0]["path"], "[R220]");
    // Prune Children: the action stays and leads to the end of the hand; it is locked.
    let cut = with(json!({"steps": [{"prune_children": {"node": 0, "action": "R220"}}, {"iterate": {"iterations": 500, "reset": "all"}}]})).unwrap().json;
    assert_eq!(cut["nodes"][0]["actions"][1]["locked"], true);
    assert!(cut["nodes"].as_array().unwrap().iter().all(|n| !n["path"].as_str().unwrap().starts_with("[R220, ")));
    // A frequency lock shows its target, the frequency played and the edge.
    let frequency = with(json!({"steps": [{"frequency_lock": {"node": 0, "targets": [-1, 0.25]}}, {"iterate": {"iterations": 3000}}]})).unwrap().json;
    let lock = &frequency["nodes"][0]["frequency_lock"];
    assert_eq!(lock["targets"], json!([null, 0.25]));
    assert!(lock["actual"][1].as_f64().unwrap() > 0.0 && lock["edge"].as_array().unwrap().len() == 2, "{lock}");
    // A line that is rarely reached is sampled with a warning, one never reached is refused.
    let rare = with(json!({"locks": [{"node": 0, "action": 1, "range": "AA:0.004"}], "solve_branch": {"node": "R220", "iterations": 250}})).unwrap().json;
    assert_eq!(rare["warnings"][0]["code"], "rarely_reached");
    assert_eq!(rare["warnings"][0]["players"], json!(["BTN"]));
    let never = with(json!({"locks": [{"node": 0, "action": 1, "range": "AA:0.00001"}], "solve_branch": {"node": "R220", "iterations": 250}}));
    assert!(never.unwrap_err().contains("never reached"));
}

#[test]
fn range_ev_operations() {
    let mut ev = vec![json!(-1.0); 169];
    ev[168] = json!(2.0);
    ev[154] = json!(0.5);
    ev[0] = Value::Null;
    let filtered = call("filter_by_edge", &json!({"ev": ev, "edge": 0.5})).unwrap().json;
    assert_eq!(filtered["combos"], 12.0);
    assert_eq!(filtered["notation"], "KK+");
    // Typed in a display unit of factor 100: the same hands.
    let scaled: Vec<Value> = ev.iter().map(|e| e.as_f64().map_or(Value::Null, |x| json!(x * 100.0))).collect();
    assert_eq!(call("filter_by_edge", &json!({"ev": scaled, "edge": 50.0, "factor": 100.0})).unwrap().json["notation"], "KK+");
    let graph = call("ev_graph", &json!({"ev": ev})).unwrap().json;
    let points = graph["points"].as_array().unwrap();
    assert_eq!(points.len(), 169);
    // A hand without an EV sorts first, as in HRC; then by EV from the top.
    assert_eq!((&points[0]["hand"], &points[1]["hand"], &points[2]["hand"]), (&json!("22"), &json!("AA"), &json!("KK")));
    assert!((points[168]["x"].as_f64().unwrap() - 1.0).abs() < 1e-6);
    assert_eq!(graph["hrc_shows"], true);
    assert!(call("ev_graph", &json!({"ev": [1, 2]})).is_err());
}

/// What a file made from an `.hrcz` says of how its hand is dealt on is what a new call takes: written down in theta-save, which does not know the calls.
#[test]
fn a_hand_from_hrcs_file_is_dealt_on_as_a_new_one() {
    let method = theta_save::inputs::Method::of_a_new_hand(0);
    let (sampling, boards) = crate::nash::load::method_of(&method);
    assert_eq!(format!("{sampling:?}"), format!("{:?}", Some(crate::nash::SamplingArg::default())));
    assert_eq!((boards, method.seed), (Some(crate::nash::montecarlo::DEFAULT_RUNOUTS), crate::nash::default_seed()));
}

/// Heads-up 20bb, the small blind's first decision: fold, call, raise. Each engine.
fn small_blind(engine: &Value, steps: Value) -> Result<Vec<f64>, String> {
    let mut args = json!({"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 0, "steps": steps, "full": true,
                          "tree": {"type": "simple", "preflop_sizes": ["2.5bb"], "allow_sb_complete": true}});
    args.as_object_mut().unwrap().extend(engine.as_object().unwrap().clone());
    let answer = call("nash", &args)?.json;
    let actions = answer["nodes"][0]["actions"].as_array().unwrap();
    assert_eq!(actions.len(), 3, "{actions:?}");
    Ok(actions.iter().map(|action| (action["frequency"].as_f64().unwrap() * 1e4).round() / 100.0).collect())
}

/// `set_strategy` sets every range it is given at once: what comes out is what was asked for, whatever was nodelocked there before; the actions left out share
/// the rest; and a hand that does not come to 100 % is refused, with its name, and nothing is set.
#[test]
fn a_whole_strategy_over_another_is_the_one_asked_for() {
    let every = |often: &f64| if *often < 0.0 { Value::Null } else { json!((0..169).map(|class| format!("{}:{often}", theta_preflop::hands::class_name(class))).collect::<Vec<_>>().join(",")) };
    let set = |shares: [f64; 3]| json!({"set_strategy": {"node": 0, "ranges": shares.iter().map(every).collect::<Vec<_>>()}});
    for engine in [json!({"iterations": 20}), json!({"engine": "monte_carlo", "iterations": 20000, "threads": 1, "seed": 7})] {
        let after = |steps: Value| small_blind(&engine, steps);
        for first in [[0.2, 0.0, 0.8], [0.5, 0.3, 0.2], [0.0, 0.0, 1.0]] {
            for asked in [[0.5, 0.3, 0.2], [0.0, 1.0, 0.0], [0.333, 0.333, 0.333]] {
                let want: Vec<f64> = asked.iter().map(|often| (often / asked.iter().sum::<f64>() * 1e4).round() / 100.0).collect();
                assert_eq!(after(json!([set(first), set(asked)])).unwrap(), want, "{engine}: {asked:?} over {first:?}");
            }
        }
        // One action left as it is (an empty box of the page): the two given are kept, it takes what is left.
        assert_eq!(after(json!([set([0.2, 0.3, 0.5]), set([0.5, -1.0, 0.5])])).unwrap(), [50.0, 0.0, 50.0], "{engine}");
        assert_eq!(after(json!([set([0.2, 0.3, 0.5]), set([0.4, -1.0, 0.1])])).unwrap(), [40.0, 50.0, 10.0], "{engine}");
        // Not 100 % in all, on a free decision and over another play.
        for before in [json!([]), json!([set([0.5, 0.3, 0.2])])] {
            for wrong in [[0.4, 0.3, 0.2], [0.5, 0.5, 0.2], [0.8, -1.0, 0.5]] {
                let mut steps = before.as_array().unwrap().clone();
                steps.push(set(wrong));
                let error = after(json!(steps)).unwrap_err();
                assert!(error.contains("22 has") && error.contains("nothing is set"), "{engine}, {wrong:?}: {error}");
            }
        }
    }
}

/// The Monte Carlo engine has no player models: it says so, and does not solve without them.
#[test]
fn a_player_model_is_refused_by_the_monte_carlo_engine() {
    let args = json!({"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 0, "engine": "monte_carlo", "iterations": 100, "models": {"BB": "nit"}});
    assert!(call("nash", &args).unwrap_err().contains("player models"));
}
