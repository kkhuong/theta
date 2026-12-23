//! docs/operations.md is what `theta ops --markdown` prints: the schemas and the document agree.

#[test]
fn operations_md_is_up_to_date() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/operations.md");
    let written = std::fs::read_to_string(&path).expect("docs/operations.md");
    let expected = theta_api::reference::markdown();
    assert!(
        written.trim_end() == expected.trim_end(),
        "docs/operations.md differs from the operations' schemas; regenerate it:\n  \
         cargo build --release && target/release/theta ops --markdown > docs/operations.md"
    );
}

#[test]
fn every_operation_has_a_section() {
    let reference = theta_api::reference::markdown();
    for op in theta_api::operations() {
        assert!(reference.contains(&format!("\n## {}\n", op.name)), "no section for {}", op.name);
    }
}
