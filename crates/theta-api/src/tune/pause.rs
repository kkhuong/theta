//! A calibration nobody asked for gives the machine up at once when somebody solves, and goes on later with everything it has measured
//! (2026-12-25). Every timed run goes through [`Session::clean`]: one that a solve touched is thrown away and run again, the ones before it
//! stay. After [`MOST_PAUSES`] pauses or [`MOST_WAIT`] of waiting in all it stops for good and what is measured is saved.

use super::{Session, HANDLE};
use serde_json::{json, Map, Value};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The errors that end a calibration rather than one of its races.
pub(super) const CANCELLED: &str = "cancelled";
pub(super) const GAVE_UP: &str = "interrupted too often: the calibration stopped with what it had";

/// Whether `e` ends the calibration.
pub(super) fn ends(e: &str) -> bool {
    e == CANCELLED || e == GAVE_UP
}

/// A file whose calibration gave up this many times is left as it is: `theta tune` measures the rest.
pub(super) const MOST_TRIES: u64 = 3;
pub(super) const MOST_PAUSES: u32 = 30;
pub(super) const MOST_WAIT: Duration = Duration::from_secs(3600);

pub(super) struct Pause {
    /// Set while somebody solves ([`watched`]); the calibration's own solves stop for it.
    pub stop: Arc<AtomicBool>,
    pub busy: fn() -> bool,
    /// The machine must have been quiet this long before the work goes on.
    pub calm: Duration,
    pub most_pauses: u32,
    pub most_wait: Duration,
    pub pauses: Cell<u32>,
    pub waited: Cell<Duration>,
}

impl Pause {
    pub fn new(stop: Arc<AtomicBool>, busy: fn() -> bool) -> Pause {
        Pause { stop, busy, calm: Duration::from_secs(5), most_pauses: MOST_PAUSES, most_wait: MOST_WAIT, pauses: Cell::new(0), waited: Cell::new(Duration::ZERO) }
    }
}

impl Session<'_> {
    /// `run` on a machine nobody else solves on: waits for that first, and runs it again where a solve started meanwhile. Errors that
    /// [`ends`] knows: cancelled, or given up.
    pub(super) fn clean<R>(&self, mut run: impl FnMut() -> Result<R, String>) -> Result<R, String> {
        loop {
            self.check()?;
            if let Some(p) = self.pause.as_ref().filter(|p| p.stop.load(Ordering::Relaxed)) {
                self.sit_out(p)?;
            }
            let out = run();
            self.check()?;
            if !self.pause.as_ref().is_some_and(|p| p.stop.load(Ordering::Relaxed)) {
                return out;
            }
        }
    }

    /// Waits until nobody solves and other programs leave the machine alone; none of it counts as the calibration's time.
    fn sit_out(&self, p: &Pause) -> Result<(), String> {
        p.pauses.set(p.pauses.get() + 1);
        if p.pauses.get() == 1 {
            eprintln!("theta: a solve started: measuring the speed settings goes on when the machine is quiet");
        }
        // The last spot's memory is for the solve.
        let _ = crate::call_uncached("postflop_close", &json!({"handle": HANDLE}));
        let start = Instant::now();
        let mut quiet_since = None;
        let ended = loop {
            if p.pauses.get() > p.most_pauses || p.waited.get() + start.elapsed() > p.most_wait {
                break Err(GAVE_UP.to_string());
            }
            if (p.busy)() || self.others_busy() {
                quiet_since = None;
            } else if quiet_since.get_or_insert_with(Instant::now).elapsed() >= p.calm {
                p.stop.store(false, Ordering::Relaxed);
                break Ok(());
            }
            std::thread::sleep(p.calm.min(Duration::from_secs(1)).max(Duration::from_millis(5)));
        };
        p.waited.set(p.waited.get() + start.elapsed());
        self.paused.set(self.paused.get() + start.elapsed());
        ended
    }
}

