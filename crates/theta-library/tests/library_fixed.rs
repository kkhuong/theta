//! Structures and number formats with HRC's bugs fixed (`compat::Fixed`), next to HRC mode.
//! The tests take turns ([`mode`]) because the setting is process-wide.

use serde_json::json;
use std::sync::{Mutex, MutexGuard};
use theta_library::jfmt::DecimalFormat;
use theta_library::structure::{
    sanitize_name, StructureEditor, StructureFolder, TournamentStructure,
};
use theta_preflop::compat::{self, Compat};

static MODE: Mutex<()> = Mutex::new(());

fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

#[test]
fn names_keep_only_the_intended_characters() {
    let cases = [
        ("$10 <b> a.]]b", "USD10 b a]]b", "USD10 <b> ab"),
        (
            "Sunday Million €109!",
            "Sunday Million EUR109",
            "Sunday Million EUR109!",
        ),
        ("a/b\\c [x]", "abc [x]", "a/b\\c [x]"),
        (
            "Turbo (6-max) 50%; ok: _+&",
            "Turbo (6-max) 50%; ok: _+&",
            "Turbo (6-max) 50%; ok: _+&",
        ),
    ];
    for (name, fixed, hrc) in cases {
        {
            let _guard = mode(Compat::Fixed);
            assert_eq!(sanitize_name(name), fixed, "{name}");
        }
        let _guard = mode(Compat::Hrc);
        assert_eq!(sanitize_name(name), hrc, "{name}");
    }
}

#[test]
fn stored_names_are_shown_as_stored() {
    // HRC's own structure names keep their slash; a name that is set is cleaned.
    let s = TournamentStructure::from_json(
        &json!({"name": "PS 9 Man Regular KO (50/30/20 3P:1B) $5", "prizes": {"1": 50}}),
    )
    .unwrap();
    let folder = StructureFolder::from_json(&json!({"name": "Mine/ok", "structures": []})).unwrap();
    {
        let _guard = mode(Compat::Fixed);
        assert_eq!(
            s.name().unwrap(),
            "PS 9 Man Regular KO (50/30/20 3P:1B) USD5"
        );
        assert_eq!(folder.name().unwrap(), "Mine/ok");
        let mut renamed = s.clone();
        renamed.set_name("a.b/c$");
        assert_eq!(renamed.name().unwrap(), "abcUSD");
    }
    let _guard = mode(Compat::Hrc);
    assert_eq!(
        s.name().unwrap(),
        "PS 9 Man Regular KO (50/30/20 3P:1B) USD5"
    );
    let mut renamed = s.clone();
    renamed.set_name("a.b/c$");
    assert_eq!(renamed.name().unwrap(), "a.b/cUSD");
}

#[test]
fn knockout_without_a_bounty() {
    let s = TournamentStructure::from_json(
        &json!({"name": "KO", "bountyType": "KO", "bounty": null, "prizes": {"1": 60, "2": 40}}),
    )
    .unwrap();
    let e = StructureEditor::from_structure(&s).unwrap();
    {
        let _guard = mode(Compat::Fixed);
        let text = e.description().unwrap();
        assert!(text.contains("\n\tKO, bounty not set"), "{text}");
        assert!(!text.contains("nu$"), "{text}");
    }
    let _guard = mode(Compat::Hrc);
    assert!(e.description().unwrap().contains("\n\tnu$ bounty (KO)"));
}

#[test]
fn decimal_format_rounds_the_exact_value() {
    // The double nearest 0.0005 is a little above it.
    let cases = [
        ("0.000", 0.0005, "0.001", "0.000"),
        ("0.000", -0.0005, "-0.001", "-0.000"),
        ("0.00", 0.005, "0.01", "0.01"),
        ("0.0000", 0.00005, "0.0001", "0.0000"),
    ];
    for (pattern, x, fixed, hrc) in cases {
        let f = DecimalFormat::new(pattern);
        {
            let _guard = mode(Compat::Fixed);
            assert_eq!(f.format(x), fixed, "{pattern} {x}");
        }
        let _guard = mode(Compat::Hrc);
        assert_eq!(f.format(x), hrc, "{pattern} {x}");
    }
}
