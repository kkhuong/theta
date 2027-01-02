//! A nodelock of the user's on a decision of a player who plays as a model: the user's wins, and when it is taken off the model plays there again.

use serde_json::{json, Value};

const LINE: &str = "check, bet 50";

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args)
        .unwrap_or_else(|e| panic!("{op}: {e}"))
        .json
}

/// A river with a model on OOP (or none yet); `handle` is its own.
struct Spot(&'static str);

impl Spot {
    fn solve(handle: &'static str) -> Spot {
        call(
            "postflop_solve",
            json!({"board": "Kh7d2c5s9h", "pot": 10, "ante": 0, "stack": 20, "handle": handle, "oop_range": "KK,86s,77,A7,QJ,JT", "ip_range": "AK,KQ,99,QJ,T9,86s",
                   "bets": {"river": {"bet": "50, 100", "raise": "60"}}, "threads": 1, "accuracy": 0.2, "max_iterations": 400}),
        );
        Spot(handle)
    }

    fn model(&self, fold_to_bet: f64) {
        let value = |value: f64| json!({"value": value, "evidence": "estimated"});
        let model = json!({"name": "folder", "description": "", "kind": "custom", "preflop": {},
                           "postflop": {"any": {"fold_to_bet": value(fold_to_bet), "raise_vs_bet": value(0.0)}}});
        call(
            "postflop_play_as_model",
            json!({"handle": self.0, "model": model, "player": "oop", "max_iterations": 0}),
        );
    }

    fn lock(&self, args: Value) -> Value {
        let mut all = json!({"handle": self.0, "max_iterations": 0});
        all.as_object_mut()
            .unwrap()
            .extend(args.as_object().unwrap().clone());
        call("postflop_lock", all)
    }

    fn call_always(&self) -> Value {
        self.lock(json!({"line": LINE, "strategy": {"all": [0, 1, 0]}}))
    }

    /// How each hand plays at the decision.
    fn play(&self) -> Value {
        call(
            "postflop_node",
            json!({"handle": self.0, "line": LINE, "hands": true}),
        )["hands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|hand| json!([hand["hand"], hand["strategy"]]))
            .collect()
    }

    /// Every nodelock in the tree, whoever made it.
    fn in_tree(&self) -> Vec<String> {
        let locks = call("postflop_locks", json!({"handle": self.0}));
        serde_json::from_value(locks["in_tree"].clone()).unwrap()
    }
}

#[test]
fn the_model_plays_again_where_the_nodelock_is_taken_off() {
    let spot = Spot::solve("nm-1");
    spot.model(0.8);
    let (play, in_tree) = (spot.play(), spot.in_tree());
    for off in [
        json!({"line": LINE, "unlock": true}),
        json!({"unlock_all": true}),
        json!({"undo": true}),
    ] {
        spot.call_always();
        assert_ne!(spot.play(), play, "the user's nodelock wins");
        let answer = spot.lock(off.clone());
        assert_eq!(spot.play(), play, "{off}");
        assert_eq!(spot.in_tree(), in_tree, "{off}");
        if off["undo"].is_null() {
            assert!(
                answer["model_note"]
                    .as_str()
                    .is_some_and(|note| note.contains("plays here again")),
                "{off}: {}",
                answer["model_note"]
            );
        }
    }
    // Twice nodelocked, once taken off: the model all the same.
    spot.call_always();
    spot.lock(json!({"line": LINE, "strategy": {"all": [0.5, 0.5, 0]}}));
    spot.lock(json!({"line": LINE, "unlock": true}));
    assert_eq!(spot.play(), play);
    // The model's own decision can be freed too, and undone.
    let answer = spot.lock(json!({"line": LINE, "unlock": true}));
    assert_eq!(spot.in_tree().len() + 1, in_tree.len());
    assert_eq!(
        answer["model_note"],
        "the player model does not play here; put it on again to have it there too"
    );
    spot.lock(json!({"undo": true}));
    assert_eq!((spot.play(), spot.in_tree()), (play, in_tree));
    call("postflop_close", json!({"handle": "nm-1"}));
}

/// A model put on over a nodelock leaves that decision out, so it has no play to go back to: said, not guessed.
#[test]
fn a_model_put_on_after_the_nodelock_is_not_there() {
    let spot = Spot::solve("nm-2");
    spot.call_always();
    spot.model(0.8);
    let path = spot.lock(json!({"line": LINE, "strategy": {"all": [0, 1, 0]}}))["path"]
        .as_str()
        .unwrap()
        .to_string();
    let answer = spot.lock(json!({"line": LINE, "unlock": true}));
    assert!(!spot.in_tree().contains(&path));
    assert!(
        answer["model_note"]
            .as_str()
            .is_some_and(|note| note.contains("put it on again")),
        "{}",
        answer["model_note"]
    );
    call("postflop_close", json!({"handle": "nm-2"}));
}

/// A model that is off comes back by no way of undoing a nodelock.
#[test]
fn undo_brings_no_model_back_that_is_off() {
    let spot = Spot::solve("nm-3");
    spot.model(0.8);
    spot.call_always();
    call(
        "postflop_play_as_model",
        json!({"handle": "nm-3", "off": true, "max_iterations": 0}),
    );
    spot.lock(json!({"undo": true}));
    assert_eq!(spot.in_tree(), Vec::<String>::new());
    // Another model after the nodelock: the one before it does not come back either.
    spot.model(0.8);
    spot.call_always();
    spot.model(0.3);
    spot.lock(json!({"undo": true}));
    let now = spot.play();
    spot.model(0.8);
    assert_ne!(now, spot.play());
    call("postflop_close", json!({"handle": "nm-3"}));
}
