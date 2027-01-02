//! A live session against `nash` with the same steps: the results must be the same bytes.

use super::{apply, cancel, close, create, result, set_limits, status, summary, wait, Error, Limits};
use crate::call;
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

/// The sessions and their limits are the process's: one test at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub(super) fn serial() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }

    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

fn merged(base: &Value, extra: Value) -> Value {
    let mut args = base.clone();
    for (key, value) in extra.as_object().unwrap() {
        args[key] = value.clone();
    }
    args
}

fn random_hand(rng: &mut Random) -> Value {
    let players = rng.pick(&[2, 2, 3, 3, 3, 4]);
    let bb = rng.pick(&[100, 200, 400]);
    let stacks: Vec<u64> = (0..players).map(|_| (3 + rng.below(20)) as u64 * bb + rng.pick(&[0, 0, 50])).collect();
    let mut hand = json!({"stacks": stacks, "big_blind": bb, "small_blind": bb / 2, "ante": rng.pick(&[0, 0, bb / 10]), "ante_type": "regular",
                          "iterations": rng.pick(&[0, 7, 25, 60])});
    match rng.below(4) {
        0 => {}
        1 => hand["equity"] = json!({"model": "chip_ev", "rake": {"fraction": 0.05, "cap": 3 * bb, "type": "no_flop_no_drop"}}),
        kind => {
            let payouts: Vec<u64> = [50, 30, 20][..(players - 1).max(1)].to_vec();
            hand["equity"] = json!({"model": "icm", "payouts": payouts});
            if kind == 3 {
                hand["equity"]["bounty"] = json!({"type": "knockout", "amount": 10});
            }
        }
    }
    if rng.chance(40) {
        hand["tree"] = json!({"type": "simple", "preflop_sizes": [rng.pick(&["2.2bb", "2.5bb"]), "all-in"],
                              "allowed_flats_per_raise": [0, rng.below(2)]});
    }
    if rng.chance(30) {
        hand["algorithm"] = json!("cfr_plus");
        hand["seed"] = json!(1 + rng.below(99));
    }
    hand
}

fn random_step(rng: &mut Random, decisions: &[usize]) -> Value {
    let ranges = ["22+, A2s+, KTo+", "TT+, AQs+", "55+, A8s+, KJs+, AJo+:0.5", "100.0%", "AA", "Kx+", "22-66, 76s:0.25", "not a range"];
    let node = rng.below(decisions.len());
    let actions = decisions[node];
    match rng.below(7) {
        0 | 1 => {
            let mut step = json!({"iterations": rng.pick(&[0, 1, 10, 40]), "reset": rng.chance(50)});
            if rng.chance(30) {
                step["algorithm"] = json!(rng.pick(&["fictitious_play", "cfr_plus"]));
                step["seed"] = json!(1 + rng.below(99));
            }
            json!({"iterate": step})
        }
        2 | 3 => {
            let mut step = json!({"node": node, "action": rng.below(actions), "range": rng.pick(&ranges)});
            if rng.chance(50) {
                step["of"] = json!("range");
            }
            json!({"lock": step})
        }
        4 => json!({"unlock": {"node": node, "action": rng.below(actions)}}),
        // The first action is refused: the session must then be as it was.
        5 => json!({"best_response": {"node": node, "action": if rng.chance(15) { 0 } else { rng.below(actions).max(1).min(actions - 1) }}}),
        _ => {
            let mut of: Vec<Value> = vec![Value::Null; actions];
            of[rng.below(actions)] = json!(rng.pick(&ranges));
            if rng.chance(30) {
                // A second range, which may be refused after the first was set.
                of[rng.below(actions)] = json!(rng.pick(&ranges));
            }
            json!({"set_strategy": {"node": node, "ranges": of, "lock": rng.chance(70)}})
        }
    }
}

/// The live result and `nash` with the session so far, as text.
fn compare(id: &str, hand: &Value, steps: &[Value], view: &Value, what: &str) {
    let live = result(id, Some(view)).unwrap_or_else(|e| panic!("{what}: live result: {e}"));
    let replay = call("nash", &merged(&merged(hand, view.clone()), json!({"steps": steps}))).unwrap_or_else(|e| panic!("{what}: nash: {e}"));
    assert_eq!(live["text"].as_str().unwrap(), replay.text, "{what}: text");
    assert!(live["result"].to_string() == replay.json.to_string(), "{what}: the results differ\nhand {hand}\nsteps {}", json!(steps));
    assert_eq!(live["state"], "idle", "{what}");
}

