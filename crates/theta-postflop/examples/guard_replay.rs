//! What a real solve returns on the traces of `late_jumps` (results/late_jumps_2026-12-24).
//!
//!   guard_replay TRACES.jsonl [TARGET_PCT] [CAPS]      default 0.3 and 60:480:10 (from:to:step; one number: that cap)
//!
//! Replays theta-study's solve loop (`run_solver_loop`) on every trace: its grid of chunks (a quarter of the iterations, 10 to
//! 50), its check timing (`CheckPlan`, predict, the default), the stop at the target, the iteration cap, and the spike guard as
//! shipped (on for the last-iterate modes). With several caps also a cancel at the same iteration (no guard's wait). One JSON
//! line per trace and stop: where it stopped, what it returns (`pct`), the best check it had made (`best`), the best the
//! trace had reached by then (`seen`), extended, flagged, past_end (the
//! stopping check lies behind the end of the trace: `pct` is then the trace's last value, an upper guess, if no new jump came).
use theta_postflop::check_timing::{CheckPlan, CheckTiming};
use theta_postflop::convergence::{Guard, GuardConfig, Limit};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let target: f64 = a.get(1).map_or(0.3, |t| t.parse().unwrap());
    let caps: Vec<usize> = a.get(2).map_or("60:480:10", |s| s.as_str()).split(':').map(|x| x.parse().unwrap()).collect();
    let (from, to, step) = if caps.len() == 1 { (caps[0], caps[0], 1) } else { (caps[0], caps[1], caps[2]) };
    for line in std::fs::read_to_string(&a[0]).unwrap().lines().filter(|l| !l.is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        let trace: Vec<(u64, f64)> = v["checks"].as_array().unwrap().iter().map(|c| (c[0].as_u64().unwrap(), c[1].as_f64().unwrap())).collect();
        // The first measured point at or after `it` (traces hold every second iteration).
        let at = |it: u64| trace.iter().find(|c| c.0 >= it).map(|c| c.1);
        let last = matches!(v["mode"].as_str().unwrap().split('+').next().unwrap(), "low" | "compact");
        for cancel in [false, true] {
            if cancel && from == to {
                continue;
            }
            for cap in (from as u64..=to as u64).step_by(step) {
                let mut g = Guard::new(GuardConfig::for_last_iterate(last), target);
                let mut plan = CheckPlan::new(CheckTiming::Predict, target);
                let grid = |done: u64| (done / 4).clamp(10, 50);
                let (mut done, mut limit, mut best, mut pct) = (0u64, cap, f64::INFINITY, f64::NAN);
                let (mut ended, mut past) = (false, false);
                while done < limit {
                    let after = done + g.spacing(grid(done)).min(limit - done);
                    if g.config.on && after * 4 >= limit * 3 {
                        plan.dense();
                    }
                    let check = after >= limit || g.extending() || plan.due(after, after + g.spacing(grid(after)));
                    done = after;
                    if !check {
                        continue;
                    }
                    let e = match (at(done), trace.last()) {
                        (Some(e), _) => e,
                        // The plan's next check lies behind the trace, which ended at the target: the solve stops at that check.
                        (None, Some(&(_, e))) if e <= target => {
                            past = true;
                            e
                        }
                        _ => {
                            ended = true;
                            break;
                        }
                    };
                    pct = e;
                    g.record(done, e);
                    plan.measured(g.checks(), g.spacing(grid(done)));
                    best = best.min(e);
                    if e <= target || g.settled() {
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
                let seen = trace.iter().filter(|c| c.0 <= done && c.0 >= 20).map(|c| c.1).fold(f64::INFINITY, f64::min);
                println!(
                    r#"{{"kind":{},"board":{},"behind":{},"mode":{},"extra":{},"cap":{cap},"cancel":{cancel},"stopped":{done},"pct":{pct},"best":{best},"seen":{seen},"target":{},"extended":{},"flagged":{},"past_end":{past}}}"#,
                    v["kind"], v["board"], v["behind"], v["mode"], v["extra"], pct <= target, r.extension.is_some(), r.warning.is_some()
                );
            }
        }
    }
}
