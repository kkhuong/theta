//! The postflop form's bunching effect (`web/app/js/postflopform.js`): what each setting sends to `postflop_solve`, a
//! preflop line's folds, a solve's setting read back, the badge. Runs `tests/bunching_form.mjs` in node; skipped with a
//! notice when node is missing.

use std::path::Path;
use std::process::Command;

#[test]
fn the_form_sends_and_reads_back_the_bunching_setting() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = match Command::new("node").arg(here.join("tests/bunching_form.mjs")).arg(here.join("web/app/js")).output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("skipped: node is not installed ({e})");
            return;
        }
    };
    assert!(out.status.success(), "bunching form checks failed:\n{}", String::from_utf8_lossy(&out.stderr));
    // What the form sends, asked of the engine: the folded players each way in is solved with.
    let sent: Vec<(String, String, serde_json::Value)> = serde_json::from_slice(&out.stdout).expect("the form's requests");
    assert!(sent.len() >= 10);
    for (name, folded, mut args) in sent {
        let spot = serde_json::json!({"board": "Kh7d2c5s9h", "oop_range": "22+,A2s+,K9s+,QJs", "ip_range": "22+,A2s+,KTs+", "bets": {"river": {"bet": "75", "raise": "a"}}, "threads": 1, "max_iterations": 2});
        // The form's own line says the same seats before the solve.
        let said = args.as_object_mut().unwrap().remove("said").unwrap();
        if !folded.is_empty() {
            assert!(said.as_str().unwrap().starts_with(&format!("Folded: {folded}.")), "{name}: {said}");
        }
        args.as_object_mut().unwrap().extend(spot.as_object().unwrap().clone());
        let answer = theta_api::call("postflop_solve", &args);
        // (Positions that cannot be are sent, and refused: without them it would be another game.)
        if name == "one seat twice" {
            assert!(answer.unwrap_err().contains("two players in one seat"));
            continue;
        }
        let r = answer.unwrap_or_else(|e| panic!("{name}: {e}")).json;
        let used = &r["run"]["bunching"];
        let seats: Vec<&str> = used["folded"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).collect();
        assert_eq!(seats.join(" "), folded, "{name}: {used}");
        assert_eq!(used["method"], if folded.is_empty() { "none" } else { "marginal" }, "{name}");
        assert!(!folded.is_empty() || used["reason"].as_str().is_some_and(|r| !r.is_empty()), "{name}: {used}");
    }
}
