//! Structures where HRC slips (docs/reference/hrc-differences.md, "Structure and folder names" and
//! "A knockout structure without a bounty").

use serde_json::json;
use theta_library::structure::{
    sanitize_name, StructureEditor, StructureFolder, TournamentStructure,
};

#[test]
fn names_keep_only_the_intended_characters() {
    for (name, kept) in [
        ("$10 <b> a.]]b", "USD10 b a]]b"),
        ("Sunday Million €109!", "Sunday Million EUR109"),
        ("a/b\\c [x]", "abc [x]"),
        ("Turbo (6-max) 50%; ok: _+&", "Turbo (6-max) 50%; ok: _+&"),
    ] {
        assert_eq!(sanitize_name(name), kept, "{name}");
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
    assert_eq!(
        s.name().unwrap(),
        "PS 9 Man Regular KO (50/30/20 3P:1B) USD5"
    );
    assert_eq!(folder.name().unwrap(), "Mine/ok");
    let mut renamed = s.clone();
    renamed.set_name("a.b/c$");
    assert_eq!(renamed.name().unwrap(), "abcUSD");
}

#[test]
fn knockout_without_a_bounty() {
    let s = TournamentStructure::from_json(
        &json!({"name": "KO", "bountyType": "KO", "bounty": null, "prizes": {"1": 60, "2": 40}}),
    )
    .unwrap();
    let e = StructureEditor::from_structure(&s).unwrap();
    let text = e.description().unwrap();
    assert!(text.contains("\n\tKO, bounty not set"), "{text}");
    assert!(!text.contains("nu$"), "{text}");
}
