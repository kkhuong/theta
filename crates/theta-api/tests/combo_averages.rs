//! Averages over combos: a hand counts in an EV or an equity as often as it is really dealt, reach x the opponent's combos it leaves. By reach
//! alone (until 2026-12-26) the EV of an action did not fit the range's EV beside it: 63.5 for a check that is always taken in a range
//! worth 42.8, and the two players' equities added up to more than 100 %. The shown frequencies stay by reach.

use serde_json::{json, Value};

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// Aces that hold the opponent's ace, beside hands that hold none of his cards.
fn spot(more: Value) -> Value {
    let mut a = json!({"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 100, "oop_range": "AcAd,KcQc", "ip_range": "AcKs,AcQs,AcJs,JhTh,8h8d", "threads": 1,
                       "bets": {"river": {"bet": "100", "raise": ""}}, "bunching": {"method": "none"}, "accuracy": 0.01, "max_iterations": 2000});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

fn icm() -> Value {
    json!({"equity": {"model": "icm", "payouts": [1000, 600, 400]}, "table": {"stacks": [150, 200], "other_stacks": [90, 300]}})
}

/// The means of the node's hands with their own weights must be what the node says of the range, of a cell and of an action.
fn holds_together(node: &Value) {
    let hands = node["hands"].as_array().unwrap();
    let who = if node["player"] == "OOP" { "oop" } else { "ip" };
    let n = node["actions"].as_array().unwrap().len();
    let near = |got: &Value, want: f64, what: &str| assert!((f(got) - want).abs() < 1e-6 * want.abs().max(1.0), "{what}: {got} is not {want}");
    // Over some hands: the EV, and per action its EV with the share of the deals in which it is taken.
    let means = |hands: &[&Value]| -> (f64, Vec<(f64, f64)>) {
        let w: f64 = hands.iter().map(|h| f(&h["ev_weight"])).sum();
        let ev = hands.iter().filter(|h| f(&h["ev_weight"]) > 0.0).map(|h| f(&h["ev_weight"]) * f(&h["ev"])).sum::<f64>() / w;
        let acts = (0..n).map(|k| {
            let taken: Vec<_> = hands.iter().map(|h| (f(&h["ev_weight"]) * f(&h["strategy"][k]), f(&h["action_ev"][k]))).filter(|x| x.0 > 0.0 && x.1.is_finite()).collect();
            let s: f64 = taken.iter().map(|x| x.0).sum();
            (s / w, taken.iter().map(|x| x.0 * x.1).sum::<f64>() / s)
        }).collect();
        (ev, acts)
    };
    let all: Vec<&Value> = hands.iter().collect();
    let (ev, acts) = means(&all);
    near(&node["players"][who]["values"]["ev"], ev, "the range");
    for (k, (_, aev)) in acts.iter().enumerate().filter(|(_, a)| a.0 > 1e-9) {
        near(&node["actions"][k]["ev"], *aev, &format!("action {k}"));
    }
    // What the actions are worth, as often as they are taken, is what the range is worth.
    let sum: f64 = acts.iter().filter(|a| a.0 > 1e-9).map(|a| a.0 * a.1).sum();
    assert!((sum - ev).abs() < 0.002 * ev.abs().max(1.0), "{sum} beside {ev}");
    for (class, cell) in node["grid"].as_object().unwrap() {
        let own: Vec<&Value> = hands.iter().filter(|h| {
            let x = h["hand"].as_str().unwrap().as_bytes();
            let c = class.as_bytes();
            let ranks = (x[0], x[2]) == (c[0], c[1]) || (x[2], x[0]) == (c[0], c[1]);
            ranks && (c.len() == 2 || (c[2] == b's') == (x[1] == x[3]))
        }).collect();
        let (ev, acts) = means(&own);
        near(&cell["ev"], ev, class);
        for (k, (_, aev)) in acts.iter().enumerate().filter(|(_, a)| a.0 > 1e-9) {
            near(&cell["action_ev"][k], *aev, &format!("{class}, action {k}"));
        }
    }
}

#[test]
fn the_actions_are_worth_what_the_range_is() {
    for more in [json!({}), icm()] {
        let s = call("postflop_solve", spot(more));
        let h = &s["handle"];
        for line in ["", "check", "bet 100"] {
            holds_together(&call("postflop_node", json!({"handle": h, "line": line, "hands": true})));
        }
        let root = call("postflop_node", json!({"handle": h, "line": ""}));
        let eq = |who: &str| f(&root["players"][who]["values"]["eq"]);
        assert!((eq("oop") + eq("ip") - 1.0).abs() < 1e-6, "{} {}", eq("oop"), eq("ip"));
        // Always (99.98 %) taken: worth the range's EV, not 1.5 times as much.
        let check = &root["actions"][0];
        assert!(f(&check["frequency"]) < 0.99 || (f(&check["ev"]) / f(&root["players"]["oop"]["values"]["ev"]) - 1.0).abs() < 0.02, "{check}");
        // The best response is measured from the same EV.
        let best = call("postflop_exploit", json!({"handle": h, "line": ""}));
        let ev = f(&root["players"]["oop"]["values"]["ev"]);
        assert!((f(&best["totals"]["ev"]) - ev).abs() < 1e-3 * ev, "{} beside {ev}", best["totals"]);
        call("postflop_close", json!({"handle": h}));
    }
}

/// The study tables: the classes' shares of the deals add up to the range's equity.
#[test]
fn the_study_tables_fit_the_range() {
    let s = call("postflop_solve", spot(json!({})));
    let study = call("postflop_study", json!({"handle": s["handle"], "line": ""}));
    let node = call("postflop_node", json!({"handle": s["handle"], "line": "", "hands": true}));
    let hands = node["hands"].as_array().unwrap();
    for b in study["players"]["oop"]["buckets"].as_array().unwrap().iter().filter(|b| f(&b["combos"]) > 0.0) {
        let own: Vec<_> = hands.iter().filter(|h| f(&h["equity"]) >= f(&b["lo"]) && (f(&h["equity"]) < f(&b["hi"]) || f(&b["hi"]) >= 1.0)).collect();
        let w: f64 = own.iter().map(|h| f(&h["ev_weight"])).sum();
        let want = own.iter().map(|h| f(&h["ev_weight"]) * f(&h["ev"])).sum::<f64>() / w;
        assert!((f(&b["ev"]) - want).abs() < 2e-3, "{b}: {want}");
    }
}

/// Three players: a class is worth its hands as often as each is dealt.
#[test]
fn three_players_too() {
    let players = json!([{"name": "BB", "stack": 20, "range": "AA,KQs"}, {"name": "CO", "stack": 20, "range": "AK,QQ"}, {"name": "BTN", "stack": 20, "range": "AQ,JJ"}]);
    let r = call("postflop_solve_multiway", json!({"board": "As7d2c9h4s", "pot": 9, "ante": 0, "players": players, "bets": {"river": {"bet": [50], "raise": [], "allin": true}},
                                                    "cap": 1, "iterations": 100, "threads": 1, "detail_depth": 1}));
    let node = &r["nodes"][0];
    let (evs, weights) = (node["hand_ev"].as_object().unwrap(), node["ev_weight"].as_object().unwrap());
    let mean = |keep: &dyn Fn(&str) -> bool| {
        let own: Vec<_> = evs.iter().filter(|(h, _)| keep(h) && f(&weights[*h]) > 0.0).map(|(h, e)| (f(&weights[h]), f(e))).collect();
        own.iter().map(|x| x.0 * x.1).sum::<f64>() / own.iter().map(|x| x.0).sum::<f64>()
    };
    assert!((mean(&|_| true) - f(&node["ev"][0])).abs() < 1e-3, "{} beside {}", mean(&|_| true), node["ev"]);
    assert!((mean(&|h| h.starts_with('A')) - f(&node["classes"]["AA"]["ev"])).abs() < 1e-3, "{}", node["classes"]["AA"]);
}

/// WHY: what a kind of hand gains by betting is the mean of its hands' gains, each as often as it is dealt, so it is the difference of the EVs
/// it explains.
#[test]
fn why_adds_up_to_the_ev_it_explains() {
    let s = call("postflop_solve", spot(json!({"max_iterations": 30, "accuracy": 5})));
    let why = call("postflop_why", json!({"handle": s["handle"], "line": "", "target": "bet 100", "hands": true}));
    let hands = why["hands"].as_array().unwrap();
    let mut kinds = 0;
    for l in why["lines"].as_array().unwrap() {
        let own: Vec<_> = hands.iter().filter(|h| h["kind"] == l["kind"]).collect();
        let w: f64 = own.iter().map(|h| f(&h["ev_weight"])).sum();
        let want = own.iter().map(|h| f(&h["ev_weight"]) * f(&h["gain"])).sum::<f64>() / w;
        let parts: f64 = l["parts"].as_object().unwrap().values().map(f).sum();
        assert!((parts - want).abs() < 1e-3 * want.abs().max(1.0), "{}: {parts} is not {want}", l["kind"]);
        kinds += 1;
    }
    assert!(kinds > 0);
}

/// WHY in a report is in shares of the pot: of what the pot is worth in prizes under ICM. (Prize money over a pot in chips until 2026-12-26: 0.4 %
/// where chips have 13 %.)
#[test]
fn why_in_a_report_is_a_share_of_the_pot_under_icm_too() {
    let largest = |more: Value| -> f64 {
        let mut s = json!({"pot": 100, "ante": 0, "stack": 200, "oop_range": "AA,KQs,98s,55", "ip_range": "KK,AJs,T9s,66", "cap": 1, "bunching": {"method": "none"},
                           "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "66", "raise": ""}, "river": {"bet": "a", "raise": ""}}, "accuracy": 1, "threads": 2});
        s.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let r = call("postflop_report", json!({"spot": s, "flops": ["7s7h2d"], "why": true}));
        ["oop", "ip_after_check"].iter().flat_map(|k| r["why"][k]["lines"].as_array().cloned().unwrap_or_default())
            .flat_map(|l| l["bet_parts"].as_object().unwrap().values().map(|v| f(v).abs()).collect::<Vec<_>>()).fold(0.0, f64::max)
    };
    let (chips, prizes) = (largest(json!({})), largest(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [200, 500], "other_stacks": [400]}})));
    assert!(chips > 0.05, "{chips}");
    assert!((0.3..3.0).contains(&(prizes / chips)), "{prizes} of the pot in prizes, {chips} in chips");
}

