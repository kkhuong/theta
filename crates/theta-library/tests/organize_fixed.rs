//! Organising the libraries with HRC's oddities fixed (README "HRC bugs fixed"), next to HRC
//! mode: a nameless imported range folder is "Imported", every file of one structure import
//! starts from the root, a node dragged with a folder above it arrives once, moves keep items
//! as they are, and "New Category" with a structure selected goes at the end of its folder.
//! The tests take turns ([`mode`]) because the setting is process-wide.

use std::sync::{Mutex, MutexGuard};
use theta_library::organize::{
    import_ranges, import_structures, move_nodes, new_folder, Address, Position,
};
use theta_library::ranges::{parse_ranges, RangeFolder};
use theta_library::structure::{parse_structures, StructureFolder};
use theta_preflop::compat::{self, Compat};

static MODE: Mutex<()> = Mutex::new(());

fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

fn a(text: &str) -> Address {
    Address::parse(text).unwrap()
}

fn names(folder: &RangeFolder) -> String {
    let ranges: Vec<String> = folder
        .ranges
        .iter()
        .map(|r| r.name.clone().unwrap_or_default())
        .collect();
    let folders: Vec<String> = folder
        .folders
        .iter()
        .map(|f| format!("{}{}", f.name.clone().unwrap_or_default(), names(f)))
        .collect();
    format!("[{}|{}]", ranges.join(","), folders.join(","))
}

fn structure_names(folder: &StructureFolder) -> String {
    let items: Vec<String> = folder
        .structures
        .iter()
        .map(|s| s.raw_name.clone().unwrap_or_default())
        .collect();
    let folders: Vec<String> = folder
        .folders
        .iter()
        .map(|f| {
            format!(
                "{}{}",
                f.raw_name.clone().unwrap_or_default(),
                structure_names(f)
            )
        })
        .collect();
    format!("[{}|{}]", items.join(","), folders.join(","))
}

fn library() -> RangeFolder {
    parse_ranges(
        r#"{"name":"Custom","folders":[
            {"name":"6max","folders":[],"ranges":[{"name":"UTG","range":"22+"},{"name":"empty","range":""}]},
            {"name":"HU","folders":[],"ranges":[]}],
          "ranges":[]}"#,
    )
    .unwrap()
}

#[test]
fn nameless_range_import_is_called_imported() {
    for (text, hrc_name) in [
        (
            r#"{"name":"","folders":[],"ranges":[{"name":"x","range":"AA"}]}"#,
            Some(""),
        ),
        (
            r#"{"folders":[],"ranges":[{"name":"x","range":"AA"}]}"#,
            None,
        ),
    ] {
        {
            let _guard = mode(Compat::Hrc);
            let mut lib = RangeFolder::new("Custom");
            import_ranges(&mut lib, text).unwrap();
            assert_eq!(lib.folders[0].name.as_deref(), hrc_name);
        }
        let _guard = mode(Compat::Fixed);
        let mut lib = RangeFolder::new("Custom");
        import_ranges(&mut lib, text).unwrap();
        assert_eq!(lib.folders[0].name.as_deref(), Some("Imported"));
        // A named folder keeps its name.
        import_ranges(&mut lib, r#"{"name":"Mine","folders":[],"ranges":[]}"#).unwrap();
        assert_eq!(lib.folders[1].name.as_deref(), Some("Mine"));
    }
}

#[test]
fn every_structure_file_starts_from_the_root() {
    let file = |name: &str| {
        format!(
            r#"{{"name":"{name}","folders":[],"structures":[{{"name":"S {name}","prizes":{{"1":100.0}}}}]}}"#
        )
    };
    let files = [file("One"), file("Two"), file("Three")];
    {
        let _guard = mode(Compat::Hrc);
        let mut lib = StructureFolder::new("Custom");
        assert_eq!(import_structures(&mut lib, &files).unwrap(), 3);
        // The third file looks for "Imported" inside the one the second found.
        assert_eq!(
            structure_names(&lib),
            "[|Imported[|One[S One|],Two[S Two|],Imported[|Three[S Three|]]]]"
        );
    }
    let _guard = mode(Compat::Fixed);
    let mut lib = StructureFolder::new("Custom");
    assert_eq!(import_structures(&mut lib, &files).unwrap(), 3);
    assert_eq!(
        structure_names(&lib),
        "[|Imported[|One[S One|],Two[S Two|],Three[S Three|]]]"
    );
}

#[test]
fn a_node_dragged_with_its_folder_arrives_once() {
    {
        let _guard = mode(Compat::Hrc);
        let mut lib = library();
        assert_eq!(
            move_nodes(&mut lib, &[a("0"), a("0#0")], &a("1"), Position::On).unwrap(),
            2
        );
        // Twice: in the folder's copy and by itself; and the empty range is gone with the copy.
        assert_eq!(names(&lib), "[|HU[UTG|6max[UTG|]]]");
    }
    let _guard = mode(Compat::Fixed);
    let mut lib = library();
    assert_eq!(
        move_nodes(&mut lib, &[a("0"), a("0#0")], &a("1"), Position::On).unwrap(),
        1
    );
    assert_eq!(names(&lib), "[|HU[|6max[UTG,empty|]]]");
}

#[test]
fn moves_keep_items_as_they_are() {
    let text = r#"{"name":"Custom","folders":[{"name":"A","folders":[],"structures":[{"name":"Big $5","prizes":{"1":100.0}}]},
                   {"name":"B","folders":[],"structures":[]}],"structures":[]}"#;
    {
        let _guard = mode(Compat::Hrc);
        let mut lib = parse_structures(text).unwrap();
        move_nodes(&mut lib, &[a("0#0")], &a("1"), Position::On).unwrap();
        assert_eq!(
            lib.folders[1].structures[0].raw_name.as_deref(),
            Some("Big USD5")
        );
    }
    let _guard = mode(Compat::Fixed);
    let mut lib = parse_structures(text).unwrap();
    move_nodes(&mut lib, &[a("0#0")], &a("1"), Position::On).unwrap();
    assert_eq!(
        lib.folders[1].structures[0].raw_name.as_deref(),
        Some("Big $5")
    );
    move_nodes(&mut lib, &[a("1")], &a("0"), Position::On).unwrap();
    assert_eq!(
        lib.folders[0].folders[0].structures[0].raw_name.as_deref(),
        Some("Big $5")
    );
    // A range folder moved keeps its ranges without text.
    let mut ranges = library();
    move_nodes(&mut ranges, &[a("0")], &a("1"), Position::After).unwrap();
    assert_eq!(names(&ranges), "[|HU[|],6max[UTG,empty|]]");
}

#[test]
fn new_category_after_a_structure_goes_at_the_end() {
    let text = r#"{"name":"Custom","folders":[{"name":"A","folders":[{"name":"old","folders":[],"structures":[]}],
                   "structures":[{"name":"S","prizes":{"1":100.0}}]}],"structures":[]}"#;
    {
        let _guard = mode(Compat::Hrc);
        let mut lib = parse_structures(text).unwrap();
        assert_eq!(
            new_folder(&mut lib, Some(&a("0#0")), "New Category", true).unwrap(),
            a("0.0")
        );
    }
    let _guard = mode(Compat::Fixed);
    let mut lib = parse_structures(text).unwrap();
    assert_eq!(
        new_folder(&mut lib, Some(&a("0#0")), "New Category", true).unwrap(),
        a("0.1")
    );
    assert_eq!(structure_names(&lib), "[|A[S|old[|],New Category[|]]]");
}
