//! Replays HRC's results for the range tools: range against range equity
//! (two and three ranges) and filling a range by a ranking.
//!
//! `tests/data/rangetools.jsonl` holds one `{"input", "hrc"}` object per
//! line, written by `re/harness/compare_tools.py --save` from HRC's own
//! classes (`ToolsHarness.java`).

use serde_json::Value;
use theta_preflop::compat::Compat;
use theta_preflop::rangetools::{self, RankedFiller};

fn floats(v: &Value) -> [f32; 169] {
    let list = v.as_array().expect("an array");
    std::array::from_fn(|i| list[i].as_f64().map_or(f32::NAN, |x| x as f32))
}

/// HRC's doubles; NaN is stored as the string "NaN".
fn doubles(v: &Value) -> Vec<f64> {
    v.as_array()
        .expect("an array")
        .iter()
        .map(|x| x.as_f64().unwrap_or(f64::NAN))
        .collect()
}

/// How far apart, in relation, a double may be from HRC's. HRC's tables of all-in outcomes are rounded in the last bit where
/// theta's hold counts (docs/reference/solver.md), and the numbers here are sums over them.
const ROUNDING: f64 = 1e-15;

fn same(ours: &[f64], theirs: &[f64], what: &str, line: usize) {
    assert_eq!(ours.len(), theirs.len(), "{what}, line {line}");
    for (a, b) in ours.iter().zip(theirs) {
        assert!(
            (a - b).abs() <= ROUNDING * b.abs() || (a.is_nan() && b.is_nan()),
            "{what}, line {line}: {a} is not HRC's {b}"
        );
    }
}

#[test]
fn hrc_fixtures() {
    let text = include_str!("data/rangetools.jsonl");
    let three_way = theta_preflop::preflop3::table(Compat::Fixed).is_ok();
    if !three_way {
        eprintln!("3wh.dat not available; skipping the three-way cases");
    }
    let (mut equity, mut fill) = (0, 0);
    for (line, text) in text.lines().enumerate() {
        let case: Value = serde_json::from_str(text).unwrap();
        let (input, hrc) = (&case["input"], &case["hrc"]);
        match input["op"].as_str().unwrap() {
            "equity" => {
                let ranges: Vec<[f32; 169]> = input["ranges"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(floats)
                    .collect();
                if ranges.len() == 3 && !three_way {
                    continue;
                }
                let outcomes = match ranges.len() {
                    2 => rangetools::two_way(&ranges[0], &ranges[1], Compat::Fixed).to_vec(),
                    _ => rangetools::three_way(&ranges[0], &ranges[1], &ranges[2], Compat::Fixed)
                        .unwrap()
                        .to_vec(),
                };
                same(&outcomes, &doubles(&hrc["outcomes"]), "outcomes", line);
                same(
                    &rangetools::equities(&outcomes),
                    &doubles(&hrc["equities"]),
                    "equities",
                    line,
                );
                if let Some(classes) = input["classes"].as_array() {
                    let ours: Vec<f64> = classes
                        .iter()
                        .map(|c| {
                            rangetools::class_equity(
                                c.as_u64().unwrap() as usize,
                                &ranges[1],
                                ranges.get(2),
                                Compat::Fixed,
                            )
                            .unwrap()
                            .unwrap_or(f64::NAN)
                        })
                        .collect();
                    same(&ours, &doubles(&hrc["classes"]), "class equities", line);
                }
                equity += 1;
            }
            "fill" => {
                let filler = RankedFiller::new(&floats(&input["values"]));
                let order: Vec<u64> = filler.order.iter().map(|&c| c as u64).collect();
                let theirs: Vec<u64> = hrc["order"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_u64().unwrap())
                    .collect();
                assert_eq!(order, theirs, "order, line {line}");
                let share = input["share"].as_f64().unwrap() as f32;
                assert_eq!(
                    filler.slide(share, &floats(&input["range"])),
                    floats(&hrc["slide"]),
                    "slider, line {line}"
                );
                match filler.top(share, Compat::Fixed) {
                    Some(top) => assert_eq!(top, floats(&hrc["top"]), "percent field, line {line}"),
                    None => assert_eq!(hrc["top"], "ERR", "line {line}"),
                }
                fill += 1;
            }
            other => panic!("unknown case {other}"),
        }
    }
    assert!(
        equity >= 5 && fill >= 15,
        "{equity} equity and {fill} fill cases"
    );
}
