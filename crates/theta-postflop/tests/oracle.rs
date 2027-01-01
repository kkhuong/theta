//! An independent oracle for the fast kernel (idea from GTOpen PR #217; theta's own code): a tiny
//! river game is written out as a matrix game (every pure plan of each player, the payoff of
//! every pair averaged over the deals), solved exactly by linear programming (a dense simplex in
//! f64 with Bland's rule), and theta's solve is checked against it for every CFR variant:
//! frequencies, per-hand EVs, the game value, and the exploitability theta reports against the
//! one computed on the matrix from theta's strategy.
//!
//! Game: board KcQd7h4s2c, pot 100 (dead), 100 behind; OOP holds KhKs (wins every showdown) or
//! 6h5h (loses every showdown), IP holds QhQs (beats 6h5h, loses to KhKs); both deals equally
//! likely. OOP checks (showdown) or bets 100 (all-in); IP calls or folds. The equilibrium is
//! unique: OOP bets KhKs always and 6h5h half the time, QhQs calls half the time, value 75.
//! Payoffs are theta's chips: the change of the player's stack, the pot counted to the winner.

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::KernelOptions;
use theta_postflop::range::Range;
use theta_postflop::tree::TreeConfig;
use theta_postflop::Game;

const OOP: [&str; 2] = ["KhKs", "6h5h"];
const IP: [&str; 1] = ["QhQs"];
/// `WINS[o][i]`: whether OOP hand o beats IP hand i at showdown.
const WINS: [[bool; 1]; 2] = [[true], [false]];
const POT: f64 = 100.0;
const BET: f64 = 100.0;
/// Pure plans: OOP 2 hands x {check, bet}, IP 1 hand x {fold, call}.
const ROWS: usize = 4;
const COLS: usize = 2;

fn game() -> Game {
    let mut cfg = TreeConfig { board: parse_board("Kc Qd 7h 4s 2c").unwrap(), pot: POT, eff_stack: BET, ..Default::default() };
    cfg.sizes[0][2].bet = vec![100.0];
    Game::new(cfg, [&Range::parse(&OOP.join(",")).unwrap(), &Range::parse(&IP.join(",")).unwrap()]).unwrap()
}

/// OOP's payoff when OOP hand `o` (betting or not) meets IP hand `i` (calling or not).
fn payoff(o: usize, i: usize, bet: bool, call: bool) -> f64 {
    let win = WINS[o][i];
    match (bet, call) {
        (false, _) => {
            if win {
                POT
            } else {
                0.0
            }
        }
        (true, false) => POT,
        (true, true) => {
            if win {
                POT + BET
            } else {
                -BET
            }
        }
    }
}

/// OOP's payoff matrix. Bit k of a plan is hand k's action (OOP: bet; IP: call).
fn matrix() -> Vec<Vec<f64>> {
    let deals = (OOP.len() * IP.len()) as f64;
    (0..ROWS)
        .map(|x| {
            (0..COLS)
                .map(|y| {
                    let mut v = 0.0;
                    for o in 0..OOP.len() {
                        for i in 0..IP.len() {
                            v += payoff(o, i, x >> o & 1 == 1, y >> i & 1 == 1) / deals;
                        }
                    }
                    v
                })
                .collect()
        })
        .collect()
}

