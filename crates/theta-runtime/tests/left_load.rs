//! The load a calibration leaves behind, and what `theta tune --show` says of a file measured on a busy machine (its own process: a tuning
//! file of its own).

use serde_json::json;
use theta_runtime::{tuning, tuning_plan};

/// The load of a calibration that ended fades as the 1-minute average does, and is nobody's after ten minutes; the file's device table is
/// shown as it is in force, not as the default.
#[test]
fn a_calibrations_own_load_is_known_and_its_choices_are_shown() {
    let dir = theta_runtime::tempdir::TempDir::new("left-load");
    // The only test of this process, before any tuning is read.
    std::env::set_var("THETA_TUNING_FILE", dir.join("tuning.json"));
    std::env::set_var("THETA_TUNE", "on");
    assert_eq!(tuning::left_load(), 0.0);
    // (Windows: this process's average begins with its first look; what is over by then is not in it.)
    let _ = theta_runtime::sysinfo::load_average();
    tuning::leave_load(8.0, std::time::Duration::ZERO);
    assert!((7.0..=8.0).contains(&tuning::left_load()), "{}", tuning::left_load());
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    let at = |ago: f64| std::fs::write(dir.join("tuning.json.load"), format!("8 {} {}\n", now - ago, now - ago)).unwrap();
    at(60.0);
    let left = tuning::left_load();
    assert!(if cfg!(windows) { left == 0.0 } else { (2.0..3.0).contains(&left) }, "a minute later: {left}");
    at(700.0);
    assert_eq!(tuning::left_load(), 0.0);
    std::fs::write(dir.join("tuning.json.load"), "nothing").unwrap();
    assert_eq!(tuning::left_load(), 0.0);

    let class = "solve/2/river/small/chipev/none/f32";
    let device = || tuning::show()["knobs"]["device"].clone();
    assert_eq!(device()["source"], "default");
    let doc = json!({"format": tuning::FORMAT, "fingerprint": tuning::fingerprint(), "profile": "quick", "confidence": "low",
        "knobs": {"device": {"value": {class: "gpu"}, "costs": {class: {"cpu": 1.0, "gpu": 0.5}}, "classes": {class: {"low_confidence": true}}}}});
    tuning::store(&doc).unwrap();
    assert_eq!((&device()["value"], &device()["source"]), (&json!({class: "gpu"}), &json!("tuning file")));

    // `auto` uses the choice and says so, and asks for no measurement by itself.
    use theta_runtime::device::{decide, Choice, Class, Context, Refusals};
    tuning::set_background_starter(|c| {
        assert!(c.contains("/flop/"), "{c} is measured");
        false
    });
    let auto = || {
        let d = decide(theta_runtime::device::Wanted::Auto, &Class::parse(class).unwrap(), &Refusals::default(), &Context { gpu_built: true, ..Context::default() }).unwrap();
        assert_eq!(d.choice, Choice::Gpu);
        d.note.unwrap()
    };
    let note = auto();
    assert!(note.contains("busy or throttled machine"), "{note}");
    let mut again = doc.clone();
    // Measured on a quiet machine: nothing to say, whatever the rest of the file is.
    again["knobs"]["device"]["classes"][class] = json!({"low_confidence": false});
    tuning::store(&again).unwrap();
    assert!(!auto().contains("low confidence"));

    // A class the file lacks: the profile that measures it; where that one ran and had no time for it, the one that has.
    let flop = Class::parse("solve/2/flop/medium/chipev/none/f32").unwrap();
    for (profile, plan, command) in [("quick", tuning_plan::VERSION, "`theta tune`"), ("default", 1, "`theta tune`"), ("default", tuning_plan::VERSION, "`theta tune --thorough`")] {
        let mut file = doc.clone();
        (file["profile"], file["device_plan"]) = (json!(profile), json!(plan));
        tuning::store(&file).unwrap();
        let note = decide(theta_runtime::device::Wanted::Auto, &flop, &Refusals::default(), &Context { gpu_built: true, ..Context::default() }).unwrap().note.unwrap();
        assert!(note.contains(&format!("{command} measures it")), "{profile}: {note}");
        let missing = tuning::show()["device_classes"]["not_measured"].as_array().unwrap().iter().find(|c| c["class"] == flop.key()).unwrap()["measured_by"].clone();
        assert_eq!(format!("`{}`", missing.as_str().unwrap()), command, "{profile}");
    }
}
