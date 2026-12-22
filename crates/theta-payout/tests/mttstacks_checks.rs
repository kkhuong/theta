//! Audit 2026-12-22: "Generate MTT Stacks" must refuse a total (or an average) that leaves the other tables no chips,
//! instead of giving them negative stacks.

use theta_payout::mttstacks::{Generator, GeneratorSettings};

#[test]
fn too_few_chips_are_refused() {
    // Six players with 6,000 chips each at the active table: 36,000 chips.
    let active = [600_000i64; 6];
    for typed in [
        // 30,000 chips in all: fewer than the table holds.
        GeneratorSettings { total_chips: Some(3_000_000), players: Some(50), ..Default::default() },
        // 500 chips on average over 50 players: 25,000 chips in all.
        GeneratorSettings { average: Some(500.0), players: Some(50), ..Default::default() },
    ] {
        match Generator::new(&active, &typed) {
            Err(e) => assert!(e.contains("too small"), "{e}"),
            Ok(g) => {
                let stacks = g.stacks(&active, &mut || 0.0).unwrap();
                panic!("{typed:?}: accepted, the other tables get {:?}..", &stacks[..3]);
            }
        }
    }
    // Just enough chips is fine.
    let g = Generator::new(&active, &GeneratorSettings { total_chips: Some(4_000_000), players: Some(50), ..Default::default() }).unwrap();
    assert!(g.stacks(&active, &mut || 0.0).unwrap().iter().all(|&s| s > 0.0));
}

/// The standard ladder never pays a place more than the one above it (audit 2026-12-22: WSOP's 15 % share with 64 to
/// 77 entries paid 10th more than 9th: the min cash, two buy-ins, was above the 9th place the pool left).
#[test]
fn standard_ladders_decrease() {
    use theta_payout::ladder::{standard, DEFAULT_PAID_SHARE, WSOP_PAID_SHARE};
    for share in [DEFAULT_PAID_SHARE, WSOP_PAID_SHARE, 0.2, 0.25] {
        for entries in 2..3000 {
            let pool = 100.0 * entries as f64;
            let p = standard(entries, pool, share).unwrap();
            assert!(p.windows(2).all(|w| w[0] >= w[1]), "{entries} entries at {share}: {:?}", &p[..p.len().min(14)]);
            assert!((p.iter().sum::<f64>() - pool).abs() < 1e-6 * pool && p.iter().all(|&x| x > 0.0));
        }
    }
}

/// A pasted lobby table with a count in thousands on a line of its own ("1,234" entries) reads that line as no
/// place, as the parser's comment says (audit 2026-12-22).
#[test]
fn a_thousands_group_alone_is_no_place() {
    use theta_payout::ladder::parse_lobby;
    let got = parse_lobby("Entries\n1,234\n1  $500\n2  $300", None);
    assert_eq!(got, Ok(vec![500.0, 300.0]), "{got:?}");
}
