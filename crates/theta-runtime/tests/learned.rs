//! Real solves overrule a race, in the decision itself (its own process: it writes a tuning file of its own).

use serde_json::json;
use theta_runtime::device::{decide, Choice, Class, Context, Refusals, Source};
use theta_runtime::tuning;

/// The GPU won the race of a turn; five real solves on it then took longer than the CPU's race: the CPU, and the note says that solves said so.
/// Also with a GPU default for what is not measured, and for the nodelocked tree that goes by this one.
#[test]
fn five_solves_overrule_the_race() {
    let dir = std::env::temp_dir().join(format!("theta-learned-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The only test of this process, before any tuning is read.
    std::env::set_var("THETA_TUNING_FILE", dir.join("tuning.json"));
    std::env::remove_var("THETA_TUNE");
    let class = Class::postflop("solve", 2, 4, 1 << 20, "chipev", "none", "f32");
    let key = class.key();
    let doc = json!({"format": 3, "fingerprint": tuning::fingerprint(), "profile": "default", "device_plan": theta_runtime::tuning_plan::VERSION,
        "knobs": {"device": {"value": {key.clone(): "gpu"}, "costs": {key.clone(): {"cpu": 1.0, "gpu": 0.8}}}}});
    tuning::check(&doc).unwrap();
    tuning::store(&doc).unwrap();
    let gpu_default = Context { unmeasured: Some((Choice::Gpu, "it is a default".into())), ..Context::default() };
    let contexts = [Context::default(), gpu_default];
    let locked = class.clone().with_extra("locked");
    for cx in &contexts {
        let d = decide("auto", &class, &Refusals::default(), cx).unwrap();
        assert_eq!((d.choice, d.source), (Choice::Gpu, Source::Tuned), "{d:?}");
        assert_eq!(decide("auto", &locked, &Refusals::default(), cx).unwrap().choice, Choice::Gpu);
    }
    for _ in 0..5 {
        tuning::observe(&key, "gpu", 1.5);
    }
    for cx in &contexts {
        let d = decide("auto", &class, &Refusals::default(), cx).unwrap();
        assert_eq!((d.choice, d.source), (Choice::Cpu, Source::Learned), "{d:?}");
        assert!(d.note.as_deref().unwrap().contains("solves on this machine"), "{d:?}");
        assert_eq!(decide("auto", &locked, &Refusals::default(), cx).unwrap().choice, Choice::Cpu);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
