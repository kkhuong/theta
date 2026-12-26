//! The port's side of `re/harness/compare_zones.py`: reads the file that
//! `re/harness/history.sh dates` takes (`[{"kind":"sdf","pattern":..,"texts":[..]}]`)
//! and prints, per list, the milliseconds `SimpleDateFormat` gives for each
//! text or null, with one formatter per list as HRC's parsers keep one.

use serde_json::Value;
use theta_history::jdate::{SimpleDateFormat, ZoneMemory};

fn main() {
    let path = std::env::args().nth(1).expect("a file of cases");
    let cases: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut out = Vec::new();
    for case in cases.as_array().unwrap() {
        assert_eq!(case["kind"], "sdf", "only SimpleDateFormat cases");
        let format = SimpleDateFormat::new(case["pattern"].as_str().unwrap());
        let mut memory = ZoneMemory::default();
        let results: Vec<Option<i64>> = case["texts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|text| format.parse(text.as_str().unwrap(), &mut memory))
            .collect();
        out.push(results);
    }
    println!("{}", serde_json::to_string(&out).unwrap());
}
