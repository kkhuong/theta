//! No setting of the data comes from the program: with every default of the program another one, each recipe draws the same
//! lists, or is refused where a call cannot say a setting. (A program of its own: the switch is the whole process's.)

mod datagen_common;

use theta_api::datagen::{form::Spot, mixes};

#[test]
fn no_default_of_the_program_reaches_a_record() {
    datagen_common::fixed_rules();
    let kinds = mixes::parse(include_str!("../../../datagen/fixtures/kinds.json")).unwrap();
    let all = || kinds.iter().chain(mixes::builtin()).flat_map(|m| (0..3).map(move |n| (m, n)));
    let today: Vec<Spot> = all().map(|(m, n)| Spot::new(m, n).unwrap()).collect();
    if !theta_study::defaults::use_others(true) {
        // (The switch needs debug assertions: the test profiles have them.)
        return;
    }
    let mut refused = 0;
    for ((m, n), before) in all().zip(&today) {
        match Spot::new(m, n) {
            Ok(s) => assert_eq!(serde_json::json!(s), serde_json::json!(before), "{} spot {n}", m.entry.name),
            Err(e) => {
                assert!(e.contains("won by a fold") && m.draw.drawn(n).unwrap().rake.is_some(), "{} spot {n}: {e}", m.entry.name);
                refused += 1;
            }
        }
    }
    theta_study::defaults::use_others(false);
    assert_eq!(refused, 3, "the raked kind's three spots");
}
