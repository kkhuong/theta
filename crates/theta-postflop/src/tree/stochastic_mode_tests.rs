use super::stochastic_mode_from_env as m;

/// Strategy-sum stochastic rounding is the default (unset, empty, unknown); `0` / `off` turns it off.
#[test]
fn the_default_is_strategy_sums_and_it_can_be_turned_off() {
    assert_eq!(m(None), 2);
    assert_eq!(m(Some("")), 2);
    assert_eq!(m(Some("strategy")), 2);
    assert_eq!(m(Some("bogus")), 2);
    for off in ["0", "off", "false", "nearest", " off "] {
        assert_eq!(m(Some(off)), 0, "{off}");
    }
    for all in ["1", "on", "true", "all"] {
        assert_eq!(m(Some(all)), 1, "{all}");
    }
}
