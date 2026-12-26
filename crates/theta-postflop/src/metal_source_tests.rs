//! What can be checked of the Metal kernels' sources on a machine without a Mac, whose builds leave them out.

/// The first `inline` function of `source` that is used above its definition. Metal reads a source from the top, so such a file does not
/// compile, and no solve that needs it starts on a Mac.
fn used_too_early(source: &str) -> Option<&str> {
    let code: Vec<&str> = source.lines().map(|l| l.split("//").next().unwrap()).collect();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let head = |l: &str| l.split('(').next().unwrap().len();
    // The length of the name a line defines.
    let defines = |l: &str| l.starts_with("inline ").then(|| l[..head(l)].rsplit(|c| !word(c)).next().unwrap().len()).filter(|&n| n > 0);
    code.iter().find_map(|l| {
        let name = &l[head(l) - defines(l)?..head(l)];
        let has = |l: &&&str| l.match_indices(name).any(|(at, _)| !l[..at].ends_with(word) && l[at + name.len()..].starts_with('('));
        let first = code.iter().find(has).unwrap();
        (defines(first) != Some(name.len()) || !first[..head(first)].ends_with(name)).then_some(name)
    })
}

/// (2026-12-25: `hold_best` stood above `alive` in the 3-way kernels.)
#[test]
fn metal_functions_are_defined_before_they_are_used() {
    assert_eq!(used_too_early("kernel void k() {\n    if (f(1)) return;\n}\ninline bool f(uint x) {"), Some("f"));
    // The subtree kernel's text, as its Rust file holds it.
    let subtree = include_str!("gpu_subtree.rs");
    let text = |name: &str| {
        let at = subtree.find(&format!("const {name}: &str = r#\"")).unwrap();
        subtree[at..].split("r#\"").nth(1).unwrap().split("\"#;").next().unwrap()
    };
    let walk = [text("FP16_METAL"), text("SHADER")].concat();
    assert!(walk.contains("inline void encode16(") && walk.contains("kernel void walk("));
    for (file, source) in [
        ("gpu_subtree.rs", walk.as_str()),
        ("gpu_multiway.metal", include_str!("gpu_multiway.metal")),
        ("gpu_df.metal", include_str!("gpu_df.metal")),
        ("gpu_split_sums.metal", include_str!("gpu_split_sums.metal")),
    ] {
        assert_eq!(used_too_early(source), None, "{file}");
    }
}
