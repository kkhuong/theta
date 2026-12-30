//! A class whose GPU race failed, in the decision itself (its own process: it writes a tuning file of its own).

use serde_json::json;
use theta_runtime::device::{decide, Choice, Class, Context, Refusals, Source};
use theta_runtime::tuning;

/// The GPU had no memory when FGS was raced (a 24 GB card, 2026-12-26): the CPU solves, and the note gives that reason. It said "measured
/// fastest". A class with both times keeps its sentence.
#[test]
fn a_failed_race_is_said_as_one() {
    let dir = theta_runtime::tempdir::TempDir::new("failed-race");
    // The only test of this process, before any tuning is read.
    std::env::set_var("THETA_TUNING_FILE", dir.join("tuning.json"));
    std::env::remove_var("THETA_TUNE");
    let failed = Class::postflop("solve", 2, 4, 1 << 20, "chipev", "none", "f32");
    let raced = Class::postflop("solve", 2, 5, 1 << 20, "chipev", "none", "f32");
    let why = "CubeCL: not enough memory on the GPU (out of device memory allocating 161480704 bytes)";
    let doc = json!({"format": 3, "fingerprint": tuning::fingerprint(), "profile": "default", "device_plan": theta_runtime::tuning_plan::VERSION,
        "knobs": {"device": {"value": {failed.key(): "cpu", raced.key(): "cpu"}, "costs": {raced.key(): {"cpu": 1.0, "gpu": 2.0}},
            "classes": {failed.key(): {"choice": "cpu", "note": tuning::gpu_failed_note(&format!("{why}\nmore lines"))}, raced.key(): {"choice": "cpu", "note": "measured pick"}}}}});
    tuning::check(&doc).unwrap();
    tuning::store(&doc).unwrap();
    let note = |c: &Class| {
        let d = decide(theta_runtime::device::Wanted::Auto, c, &Refusals::default(), &Context::default()).unwrap();
        assert_eq!((d.choice, d.source), (Choice::Cpu, Source::Tuned), "{d:?}");
        d.note.unwrap()
    };
    let said = note(&failed);
    assert!(said.contains("the GPU failed") && said.contains(why) && said.contains("`theta tune` measures it again") && !said.contains("more lines"), "{said}");
    assert!(!said.contains("fastest") && !said.contains("faster"), "{said}");
    assert!(note(&raced).contains("2.0x faster"), "{}", note(&raced));
    // The nodelocked tree goes by the open one: the same failure, and no "faster" either. By a race with both times: "faster".
    let locked = |c: &Class| {
        let d = decide(theta_runtime::device::Wanted::Auto, &c.clone().with_extra("locked"), &Refusals::default(), &Context::default()).unwrap();
        assert_eq!(d.choice, Choice::Cpu, "{d:?}");
        d.note.unwrap()
    };
    let said = locked(&failed);
    assert!(said.contains("the GPU failed when the same tree without nodelocks was measured here") && said.contains(why) && !said.contains("faster"), "{said}");
    assert!(locked(&raced).contains("it was faster on the same tree without nodelocks"), "{}", locked(&raced));
}
