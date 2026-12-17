//! Rake on uncalled chips (README "HRC bugs fixed"): HRC rakes a bet nobody called as part of
//! the pot; the port rakes only the contested pot unless HRC mode is on.
//!
//! Both modes in one test: the mode is the hand's (`HandSetup::compat`), not the process's.

use theta_preflop::betting::{end_states, HandSetup, Position, Rake, RakeType};
use theta_preflop::compat::Compat;

fn play<'a>(setup: &'a HandSetup, script: &str) -> Position<'a> {
    let mut pos = Position::new(setup);
    for step in script.split_whitespace() {
        pos = match step {
            "f" => pos.fold(),
            "x" => pos.check(),
            "c" => pos.call(),
            "r" => pos.raise_to(pos.max_raise),
            other => panic!("{other}"),
        };
    }
    pos
}

#[test]
fn rake_only_on_the_contested_pot() {
    let hrc = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0).with_compat(Compat::Hrc);
    let setup = &hrc;
    let capped = Rake { fraction: 0.05, cap: 3_000, kind: RakeType::Full };
    let uncapped = Rake { cap: 300_000, ..capped };
    let hrc_short = HandSetup::new(vec![100_000, 50_000, 100_000], 10_000, 5_000, 0).with_compat(Compat::Hrc);
    let short = &hrc_short;

    // HRC: the shove of 1000 into a fold is raked as a pot of 1100; a walk as 150; a shove
    // called by a shorter stack as the whole 1500.
    assert_eq!(end_states(&play(setup, "r f"), Some(&capped))[0].stacks, [107_000, 90_000]);
    assert_eq!(end_states(&play(setup, "r f"), Some(&uncapped))[0].stacks, [104_500, 90_000]);
    assert_eq!(end_states(&play(setup, "f x"), Some(&uncapped))[0].stacks, [95_000, 104_250]);
    assert_eq!(end_states(&play(short, "r c f"), Some(&uncapped))[1].stacks, [152_000, 0, 90_000]);

    // Fixed: only what was matched is raked (200, 100 and 1100).
    let fixed = hrc.clone().with_compat(Compat::Fixed);
    let fixed_short = hrc_short.clone().with_compat(Compat::Fixed);
    let (setup, short) = (&fixed, &fixed_short);
    assert_eq!(end_states(&play(setup, "r f"), Some(&capped))[0].stacks, [109_000, 90_000]);
    assert_eq!(end_states(&play(setup, "r f"), Some(&uncapped))[0].stacks, [109_000, 90_000]);
    assert_eq!(end_states(&play(setup, "f x"), Some(&uncapped))[0].stacks, [95_000, 104_500]);
    let ends = end_states(&play(short, "r c f"), Some(&uncapped));
    assert_eq!(ends[1].stacks, [154_500, 0, 90_000]);
    assert_eq!(ends[1].busted_by, vec![None, Some(vec![0]), None]);
    // The short stack winning, or a split, is the same in both modes.
    assert_eq!(ends[2].stacks, [50_000, 104_500, 90_000]);
    assert_eq!(ends[2].busted_by, vec![None, None, None]);
    assert_eq!(ends[0].stacks, [102_250, 52_250, 90_000]);
    // No rake: nothing changes.
    let plain = end_states(&play(short, "r c f"), None);
    assert_eq!(plain[1].stacks, [160_000, 0, 90_000]);
}
