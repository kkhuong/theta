//! Nodelocking a player model onto a spot and the answer to it stay on the spot's own threads (`threads`), never on
//! rayon's global pool: a report's two workers each have their share of the cores, and the global pool is all of them.
//! Its own test program: it keeps the global pool busy. No ante (the pot is dead money).

use serde_json::{json, Value};
use std::sync::{Arc, Barrier};

/// A model that leaves decisions free (solved again) and one that fixes them all (one walk): with every thread of the
/// global pool held, both finish.
#[test]
fn a_model_is_locked_and_answered_on_the_spots_threads() {
    let call = |op: &str, a: Value| {
        theta_api::call(op, &a)
            .unwrap_or_else(|e| panic!("{op}: {e}"))
            .json
    };
    let free =
        json!({"name": "bettor", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6}}});
    let fixed = json!({"name": "robot", "postflop": {"any": {"stab": 0.6, "cbet": 0.6, "lead": 0.6, "fold_to_bet": 0.4, "raise_vs_bet": 0.1, "fold_to_raise": 0.5, "reraise": 0.1}}});
    for (handle, model) in [("held-free", free), ("held-fixed", fixed)] {
        call(
            "postflop_solve",
            json!({"handle": handle, "board": "Ks7d2c5h", "pot": 100, "ante": 0, "stack": 150, "oop_range": "AA,KK,QQ,AK,KQ,QJ,JT", "ip_range": "AA,KK,TT,AK,KJ,QJ,T9s",
            "bets": {"turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}}, "cap": 2, "accuracy": 0, "max_iterations": 20, "threads": 2, "device": "cpu"}),
        );
        let held = Arc::new(Barrier::new(rayon::current_num_threads() + 1));
        let release = Arc::new(Barrier::new(rayon::current_num_threads() + 1));
        let (h, r) = (held.clone(), release.clone());
        rayon::spawn_broadcast(move |_| {
            h.wait();
            r.wait();
        });
        held.wait();
        let (tx, rx) = std::sync::mpsc::channel();
        let args = json!({"handle": handle, "model": model, "player": "ip", "accuracy": 0, "max_iterations": 20});
        let worker = std::thread::spawn(move || {
            tx.send(theta_api::call("postflop_play_as_model", &args).map(|o| o.json))
        });
        let answer = rx.recv_timeout(std::time::Duration::from_secs(60));
        // Let the pool go before any failure: the call can then end.
        release.wait();
        let _ = worker.join();
        let answer = answer
            .unwrap_or_else(|_| panic!("{handle}: the call waited for the global pool"))
            .unwrap();
        assert!(
            answer["model"]["decisions"].as_u64().unwrap() > 0,
            "{answer}"
        );
        call("postflop_close", json!({"handle": handle}));
    }
}
