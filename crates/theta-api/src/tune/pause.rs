//! A calibration nobody asked for gives the machine up at once when somebody solves, and goes on later with everything it has measured
//! (2026-12-25). Another program that keeps half the cores busy has it stand still too. Every timed run goes through [`Session::clean`]: one that either touched is thrown away and run again, the ones before it
//! stay. After [`MOST_PAUSES`] pauses or [`MOST_WAIT`] of waiting in all it stops for good and what is measured is saved.

use super::{Profile, Session, HANDLE};
use serde_json::{json, Map, Value};
use std::cell::Cell;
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
    /// Notes that the time was up before `name`, a knob or a class. Whether it is the first of its path.
    pub(super) fn cut(&self, name: &str) -> bool {
        let path = |n: &str| n.split('/').next().map(String::from);
        let mut all = self.cut.borrow_mut();
        let first = all.iter().all(|n| path(n) != path(name));
        all.push(name.into());
        first
    }

    /// Whether the device measurements' time ([`super::device::device_budget`]) is used up (it starts at the first call).
    pub(super) fn device_time_up(&self) -> bool {
        let (since, paused) = self.devices_since.get().unwrap_or_else(|| (Instant::now(), self.paused.get()));
        self.devices_since.set(Some((since, paused)));
        since.elapsed().saturating_sub(self.paused.get() - paused) > super::device::device_budget(self.profile)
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
        if theta_runtime::tuning::another_size(class, &d["costs"][class]) {
            return false;
        }
        for (part, out) in [("value", table), ("costs", costs), ("classes", detail)] {
            if !d[part][class].is_null() {
                out.insert(class.into(), d[part][class].clone());
            }
        }
        true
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
    // (A class whose GPU failed is raced again.)
    let raced = |d: &Value, k: &str| theta_runtime::tuning::gpu_failure(&d["classes"][k]).is_none();
    let classes = s.knobs.get("device").into_iter().flat_map(|d| d["costs"].as_object().into_iter().flatten().filter(|(k, _)| raced(d, k)).map(|(k, _)| k.clone()));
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
    let failed = |class: &Value| class.as_str().is_some_and(|c| theta_runtime::tuning::gpu_failure(&new["knobs"]["device"]["classes"][c]).is_some());
    let mut profiles = map(&old["interrupted"]["profiles"]);
    for (name, mut part) in map(&new["interrupted"]["profiles"]) {
        let before = profiles.get(&name).and_then(|p| p["measured"].as_array()).cloned().unwrap_or_default();
        if let Some(now) = part["measured"].as_array_mut() {
            let more: Vec<Value> = before.into_iter().filter(|b| !now.contains(b) && !failed(b)).collect();
            now.extend(more);
        }
        profiles.insert(name, part);
    }
    out["interrupted"] = json!({"why": new["interrupted"]["why"], "profiles": profiles});
    out
}

