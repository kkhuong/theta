//! A calibration nobody asked for gives the machine up at once when somebody solves, and goes on later with everything it has measured
//! (2026-12-25). Another program that keeps half the cores busy has it stand still too. Every timed run goes through [`Session::clean`]: one that either touched is thrown away and run again, the ones before it
//! stay. After [`MOST_PAUSES`] pauses or [`MOST_WAIT`] of waiting in all it stops for good and what is measured is saved.

use super::{Profile, Session, HANDLE};
use serde_json::{json, Map, Value};
use std::cell::Cell;
use theta_runtime::tuning;
use theta_runtime::tuning_plan::Level;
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
    /// Somebody runs `theta tune` by hand: it ends with what it has.
    pub end: fn() -> bool,
    /// Other programs' load stops it too (not where it was told to start whatever the load).
    pub heeds_load: bool,
    /// The machine must have been quiet this long before the work goes on.
    pub calm: Duration,
    pub most_pauses: u32,
    pub most_wait: Duration,
    pub pauses: Cell<u32>,
    pub waited: Cell<Duration>,
}

impl Pause {
    pub fn new(stop: Arc<AtomicBool>, busy: fn() -> bool) -> Pause {
        Pause { stop, busy, end: || false, heeds_load: true, calm: Duration::from_secs(5), most_pauses: MOST_PAUSES, most_wait: MOST_WAIT, pauses: Cell::new(0), waited: Cell::new(Duration::ZERO) }
    }
}