/// Exact solution of the zero-sum matrix game `a` (row player maximises): (row mix, column
/// mix, value). LP: with `a` shifted positive, maximise sum(y) s.t. A y <= 1, y >= 0; then
/// value = 1 / sum(y), the column mix is y x value and the row mix comes from the slacks'
/// reduced costs (the dual). Dense simplex tableau, Bland's rule (no cycling).
fn solve_matrix(a: &[Vec<f64>]) -> (Vec<f64>, Vec<f64>, f64) {
    let (m, n) = (a.len(), a[0].len());
    let lo = a.iter().flatten().fold(f64::INFINITY, |x, &y| x.min(y));
    let shift = 1.0 - lo;
    let w = n + m + 1;
    let mut t = vec![vec![0.0f64; w]; m + 1];
    for r in 0..m {
        for c in 0..n {
            t[r][c] = a[r][c] + shift;
        }
        t[r][n + r] = 1.0;
        t[r][w - 1] = 1.0;
    }
    for c in 0..n {
        t[m][c] = -1.0;
    }
    let mut basis: Vec<usize> = (n..n + m).collect();
    while let Some(enter) = (0..n + m).find(|&c| t[m][c] < -1e-12) {
        let mut leave: Option<usize> = None;
        let mut best = f64::INFINITY;
        for r in 0..m {
            if t[r][enter] > 1e-12 {
                let q = t[r][w - 1] / t[r][enter];
                if q < best - 1e-15 || (q <= best + 1e-15 && leave.is_some_and(|l| basis[r] < basis[l])) {
                    best = q;
                    leave = Some(r);
                }
            }
        }
        let r = leave.expect("bounded LP");
        let p = t[r][enter];
        for x in t[r].iter_mut() {
            *x /= p;
        }
        for k in 0..=m {
            if k != r && t[k][enter] != 0.0 {
                let f = t[k][enter];
                for c in 0..w {
                    t[k][c] -= f * t[r][c];
                }
            }
        }
        basis[r] = enter;
    }
    let mut y = vec![0.0; n];
    for (r, &b) in basis.iter().enumerate() {
        if b < n {
            y[b] = t[r][w - 1];
        }
    }
    let value = 1.0 / y.iter().sum::<f64>();
    let x: Vec<f64> = (0..m).map(|r| t[m][n + r] * value).collect();
    (x, y.iter().map(|v| v * value).collect(), value - shift)
}

/// Per-hand probability of the plan bit (OOP: bet; IP: call) from a mix over plans.
fn per_hand(mix: &[f64], hands: usize) -> Vec<f64> {
    (0..hands).map(|k| mix.iter().enumerate().filter(|(x, _)| x >> k & 1 == 1).map(|(_, p)| p).sum()).collect()
}

/// The mix over plans of independent per-hand behaviour.
fn mix_of(p: &[f64]) -> Vec<f64> {
    (0..1usize << p.len()).map(|x| (0..p.len()).map(|k| if x >> k & 1 == 1 { p[k] } else { 1.0 - p[k] }).product()).collect()
}

fn index(g: &Game, p: usize, s: &str) -> usize {
    let c = parse_board(s).unwrap();
    let k = theta_postflop::cards::combo_index(c[0], c[1]);
    g.t.hands[p].iter().position(|&(a, b)| theta_postflop::cards::combo_index(a, b) == k).unwrap()
}

/// theta's average strategy: (OOP bet probability per `OOP` hand, IP call probability per `IP` hand).
fn theta_freqs(g: &Game) -> (Vec<f64>, Vec<f64>) {
    let (_, root) = g.strategy_at("r:0").unwrap();
    let (_, facing) = g.strategy_at("r:0:b100").unwrap();
    let (n0, n1) = (g.t.hands[0].len(), g.t.hands[1].len());
    // Actions: root [check, bet]; facing the bet [fold, call].
    let bet = OOP.iter().map(|h| root[n0 + index(g, 0, h)] as f64).collect();
    let call = IP.iter().map(|h| facing[n1 + index(g, 1, h)] as f64).collect();
    (bet, call)
}

#[test]
fn the_oracle_solves_the_polar_game() {
    let a = matrix();
    let (x, y, v) = solve_matrix(&a);
    // OOP bets KK always and bluffs 6h5h half the time (QQ then breaks even calling: -100
    // against KK, +200 against the bluff); QQ calls half the time (the bluff breaks even: +100
    // when QQ folds, -100 when it calls). Value (150 + 0) / 2 = 75.
    let (bet, call) = (per_hand(&x, 2), per_hand(&y, 1));
    println!("oracle: value {v}, OOP bets {bet:?}, IP calls {call:?}");
    assert!((bet[0] - 1.0).abs() < 1e-9 && (bet[1] - 0.5).abs() < 1e-9, "{bet:?}");
    assert!((call[0] - 0.5).abs() < 1e-9 && (v - 75.0).abs() < 1e-9, "{call:?} {v}");
    // A check of the LP itself: no pure deviation gains.
    let row: Vec<f64> = a.iter().map(|r| r.iter().zip(&y).map(|(p, q)| p * q).sum()).collect();
    let col: Vec<f64> = (0..COLS).map(|c| (0..ROWS).map(|r| a[r][c] * x[r]).sum()).collect();
    assert!(row.iter().all(|&u| u <= v + 1e-9) && col.iter().all(|&u| u >= v - 1e-9));
}