/// `new`, a whole calibration, with what `old` has of the knobs and classes its time did not reach.
fn not_reached(old: &Value, mut new: Value) -> Value {
    let mut low = false;
    let mut left = vec![];
    for name in new["not_reached"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>() {
        if name.contains('/') {
            let (had, has) = (&old["knobs"]["device"], &mut new["knobs"]["device"]);
            if had["value"][&name].is_null() || !has["value"][&name].is_null() {
                left.extend(has["value"][&name].is_null().then_some(name));
                continue;
            }
            for part in ["value", "costs", "classes"] {
                if !had[part][&name].is_null() {
                    has[part][&name] = had[part][&name].clone();
                }
            }
            low |= had["classes"][&name]["low_confidence"] == true;
            continue;
        }
        let (had, has) = (&old["knobs"][&name], &mut new["knobs"][&name]);
        if had["value"].is_null() {
            left.push(name);
        } else if has["value"].is_null() {
            *has = had.clone();
            low |= old["confidence"] == "low";
        } else if let (Some(all), Some(before)) = (has["value"].as_object_mut(), had["value"].as_object()) {
            // (`batch.device`: one of its races.)
            before.iter().for_each(|(k, v)| { all.entry(k).or_insert_with(|| v.clone()); });
        }
    }
    if low {
        new["confidence"] = json!("low");
    }
    if new["not_reached"].is_array() {
        new["not_reached"] = json!(Some(left).filter(|l| !l.is_empty()));
    }
    new
}

/// The file to keep after any calibration: `new`, beside what the valid file `old` has that `new` cannot stand for. After one that gave up
/// that is [`over`]; after a whole one, what a longer profile had measured when it gave up.
pub(super) fn joined(old: Option<&Value>, new: Value) -> Value {
    let Some(old) = old else { return new };
    if !new["interrupted"].is_null() {
        return over(old, new);
    }
    let new = not_reached(old, new);
    let rank = |name: &str| Level::parse(name).map_or(0, |l| 1 + l as usize);
    let mine = rank(new["profile"].as_str().unwrap_or(""));
    let map = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let longer: Map<String, Value> = map(&old["interrupted"]["profiles"]).into_iter().filter(|(p, _)| rank(p) > mine).collect();
    if longer.is_empty() {
        return new;
    }
    let mut out = new;
    let low = |doc: &Value, class: &str| doc["knobs"]["device"]["classes"][class]["low_confidence"].as_bool();
    for name in longer.values().filter_map(|p| p["measured"].as_array()).flatten().filter_map(Value::as_str) {
        // One from a busy machine never goes before a fresh one that is not.
        if low(old, name) == Some(true) && low(&out, name) == Some(false) {
            continue;
        }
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

    /// An interrupted file from before a tree's size was its own: its medium turns are raced again on Linux, where they may have been small ones.
    #[test]
    fn an_older_files_medium_turns_are_not_taken_over_on_linux() {
        let (old, new) = ("solve/2/turn/medium/chipev/none/f32", "solve/2/turn/medium/icm/none/f32");
        let mut s = session(30, Duration::from_secs(60), || false);
        s.kept = Some(json!({"knobs": {"device": {"value": {old: "gpu", new: "gpu"}, "costs": {old: {"cpu": 1.0}, new: {"cpu": 1.0, "per": "tree"}}, "classes": {}}},
            "interrupted": {"profiles": {"default": {"times": 1, "measured": [old, new]}}}}));
        let [mut table, mut costs, mut detail] = [Map::new(), Map::new(), Map::new()];
        assert_eq!(s.take_class(old, &mut table, &mut costs, &mut detail), !cfg!(target_os = "linux"));
        assert!(s.take_class(new, &mut table, &mut costs, &mut detail) && costs[new]["per"] == "tree");
    }

    /// A class whose GPU failed is not measured: the next calibration races it again, also where an earlier one had it.
    #[test]
    fn a_class_whose_gpu_failed_is_raced_again() {
        let mut s = session(30, Duration::from_secs(60), || false);
        let device = |note: &str| json!({"value": {"a": "cpu", "b": "cpu"}, "costs": {"a": {"cpu": 1.0}, "b": {"cpu": 1.0, "gpu": 2.0}}, "classes": {"a": {"choice": "cpu", "note": note}, "b": {"choice": "cpu"}}});
        let new = |s: &Session| json!({"profile": "default", "tuned_at": 2, "knobs": s.knobs, "speeds": {}, "interrupted": interrupted(s)});
        s.knobs.insert("device".into(), device("measured pick"));
        let good = new(&s);
        assert_eq!(good["interrupted"]["profiles"]["default"]["measured"], json!(["a", "b"]));
        s.knobs.insert("device".into(), device(&theta_runtime::tuning::gpu_failed_note("not enough memory on the GPU")));
        let failed = over(&good, new(&s));
        assert_eq!(failed["interrupted"]["profiles"]["default"]["measured"], json!(["b"]));
        s.kept = Some(failed);
        let [mut table, mut costs, mut detail] = [Map::new(), Map::new(), Map::new()];
        assert!(!s.take_class("a", &mut table, &mut costs, &mut detail) && s.take_class("b", &mut table, &mut costs, &mut detail));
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

    /// A whole run whose time was up keeps what the file before it has of the rest, and nothing of what it raced itself; and what a longer
    /// profile measured on a busy machine never goes before a fresh race that was not.
    #[test]
    fn what_the_time_left_out_stays_and_a_busy_race_gives_way() {
        let class = |low: bool, note: &str| json!({"low_confidence": low, "note": note});
        let doc = |profile: &str, table: Value, classes: Value| json!({"profile": profile, "device_plan": 3, "tuned_at": 1, "confidence": "normal", "speeds": {},
            "knobs": {"device": {"value": table, "costs": {}, "classes": classes}}});
        let mut old = doc("default", json!({"a/1": "gpu", "b/1": "gpu", "d/1": "gpu"}), json!({"a/1": class(false, "old"), "b/1": class(true, "old"), "d/1": class(false, "old")}));
        old["knobs"]["pf.split"] = json!({"value": 4});
        old["knobs"]["batch.device"] = json!({"value": {"flop": "both", "flop+locked": "both"}});
        let mut new = doc("default", json!({"a/1": "cpu"}), json!({"a/1": class(false, "new"), "b/1": {"note": "time"}, "c/1": {"note": "time"}}));
        new["knobs"]["pf.split"] = json!({"value": null});
        new["knobs"]["batch.device"] = json!({"value": {"flop": "cpu"}});
        new["not_reached"] = json!(["pf.split", "b/1", "c/1", "batch.device"]);
        let kept = joined(Some(&old), new);
        let device = &kept["knobs"]["device"];
        // `d/1` was refused, not cut: the old race does not stand.
        assert_eq!(device["value"], json!({"a/1": "cpu", "b/1": "gpu"}));
        assert_eq!((&device["classes"]["a/1"]["note"], &device["classes"]["b/1"]["note"], &device["classes"]["c/1"]["note"]), (&json!("new"), &json!("old"), &json!("time")));
        assert_eq!((&kept["knobs"]["pf.split"]["value"], &kept["knobs"]["batch.device"]["value"]), (&json!(4), &json!({"flop": "cpu", "flop+locked": "both"})));
        assert_eq!((&kept["not_reached"], &kept["confidence"]), (&json!(["c/1"]), &json!("low")));
        // The longer profile's, given up: `x` from a busy machine, `y` not.
        let mut old = doc("quick", json!({"x/1": "gpu", "y/1": "gpu"}), json!({"x/1": class(true, "old"), "y/1": class(false, "old")}));
        old["interrupted"] = json!({"why": WHY, "profiles": {"default": {"times": 1, "measured": ["x/1", "y/1"]}}});
        let fresh = doc("quick", json!({"x/1": "cpu", "y/1": "cpu"}), json!({"x/1": class(false, "new"), "y/1": class(false, "new")}));
        assert_eq!(joined(Some(&old), fresh)["knobs"]["device"]["value"], json!({"x/1": "cpu", "y/1": "gpu"}));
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
