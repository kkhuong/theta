//! `jmath` must reproduce `java.lang.Math` bit for bit; see the module docs.

use theta_runtime::jmath;

#[test]
fn matches_recorded_jvm_results() {
    let data = include_str!("data/java_math.txt");
    let mut checked = 0;
    for line in data.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let mut parts = line.split(' ');
        let function = parts.next().unwrap();
        let values: Vec<f64> = parts.map(|h| f64::from_bits(u64::from_str_radix(h, 16).unwrap())).collect();
        let (got, want) = match function {
            "exp" => (jmath::exp(values[0]), values[1]),
            "ln" => (jmath::ln(values[0]), values[1]),
            "pow" => (jmath::pow(values[0], values[1]), values[2]),
            other => panic!("{other}"),
        };
        assert_eq!(got.to_bits(), want.to_bits(), "{line}: got {got:e}, Java has {want:e}");
        checked += 1;
    }
    assert!(checked > 10_000, "{checked}");
}

#[test]
fn special_values() {
    assert_eq!(jmath::ln(1.0), 0.0);
    assert_eq!(jmath::ln(0.0), f64::NEG_INFINITY);
    assert!(jmath::ln(-1.0).is_nan());
    assert_eq!(jmath::ln(f64::INFINITY), f64::INFINITY);
    assert!((jmath::ln(5e-324) + 744.4400719213812).abs() < 1e-9);
}