#[test]
fn random_sessions_equal_their_replay() {
    let _guard = serial();
    let mut rng = Random(0x9E37_79B9_7F4A_7C15);
    let (mut sessions, mut steps_done, mut refused, mut plotted) = (0, 0, 0, 0);
    while sessions < 40 {
        let hand = random_hand(&mut rng);
        // The decisions of the tree; a hand that is refused is refused by a session too.
        let tree = match call("nash", &merged(&hand, json!({"iterations": 0}))) {
            Ok(tree) => tree.json,
            Err(error) => {
                let id = create(&hand).unwrap();
                let state = wait(&id).unwrap();
                assert_eq!((&state["state"], &state["error"]), (&json!("failed"), &json!(error)), "{hand}");
                assert_eq!(result(&id, None), Err(Error::Failed(error)));
                assert!(close(&id));
                continue;
            }
        };
        sessions += 1;
        let decisions: Vec<usize> = tree["nodes"].as_array().unwrap().iter().filter(|n| n["type"] == "decision").map(|n| n["actions"].as_array().unwrap().len()).collect();
        let view = match rng.below(3) {
            0 => json!({"detail": ["evs", "reach", "locks"], "display": "table_equity"}),
            1 => json!({"detail": ["locks"], "full": true}),
            _ => json!({}),
        };
        // The view the session is created with is what a result without one shows.
        let id = create(&merged(&hand, view.clone())).unwrap();
        let state = wait(&id).unwrap();
        assert_eq!((&state["state"], &state["revision"]), (&json!("idle"), &json!(1)), "{hand}: {state}");
        let first = result(&id, None).unwrap();
        let replay = call("nash", &merged(&hand, view.clone())).unwrap();
        assert!(first["result"].to_string() == replay.json.to_string() && first["text"] == replay.text, "first run of {hand}");

        let mut steps: Vec<Value> = Vec::new();
        for _ in 0..1 + rng.below(6) {
            // One step at a time, or a few together.
            let batch: Vec<Value> = (0..if rng.chance(25) { 2 + rng.below(2) } else { 1 }).map(|_| random_step(&mut rng, &decisions)).collect();
            let revision = status(&id).unwrap()["revision"].as_u64().unwrap();
            apply(&id, &json!(batch)).unwrap();
            let state = wait(&id).unwrap();
            let last = &state["last"];
            let applied = last["applied"].as_u64().unwrap() as usize;
            let with_all: Vec<Value> = steps.iter().chain(&batch).cloned().collect();
            match last["error"].as_str() {
                None => {
                    assert_eq!(applied, batch.len(), "{state}");
                    steps = with_all;
                    steps_done += batch.len();
                }
                Some(error) => {
                    // `nash` refuses the same session for the same reason, and the steps before stand.
                    let whole = call("nash", &merged(&hand, json!({"steps": with_all}))).unwrap_err();
                    assert_eq!(error, whole, "{hand} {}", json!(with_all));
                    let atomic = !batch.iter().any(|s| s.get("iterate").is_some());
                    assert!(applied < batch.len() && (!atomic || applied == 0), "{state}");
                    steps.extend(batch[..applied].iter().cloned());
                    refused += 1;
                }
            }
            let changed = state["revision"].as_u64().unwrap() != revision;
            assert!(changed || applied == 0, "{state}");
            compare(&id, &hand, &steps, &view, &format!("session {sessions} after {} steps", steps.len()));
        }

        // Plots work on a copy: asking for them does not change the hand.
        if tree["iterations"] == 0 && hand["iterations"] != 0 || !steps.is_empty() {
            let node = rng.below(decisions.len());
            let plots = json!({"plots": [{"type": "hot_cold", "node": node, "action": decisions[node] - 1},
                                         {"type": "range_vs_players", "node": node, "action": decisions[node] - 1}]});
            let with_plots = merged(&view, plots);
            let live = result(&id, Some(&with_plots));
            let replay = call("nash", &merged(&merged(&hand, with_plots), json!({"steps": steps})));
            match (live, replay) {
                (Ok(live), Ok(replay)) => {
                    assert!(live["result"].to_string() == replay.json.to_string(), "plots of {hand} {}", json!(steps));
                    plotted += 1;
                }
                (Err(Error::Rejected(live)), Err(replay)) => assert_eq!(live, replay),
                (live, replay) => panic!("plots: {live:?} against {replay:?}"),
            }
            compare(&id, &hand, &steps, &view, "after the plots");
        }
        assert!(close(&id));
        assert!(status(&id).is_none());
    }
    assert!(steps_done > 60 && refused > 3 && plotted > 10, "{steps_done} steps, {refused} refused, {plotted} plotted");
}

