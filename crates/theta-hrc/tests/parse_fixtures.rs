//! The combo-range and board parsers against HRC's (`ComboRangeParser.m1678_a`,
//! `Cards.m1766_a`): `tests/data/parse_cases.jsonl` holds 400 random texts with
//! HRC's answers (`re/harness/compare_parse.py --save`). A range gives the
//! same weights bit for bit, nothing, or an error where HRC throws on a
//! weight that is not a number; a board the same card sets, except that the
//! port refuses the boards of more than five cards that HRC's parser reads.

use serde_json::Value;
use theta_preflop::cards::Board;
use theta_preflop::range::parse_combo_range_checked;

#[test]
fn parsers_equal_hrc() {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/parse_cases.jsonl"
    ))
    .unwrap();
    let (mut ranges, mut errors, mut boards, mut long) = (0, 0, 0, 0);
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let input = case["input"]["text"].as_str().unwrap();
        let hrc = &case["hrc"];
        if case["input"]["op"] == "comborange" {
            let ours = parse_combo_range_checked(input);
            if hrc.get("error").is_some() {
                assert!(ours.is_err(), "{input:?}");
                errors += 1;
                continue;
            }
            let ours = ours.unwrap_or_else(|e| panic!("{input:?}: {e}"));
            match hrc["range"].as_array() {
                None => assert!(ours.is_none(), "{input:?}"),
                Some(listed) => {
                    let ours = ours.unwrap_or_else(|| panic!("{input:?}: no range"));
                    let mut expected = vec![0.0; ours.len()];
                    for pair in listed {
                        expected[pair[0].as_u64().unwrap() as usize] = pair[1].as_f64().unwrap();
                    }
                    assert_eq!(ours, expected, "{input:?}");
                }
            }
            ranges += 1;
        } else {
            let ours = Board::parse(input)
                .map(|b| b.streets.iter().map(|s| s.to_string()).collect::<Vec<_>>());
            let theirs: Option<Vec<String>> = hrc["boards"]
                .as_array()
                .map(|l| l.iter().map(|x| x.as_str().unwrap().to_string()).collect());
            if theirs.as_ref().is_some_and(|b| b.len() > 4) {
                assert!(ours.is_none(), "{input:?}");
                long += 1;
            } else {
                assert_eq!(ours, theirs, "{input:?}");
                boards += 1;
            }
        }
    }
    assert_eq!((ranges, errors, boards, long), (103, 97, 180, 20));
}