impl Session<'_> {
    /// Whether the interrupted calibration this one goes on from measured `name`, a knob or a class.
    fn had(&self, name: &str) -> Option<&Value> {
        self.kept.as_ref().filter(|k| k["interrupted"]["measured"].as_array().is_some_and(|m| m.iter().any(|x| x == name)))
    }

    /// Takes a knob over from it, in force for what is measured later.
    pub(super) fn take_knob(&mut self, knob: &str) -> bool {
        let Some(entry) = self.had(knob).map(|k| k["knobs"][knob].clone()).filter(|e| !e["value"].is_null()) else { return false };
        self.chosen.push((knob.into(), entry["value"].clone()));
        self.knobs.insert(knob.into(), entry);
        self.measured += 1;
        true
    }

    /// Takes a class of the device table over from it.
    pub(super) fn take_class(&self, class: &str, table: &mut Map<String, Value>, costs: &mut Map<String, Value>, detail: &mut Map<String, Value>) -> bool {
        let Some(d) = self.had(class).map(|k| &k["knobs"]["device"]).filter(|d| !d["value"][class].is_null()) else { return false };
        for (part, out) in [("value", table), ("costs", costs), ("classes", detail)] {
            if !d[part][class].is_null() {
                out.insert(class.into(), d[part][class].clone());
            }
        }
        true
    }
}

/// What the file of a calibration that gave up says of itself: the profile, how often it was, and every knob and class measured.
pub(super) fn interrupted(s: &Session) -> Value {
    let knobs = s.knobs.iter().filter(|(k, v)| k.as_str() != "device" && !v["value"].is_null()).map(|(k, _)| k.clone());
    let classes = s.knobs.get("device").and_then(|d| d["costs"].as_object()).into_iter().flatten().map(|(k, _)| k.clone());
    let times = s.kept.as_ref().and_then(|k| k["interrupted"]["times"].as_u64()).unwrap_or(0) + 1;
    json!({"why": "a calibration in the background, stopped for solves too often: not all of the profile", "profile": s.profile.name(), "times": times, "measured": knobs.chain(classes).collect::<Vec<_>>()})
}

/// The file to keep after a calibration that gave up: `old`, the valid one there was, with what `new` measured in it. It stays a file of
/// the old one's profile.
pub(super) fn over(old: &Value, new: Value) -> Value {
    let mut out = old.clone();
    let map = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let mut knobs = map(&out["knobs"]);
    for (name, entry) in map(&new["knobs"]) {
        if name == "device" {
            let kept = knobs.entry(name).or_insert_with(|| json!({}));
            for part in ["value", "costs", "classes"] {
                let mut all = map(&kept[part]);
                all.extend(map(&entry[part]));
                kept[part] = Value::Object(all);
            }
        } else if !entry["value"].is_null() || !knobs.contains_key(&name) {
            knobs.insert(name, entry);
        }
    }
    out["knobs"] = Value::Object(knobs);
    let mut speeds = map(&out["speeds"]);
    speeds.extend(map(&new["speeds"]));
    out["speeds"] = Value::Object(speeds);
    if new["confidence"] == "low" {
        out["confidence"] = json!("low");
    }
    for k in ["tuned_at", "interrupted"] {
        out[k] = new[k].clone();
    }
    // Measured before and not reached this time: still measured.
    if let (Some(before), Some(now)) = (old["interrupted"]["measured"].as_array(), out["interrupted"]["measured"].as_array_mut()) {
        if old["interrupted"]["profile"] == new["interrupted"]["profile"] {
            let more: Vec<Value> = before.iter().filter(|b| !now.contains(b)).cloned().collect();
            now.extend(more);
        }
    }
    out
}

