//! The mark of a calibration nobody asked for (its own process: a tuning file of its own).

use theta_runtime::tuning::{self, InBackground};

/// Asked to end while it lives; where it was killed, its lock goes with its mark at once; a lock of somebody else stays.
#[test]
fn a_calibration_in_the_background_ends_or_is_found_dead() {
    let dir = theta_runtime::tempdir::TempDir::new("background-mark");
    // The only test of this process, before any tuning is read.
    std::env::set_var("THETA_TUNING_FILE", dir.join("tuning.json"));
    assert_eq!(tuning::end_background(), InBackground::None);
    let lock = tuning::lock().unwrap();
    let mark = tuning::in_background().unwrap();
    assert!(!tuning::asked_to_end() && tuning::lock().is_none());
    // Who only looks whether it lives leaves it alone.
    tuning::clear_dead_background();
    assert!(!tuning::asked_to_end() && tuning::lock().is_none());
    assert_eq!(tuning::end_background(), InBackground::Asked);
    assert!(tuning::asked_to_end() && tuning::lock().is_none(), "it still holds the lock until it has saved");
    drop((mark, lock));
    // Killed: both files are there, and nothing holds the mark.
    let left = |lock_of: &str| {
        std::fs::write(dir.join("tuning.json.lock"), format!("{lock_of} 1 1\n")).unwrap();
        std::fs::write(dir.join("tuning.json.background"), "4000000\n").unwrap();
    };
    left("4000000");
    assert!(tuning::lock().is_none());
    assert_eq!(tuning::end_background(), InBackground::Dead);
    drop(tuning::lock().expect("free at once"));
    left("4000000");
    tuning::clear_dead_background();
    drop(tuning::lock().expect("free at once for the next one in the background too"));
    // The lock is a later run's: not taken from it.
    left("4000001");
    assert_eq!(tuning::end_background(), InBackground::Dead);
    assert!(tuning::lock().is_none());
    // Who has the lock clears a mark left there.
    left("4000001");
    tuning::clear_background();
    assert_eq!(tuning::end_background(), InBackground::None);
}
