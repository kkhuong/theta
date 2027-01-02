//! Rake on uncalled chips (docs/reference/hrc-differences.md, "HRC bugs fixed"): HRC rakes a bet nobody called as part of
//! the pot; the port rakes only the contested pot.

use theta_preflop::betting::{end_states, HandSetup, Position, Rake, RakeType};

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
    let setup = &HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
    let capped = Rake { fraction: 0.05, cap: 3_000, kind: RakeType::Full };
    let uncapped = Rake { cap: 300_000, ..capped };
    let short = &HandSetup::new(vec![100_000, 50_000, 100_000], 10_000, 5_000, 0);

    // Only what was matched is raked (200, 100 and 1100), where HRC rakes 1100, 150 and 1500.
    assert_eq!(end_states(&play(setup, "r f"), Some(&capped))[0].stacks, [109_000, 90_000]);
    assert_eq!(end_states(&play(setup, "r f"), Some(&uncapped))[0].stacks, [109_000, 90_000]);
    assert_eq!(end_states(&play(setup, "f x"), Some(&uncapped))[0].stacks, [95_000, 104_500]);
    let ends = end_states(&play(short, "r c f"), Some(&uncapped));
    assert_eq!(ends[1].stacks, [154_500, 0, 90_000]);
    assert_eq!(ends[1].busted_by, vec![None, Some(vec![0]), None]);
    // The short stack winning, or a split, too.
    assert_eq!(ends[2].stacks, [50_000, 104_500, 90_000]);
    assert_eq!(ends[2].busted_by, vec![None, None, None]);
    assert_eq!(ends[0].stacks, [102_250, 52_250, 90_000]);
    // No rake: nothing changes.
    let plain = end_states(&play(short, "r c f"), None);
    assert_eq!(plain[1].stacks, [160_000, 0, 90_000]);
}
