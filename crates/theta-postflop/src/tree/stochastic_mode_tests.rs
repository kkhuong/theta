use super::{mode_of, DEFAULT_ROUNDING};
use theta_runtime::environment::{Rounding, STOCHASTIC_ROUNDING};

/// The strategy sums round by chance where nothing is said; `0` / `off` turns it off, `1` / `all` takes the regrets too.
#[test]
fn the_default_is_strategy_sums_and_it_can_be_turned_off() {
    let read = |v: &str| mode_of(STOCHASTIC_ROUNDING.read(v).unwrap().unwrap_or(DEFAULT_ROUNDING));
    for (words, mode) in [(&["", "strategy"][..], 2), (&["0", "off", "false", "nearest", " off "], 0), (&["1", "on", "true", "all"], 1)] {
        for w in words {
            assert_eq!(read(w), mode, "{w}");
        }
    }
    assert!(STOCHASTIC_ROUNDING.read("bogus").is_err());
    assert_eq!(DEFAULT_ROUNDING, Rounding::Sums);
}
