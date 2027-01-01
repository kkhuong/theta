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

#[test]
fn every_operation_and_argument_can_be_asked_for() {
    for op in theta_api::operations() {
        let topic = theta_api::reference::topic(op.name).expect(op.name);
        assert_eq!(topic.json["schema"], op.input_schema, "{}", op.name);
        // Read before a call by programs that pay for every word: nash, the largest, is 126 KB as a schema.
        assert!(topic.text.len() < 20_000, "{}: {} bytes of text", op.name, topic.text.len());
        for name in op.input_schema["properties"].as_object().into_iter().flatten().map(|(name, _)| name) {
            let whole = format!("{}.{name}", op.name);
            let argument = theta_api::reference::topic(&whole).expect(&whole);
            assert_eq!(argument.json["name"], whole.as_str());
        }
    }
}

#[test]
fn an_argument_inside_a_variant_is_found_and_a_wrong_name_lists_the_right_ones() {
    let bounty = theta_api::reference::topic("nash.equity.bounty").unwrap();
    assert!(bounty.text.contains("progressive") && bounty.text.contains("bounties"), "{}", bounty.text);
    // The satellite's other_bounty has no description, the tournament's has.
    assert!(theta_api::reference::topic("nash.equity.other_bounty").unwrap().text.contains("other tables"));
    let refused = theta_api::reference::topic("nash.equity.bouty").unwrap_err().to_string();
    assert!(refused.contains("bounty") && refused.contains("payouts"), "{refused}");
    assert!(theta_api::reference::topic("nsh").unwrap_err().to_string().contains("unknown operation"));
}