#[test]
fn every_cfr_variant_matches_the_lp_oracle() {
    let a = matrix();
    let (x, y, value) = solve_matrix(&a);
    let (bet_o, call_o) = (per_hand(&x, OOP.len()), per_hand(&y, IP.len()));
    // Per-hand EVs of OOP at the equilibrium (each hand against IP's hands).
    let ev_o: Vec<f64> = (0..OOP.len())
        .map(|o| {
            let mut e = 0.0;
            for i in 0..IP.len() {
                for (call, pc) in [(false, 1.0 - call_o[i]), (true, call_o[i])] {
                    e += pc * ((1.0 - bet_o[o]) * payoff(o, i, false, call) + bet_o[o] * payoff(o, i, true, call));
                }
            }
            e / IP.len() as f64
        })
        .collect();
    let mut failures = vec![];
    for variant in theta_postflop::support::variants(theta_postflop::support::Solver::Cpu) {
        let mut g = game();
        g.set_kernel_options(KernelOptions { variant, prune: None, last_iterate: variant.last_iterate_only() });
        for _ in 0..3000 {
            g.iterate();
        }
        let (bet, call) = theta_freqs(&g);
        let (xs, ys) = (mix_of(&bet), mix_of(&call));
        // The value and both best responses on the matrix, from theta's strategy.
        let val: f64 = (0..ROWS).map(|r| (0..COLS).map(|c| xs[r] * a[r][c] * ys[c]).sum::<f64>()).sum();
        let br_oop = (0..ROWS).map(|r| (0..COLS).map(|c| a[r][c] * ys[c]).sum::<f64>()).fold(f64::MIN, f64::max);
        let br_ip = (0..COLS).map(|c| (0..ROWS).map(|r| xs[r] * a[r][c]).sum::<f64>()).fold(f64::MAX, f64::min);
        let expl_matrix = (br_oop - br_ip) / 2.0;
        let expl_theta = g.exploitability_fast().0;
        let ev = g.ev_fast();
        let hand_ev = g.hand_evs_fast(0);
        let name = variant.name();
        println!("{name:9} bets {bet:.4?} calls {call:.4?} value {val:.4} (theta {:.4}) exploitability matrix {expl_matrix:.5} theta {expl_theta:.5}", ev[0]);
        let mut check = |ok: bool, what: String| {
            if !ok {
                failures.push(format!("{name}: {what}"));
            }
        };
        // theta's own numbers against the matrix evaluated from theta's strategy: tight.
        check((val - ev[0]).abs() < 1e-3, format!("value {} vs matrix {val}", ev[0]));
        check((expl_theta - expl_matrix).abs() < 1e-3, format!("exploitability {expl_theta} vs matrix {expl_matrix}"));
        // Against the exact equilibrium after 3000 iterations.
        check(expl_matrix < 0.002 * POT, format!("exploitability {expl_matrix}"));
        check((ev[0] - value).abs() < 0.002 * POT, format!("game value {} vs {value}", ev[0]));
        for o in 0..OOP.len() {
            let h = hand_ev[index(&g, 0, OOP[o])];
            check((bet[o] - bet_o[o]).abs() < 0.01, format!("{} bets {} vs {}", OOP[o], bet[o], bet_o[o]));
            check((h - ev_o[o]).abs() < 0.004 * POT, format!("{} EV {h} vs {}", OOP[o], ev_o[o]));
        }
        for i in 0..IP.len() {
            check((call[i] - call_o[i]).abs() < 0.01, format!("{} calls {} vs {}", IP[i], call[i], call_o[i]));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
