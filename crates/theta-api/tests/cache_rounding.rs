//! The solve cache's key holds the process-wide 16-bit rounding settings (`THETA_STOCHASTIC_ROUNDING`,
//! `THETA_MULTIWAY_STOCHASTIC`, `THETA_EXACT_DITHER`): they change answers without being call arguments, so a call made
//! with one of them changed is solved, not answered from a run without it. One test in its own binary: the settings
//! are process-wide.

use serde_json::json;
use theta_api::cache::Cache;
use theta_postflop::{multiway, tree};

#[test]
fn the_cache_key_changes_with_every_rounding_setting() {
    let dir = theta_runtime::tempdir::TempDir::new("cache-rounding");
    let cache = Cache {
        dir: dir.to_path_buf(),
        limit_bytes: 1 << 30,
        version: "test-1".into(),
        build: "b".into(),
    };
    let args = json!({"board": "Kh7d2c5s", "pot": 20, "ante": 0, "stack": 80, "oop_range": "AA,KK", "ip_range": "QQ,AK", "players": 3});
    let key = || cache.key("postflop_solve", &args);
    let base = key();
    assert_eq!(key(), base, "the same settings: the same key");
    multiway::tree::set_stochastic_rounding(!multiway::tree::stochastic_rounding());
    let three = key();
    assert_ne!(three, base, "THETA_MULTIWAY_STOCHASTIC");
    tree::set_exact_dither(!tree::exact_dither());
    let exact = key();
    assert_ne!(exact, three, "THETA_EXACT_DITHER");
    tree::set_stochastic_rounding(false);
    multiway::tree::set_stochastic_rounding(true);
    let nearest = key();
    tree::set_stochastic_rounding(true);
    assert_ne!(key(), nearest, "THETA_STOCHASTIC_ROUNDING");
}
