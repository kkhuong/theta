//! `theta tune` by hand while a calibration in the background runs (its own process: a tuning file of its own).

use serde_json::json;
use theta_runtime::tuning;

/// The one by hand ends the one in the background and takes over what of the machine's load was that one's: what it measures is not marked as
/// measured on a busy machine. (The load is given here, more than any machine has, so another program's cannot decide the test.)
#[test]
fn the_load_of_an_ended_calibration_is_not_another_programs() {
    let dir = theta_runtime::tempdir::TempDir::new("tune-after-another");
    // The only test of this process, before any tuning is read.
    std::env::set_var("THETA_TUNING_FILE", dir.join("tuning.json"));
    std::env::set_var("THETA_TUNE", "on");
    std::env::set_var("THETA_TUNE_BACKGROUND_WAIT", "0");
    std::env::remove_var("THETA_TUNE_BUSY");
    // (Windows makes its average from this process's first look on.)
    let _ = theta_runtime::sysinfo::load_average();
    tuning::leave_load(1e9, std::time::Duration::ZERO);
    let ended = std::thread::spawn(|| theta_api::tune::background_calibrate(theta_api::tune::Profile::Quick));
    while !dir.join("tuning.json.background").exists() {
        assert!(!ended.is_finished(), "{:?}", ended.join());
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // Two calibrations in one process are refused, so the one by hand waits for the lock as another process would.
    let doc = theta_api::call("tune", &json!({"profile": "quick"})).unwrap().json;
    let _ = ended.join().unwrap();
    assert_eq!((&doc["confidence"], &doc["machine"]["busy"]), (&json!("normal"), &json!(false)), "{}", doc["machine"]);
    assert!(!dir.join("tuning.json.background").exists() && !dir.join("tuning.json.lock").exists());
    let shown = theta_api::call("tune", &json!({"show": true})).unwrap();
    assert!(!shown.text.contains("busy or throttled"), "{}", shown.text);
}
