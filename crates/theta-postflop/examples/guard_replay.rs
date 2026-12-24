//! What a solve stopped by an iteration cap, or cancelled, returns on the traces of `late_jumps` (results/late_jumps_2026-12-24).
//!
//!   guard_replay TRACES.jsonl
//!
//! For every trace and every cap from 60 to 480 (steps of 10) it replays theta-study's solve loop: checks at its fixed
//! spacing (a quarter of the iterations, 10 to 50, and at the cap), target 0.3 % of the pot, the spike guard on for the
//! last-iterate modes as shipped. One JSON line per trace and stop: the cap, `cancel` (stopped there without the guard's
//! wait), where it stopped, what it returns (`pct`), the best check it had made (`best`), extended, flagged.
use theta_postflop::convergence::{Guard, GuardConfig, Limit};

fn main() {
    let path = std::env::args().nth(1).expect("guard_replay TRACES.jsonl");
    for line in std::fs::read_to_string(path).unwrap().lines().filter(|l| !l.is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let trace: Vec<(u64, f64)> = v["checks"].as_array().unwrap().iter().map(|c| (c[0].as_u64().unwrap(), c[1].as_f64().unwrap())).collect();
        // The first measured point at or after `it` (traces hold every second iteration).
        let at = |it: u64| trace.iter().find(|c| c.0 >= it).copied();
        let last = matches!(v["mode"].as_str().unwrap(), "low" | "compact");
        for cancel in [false, true] {
            for cap in (60..=480).step_by(10) {
                let mut g = Guard::new(GuardConfig::for_last_iterate(last), 0.3);
                let (mut done, mut limit, mut best, mut pct) = (0u64, cap, f64::INFINITY, f64::NAN);
                let mut ended = false;
                while done < limit {
                    let step = g.spacing((done / 4).clamp(10, 50)).min(limit - done);
                    let Some((_, e)) = at(done + step) else { ended = true; break };
                    done += step;
                    pct = e;
                    g.record(done, e);
                    best = best.min(e);
                    if e <= 0.3 || g.settled() {
                        break;
                    }
                    if done >= limit && !cancel && g.extend(Limit::Iterations, done, 0.0, cap, None) {
                        limit = g.iteration_cap(limit);
                    }
                }
                if ended {
                    continue;
                }
                let r = g.finish(done, 0.0, false);
                println!(
                    r#"{{"kind":{},"board":{},"behind":{},"mode":{},"extra":{},"cap":{cap},"cancel":{cancel},"stopped":{done},"pct":{pct},"best":{best},"target":{},"extended":{},"flagged":{}}}"#,
                    v["kind"], v["board"], v["behind"], v["mode"], v["extra"], pct <= 0.3, r.extension.is_some(), r.warning.is_some()
                );
            }
        }
    }
}