/// The turn's cards together are worth what the turn is worth before it is dealt, and a group what its cards are.
#[test]
fn the_turn_cards_are_worth_what_the_turn_is() {
    // Narrow ranges full of hearts: how often a hand is dealt goes far by the card.
    call("postflop_solve", json!({"board": "Kh7h2c", "pot": 10, "ante": 0, "stack": 20, "oop_range": "AhQh,AhJh,JhTh,KsQs,7s7c,AcKc,QdJd", "ip_range": "AhKs,QhJh,KdQd,Th9h,2s2d,AsAd,9c8c",
        "bets": {"flop": {"bet": "50"}, "turn": {"bet": "75"}, "river": {"bet": "75"}}, "cap": 1, "bunching": "none", "device": "cpu", "threads": 2, "accuracy": 0.2, "max_iterations": 300, "settle": false, "handle": "cards"}));
    let before = call("postflop_node", json!({"handle": "cards", "line": "check, check"}));
    let t = call("postflop_turn_cards", json!({"handle": "cards", "line": "check, check"}));
    call("postflop_close", json!({"handle": "cards"}));
    let cards = t["cards"].as_array().unwrap();
    let mean = |by: &str, of: &str, list: &[&Value]| list.iter().map(|c| f(&c[by]) * f(&c[of])).sum::<f64>() / list.iter().map(|c| f(&c[by])).sum::<f64>();
    let all: Vec<&Value> = cards.iter().collect();
    for of in ["ev", "equity"] {
        let whole = f(&before["players"]["oop"][of]);
        assert!((mean("ev_weight", of, &all) - whole).abs() < 2e-3, "{of}: {} over the cards, {whole} before them", mean("ev_weight", of, &all));
    }
    let mut apart: f64 = 0.0;
    for g in t["groups"].as_array().unwrap() {
        let mine: Vec<&Value> = cards.iter().filter(|c| c["groups"].as_array().unwrap().contains(&g["group"])).collect();
        assert!((f(&g["ev"]) - mean("ev_weight", "ev", &mine)).abs() < 2e-3, "{}", g["group"]);
        apart = apart.max((f(&g["ev"]) - mean("combos", "ev", &mine)).abs());
    }
    assert!(apart > 0.01, "by combos it is as good ({apart}): this spot checks nothing");
}