/// A result in the middle of a run is the hand after the iterations done so far; a cancelled
/// run keeps them.
#[test]
fn snapshots_and_cancel() {
    let _guard = serial();
    let hand = json!({"stacks": [1500, 1200, 900, 2100], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular",
                      "equity": {"model": "icm", "payouts": [50, 30, 20]}, "detail": ["evs", "locks"]});
    let id = create(&merged(&hand, json!({"iterations": 1_000_000}))).unwrap();
    // Steps have to wait for the run.
    assert!(apply(&id, &json!([{"iterate": [5]}])).unwrap_err().to_string().contains("steps.0.iterate is no object: an object with names is needed, not [5]"));
    assert_eq!(apply(&id, &json!([{"unlock": {"node": 0, "action": 1}}])), Err(Error::Busy));
    let mut seen = Vec::new();
    while seen.len() < 3 {
        let snapshot = result(&id, None).unwrap();
        let done = snapshot["iterations"].as_u64().unwrap();
        if snapshot["state"] != "running" || done == 0 || seen.last() == Some(&done) {
            continue;
        }
        assert_eq!(snapshot["progress"]["iteration"], done);
        assert_eq!(snapshot["progress"]["total"], 1_000_000);
        assert!(snapshot["progress"]["max_exploit"].is_number());
        let replay = call("nash", &merged(&hand, json!({"iterations": done}))).unwrap();
        assert!(snapshot["result"].to_string() == replay.json.to_string(), "snapshot after {done} iterations");
        seen.push(done);
    }
    let running = status(&id).unwrap();
    assert_eq!((&running["state"], &running["progress"]["phase"]), (&json!("running"), &json!("enumerated")));
    assert!(summary()["sessions"].as_array().unwrap().iter().any(|s| s["session"] == json!(id) && s["bytes"].as_u64() > Some(10_000)));
    assert!(cancel(&id));
    let stopped = wait(&id).unwrap();
    let done = stopped["iterations"].as_u64().unwrap();
    assert_eq!((&stopped["state"], &stopped["last"]["cancelled"], &stopped["last"]["partial"]), (&json!("idle"), &json!(true), &json!(done)));
    assert!(done >= *seen.last().unwrap() && done < 1_000_000);

    // Go on from there: a cancelled step says how far it got.
    apply(&id, &json!([{"lock": {"node": 0, "action": 1, "range": "TT+"}}, {"iterate": {"iterations": 1_000_000}}, {"unlock": {"node": 0, "action": 1}}])).unwrap();
    let snapshot = loop {
        let snapshot = result(&id, None).unwrap();
        if snapshot["progress"]["step"] == 1 && snapshot["progress"]["iteration"].as_u64() > Some(1) {
            break snapshot;
        }
    };
    let more = snapshot["progress"]["iteration"].as_u64().unwrap();
    let steps = |more: u64| json!([{"lock": {"node": 0, "action": 1, "range": "TT+"}}, {"iterate": {"iterations": more}}]);
    let replay = call("nash", &merged(&hand, json!({"iterations": done, "steps": steps(more)}))).unwrap();
    assert!(snapshot["result"].to_string() == replay.json.to_string(), "snapshot in a step");
    assert!(cancel(&id));
    let stopped = wait(&id).unwrap();
    assert_eq!((&stopped["last"]["applied"], &stopped["last"]["of"], &stopped["last"]["cancelled"]), (&json!(1), &json!(3), &json!(true)));
    let more = stopped["last"]["partial"].as_u64().unwrap();
    let replay = call("nash", &merged(&hand, json!({"iterations": done, "steps": steps(more)}))).unwrap();
    let live = result(&id, None).unwrap();
    assert!(live["result"].to_string() == replay.json.to_string(), "after the second cancel");
    assert_eq!(live["result"]["nodes"][0]["actions"][1]["locked"], true);

    // Closing a session that runs stops it.
    apply(&id, &json!([{"iterate": {"iterations": 1_000_000}}])).unwrap();
    assert!(close(&id));
    assert!(!close(&id) && !cancel(&id) && status(&id).is_none() && wait(&id).is_none());
    assert_eq!(result(&id, None), Err(Error::Unknown));
    assert_eq!(apply(&id, &json!([])), Err(Error::Unknown));
}