impl Session<'_> {
    /// `run` on a machine that is the calibration's own: waits for that first, and runs it again where a solve started meanwhile or other
    /// programs came to keep half the cores busy. One asked for by hand never waits: it measures, and marks what it measured. Errors that
    /// [`ends`] knows: cancelled, or given up.
    pub(super) fn clean<R>(&self, mut run: impl FnMut() -> Result<R, String>) -> Result<R, String> {
        loop {
            self.check()?;
            if let Some(p) = self.pause.as_ref().filter(|p| self.disturbed(p)) {
                self.sit_out(p)?;
            }
            let out = run();
            self.check()?;
            if !self.pause.as_ref().is_some_and(|p| self.disturbed(p)) {
                return out;
            }
        }
    }

    fn disturbed(&self, p: &Pause) -> bool {
        p.stop.load(Ordering::Relaxed) || p.heeds_load && self.others_busy()
    }

    /// Waits until nobody solves and other programs leave the machine alone; none of it counts as the calibration's time.
    fn sit_out(&self, p: &Pause) -> Result<(), String> {
        if (p.end)() {
            return Err(GAVE_UP.into());
        }
        p.pauses.set(p.pauses.get() + 1);
        if p.pauses.get() == 1 {
            let why = if p.stop.load(Ordering::Relaxed) { "a solve started" } else { "other programs keep the machine busy" };
            eprintln!("theta: {why}: measuring the speed settings goes on when the machine is quiet");
        }
        // The last spot's memory is for the solve.
        let _ = crate::call_uncached("postflop_close", &json!({"handle": HANDLE}));
        let start = Instant::now();
        let mut quiet_since = None;
        let ended = loop {
            if (p.end)() || p.pauses.get() > p.most_pauses || p.waited.get() + start.elapsed() > p.most_wait {
                break Err(GAVE_UP.to_string());
            }
            if (p.busy)() || p.heeds_load && self.others_busy() {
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
        self.kept.as_ref().filter(|k| k["interrupted"]["profiles"][self.profile.name()]["measured"].as_array().is_some_and(|m| m.iter().any(|x| x == name)))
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

/// The file `doc` for a calibration of `profile` in the background to go on from: what of it stands. Of an interrupted one that is what it lists,
/// of a whole one all it has (of one from before some class was raced nothing); but not a class measured on a busy machine, which is measured once more.
pub(super) fn standing(doc: &Value, profile: Profile) -> Value {
    let mut out = doc.clone();
    let has = |v: &Value| v.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()).map(|(k, _)| k.clone()).collect::<Vec<_>>();
    let mut names: Vec<String> = match doc["interrupted"]["profiles"][profile.name()]["measured"].as_array() {
        Some(m) => m.iter().filter_map(Value::as_str).map(String::from).collect(),
        None if doc["profile"] == profile.name() && doc["device_plan"].as_u64() >= Some(theta_runtime::tuning_plan::VERSION) => {
            let knobs = doc["knobs"].as_object().into_iter().flatten().filter(|(k, v)| k.as_str() != "device" && !v["value"].is_null()).map(|(k, _)| k.clone());
            knobs.chain(has(&doc["knobs"]["device"]["value"])).collect()
        }
        None => return out,
    };
    names.retain(|n| !tuning::to_measure_again(&doc["knobs"]["device"]["classes"][n.as_str()]));
    out["interrupted"]["profiles"][profile.name()] = json!({"times": times(doc, profile), "measured": names});
    out
}

/// Marks in the finished `classes` those the calibration was to measure once more and did: not a third time.
pub(super) fn mark_again(s: &Session, classes: &mut Value) {
    for (name, was) in s.kept.as_ref().and_then(|k| k["knobs"]["device"]["classes"].as_object()).into_iter().flatten() {
        if tuning::to_measure_again(was) && classes[name.as_str()].is_object() {
            classes[name.as_str()]["measured_again"] = json!(true);
        }
    }
}

/// How often a calibration of `profile` gave up over the file `doc`.
pub(super) fn times(doc: &Value, profile: Profile) -> u64 {
    doc["interrupted"]["profiles"][profile.name()]["times"].as_u64().unwrap_or(0)
}

const WHY: &str = "a calibration in the background, stopped for solves or other programs too often: not all of the profile";

const ENDED: &str = "a calibration in the background, ended for one asked for by hand: not all of the profile";

/// What the file of a calibration that gave up says of itself, by profile: how often it was, and every knob and class measured.
pub(super) fn interrupted(s: &Session) -> Value {
    let knobs = s.knobs.iter().filter(|(k, v)| k.as_str() != "device" && !v["value"].is_null()).map(|(k, _)| k.clone());
    let classes = s.knobs.get("device").and_then(|d| d["costs"].as_object()).into_iter().flatten().map(|(k, _)| k.clone());
    // Ended by `theta tune` by hand: no try that failed.
    let asked = s.pause.as_ref().is_some_and(|p| (p.end)());
    let times = s.kept.as_ref().map_or(0, |k| times(k, s.profile)) + u64::from(!asked);
    json!({"why": if asked { ENDED } else { WHY }, "profiles": {s.profile.name(): {"times": times, "measured": knobs.chain(classes).collect::<Vec<_>>()}}})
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
    out["tuned_at"] = new["tuned_at"].clone();
    // Measured before and not reached this time: still measured. Another profile's part stays as it is.
    let mut profiles = map(&old["interrupted"]["profiles"]);
    for (name, mut part) in map(&new["interrupted"]["profiles"]) {
        let before = profiles.get(&name).and_then(|p| p["measured"].as_array()).cloned().unwrap_or_default();
        if let Some(now) = part["measured"].as_array_mut() {
            let more: Vec<Value> = before.into_iter().filter(|b| !now.contains(b)).collect();
            now.extend(more);
        }
        profiles.insert(name, part);
    }
    out["interrupted"] = json!({"why": new["interrupted"]["why"], "profiles": profiles});
    out
}

/// The file to keep after any calibration: `new`, beside what the valid file `old` has that `new` cannot stand for. After one that gave up
/// that is [`over`]; after a whole one, what a longer profile had measured when it gave up.
pub(super) fn joined(old: Option<&Value>, new: Value) -> Value {
    let Some(old) = old else { return new };
    if !new["interrupted"].is_null() {
        return over(old, new);
    }
    let rank = |name: &str| Level::parse(name).map_or(0, |l| 1 + l as usize);
    let mine = rank(new["profile"].as_str().unwrap_or(""));
    let map = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let longer: Map<String, Value> = map(&old["interrupted"]["profiles"]).into_iter().filter(|(p, _)| rank(p) > mine).collect();
    if longer.is_empty() {
        return new;
    }
    let mut out = new;
    for name in longer.values().filter_map(|p| p["measured"].as_array()).flatten().filter_map(Value::as_str) {
        if old["knobs"].get(name).is_some() {
            out["knobs"][name] = old["knobs"][name].clone();
            continue;
        }
        for part in ["value", "costs", "classes"] {
            let v = &old["knobs"]["device"][part][name];
            if !v.is_null() {
                out["knobs"]["device"][part][name] = v.clone();
            }
        }
    }
    if old["confidence"] == "low" {
        out["confidence"] = json!("low");
    }
    out["interrupted"] = json!({"why": old["interrupted"]["why"], "profiles": longer});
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
    use super::super::Machine;
    use super::*;

    fn session(most_pauses: u32, most_wait: Duration, busy: fn() -> bool) -> Session<'static> {
        let mut s = Session::new(Profile::Default, Machine::now(), Duration::from_secs(3600), None);
        s.machine.cores = 1_000_000; // other programs' load is not this test's
        s.pause = Some(Pause { calm: Duration::from_millis(20), most_pauses, most_wait, ..Pause::new(Default::default(), busy) });
        s
    }

    /// Another program that keeps the machine busy has the calibration in the background stand still, before a run and in the middle of one,
    /// and end after its limits; one asked for by hand never waits, nor one told to start whatever the load.
    #[test]
    fn it_stands_still_while_other_programs_keep_the_machine_busy() {
        use std::sync::atomic::AtomicU32;
        // Busy at the first three looks (quiet at the fourth: the first run), and again at the fifth, after it, and the sixth.
        static LOOKS: AtomicU32 = AtomicU32::new(0);
        fn load() -> bool {
            matches!(LOOKS.fetch_add(1, Ordering::Relaxed) + 1, 1..=3 | 5..=6)
        }
        let mut s = session(30, Duration::from_secs(60), || false);
        s.pause.as_mut().unwrap().calm = Duration::ZERO;
        s.made_up_load = Some(load);
        let mut looks = vec![];
        s.clean(|| {
            looks.push(LOOKS.load(Ordering::Relaxed));
            Ok(())
        }).unwrap();
        assert_eq!((looks.len(), s.pause.as_ref().unwrap().pauses.get()), (2, 2), "one run void, one clean: {looks:?}");
        // Never quiet: it ends, with nothing run.
        let mut s = session(30, Duration::from_millis(50), || false);
        s.made_up_load = Some(|| true);
        assert_eq!(s.clean(|| -> Result<(), String> { panic!("run on a busy machine") }), Err(GAVE_UP.into()));
        // Told to start whatever the load; asked for by hand.
        s.pause.as_mut().unwrap().heeds_load = false;
        assert_eq!(s.clean(|| Ok(1)), Ok(1));
        s.pause = None;
        assert!(s.others_busy());
        assert_eq!(s.clean(|| Ok(2)), Ok(2));
    }

    /// A class measured on a busy machine is all the next calibration in the background measures, once; the rest of the file stands.
    #[test]
    fn a_class_of_a_busy_machine_is_measured_once_more() {
        let race = |low: bool| json!({"low_confidence": low});
        let doc = json!({"profile": "default", "device_plan": theta_runtime::tuning_plan::VERSION, "knobs": {
            "mc.threads": {"value": 4}, "icm.lanes": {"value": null},
            "device": {"value": {"a": "cpu", "b": "gpu"}, "costs": {"a": {"cpu": 1.0}, "b": {"cpu": 1.0}}, "classes": {"a": race(false), "b": race(true)}}}});
        let part = |doc: &Value| standing(doc, Profile::Default)["interrupted"]["profiles"]["default"].clone();
        assert_eq!(part(&doc), json!({"times": 0, "measured": ["mc.threads", "a"]}));
        let mut s = session(30, Duration::from_secs(60), || false);
        s.kept = Some(standing(&doc, Profile::Default));
        let (mut table, mut costs, mut detail) = Default::default();
        assert!(s.take_class("a", &mut table, &mut costs, &mut detail) && !s.take_class("b", &mut table, &mut costs, &mut detail));
        // Busy again: it stays, marked.
        let mut classes = json!({"a": race(false), "b": race(true), "c": race(true)});
        mark_again(&s, &mut classes);
        assert_eq!(classes, json!({"a": race(false), "b": {"low_confidence": true, "measured_again": true}, "c": race(true)}));
        let mut after = doc.clone();
        after["knobs"]["device"]["classes"] = json!({"a": race(false), "b": classes["b"]});
        assert_eq!(part(&after)["measured"], json!(["mc.threads", "a", "b"]), "not a third time");
        // One that gave up keeps its count and its list, less that class; an older plan's file is measured whole.
        let mut gave_up = doc.clone();
        gave_up["interrupted"] = json!({"profiles": {"default": {"times": 2, "measured": ["a", "b"]}}});
        assert_eq!(part(&gave_up), json!({"times": 2, "measured": ["a"]}));
        let mut older = doc;
        older["device_plan"] = json!(1);
        assert!(part(&older).is_null());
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
        assert_eq!(first["interrupted"]["profiles"], json!({"default": {"times": 1, "measured": ["threads.nash", "a"]}}));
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
        assert_eq!(second["interrupted"]["profiles"], json!({"default": {"times": 2, "measured": ["threads.nash", "a"]}}));
    }

    /// The quick profile gave up, then the default one over its file, then the quick one is whole: what the default one measured is still
    /// there, with its count of tries, and it goes on from there. A whole default one leaves nothing of either.
    #[test]
    fn a_whole_run_keeps_what_a_longer_one_measured() {
        let doc = |profile: &str, whole: bool, times: u64, table: Value| {
            let keys: Vec<String> = table.as_object().unwrap().keys().cloned().collect();
            let costs: Map<String, Value> = keys.iter().map(|k| (k.clone(), json!({"cpu": 1.0}))).collect();
            json!({"profile": profile, "device_plan": if whole { 3 } else { 1 }, "tuned_at": 1, "confidence": "normal", "speeds": {}, "knobs": {"device": {"value": table, "costs": costs, "classes": {}}, "threads.nash": {"value": 4}},
                "interrupted": (!whole).then(|| json!({"why": WHY, "profiles": {profile: {"times": times, "measured": keys}}}))})
        };
        let quick = joined(None, doc("quick", false, 1, json!({"q1": "cpu"})));
        let both = joined(Some(&quick), doc("default", false, 2, json!({"d1": "gpu", "d2": "cpu"})));
        assert_eq!((times(&both, Profile::Quick), times(&both, Profile::Default)), (1, 2));
        let whole = joined(Some(&both), doc("quick", true, 0, json!({"q1": "gpu", "q2": "gpu", "d2": "gpu"})));
        assert_eq!(whole["knobs"]["device"]["value"], json!({"q1": "gpu", "q2": "gpu", "d1": "gpu", "d2": "cpu"}));
        assert_eq!((&whole["profile"], &whole["device_plan"], times(&whole, Profile::Quick), times(&whole, Profile::Default)), (&json!("quick"), &json!(3), 0, 2));
        let mut s = session(30, Duration::from_secs(60), || false);
        s.kept = Some(whole.clone());
        let [mut a, mut b, mut c] = [Map::new(), Map::new(), Map::new()];
        assert!(s.take_class("d1", &mut a, &mut b, &mut c) && !s.take_class("q2", &mut a, &mut b, &mut c));
        assert_eq!(joined(Some(&whole), doc("default", true, 0, json!({"q1": "cpu"})))["knobs"]["device"]["value"], json!({"q1": "cpu"}));
    }

    /// `theta tune` by hand: the one in the background ends at once, also while it stands still for a solve.
    #[test]
    fn it_ends_when_asked() {
        let mut s = session(30, Duration::from_secs(3600), || true);
        s.pause.as_mut().unwrap().end = || true;
        s.pause.as_ref().unwrap().stop.store(true, Ordering::Relaxed);
        assert_eq!(s.clean(|| Ok(())), Err(GAVE_UP.to_string()));
        let said = interrupted(&s);
        assert_eq!((&said["why"], &said["profiles"]["default"]["times"]), (&json!(ENDED), &json!(0)), "no try that failed");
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
