//! The range parser and percentages (README "HRC bugs fixed"): HRC reads a share of hands only
//! as a text starting with "100.0%", so "100%" is the empty range; outside HRC mode a text that
//! is just a percentage is that share of all hands. And the warnings of what the parser
//! ignores, which do not change what it reads.
//!
//! The mode is process-wide, so the whole check runs in one test that sets it itself.

use theta_preflop::compat::{self, Compat};
use theta_preflop::hands::class_index;
use theta_preflop::range::{fraction, parse_range};
use theta_preflop::range_warn::{collect, warnings};

#[test]
fn percentages_and_warnings() {
    let combos = |text: &str| (fraction(&parse_range(text, theta_preflop::compat::mode()).unwrap()) as f64 * 1326.0).round();

    compat::set(Compat::Hrc);
    assert_eq!(combos("100%"), 0.0);
    assert_eq!(combos("50.0%"), 0.0);
    assert_eq!(combos("100.0%"), 1326.0);
    assert!(warnings("100%", theta_preflop::compat::mode())[0].contains("needs a decimal point"), "{:?}", warnings("100%", theta_preflop::compat::mode()));
    assert!(warnings("50.0%", theta_preflop::compat::mode())[0].contains("read as nothing"));

    compat::set(Compat::Fixed);
    assert_eq!(combos("100%"), 1326.0);
    assert_eq!(combos("100.0%"), 1326.0);
    assert_eq!(combos(" 100 % "), 1326.0);
    assert_eq!(combos("0%"), 0.0);
    // The share of all hands, the best first as in sklansky.range: 10% is 132.6 combos.
    assert!((fraction(&parse_range("10%", theta_preflop::compat::mode()).unwrap()) - 0.10).abs() < 1e-5);
    assert!((fraction(&parse_range("12.5%", theta_preflop::compat::mode()).unwrap()) - 0.125).abs() < 1e-5);
    let top = parse_range("2%", theta_preflop::compat::mode()).unwrap();
    assert_eq!(top[class_index("AA").unwrap()], 1.0);
    assert_eq!(top[class_index("72o").unwrap()], 0.0);
    assert!(warnings("100%", theta_preflop::compat::mode()).is_empty());
    assert!(warnings("12.5%", theta_preflop::compat::mode()).is_empty());
    // Above 100% is nothing, as in HRC, and said so; a percentage among hands is ignored.
    assert_eq!(combos("150%"), 0.0);
    assert!(warnings("150%", theta_preflop::compat::mode())[0].contains("above 100%"));
    assert_eq!(combos("AA, 50%"), 6.0);
    assert!(warnings("AA, 50%", theta_preflop::compat::mode())[0].contains("must be the whole text"));

    // Warnings in both modes: they leave the range as it is read.
    for mode in [Compat::Hrc, Compat::Fixed] {
        compat::set(mode);
        let text = "AA, KQx, AKs:1.5, AK, AKs, QQ@150, AsKd, AsKd, [50]JJ[/40], T9s\u{00e9}";
        let (range, found) = collect(|| parse_range(text, theta_preflop::compat::mode()));
        let range = range.unwrap();
        assert_eq!(range[class_index("AKs").unwrap()], 1.0);
        assert_eq!(range[class_index("QQ").unwrap()], 1.0);
        assert_eq!(range[class_index("JJ").unwrap()], 0.5);
        let messages: Vec<&str> = found.iter().map(|w| w.message.as_str()).collect();
        assert!(found.iter().all(|w| w.range == text));
        for expected in [
            "\"KQx\" is not a hand or range",
            "the weight in \"AKs:1.5\" must be between 0 and 1",
            "AKs given by \"AK\" and again by \"AKs\"",
            "\"QQ@150\" gives a weight above 1",
            "\"AsKd\" is given twice: the weights add up",
            "closes with a different weight",
            "characters that are not range notation are dropped: \"\\u{e9}\"",
        ] {
            assert!(messages.iter().any(|m| m.contains(expected)), "{expected} not in {messages:?}");
        }
        assert!(warnings("22+, A9s-A2s, KTo+, AKs:0.5, [50]QJs[/50], AsKd@50", theta_preflop::compat::mode()).is_empty());
        assert!(warnings("100.0%, AA", theta_preflop::compat::mode())[0].contains("is ignored"));
    }
}
