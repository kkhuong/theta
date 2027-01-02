//! The table of a CSV export without the line above it.

/// What stands below the first line, which says how good the numbers are.
pub fn below_the_quality(csv: &str) -> &str {
    let (first, table) = csv.split_once('\n').unwrap();
    assert!(first.starts_with("# quality: "), "{first}");
    table
}
