//! The three-way kernels against their first versions.

use super::*;

/// A small deterministic generator for the test inputs.
fn numbers(seed: u64, len: usize, zeros: f64) -> Vec<f64> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let u = (state >> 11) as f64 / (1u64 << 53) as f64;
            if u < zeros {
                0.0
            } else {
                u
            }
        })
        .collect()
}

/// [`triple_changes`] gives the first version's numbers to the last bit: sparse and dense
/// reaches, deltas of both signs, weights that start non-zero.
#[test]
fn triple_changes_match_reference() {
    let Ok(frequency) = three_way_frequency(Compat::Hrc) else {
        eprintln!("3wh.dat not available; skipping");
        return;
    };
    for (case, zeros) in [0.0, 0.3, 0.9, 0.99].into_iter().enumerate() {
        let seed = case as u64 * 10;
        let delta: Vec<f64> = numbers(seed + 1, N, zeros)
            .iter()
            .enumerate()
            .map(|(i, v)| if i % 3 == 0 { -v } else { *v })
            .collect();
        let reach_c = numbers(seed + 2, N, zeros);
        let reach_d = numbers(seed + 3, N, zeros);
        let start_c = numbers(seed + 4, N, 0.0);
        let start_d = numbers(seed + 5, N, 0.0);
        let (mut wc, mut wd, mut total) = (start_c.clone(), start_d.clone(), 0.25);
        triple_changes(
            &delta, &reach_c, &reach_d, &mut wc, &mut wd, &mut total, frequency,
        );
        let (mut rc, mut rd, mut rtotal) = (start_c, start_d, 0.25);
        triple_changes_reference(
            &delta,
            &reach_c,
            &reach_d,
            &mut rc,
            &mut rd,
            &mut rtotal,
            frequency,
        );
        assert_eq!(total.to_bits(), rtotal.to_bits(), "total, zeros {zeros}");
        assert!(
            wc.iter().zip(&rc).all(|(a, b)| a.to_bits() == b.to_bits()),
            "weight_c, zeros {zeros}"
        );
        assert!(
            wd.iter().zip(&rd).all(|(a, b)| a.to_bits() == b.to_bits()),
            "weight_d, zeros {zeros}"
        );
    }
}

/// The rows of a table task as `preflop3::Table::add_results` adds them up, to the last bit.
#[test]
fn table_rows_match_add_results() {
    let Ok(table) = preflop3::table(Compat::Hrc) else {
        eprintln!("3wh.dat not available; skipping");
        return;
    };
    for (case, zeros) in [0.0, 0.5, 0.95].into_iter().enumerate() {
        let seed = 100 + case as u64 * 10;
        let delta: Vec<f64> = numbers(seed + 1, N, zeros)
            .iter()
            .enumerate()
            .map(|(i, v)| if i % 2 == 0 { -v } else { *v })
            .collect();
        let other = numbers(seed + 2, N, zeros);
        let mut got = vec![[0.0f64; 13]; N];
        table_rows(&delta, &other, 0, &mut got, table);
        for (x, row) in got.iter().enumerate() {
            let mut want = [0.0f64; 13];
            for a in (0..N).filter(|&a| delta[a] != 0.0) {
                for b in (0..N).filter(|&b| other[b] != 0.0) {
                    table.add_results(a, x, b, &mut want, delta[a] * other[b]);
                }
            }
            assert!(
                want.iter()
                    .zip(row)
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "row {x}, zeros {zeros}"
            );
        }
    }
}
