//! The range parser and percentages (README "HRC bugs fixed"): HRC reads a share of hands only
//! as a text starting with "100.0%", so "100%" is the empty range; here a text that
//! is just a percentage is that share of all hands. And the warnings of what the parser
//! ignores, which do not change what it reads.

use theta_preflop::compat::Compat;
use theta_preflop::hands::class_index;
use theta_preflop::range::{fraction, parse_range};
use theta_preflop::range_warn::{collect, warnings};

#[test]
fn percentages_and_warnings() {
    let combos = |text: &str| (fraction(&parse_range(text, Compat::Fixed).unwrap()) as f64 * 1326.0).round();

    assert_eq!(combos("100%"), 1326.0);
    assert_eq!(combos("100.0%"), 1326.0);
    assert_eq!(combos(" 100 % "), 1326.0);
    assert_eq!(combos("0%"), 0.0);
    // The share of all hands, the best first as in sklansky.range: 10% is 132.6 combos.
    assert!((fraction(&parse_range("10%", Compat::Fixed).unwrap()) - 0.10).abs() < 1e-5);
    assert!((fraction(&parse_range("12.5%", Compat::Fixed).unwrap()) - 0.125).abs() < 1e-5);
    let top = parse_range("2%", Compat::Fixed).unwrap();
    assert_eq!(top[class_index("AA").unwrap()], 1.0);
    assert_eq!(top[class_index("72o").unwrap()], 0.0);
    assert!(warnings("100%", Compat::Fixed).is_empty());
    assert!(warnings("12.5%", Compat::Fixed).is_empty());
    // Above 100% is nothing, as in HRC, and said so; a percentage among hands is ignored.
    assert_eq!(combos("150%"), 0.0);
    assert!(warnings("150%", Compat::Fixed)[0].contains("above 100%"));
    assert_eq!(combos("AA, 50%"), 6.0);
    assert!(warnings("AA, 50%", Compat::Fixed)[0].contains("must be the whole text"));

    // Warnings leave the range as it is read.
    let text = "AA, KQx, AKs:1.5, AK, AKs, QQ@150, AsKd, AsKd, [50]JJ[/40], T9s\u{00e9}";
    let (range, found) = collect(|| parse_range(text, Compat::Fixed));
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
    assert!(warnings("22+, A9s-A2s, KTo+, AKs:0.5, [50]QJs[/50], AsKd@50", Compat::Fixed).is_empty());
    assert!(warnings("100.0%, AA", Compat::Fixed)[0].contains("is ignored"));
}