/// Runs `work` while `busy` is asked ten times a second whether somebody else wants the machine; then `stop` is set.
pub(super) fn watched<R>(stop: &AtomicBool, busy: impl Fn() -> bool + Sync, work: impl FnOnce() -> R) -> R {
    let over = AtomicBool::new(false);
    std::thread::scope(|s| {
        let watch = s.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if busy() {
                    stop.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let done = work();
        over.store(true, Ordering::Relaxed);
        let _ = watch.join();
        done
    })
}

#[cfg(test)]
mod tests {
    use super::super::{Machine, Profile};
    use super::*;

    fn session(most_pauses: u32, most_wait: Duration, busy: fn() -> bool) -> Session<'static> {
        let mut s = Session::new(Profile::Default, Machine::now(), Duration::from_secs(3600), None);
        s.machine.cores = 1_000_000; // other programs' load is not this test's
        s.pause = Some(Pause { calm: Duration::from_millis(20), most_pauses, most_wait, ..Pause::new(Default::default(), busy) });
        s
    }

    /// A solve voids the run it touched and no other; the calibration goes on where it was, and its clock stood still.
    #[test]
    fn a_run_a_solve_touched_is_run_again_and_the_others_stay() {
        let s = session(30, Duration::from_secs(60), || false);
        let stop = s.pause.as_ref().unwrap().stop.clone();
        let (mut calls, mut kept) = (0, vec![]);
        for run in 0..4 {
            kept.push(s.clean(|| {
                calls += 1;
                // The second run is disturbed twice.
                if run == 1 && calls < 4 {
                    stop.store(true, Ordering::Relaxed);
                    return Err("a solve cut short".into());
                }
                Ok(run)
            }));
        }
        assert_eq!((kept, calls), ((0..4).map(Ok).collect::<Vec<_>>(), 6));
        assert!(s.paused.get() >= Duration::from_millis(40) && s.elapsed() < s.start.elapsed());
    }

    /// Given up, a calibration leaves the file it found with what it measured in it, and the next one takes that over instead of measuring it.
    #[test]
    fn the_next_calibration_goes_on_from_there() {
        let mut s = session(30, Duration::from_secs(60), || false);
        s.knobs.insert("threads.nash".into(), json!({"value": 6}));
        s.knobs.insert("threads.fgs".into(), json!({"value": null, "note": "not measured"}));
        s.knobs.insert("device".into(), json!({"value": {"a": "gpu", "x/*": "cpu"}, "costs": {"a": {"cpu": 1.0}}, "classes": {"a": {"choice": "gpu"}}}));
        let new = |s: &Session| json!({"profile": "default", "device_plan": 1, "tuned_at": 2, "confidence": "normal", "knobs": s.knobs, "speeds": {}, "interrupted": interrupted(s)});
        let old = json!({"profile": "quick", "device_plan": 3, "tuned_at": 1, "confidence": "normal", "speeds": {"mc": 1.0},
            "knobs": {"threads.fgs": {"value": 4}, "device": {"value": {"b": "cpu"}, "costs": {"b": {}}, "classes": {}}}});
        let first = over(&old, new(&s));
        assert_eq!((&first["profile"], &first["device_plan"], &first["tuned_at"], &first["speeds"]["mc"]), (&json!("quick"), &json!(3), &json!(2), &json!(1.0)));
        assert_eq!((&first["knobs"]["threads.fgs"]["value"], &first["knobs"]["threads.nash"]["value"]), (&json!(4), &json!(6)));
        assert_eq!(first["knobs"]["device"]["value"], json!({"a": "gpu", "b": "cpu", "x/*": "cpu"}));
        assert_eq!((&first["interrupted"]["times"], &first["interrupted"]["measured"]), (&json!(1), &json!(["threads.nash", "a"])));
        // The next one: `a` and the knob are there, `b` (another profile's race) and what was not reached are not.
        let mut s = session(30, Duration::from_secs(60), || false);
        s.kept = Some(first.clone());
        let [mut table, mut costs, mut detail] = [Map::new(), Map::new(), Map::new()];
        assert!(s.take_class("a", &mut table, &mut costs, &mut detail) && !s.take_class("b", &mut table, &mut costs, &mut detail));
        assert_eq!((&table["a"], &costs["a"]["cpu"], &detail["a"]["choice"]), (&json!("gpu"), &json!(1.0), &json!("gpu")));
        assert!(!s.take_knob("threads.fgs") && s.take_knob("threads.nash"));
        assert_eq!((s.chosen.len(), s.measured), (1, 1));
        // Interrupted again before it came to `a`: `a` is still measured.
        let second = over(&first, new(&s));
        assert_eq!((&second["interrupted"]["times"], &second["interrupted"]["measured"]), (&json!(2), &json!(["threads.nash", "a"])));
    }

    /// Somebody who never stops solving: given up after the time, and after the number of pauses, with an error that ends the calibration.
    #[test]
    fn it_gives_up() {
        for s in [session(30, Duration::from_millis(60), || true), session(3, Duration::from_secs(60), || false)] {
            let stop = s.pause.as_ref().unwrap().stop.clone();
            stop.store(true, Ordering::Relaxed);
            let e = s.clean(|| { stop.store(true, Ordering::Relaxed); Ok(()) }).unwrap_err();
            assert!(ends(&e) && e == GAVE_UP, "{e}");
        }
    }

    #[test]
    fn a_solve_is_noticed_while_the_work_runs() {
        let (stop, solving) = (AtomicBool::new(false), AtomicBool::new(false));
        let seen = watched(&stop, || solving.load(Ordering::Relaxed), || {
            let before = stop.load(Ordering::Relaxed);
            solving.store(true, Ordering::Relaxed);
            let t = Instant::now();
            while !stop.load(Ordering::Relaxed) && t.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
            }
            (before, stop.load(Ordering::Relaxed))
        });
        assert_eq!(seen, (false, true));
    }
}
