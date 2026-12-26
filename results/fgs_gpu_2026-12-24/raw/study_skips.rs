
#[test]
fn study_skips() {
    for (n, its) in [(6usize, 50usize), (9, 50), (6, 200), (9, 200)] {
        let (list, payouts) = hands(n, 12, 77 + n as u64);
        let (mut rows, mut kept) = (0f64, 0f64);
        let (mut by_half, mut half_total) = ([0f64; 4], [0f64; 4]);
        for (setup, _) in &list {
            let calc = Calculator::new(setup, payouts.clone(), 1, 1, None).unwrap();
            let mut s = ThresholdSolver::new(setup, calc.end_equities_batched(setup, 1, None).unwrap(), tables(setup.compat).unwrap()).with_memo();
            let mut before: Option<(Vec<i32>, Vec<Vec<i32>>, Vec<Vec<Vec<i32>>>)> = None;
            for it in 0..its {
                let now = (s.push.clone(), s.call.clone(), s.over.clone());
                let w = |m: i32, it: i32| (169 / (1 + it)).max(m);
                let q = 4 * it / its;
                let mut add = |cost: f64, same: bool| {
                    rows += cost;
                    half_total[q] += cost;
                    if !same { kept += cost; by_half[q] += cost; }
                };
                let c2 = |m: usize| (m * m.saturating_sub(1) / 2) as f64;
                for i in 0..n - 1 {
                    let win = |m| it > 0 && w(m, it as i32) == w(m, it as i32 - 1);
                    let b = before.as_ref();
                    let row = |r: usize| b.is_some_and(|b| b.0[r] == now.0[r] && b.1[r] == now.1[r] && b.2[r] == now.2[r]);
                    add(29.0 * c2(n - i - 1) + 5.0, win(14) && (i..n - 1).all(row));
                    for jj in 0..n - i - 1 {
                        let same = b.is_some_and(|b| b.0[i] == now.0[i] && b.1[i][jj..] == now.1[i][jj..] && b.2[i][jj..] == now.2[i][jj..]);
                        add(17.0 * (n - i - jj - 2) as f64 + c2(n - i - jj - 2) + 2.0, win(8) && same);
                        for kk in 0..n - i - jj - 2 {
                            let same = b.is_some_and(|b| b.0[i] == now.0[i] && b.1[i][jj] == now.1[i][jj] && b.2[i][jj][kk..] == now.2[i][jj][kk..]);
                            add(7.0 + (n - i - jj - 3 - kk) as f64, win(3) && same);
                        }
                    }
                }
                before = Some(now);
                s.iterate();
            }
        }
        eprintln!("{n} players {its} rounds: work left {:.2}; by quarter {:?}", kept / rows, (0..4).map(|q| (100.0 * by_half[q] / half_total[q]).round()).collect::<Vec<_>>());
    }
}
