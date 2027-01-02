//! A spot that is changed, closed or solved anew while it is read for a long time: the answer is of the spot that was asked, whole, and the next one is
//! of what there is then.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

fn turn(handle: &str, pot: f64) -> Value {
    let sizes = json!({"bet": "50,a", "raise": "a"});
    json!({"board": "Ks7s2c5h", "pot": pot, "stack": 40, "ante": 0, "oop_range": "22+,A8s+,KTs+,QJs,AJo+,KQo", "ip_range": "22+,A8s+,KTs+,QJs,AJo+,KQo",
        "bets": {"turn": sizes, "river": sizes}, "device": "cpu", "threads": 1, "max_iterations": 20, "accuracy": 0.01, "handle": handle})
}

/// What may happen to a spot while it is read.
const CHANGES: [fn(&str); 3] = [
    |handle| {
        lock::lock(&json!({"handle": handle, "line": "", "frequency": {"action": "check", "frequency": 1.0}, "fit": "scale", "max_iterations": 0})).unwrap();
    },
    |handle| {
        close(&json!({"handle": handle})).unwrap();
    },
    |handle| {
        solve(&turn(handle, 9.0)).unwrap();
    },
];

/// `ask` while each of the changes comes: what it says alone. The change is asked for once the spot is held.
fn stays_whole(name: &str, ask: fn(&str) -> Result<Value, String>) {
    for (at, change) in CHANGES.into_iter().enumerate() {
        let handle = format!("held-{name}-{at}");
        solve(&turn(&handle, 6.0)).unwrap();
        let alone = ask(&handle).unwrap();
        let spot = get(&handle).unwrap();
        let done = AtomicBool::new(false);
        let (during, held) = std::thread::scope(|scope| {
            let count = scope.spawn(|| {
                let answer = ask(&handle);
                done.store(true, Ordering::SeqCst);
                answer
            });
            let mut held = false;
            while !held && !done.load(Ordering::SeqCst) {
                held = spot.try_lock().is_err();
            }
            change(&handle);
            (count.join().unwrap().unwrap(), held)
        });
        assert!(
            held,
            "{name}: answered before the change came: the test checks nothing"
        );
        assert_eq!(during, alone, "{name}, change {at}");
        match ask(&handle) {
            Ok(after) => assert_ne!(
                after, alone,
                "{name}, change {at}: the old answer on a changed spot"
            ),
            Err(gone) => assert!(at == 1 && gone.contains("is open"), "{gone}"),
        }
        let _ = close(&json!({"handle": handle}));
    }
}

#[test]
#[cfg_attr(miri, ignore = "solves turns: too slow under Miri")]
fn why_is_of_the_spot_that_was_asked() {
    // (The all-in is hardly played: its split solves a private copy.)
    stays_whole("why", |handle| {
        exploit::why(&json!({"handle": handle, "line": "", "target": "bet 50", "also": ["allin"]}))
            .map(|o| o.json)
    });
}

#[test]
#[cfg_attr(miri, ignore = "solves turns: too slow under Miri")]
fn a_card_report_is_of_one_solve() {
    stays_whole("cards", |handle| {
        crate::street_cards::run(
            crate::street_cards::Street::River,
            &json!({"handle": handle, "line": "check, check"}),
        )
        .map(|o| o.json)
        .map_err(String::from)
    });
}