#[test]
fn arguments_and_limits() {
    let _guard = serial();
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 5});
    assert!(create(&json!({"stacks": [1000, 1000]})).unwrap_err().contains("invalid arguments"));
    // A Monte Carlo hand is kept by the session: it writes no file of its own.
    assert!(create(&merged(&hand, json!({"engine": "monte_carlo", "save": "x.hrcz"}))).unwrap_err().contains("save"));
    // What `nash` refuses after reading its arguments fails the session.
    let id = create(&merged(&hand, json!({"estimate_only": true}))).unwrap();
    let state = wait(&id).unwrap();
    assert_eq!((&state["state"], &state["error"]), (&json!("failed"), &json!("estimate_only needs the monte_carlo engine")));
    assert!(matches!(apply(&id, &json!([])), Err(Error::Failed(_))));
    assert!(close(&id));

    let id = create(&hand).unwrap();
    wait(&id).unwrap();
    assert!(matches!(apply(&id, &json!([{"shove": {}}])), Err(Error::Rejected(_))));
    assert!(matches!(result(&id, Some(&json!({"detail": ["everything"]}))), Err(Error::Rejected(_))));
    assert!(matches!(result(&id, Some(&json!({"display": "furlongs"}))), Err(Error::Rejected(_))));
    assert_eq!(status(&id).unwrap()["revision"], 1);

    // Too many: the one unused for longest goes.
    let before = set_limits(Limits { max_sessions: 2, idle: Duration::from_secs(3600), ..super::limits() });
    let second = create(&hand).unwrap();
    wait(&second).unwrap();
    // windows: a gap between two uses, not a wait (their order is all that counts; the clock is `Instant`, 100 ns there)
    std::thread::sleep(Duration::from_millis(100));
    assert!(status(&id).is_some());
    let third = create(&hand).unwrap();
    wait(&third).unwrap();
    assert!(status(&second).is_none() && status(&id).is_some() && status(&third).is_some());
    let all = summary();
    assert_eq!((&all["count"], &all["max_sessions"], &all["idle_seconds"]), (&json!(2), &json!(2), &json!(3600)));
    assert!(all["bytes"].as_u64() > Some(1000));
    // Unused for too long: forgotten.
    set_limits(Limits { max_sessions: 2, idle: Duration::from_millis(40), ..before });
    // windows: past the idle limit of 40 ms, then polled
    std::thread::sleep(Duration::from_millis(60));
    // Polled (at most 10 s), so a slow machine cannot fail it.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while summary()["count"] != 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(summary()["count"], 0);
    assert!(status(&id).is_none() && status(&third).is_none());
    set_limits(before);
}

/// A session made with a study mode says it in every result, and a session that had to make room for another leaves nothing behind.
#[test]
fn a_session_that_made_room_leaves_nothing_behind() {
    let _guard = serial();
    let hand = json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "iterations": 20, "mode": "fast"});
    let before = set_limits(Limits { max_sessions: 1, ..super::limits() });
    let first = create(&hand).unwrap();
    wait(&first).unwrap();
    let answer = &result(&first, None).unwrap()["result"];
    assert!(answer["mode"] == "fast" && answer["accuracy"].is_object(), "{answer}");
    let kept = std::sync::Arc::downgrade(&super::find(&first).unwrap().0);
    let second = create(&hand).unwrap();
    wait(&second).unwrap();
    assert!(status(&first).is_none());
    // (Its thread ends by itself once nobody can send to it.)
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while kept.upgrade().is_some() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(kept.upgrade().is_none());
    close(&second);
    set_limits(before);
}

/// Amounts that no count of the chips holds (a seventh of a chip): both engines' sessions say so in every result, as `nash` does, and `nash`
/// also about the next level of FGS.
#[test]
fn a_session_says_which_amounts_were_rounded() {
    let _guard = serial();
    let codes = |v: &Value| v["warnings"].as_array().map_or(0, |l| l.iter().filter(|w| w["code"] == "amount_rounded").count());
    let hand = json!({"stacks": [10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 1.0 / 7.0, "ante_type": "regular", "iterations": 100});
    let monte_carlo = json!({"engine": "monte_carlo", "threads": 1});
    for (extra, exact) in [(json!({}), false), (monte_carlo, false), (json!({"ante": 0.12, "ante_type": "regular"}), true)] {
        let id = create(&merged(&hand, extra)).unwrap();
        wait(&id).unwrap();
        for _ in 0..2 {
            let answer = result(&id, None).unwrap();
            assert_eq!(codes(&answer["result"]), usize::from(!exact), "{answer}");
            assert_eq!(answer["text"].as_str().unwrap().contains("was played as 0.14"), !exact);
        }
        close(&id);
    }
    let level = json!({"at_depth": 1, "big_blind": 2, "small_blind": 1, "ante": 1.0 / 7.0});
    let fgs = json!({"ante": 0, "iterations": 1, "cache": false, "equity": {"model": "fgs", "payouts": [60, 40], "depth": 1, "next_level": level}});
    let answer = call("nash", &merged(&hand, fgs)).unwrap().json;
    assert_eq!(codes(&answer), 1, "{}", answer["warnings"]);
    assert!(answer["warnings"][0]["message"].as_str().unwrap().starts_with("next_level.ante"));
}
