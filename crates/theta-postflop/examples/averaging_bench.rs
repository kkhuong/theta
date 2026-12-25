//! The averaging weights t^2, t^3 and t^4 (`dcfr`, `dcfr-g3`, `dcfr-g4`) compared (results/averaging_weight_fast_2026-12-24).
//!
//!   cargo run --release -p theta-postflop --example averaging_bench -- MODE [ARGS]
//!
//! - `cases [FILTER]`: named spots the first study left out (full menus, narrow and polar ranges, nodelocks, re-solves,
//!   ICM, rake, bunching, suit twins, deep and shallow); for each weight and target the iterations, the exploitability reached, and
//!   the error against a much tighter reference: game value, hand EVs, strategies (`Err`).
//! - `fuzz FROM TO`: random river and turn spots by seed, iterations only. `polar FROM TO`: random rivers of the nuts and air
//!   against bluff catchers.
//! - `flops FROM TO`: random flops with single-raised, 3-bet, 4-bet, polar and random narrow ranges, one to three bet sizes.
//!   `starts`: head starts (`warm::carry`) after stack, pot and bet-size edits on rivers and turns.
//! - `wide flop|turn FROM TO`: spots drawn over every texture, eight pairs of ranges, 0.5 to 15 pots behind, five menus (donk bets, raises),
//!   and on about half of them one of: rake, ICM, bounties, a nodelock, bunching, 16-bit storage. The last column is the seconds an iteration took.
//! - `review FROM TO`: the independent review's turns (another generator: any board, slices of a hand ranking, continuous stacks, random
//!   sizes), t^2 against t^4, each with its own seconds.
//! - `gpu [ITERATIONS]` (a build with `gpu-cubecl-cuda`, `gpu-cubecl` or `gpu`): turns under t^2 and t^4 on the GPU and on the CPU, iterations and
//!   seconds to 0.3 and 0.1 % of the pot and the exploitability after ITERATIONS (3,000), always measured by the CPU's best response.
//! - `flop-default gpu|cpu [TARGET]` (gpu: a build as above): eight small flops at half a pot to 10 pots behind under t^2 and t^4, twice each in
//!   turned order after a run that is not timed (it compiles the kernels): iterations and seconds (iterating only) to TARGET (0.3) % of the pot,
//!   checked every 5 iterations by the CPU's best response; the last column is what `CfrVariant::automatic` picks.
//! - `three [FILTER]`: the 3-way CPU engine (the largest best-response gain, % of the pot).
//! - `time SPOTS REPEATS TARGET`: seconds to the target (SPOTS: KIND:BOARD, `timed`) in rotated order (iterating only, checks apart), f32 and 16-bit;
//!   `dcfr-general` / `dcfr-g4-general` are the same weights through the general kernel.
//!
//! Tab-separated on stdout. Chips; no ante anywhere (dead money is in the pot); chip EV unless the case says ICM.

use std::time::Instant;

use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, Kernel, KernelOptions, Pruning};
use theta_postflop::multiway::solver::Algorithm;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

#[path = "gpu3_common/mod.rs"]
mod gpu3_common;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const VARIANTS: [CfrVariant; 3] = [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4];
const TARGETS: [f64; 7] = [1.0, 0.5, 0.3, 0.1, 0.05, 0.02, 0.01];

fn opts(variant: CfrVariant) -> KernelOptions {
    KernelOptions { variant, prune: None, last_iterate: false }
}

fn config(board: &str, pot: f64, stack: f64, bets: &[f64], raises: &[f64], cap: u32) -> TreeConfig {
    let s = StreetSizes { bet: bets.to_vec(), raise: raises.to_vec(), reraise: vec![], donk: None, allin: true };
    TreeConfig { board: parse_board(board).unwrap(), pot, eff_stack: stack, sizes: [[s.clone(), s.clone(), s.clone()], [s.clone(), s.clone(), s]], cap, ..Default::default() }
}

fn build(cfg: &TreeConfig, r: [&str; 2], iso: bool, compressed: bool) -> Game {
    let r = r.map(|x| Range::parse(x).unwrap());
    Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed, isomorphic: iso }).unwrap()
}

/// % of the pot; under ICM, of the pot's worth in the payoff's units (`scale`).
fn pct(g: &Game, scale: f64) -> f64 {
    100.0 * g.exploitability_fast().0 / scale
}

struct Case {
    name: String,
    /// The game ready to solve (set up, nothing iterated), or solved so far for the re-solves.
    make: Box<dyn Fn(CfrVariant) -> Game>,
    /// What the exploitability is a share of.
    scale: f64,
    /// Down to this target.
    tightest: f64,
}

/// Distance to a reference, see `error`.
#[derive(Default, Clone, Copy)]
struct Err {
    value: f64,
    hand_ev: f64,
    strategy: f64,
}

/// `g` against the reference `r` (the same tree): the game value and the hand EVs' mean absolute difference (weighted by the
/// starting weights), % of `scale`; the average strategies' total variation distance over the decisions, % (each hand weighted by its own
/// reach in the reference times the opponent's total reach there).
fn error(g: &Game, r: &Game, scale: f64) -> Err {
    let (a, b) = (g.ev_fast(), r.ev_fast());
    let mut e = Err { value: 100.0 * (a[0] - b[0]).abs().max((a[1] - b[1]).abs()) / scale, ..Default::default() };
    for p in 0..2 {
        let (x, y, w) = (g.hand_evs_fast(p), r.hand_evs_fast(p), &g.t.weights[p]);
        let total: f64 = w.iter().map(|&w| w as f64).sum();
        e.hand_ev += 50.0 * x.iter().zip(&y).zip(w).map(|((x, y), &w)| (x - y).abs() * w as f64).sum::<f64>() / total / scale;
    }
    let (mut sum, mut weight) = (0.0, 0.0);
    distance(&g.root, &r.root, [g.t.weights[0].clone(), g.t.weights[1].clone()], g, &mut sum, &mut weight);
    e.strategy = 100.0 * sum / weight;
    e
}

fn average(sums: &[f32], k: usize, n: usize) -> Vec<f32> {
    let mut v = sums.to_vec();
    for h in 0..n {
        let s: f32 = (0..k).map(|i| sums[i * n + h]).sum();
        (0..k).for_each(|i| v[i * n + h] = if s > 0.0 { sums[i * n + h] / s } else { 1.0 / k as f32 });
    }
    v
}

fn distance(a: &Node, b: &Node, reach: [Vec<f32>; 2], g: &Game, sum: &mut f64, weight: &mut f64) {
    let total = |r: &[f32]| r.iter().map(|&x| x as f64).sum::<f64>();
    if total(&reach[0]) * total(&reach[1]) < 1e-9 * total(&g.t.weights[0]) * total(&g.t.weights[1]) {
        return;
    }
    match (a, b) {
        (Node::Action(x), Node::Action(y)) => {
            let (p, k) = (x.player, x.actions.len());
            let n = reach[p].len();
            let (s, t) = (average(&x.sums(), k, n), average(&y.sums(), k, n));
            let opp = total(&reach[1 - p]);
            for h in 0..n {
                let w = reach[p][h] as f64 * opp;
                *sum += w * 0.5 * (0..k).map(|i| (s[i * n + h] - t[i * n + h]).abs() as f64).sum::<f64>();
                *weight += w;
            }
            for i in 0..k {
                let mut r = reach.clone();
                (0..n).for_each(|h| r[p][h] *= t[i * n + h]);
                distance(&x.children[i], &y.children[i], r, g, sum, weight);
            }
        }
        (Node::Chance(x), Node::Chance(y)) => {
            for (i, &card) in x.cards.iter().enumerate() {
                let mut r = reach.clone();
                for (p, row) in r.iter_mut().enumerate() {
                    g.t.card_hands[p][card as usize].iter().for_each(|&h| row[h as usize] = 0.0);
                    row.iter_mut().for_each(|v| *v /= x.cards.len() as f32);
                }
                distance(&x.children()[i], &y.children()[i], r, g, sum, weight);
            }
        }
        _ => {}
    }
}

/// Iterations until the next check: every 5 to 200, then every 2.5 % of what is done.
fn gap(done: u32) -> u32 {
    if done < 200 { 5 } else { (done / 200) * 5 }
}

fn run_case(c: &Case) {
    // References from both ends (t^2 and t^4): a spot with several equilibria would favour the weight of a single one.
    let references: Vec<Game> = [CfrVariant::Dcfr, CfrVariant::DcfrG4]
        .into_iter()
        .map(|v| {
            let mut g = (c.make)(v);
            let mut done = 0;
            while done < 20_000 {
                let n = gap(done).max(50);
                (0..n).for_each(|_| g.iterate());
                done += n;
                if pct(&g, c.scale) <= c.tightest / 10.0 {
                    break;
                }
            }
            eprintln!("{}: reference {} at {:.5} % after {done}", c.name, v.name(), pct(&g, c.scale));
            g
        })
        .collect();
    for v in VARIANTS {
        let mut g = (c.make)(v);
        let mut done = 0u32;
        let targets: Vec<f64> = TARGETS.into_iter().filter(|&t| t >= c.tightest).collect();
        let mut next = 0;
        while next < targets.len() && done < 20_000 {
            let n = gap(done);
            (0..n).for_each(|_| g.iterate());
            done += n;
            let e = pct(&g, c.scale);
            if e > targets[next] {
                continue;
            }
            let (x, y) = (error(&g, &references[0], c.scale), error(&g, &references[1], c.scale));
            while next < targets.len() && e <= targets[next] {
                println!("{}\t{}\t{}\t{done}\t{e:.5}\t{:.5}\t{:.5}\t{:.5}\t{:.5}\t{:.3}\t{:.3}", c.name, v.name(), targets[next], x.value, y.value, x.hand_ev, y.hand_ev, x.strategy, y.strategy);
                next += 1;
            }
        }
        targets[next..].iter().for_each(|t| println!("{}\t{}\t{t}\tnever", c.name, v.name()));
    }
}

fn cases() -> Vec<Case> {
    let mut v: Vec<Case> = vec![];
    let ready = |mut g: Game, variant| {
        g.set_kernel_options(opts(variant));
        g
    };
    let mut plain = |name: &str, cfg: TreeConfig, r: [&'static str; 2], iso: bool, sixteen: bool, tightest: f64| {
        let scale = cfg.pot;
        v.push(Case { name: name.into(), make: Box::new(move |x| ready(build(&cfg, r, iso, sixteen), x)), scale, tightest });
    };
    let srp = [BB_DEF, BTN_OPEN];
    const FULL: &[f64] = &[20.0, 33.0, 55.0, 80.0, 125.0, 200.0];
    for (b, w) in [("Kh7d2c5s9h", "dry"), ("QsJs7d8c2s", "flush"), ("9h9d4c4s2d", "paired")] {
        plain(&format!("river_{w}"), config(b, 1000.0, 2000.0, &[33.0, 75.0], &[], 2), srp, true, false, 0.01);
        plain(&format!("river_{w}_16bit"), config(b, 1000.0, 2000.0, &[33.0, 75.0], &[], 2), srp, true, true, 0.01);
        plain(&format!("river_{w}_full_menu"), config(b, 1000.0, 3000.0, FULL, &[50.0, 100.0], 4), srp, true, false, 0.01);
    }
    plain("turn_dry", config("Kh7d2c5s", 1000.0, 2000.0, &[33.0, 75.0], &[], 2), srp, true, false, 0.02);
    plain("turn_dry_16bit", config("Kh7d2c5s", 1000.0, 2000.0, &[33.0, 75.0], &[], 2), srp, true, true, 0.02);
    plain("turn_wet_full_menu", config("QsJs7d8c", 1000.0, 2000.0, &[20.0, 50.0, 80.0, 125.0], &[50.0, 100.0], 3), srp, true, false, 0.05);
    // Suit twins: the same monotone / two-tone turn on the reduced and the full tree.
    for iso in [true, false] {
        plain(&format!("turn_mono_iso_{iso}"), config("9s7s4s2d", 1000.0, 2000.0, &[75.0], &[], 2), srp, iso, false, 0.05);
    }
    plain("river_polar", config("KcQd7h4s2c", 100.0, 100.0, &[100.0], &[], 2), ["KK,65s", "QQ"], true, false, 0.01);
    plain("river_polar_deep", config("KcQd7h4s2c", 100.0, 500.0, &[50.0, 100.0, 200.0], &[100.0], 3), ["KK,77,65s,A5s,JTs", "QQ,AQ,KJs,KTs"], true, false, 0.01);
    plain("river_narrow", config("Kh7d2c5s9h", 1000.0, 2000.0, &[33.0, 75.0], &[], 3), ["TT,88,AKs,76s", "QQ,99,KQs,A5s"], true, false, 0.01);
    plain("turn_narrow_4bet", config("Kh7d2c5s", 1000.0, 700.0, &[25.0, 60.0], &[], 3), ["QQ-TT,AKs,AQs,KQs", "AA,KK,AKs,AKo,A5s,A4s"], true, false, 0.01);
    plain("turn_nuts_or_air", config("QsJs7d2c", 100.0, 300.0, &[50.0, 100.0], &[100.0], 3), ["QQ,JJ,77,65s,43s", "AA,KK,AQ,KQs"], true, false, 0.01);
    plain("turn_deep", config("9h8d4c2s", 1000.0, 12_000.0, &[50.0, 100.0, 200.0], &[100.0], 3), srp, true, false, 0.05);
    plain("turn_shallow", config("9h8d4c2s", 1000.0, 400.0, &[25.0, 50.0], &[], 2), srp, true, false, 0.02);
    plain("flop_small", config("Ks7s2h", 1000.0, 1000.0, &[75.0], &[], 1), ["99-55,A9s-A6s,KTs-K8s,QTs,JTs,98s,87s,A9o,K9o", "AA,KK,77,A9s+,KTs+,QTs+,JTs,AJo+,KQo"], true, false, 0.05);

    let river = config("Kh7d2c5s9h", 1000.0, 2000.0, &[33.0, 75.0], &[], 2);
    let turn = config("Kh7d2c5s", 1000.0, 2000.0, &[33.0, 75.0], &[], 2);
    for (name, cfg, tightest) in [("river", river.clone(), 0.01), ("turn", turn.clone(), 0.05)] {
        // Rake: 5 %, capped at 60 chips.
        let c = cfg.clone();
        v.push(Case { name: format!("{name}_rake"), scale: 1000.0, tightest, make: Box::new(move |x| {
            let mut g = build(&c, srp, true, false);
            (g.rake_fraction, g.rake_cap) = (0.05, 60.0);
            ready(g, x)
        }) });
        // ICM: four left, two other stacks; the scale is what winning the pot is worth.
        let c = cfg.clone();
        let icm = move || {
            let mut g = build(&c, srp, true, false);
            g.set_icm([2500.0, 3500.0], &[1500.0, 6000.0], &[50.0, 30.0, 20.0]).unwrap();
            g
        };
        // What OOP gains by winning the pot uncontested, in prize money.
        let worth = |oop: f64| theta_postflop::payoff::icm_equity(&[oop, 3500.0, 1500.0, 6000.0], &[50.0, 30.0, 20.0])[0];
        let scale = worth(3500.0) - worth(2500.0);
        v.push(Case { name: format!("{name}_icm"), scale, tightest, make: Box::new(move |x| ready(icm(), x)) });
        // Bunching: the six folded players of BTN vs BB, 8-max, 20bb.
        let c = cfg.clone();
        let (folded, _) = default_folded("8max", &["BTN", "BB"], 20.0).unwrap();
        let folded: Vec<Range> = folded.into_iter().map(|(_, r)| r).collect();
        let b = Bunching::build(&folded, &c.board[..3], BunchingMethod::Separable, Counting::Sampled(500_000)).unwrap();
        v.push(Case { name: format!("{name}_bunching"), scale: 1000.0, tightest, make: Box::new(move |x| {
            let mut g = build(&c, srp, true, false);
            g.set_bunching(&b).unwrap();
            ready(g, x)
        }) });
        // Nodelocks: OOP checks everything from the start; and IP's answer to a check locked half way to more betting.
        let c = cfg.clone();
        v.push(Case { name: format!("{name}_lock_range_check"), scale: 1000.0, tightest, make: Box::new(move |x| {
            let mut g = ready(build(&c, srp, true, false), x);
            let (_, st) = g.strategy_at("r:0").unwrap();
            let n = g.t.hands[0].len();
            let row: Vec<f32> = (0..st.len()).map(|i| if i < n { 1.0 } else { 0.0 }).collect();
            g.lock_strategy("r:0", &row, None).unwrap();
            g
        }) });
        let c = cfg.clone();
        v.push(Case { name: format!("{name}_lock_mid_solve"), scale: 1000.0, tightest, make: Box::new(move |x| {
            let mut g = ready(build(&c, srp, true, false), x);
            (0..100).for_each(|_| g.iterate());
            let (p, mut st) = g.strategy_at("r:0:c").unwrap();
            let n = g.t.hands[p].len();
            for h in 0..n {
                let moved = 0.5 * st[h];
                st[h] -= moved;
                st[n + h] += moved;
            }
            g.lock_strategy("r:0:c", &st, None).unwrap();
            g
        }) });
        // Re-solves: from a save at 1 %, and the head start after a stack edit (`warm::carry`).
        let c = cfg.clone();
        v.push(Case { name: format!("{name}_resumed_save"), scale: 1000.0, tightest, make: Box::new(move |x| {
            let mut g = ready(build(&c, srp, true, false), x);
            while pct(&g, 1000.0) > 1.0 {
                (0..5).for_each(|_| g.iterate());
            }
            let mut file = std::io::Cursor::new(Vec::new());
            theta_postflop::save::save(&g, "{}", &mut file, Default::default()).unwrap();
            let mut h = ready(build(&c, srp, true, false), x);
            file.set_position(0);
            theta_postflop::save::install(&mut h, &mut file).unwrap();
            h
        }) });
        let c = cfg.clone();
        v.push(Case { name: format!("{name}_head_start"), scale: 1000.0, tightest, make: Box::new(move |x| {
            let mut old = ready(build(&c, srp, true, false), x);
            while pct(&old, 1000.0) > 0.3 {
                (0..5).for_each(|_| old.iterate());
            }
            let edited = TreeConfig { eff_stack: 2400.0, ..c.clone() };
            let mut g = ready(build(&edited, srp, true, false), x);
            theta_postflop::warm::carry(&mut old, &mut g, theta_postflop::warm::EDIT_CLOCK).unwrap();
            g
        }) });
    }
    v
}

struct Rng(u64);
impl Rng {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.unit() * n as f64) as usize
    }
}

/// A random spot: board, stack, menu, cap, rake, storage, and ranges of random classes at random weights.
fn random(seed: u64) -> (String, Game) {
    let mut r = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
    let n = if r.unit() < 0.35 { 4 } else { 5 };
    let mut deck: Vec<u8> = (0..52).collect();
    let board: Vec<u8> = (0..n).map(|_| deck.swap_remove(r.below(deck.len()))).collect();
    let spr = [0.4, 1.0, 2.0, 3.5, 7.0, 15.0][r.below(6)];
    let menus: [&[f64]; 6] = [&[50.0], &[33.0, 75.0], &[100.0], &[25.0, 75.0, 150.0], &[20.0, 40.0, 60.0, 100.0], &[200.0]];
    let raises: [&[f64]; 3] = [&[], &[60.0], &[50.0, 100.0]];
    let (menu, raise, cap) = (r.below(if n == 4 { 3 } else { 6 }), r.below(3), 1 + r.below(3) as u32);
    let cfg = TreeConfig { board: board.clone(), ..config("2c3c4c", 100.0, 100.0 * spr, menus[menu], raises[raise], cap) };
    // From a few combos to nearly any two.
    let density = [0.04, 0.1, 0.25, 0.5, 0.8].map(|d: f64| d);
    let mut range = || {
        // Turns with ranges of at most a quarter of the combos: one spot stays in seconds.
        let d = density[r.below(if n == 4 { 3 } else { 5 })];
        let mut x = Range(vec![0.0; 1326]);
        x.0.iter_mut().for_each(|w| if r.unit() < d { *w = (0.05 + 0.95 * r.unit()) as f32 });
        // Never empty: the last combos of the deck in full.
        if x.0.iter().filter(|&&w| w > 0.0).count() < 8 { x.0.iter_mut().step_by(97).for_each(|w| *w = 1.0) }
        (d, x)
    };
    let ((d0, a), (d1, b)) = (range(), range());
    let (rake, sixteen) = (r.unit() < 0.25, r.unit() < 0.3);
    let mut g = Game::with_options(cfg, [&a, &b], BuildOptions { compressed: sixteen, isomorphic: true }).unwrap();
    if rake {
        (g.rake_fraction, g.rake_cap) = (0.05, 8.0);
    }
    let cards: String = board.iter().map(|&c| theta_postflop::cards::card_str(c)).collect();
    (format!("{seed}:{cards} spr {spr} menu {menu}/{raise} cap {cap} density {d0}/{d1} rake {rake} 16bit {sixteen}"), g)
}

/// A random polar river: one player holds the best and the worst hands of the board, the other the ones between.
fn polar(seed: u64) -> (String, Game) {
    let mut r = Rng(seed.wrapping_mul(0xA24B_AED4_963E_E407));
    let mut deck: Vec<u8> = (0..52).collect();
    let board: Vec<u8> = (0..5).map(|_| deck.swap_remove(r.below(deck.len()))).collect();
    let (rank, _) = theta_postflop::multiway::solver::river_strengths(&board);
    let mut order: Vec<usize> = (0..1326).filter(|&c| rank[c] > 0).collect();
    order.sort_by_key(|&c| rank[c]);
    let n = order.len() as f64;
    let (nuts, air) = ([0.02, 0.05, 0.1, 0.2][r.below(4)], [0.05, 0.1, 0.2, 0.4][r.below(4)]);
    let keep = [0.1, 0.3, 1.0][r.below(3)];
    let (mut a, mut b) = (Range(vec![0.0; 1326]), Range(vec![0.0; 1326]));
    for (i, &c) in order.iter().enumerate() {
        let at = i as f64 / n;
        if r.unit() < keep {
            if at < air || at >= 1.0 - nuts { a.0[c] = 1.0 } else if (0.5..0.85).contains(&at) { b.0[c] = 1.0 }
        }
    }
    let spr = [0.5, 1.0, 2.0, 5.0][r.below(4)];
    let menus: [&[f64]; 4] = [&[50.0], &[100.0], &[33.0, 75.0], &[50.0, 100.0, 200.0]];
    let menu = r.below(4);
    let cfg = TreeConfig { board: board.clone(), ..config("2c3c4c", 100.0, 100.0 * spr, menus[menu], &[], 2) };
    let oop_polar = r.unit() < 0.5;
    let ranges = if oop_polar { [&a, &b] } else { [&b, &a] };
    let g = Game::with_options(cfg, ranges, BuildOptions::default()).unwrap();
    let cards: String = board.iter().map(|&c| theta_postflop::cards::card_str(c)).collect();
    (format!("{seed}:{cards} polar oop {oop_polar} nuts {nuts} air {air} kept {keep} spr {spr} menu {menu}"), g)
}

fn fuzz(from: u64, to: u64, random: fn(u64) -> (String, Game)) {
    for seed in from..to {
        for v in VARIANTS {
            let (text, mut g) = random(seed);
            g.set_kernel_options(opts(v));
            let mut hit = [0u32; TARGETS.len()];
            let mut done = 0;
            // Rivers to 0.01 % of the pot, turns and flops to 0.05 %; at most 3,000 iterations, flops 1,000 (0: not reached).
            let last = if g.cfg.board.len() == 5 { TARGETS.len() - 1 } else { 4 };
            while hit[last] == 0 && done < if g.cfg.board.len() == 3 { 1000 } else { 3000 } {
                let n = gap(done);
                (0..n).for_each(|_| g.iterate());
                done += n;
                let e = pct(&g, g.cfg.pot);
                for (h, t) in hit.iter_mut().zip(TARGETS) {
                    if *h == 0 && e <= t {
                        *h = done;
                    }
                }
            }
            println!("{text}\t{}\t{}", v.name(), hit.map(|h| h.to_string()).join("\t"));
        }
    }
}

/// A random flop: the pot's kind sets the ranges (OOP, IP) and the stack-to-pot ratio.
fn flop(seed: u64) -> (String, Game) {
    let mut r = Rng(seed.wrapping_mul(0xE703_7ED1_A0B4_28DB));
    let mut deck: Vec<u8> = (0..52).collect();
    let board: Vec<u8> = (0..3).map(|_| deck.swap_remove(r.below(deck.len()))).collect();
    let kinds: [(&str, &str, &str, f64); 5] = [
        ("3bet", "TT+,AQs+,AKo,A5s-A2s,K9s,K5s,76s,65s,T8s", "JJ-66,AJs-A9s,KQs-KTs,QJs,JTs,T9s,98s,AQo", 1.8),
        ("4bet", "QQ+,AKs,AKo,A5s,A4s,KQs", "KK-TT,AKs,AQs,AKo,KQs", 0.6),
        ("polar", "AA,KK,AKs,54s,43s,86s,J7s,Q6s", "JJ-88,AJs,ATs,KJs,QJs", 1.5),
        ("condensed", "TT-66,AJs-ATs,KJs,QTs,T9s", "AA-QQ,AKs,AQs,A5s-A2s,87s", 3.0),
        ("srp", BB_DEF, BTN_OPEN, 2.0),
    ];
    let (kind, oop, ip, spr) = kinds[r.below(5)];
    let menus: [(&[f64], &[f64], u32); 4] = [(&[75.0], &[], 2), (&[33.0, 75.0], &[], 2), (&[33.0, 75.0, 125.0], &[60.0], 2), (&[50.0], &[75.0], 3)];
    // The widest ranges with one size only: a spot stays in a minute or two.
    let menu = if kind == "srp" { 0 } else { r.below(4) };
    let (bets, raises, cap) = menus[menu];
    let cfg = TreeConfig { board: board.clone(), ..config("2c3c4c", 1000.0, 1000.0 * spr, bets, raises, cap) };
    let g = build(&cfg, [oop, ip], true, false);
    let cards: String = board.iter().map(|&c| theta_postflop::cards::card_str(c)).collect();
    (format!("{seed}:{cards} {kind} spr {spr} menu {menu}"), g)
}

/// Head starts: the old spot solved to 0.3 %, the edited one from its regrets, against the edited one from nothing. The regrets
/// carried do not depend on the averaging weight (nothing reads the averages back), so one old solve serves all three.
fn starts() {
    let srp = [BB_DEF, BTN_OPEN];
    println!("spot\tedit\tstart\tweight\t{}", TARGETS[..5].iter().map(|t| format!("it_{t}")).collect::<Vec<_>>().join("\t"));
    for b in ["Kh7d2c5s9h", "QsJs7d8c2s", "9h9d4c4s2d", "As8s3sKd4c", "Th6d2c9h8d", "Kh7d2c5s", "QsJs7d8c", "9s7s4s2d", "AhKdQcJs", "9h6d2cTh"] {
        let old_cfg = config(b, 1000.0, 2000.0, &[33.0, 75.0], &[], 2);
        let mut old = build(&old_cfg, srp, true, false);
        while pct(&old, 1000.0) > 0.3 {
            (0..5).for_each(|_| old.iterate());
        }
        let edits: [(&str, TreeConfig); 5] = [
            ("stack x 0.7", config(b, 1000.0, 1400.0, &[33.0, 75.0], &[], 2)),
            ("stack x 1.2", config(b, 1000.0, 2400.0, &[33.0, 75.0], &[], 2)),
            ("stack x 1.8", config(b, 1000.0, 3600.0, &[33.0, 75.0], &[], 2)),
            ("sizes 50, 100", config(b, 1000.0, 2000.0, &[50.0, 100.0], &[], 2)),
            ("sizes 33, 75, 150", config(b, 1000.0, 2000.0, &[33.0, 75.0, 150.0], &[], 2)),
        ];
        for (edit, cfg) in &edits {
            for start in ["cold", "head"] {
                for v in VARIANTS {
                    let mut g = build(cfg, srp, true, false);
                    g.set_kernel_options(opts(v));
                    if start == "head" {
                        theta_postflop::warm::carry(&mut old, &mut g, theta_postflop::warm::EDIT_CLOCK).unwrap();
                    }
                    let (mut hit, mut done) = ([0u32; 5], 0);
                    while hit[4] == 0 && done < 3000 {
                        (0..gap(done)).for_each(|_| g.iterate());
                        done += gap(done);
                        let e = pct(&g, 1000.0);
                        for (h, t) in hit.iter_mut().zip(TARGETS) {
                            if *h == 0 && e <= t {
                                *h = done;
                            }
                        }
                    }
                    println!("{b}\t{edit}\t{start}\t{}\t{}", v.name(), hit.map(|h| h.to_string()).join("\t"));
                }
            }
        }
    }
}

/// A menu of `wide`: its name, bets, raises, raise cap and OOP's donk bet.
type Menu = (&'static str, &'static [f64], &'static [f64], u32, Option<f64>);

/// A spot of `wide` (module docs). Every named flop is as likely; the turn card is random.
fn drawn(turn: bool, seed: u64) -> (String, Game, f64) {
    let mut r = Rng(seed.wrapping_mul(if turn { 0x9FB2_1C65_1E98_DF25 } else { 0xC2B2_AE3D_27D4_EB4F }));
    let textures: [(&str, [&str; 4]); 10] = [
        ("dry high", ["Kh7d2c", "Qh7d2c", "Kd8s3h", "Jh6d2c"]),
        ("ace high", ["Ah7d2c", "Ad9s4h", "AhTd5c", "Ac5d3h"]),
        ("broadway", ["KhQdTc", "QhJdTc", "AhKdJc", "KsJhTd"]),
        ("nine high", ["9h6d2c", "9h8d3c", "9d7s4h", "9c5d3h"]),
        ("low connected", ["7h6d5c", "6h5d4c", "8h7d5c", "5h4d3c"]),
        ("two tone", ["Ks8s3d", "QhJh6c", "9s7s2h", "Ad6d4s"]),
        ("wet two tone", ["JsTs8d", "9h8h7c", "QsTs9h", "7d6d4c"]),
        ("monotone", ["Kh8h3h", "Js9s5s", "Ad7d4d", "8c6c5c"]),
        ("paired", ["KhKd6c", "8h8d3c", "QsJdJc", "5h5dAc"]),
        ("trips", ["7h7d7c", "KhKdKc", "3h3d3c", "JhJdJs"]),
    ];
    let (texture, boards) = &textures[r.below(10)];
    let mut board = boards[r.below(4)].to_string();
    if turn {
        let dealt = parse_board(&board).unwrap();
        let deck: Vec<u8> = (0..52).filter(|c| !dealt.contains(c)).collect();
        board += &theta_postflop::cards::card_str(deck[r.below(49)]);
    }
    let styles: [(&str, &str, &str); 8] = [
        ("wide v wide", BB_DEF, BTN_OPEN),
        ("wide v narrow", BB_DEF, "88+,A9s+,KTs+,QTs+,JTs,ATo+,KJo+"),
        ("narrow", "99-22,AJs-A8s,KTs-K9s,QTs,JTs,T9s,98s,87s,76s", "TT+,AJs+,KQs,AQo+,QJs,A5s"),
        ("capped v wide", "TT-55,ATs-A6s,KTs-K8s,QTs-Q9s,J9s,T9s,98s,87s,AJo-ATo,KQo", "22+,A2s+,K9s+,QTs+,JTs,T9s,98s,ATo+,KQo"),
        ("3bet pot", "TT+,AQs+,AKo,A5s-A2s,K9s,K5s,76s,65s,T8s", "JJ-66,AJs-A9s,KQs-KTs,QJs,JTs,T9s,98s,AQo"),
        ("4bet pot", "QQ+,AKs,AKo,A5s,A4s,KQs", "KK-TT,AKs,AQs,AKo,KQs"),
        ("polar v condensed", "AA,KK,AKs,54s,43s,86s,J7s,Q6s,T2s", "JJ-88,AJs,ATs,KJs,QJs"),
        ("condensed v polar", "JJ-77,AJs,ATs,KJs,QTs", "AA,KK,QQ,AKs,A3s,A2s,64s,53s,97s,J5s"),
    ];
    let (style, oop, ip) = styles[r.below(8)];
    let spr = [0.5, 1.0, 2.0, 4.0, 8.0, 15.0][r.below(6)];
    let wide = style.contains("wide");
    // Bets, raises, cap, OOP's donk bets. Wide or deep flops take the small menus: a spot stays in a minute or two.
    let menus: [Menu; 5] = [
        ("75", &[75.0], &[], 2, None),
        ("33 75", &[33.0, 75.0], &[], 2, None),
        ("50, donk 33", &[50.0], &[], 2, Some(33.0)),
        ("50, raise 60", &[50.0], &[60.0], 3, None),
        ("33 75 150, raise 60", &[33.0, 75.0, 150.0], &[60.0], 2, None),
    ];
    let menu = &menus[if turn { r.below(5) } else if wide || spr > 4.0 { [0, 0, 2][r.below(3)] } else { r.below(5) }];
    let mut cfg = config(&board, 1000.0, 1000.0 * spr, menu.1, menu.2, menu.3);
    for street in &mut cfg.sizes[0] {
        street.donk = Some(menu.4.into_iter().collect());
    }
    let twist = ["", "", "", "", "", "rake", "icm", "bounty", "nodelock", "bunching", "16bit", "nodelock"][r.below(12)];
    let mut g = build(&cfg, [oop, ip], true, twist == "16bit");
    let mut scale = 1000.0;
    let s = 1000.0 * spr;
    match twist {
        "rake" => (g.rake_fraction, g.rake_cap) = (0.05, 60.0),
        "icm" => {
            let (others, prizes) = ([0.7 * s + 300.0, 2.0 * s + 900.0], [50.0, 30.0, 20.0]);
            let start = [s, 1.4 * s + 200.0];
            g.set_icm(start, &others, &prizes).unwrap();
            let worth = |x: f64| theta_postflop::payoff::icm_equity(&[x, start[1], others[0], others[1]], &prizes)[0];
            scale = worth(s + 1000.0) - worth(s);
        }
        // A bounty worth a third of a stack for the player who takes the other's last chip.
        "bounty" => g.set_utility([s; 2], move |p, end| end[p] + if end[1 - p] < 1e-6 { s / 3.0 } else { 0.0 }).unwrap(),
        "nodelock" => {
            // Half of OOP's hands check for good, or all of them.
            let n = g.t.hands[0].len();
            let (_, st) = g.strategy_at("r:0").unwrap();
            let row: Vec<f32> = (0..st.len()).map(|i| if i < n { 1.0 } else { 0.0 }).collect();
            let all = r.unit() < 0.5;
            let mask: Vec<bool> = (0..n).map(|h| all || h % 2 == 0).collect();
            g.lock_strategy("r:0", &row, Some(&mask)).unwrap();
        }
        "bunching" => {
            let (folded, _) = default_folded("8max", &["BTN", "BB"], 20.0).unwrap();
            let folded: Vec<Range> = folded.into_iter().map(|(_, r)| r).collect();
            g.set_bunching(&Bunching::build(&folded, &cfg.board[..3], BunchingMethod::Separable, Counting::Sampled(200_000)).unwrap()).unwrap();
        }
        _ => {}
    }
    (format!("{seed}:{board}\t{texture}\t{style}\t{spr}\t{}\t{}", menu.0, if twist.is_empty() { "plain" } else { twist }), g, scale)
}

fn wide(turn: bool, from: u64, to: u64) {
    println!("spot\ttexture\tranges\tspr\tmenu\ttwist\tweight\t{}\tsecs_per_it", TARGETS[..6].iter().map(|t| format!("it_{t}")).collect::<Vec<_>>().join("\t"));
    // `THETA_AB_SKIP=S`: spots over S seconds an iteration are named on stderr and left out (their size, not the weight, decides).
    let skip: f64 = std::env::var("THETA_AB_SKIP").map_or(f64::MAX, |v| v.parse().unwrap());
    'spots: for seed in from..to {
        for v in VARIANTS {
            let (text, mut g, scale) = drawn(turn, seed);
            g.set_kernel_options(opts(v));
            let (mut hit, mut done, mut secs) = ([0u32; 6], 0, 0.0);
            // To 0.05 %, and 0.02 % where an iteration takes under 2 ms; 0: not reached.
            while hit[4] == 0 && done < 1500 || hit[5] == 0 && done < 1500 && secs < 0.002 * done as f64 {
                let n = gap(done);
                let t = Instant::now();
                (0..n).for_each(|_| g.iterate());
                secs += t.elapsed().as_secs_f64();
                done += n;
                if done == n && secs > skip * n as f64 && v == CfrVariant::Dcfr {
                    eprintln!("left out, {:.2} s an iteration: {text}", secs / n as f64);
                    continue 'spots;
                }
                let e = pct(&g, scale);
                for (h, t) in hit.iter_mut().zip(TARGETS) {
                    if *h == 0 && e <= t {
                        *h = done;
                    }
                }
            }
            println!("{text}\t{}\t{}\t{:.6}", v.name(), hit.map(|h| h.to_string()).join("\t"), secs / done as f64);
        }
    }
}

/// The reviewer's own turns, drawn another way than [`drawn`]: any four cards, each player a slice of the hands ranked by
/// preflop strength (from a random top to a random bottom) plus random low suited combos, continuous stacks, random sizes,
/// raises and rake, and on some a nodelock at random frequencies or 16-bit storage.
fn review(seed: u64) -> (String, Game) {
    let mut r = Rng(seed.wrapping_mul(0x8CB9_2BA7_2F3D_8DD7) ^ 0x5851_F42D_4C95_7F2D);
    let mut deck: Vec<u8> = (0..52).collect();
    let board: Vec<u8> = (0..4).map(|_| deck.swap_remove(r.below(deck.len()))).collect();
    let text: String = board.iter().map(|&c| theta_postflop::cards::card_str(c)).collect();
    // Hands of two cards by rank value, a pair bonus and suitedness: a rough preflop order, enough to draw ranges from.
    let score = |c: usize| {
        let (a, b) = theta_postflop::cards::combo_cards(c);
        let (hi, lo) = ((a / 4).max(b / 4) as f64, (a / 4).min(b / 4) as f64);
        if hi == lo { 14.0 + 1.6 * hi } else { hi + 0.75 * lo + if a % 4 == b % 4 { 2.5 } else { 0.0 } - 0.35 * (hi - lo).min(5.0) }
    };
    let mut order: Vec<usize> = (0..1326).collect();
    order.sort_by(|&x, &y| score(y).total_cmp(&score(x)));
    let mut range = || {
        let (top, width) = (if r.unit() < 0.5 { 0.0 } else { 0.12 * r.unit() }, 0.05 + 0.35 * r.unit());
        let bluffs = 0.15 * r.unit();
        let mut x = Range(vec![0.0; 1326]);
        for (i, &c) in order.iter().enumerate() {
            let at = i as f64 / 1326.0;
            let (a, b) = theta_postflop::cards::combo_cards(c);
            if (top..top + width).contains(&at) {
                x.0[c] = if r.unit() < 0.8 { 1.0 } else { (0.1 + 0.9 * r.unit()) as f32 };
            } else if at > top + width && a % 4 == b % 4 && r.unit() < bluffs {
                x.0[c] = (0.25 + 0.75 * r.unit()) as f32;
            }
        }
        (format!("{:.0}-{:.0}%+{:.0}", 100.0 * top, 100.0 * (top + width), 100.0 * bluffs), x)
    };
    let ((ta, a), (tb, b)) = (range(), range());
    let spr = 0.3 * 40f64.powf(r.unit());
    let mut bets: Vec<f64> = (0..1 + r.below(3)).map(|_| (20.0 + 150.0 * r.unit()).round()).collect();
    bets.sort_by(f64::total_cmp);
    let raises: Vec<f64> = if r.unit() < 0.5 { vec![(40.0 + 80.0 * r.unit()).round()] } else { vec![] };
    let cfg = TreeConfig { board, ..config("2c3c4c", 1000.0, (1000.0 * spr).round(), &bets, &raises, 1 + r.below(3) as u32) };
    let sixteen = r.unit() < 0.2;
    let mut g = Game::with_options(cfg, [&a, &b], BuildOptions { compressed: sixteen, isomorphic: true }).unwrap();
    let rake = if r.unit() < 0.3 { 0.01 + 0.05 * r.unit() } else { 0.0 };
    (g.rake_fraction, g.rake_cap) = (rake, 100.0);
    // (Locks are refused on the 16-bit storage.)
    let lock = r.unit() < 0.15 && !sixteen;
    if lock {
        let (_, mut st) = g.strategy_at("r:0").unwrap();
        let n = g.t.hands[0].len();
        let k = st.len() / n;
        for h in 0..n {
            let w: Vec<f64> = (0..k).map(|_| r.unit()).collect();
            (0..k).for_each(|i| st[i * n + h] = (w[i] / w.iter().sum::<f64>()) as f32);
        }
        g.lock_strategy("r:0", &st, None).unwrap();
    }
    (format!("{seed}:{text}\t{ta} v {tb}\t{spr:.2}\t{bets:?}/{raises:?}\trake {:.1}% 16bit {sixteen} lock {lock}", 100.0 * rake), g)
}

/// How many regrets a tree holds.
fn entries(n: &Node, hands: [usize; 2]) -> usize {
    match n {
        Node::Action(a) => a.actions.len() * hands[a.player] + a.children.iter().map(|c| entries(c, hands)).sum::<usize>(),
        Node::Chance(c) => c.children().iter().map(|c| entries(c, hands)).sum(),
        _ => 0,
    }
}

/// t^2 against t^4 on [`review`]'s turns, each on its own clock (the order alternates): iterations and iterating seconds to
/// 1, 0.5, 0.3 and 0.1 % of the pot (0: not within 2,000). `THETA_AB_ENTRIES=N`: trees of more than N regrets
/// are named on stderr and left out (the size decides, not the machine's load).
fn review_run(from: u64, to: u64) {
    println!("spot\tranges\tspr\tmenu\ttwist\tweight\t{0}\t{1}", TARGETS[..4].iter().map(|t| format!("it_{t}")).collect::<Vec<_>>().join("\t"), TARGETS[..4].iter().map(|t| format!("s_{t}")).collect::<Vec<_>>().join("\t"));
    let most: usize = std::env::var("THETA_AB_ENTRIES").map_or(usize::MAX, |v| v.parse().unwrap());
    for seed in from..to {
        let (text, g) = review(seed);
        let size = entries(&g.root, [g.t.hands[0].len(), g.t.hands[1].len()]);
        if size > most {
            eprintln!("left out, {size} regrets: {text}");
            continue;
        }
        let mut order = [CfrVariant::Dcfr, CfrVariant::DcfrG4];
        if seed % 2 == 1 {
            order.reverse();
        }
        for v in order {
            let (text, mut g) = review(seed);
            g.set_kernel_options(opts(v));
            let (mut hit, mut at, mut done, mut secs) = ([0u32; 4], [0.0; 4], 0, 0.0);
            while hit[3] == 0 && done < 2000 {
                let n = gap(done);
                let t = Instant::now();
                (0..n).for_each(|_| g.iterate());
                secs += t.elapsed().as_secs_f64();
                done += n;
                let e = pct(&g, 1000.0);
                for i in 0..4 {
                    if hit[i] == 0 && e <= TARGETS[i] {
                        (hit[i], at[i]) = (done, secs);
                    }
                }
            }
            println!("{text}\t{}\t{}\t{}", v.name(), hit.map(|h| h.to_string()).join("\t"), at.map(|h| format!("{h:.5}")).join("\t"));
        }
    }
}

fn three(filter: &str) {
    for class in ["river", "river_growing", "river_big", "turn_mid", "flop"].into_iter().filter(|c| c.contains(filter)) {
        for a in [Algorithm::Dcfr, Algorithm::DcfrG3, Algorithm::DcfrG4] {
            let mut g = gpu3_common::game(class);
            g.algorithm = a;
            let pot = if class.starts_with("river") { 9.0 } else if class.starts_with("turn") { 12.0 } else { 10.0 };
            let mut hit = [0u32; TARGETS.len()];
            let max = if class == "flop" { 600 } else { 3000 };
            let mut last = f64::MAX;
            while hit[TARGETS.len() - 1] == 0 && g.iterations < max {
                (0..gap(g.iterations)).for_each(|_| g.iterate());
                last = 100.0 * g.exploitability().1.into_iter().fold(0.0, f64::max) / pot;
                for (h, t) in hit.iter_mut().zip(TARGETS) {
                    if *h == 0 && last <= t {
                        *h = g.iterations;
                    }
                }
            }
            println!("{class}\t{}\t{}\t{last:.5} at {}", format!("{a:?}").to_lowercase(), hit.map(|h| h.to_string()).join("\t"), g.iterations);
        }
    }
}

/// The spots of `time`: BTN vs BB, pot 1,000.
fn timed(name: &str) -> TreeConfig {
    match name.split_once(':') {
        Some(("flop", b)) => config(b, 1000.0, 3500.0, &[75.0], &[], 2),
        Some(("short", b)) => config(b, 1000.0, 1000.0, &[75.0], &[], 2),
        Some(("turn" | "river", b)) => config(b, 1000.0, 2000.0, &[33.0, 75.0], &[], 2),
        Some(("menu", b)) => config(b, 1000.0, 2000.0, &[20.0, 50.0, 80.0, 125.0], &[50.0, 100.0], 3),
        // Several sizes and a raise on every street of a flop.
        Some(("wide", b)) => config(b, 1000.0, 1500.0, &[33.0, 75.0, 125.0], &[60.0], 2),
        _ => panic!("spot KIND:BOARD, not {name}"),
    }
}

fn time(spots: &str, repeats: usize, target: f64) {
    let general = Some(Pruning { warmup: u32::MAX, ..Default::default() });
    let configs: [(&str, KernelOptions); 5] = [
        ("dcfr", opts(CfrVariant::Dcfr)),
        ("dcfr-g3", opts(CfrVariant::DcfrG3)),
        ("dcfr-g4", opts(CfrVariant::DcfrG4)),
        ("dcfr-general", KernelOptions { prune: general, ..opts(CfrVariant::Dcfr) }),
        ("dcfr-g4-general", KernelOptions { prune: general, ..opts(CfrVariant::DcfrG4) }),
    ];
    for spot in spots.split(',') {
        let cfg = timed(spot);
        for sixteen in [false, true] {
            let run = |o: KernelOptions| {
                let mut g = build(&cfg, [BB_DEF, BTN_OPEN], true, sixteen);
                let mut k = Kernel::new(o);
                let (mut secs, mut checks) = (0.0, 0.0);
                loop {
                    let t = Instant::now();
                    (0..5).for_each(|_| g.iterate_with(&mut k));
                    secs += t.elapsed().as_secs_f64();
                    let t = Instant::now();
                    let e = pct(&g, 1000.0);
                    checks += t.elapsed().as_secs_f64();
                    if e <= target || g.iteration >= 2000 {
                        return (g.iteration, secs, checks);
                    }
                }
            };
            // Page cache, pool, allocator.
            run(configs[0].1);
            for rep in 0..repeats {
                for i in 0..configs.len() {
                    // Rotated, and every other repeat backwards.
                    let at = if rep % 2 == 0 { (rep + i) % configs.len() } else { (rep + configs.len() - i) % configs.len() };
                    let (it, s, c) = run(configs[at].1);
                    println!("{spot}\t{}\t{}\t{rep}\t{i}\t{target}\t{it}\t{s:.5}\t{c:.5}", if sixteen { "16-bit" } else { "f32" }, configs[at].0);
                }
            }
        }
    }
}

/// The default turn on the GPU against the CPU (module docs).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
fn gpu(last: u32) {
    use theta_postflop::gpu_kernel::GpuRun;
    if let Some(why) = GpuRun::unavailable_reason() {
        panic!("no GPU: {why}");
    }
    println!("spot\tstorage\tdevice\tweight\tit_0.3\tit_0.1\ts_0.3\ts_0.1\ts_per_iteration\tpct_at_{last}\tev_oop");
    for name in ["turn:Kh7d2c5s", "turn:QsJs7d8c", "turn:9s7s4s2s", "turn:KhKd7c7s", "menu:Kh7d2c5s"] {
        for sixteen in [false, true] {
            for (device, v) in [("cpu", CfrVariant::Dcfr), ("cpu", CfrVariant::DcfrG4), ("gpu", CfrVariant::Dcfr), ("gpu", CfrVariant::DcfrG4)] {
                let mut g = build(&timed(name), [BB_DEF, BTN_OPEN], !sixteen, sixteen);
                g.set_kernel_options(opts(v));
                g.settle();
                let mut run = (device == "gpu").then(|| GpuRun::start(&mut g).unwrap());
                let (mut hit, mut at, mut done, mut secs) = ([0u32; 2], [0.0; 2], 0, 0.0);
                while done < last {
                    // Checks 5 apart to 300, then every 100.
                    let n = if done < 300 { 5 } else { 100.min(last - done) };
                    let t = Instant::now();
                    match run.as_mut() {
                        Some(r) => {
                            r.iterate(n).unwrap();
                            r.sync_strategy_sums(&mut g).unwrap();
                        }
                        None => (0..n).for_each(|_| g.iterate()),
                    }
                    secs += t.elapsed().as_secs_f64();
                    done += n;
                    let e = pct(&g, 1000.0);
                    assert!(e.is_finite());
                    for (i, target) in [0.3, 0.1].into_iter().enumerate() {
                        if hit[i] == 0 && e <= target {
                            (hit[i], at[i]) = (done, secs);
                        }
                    }
                }
                if let Some(r) = run {
                    r.finish(&mut g).unwrap();
                }
                assert_eq!((g.iteration, Some(g.averaging())), (last, v.averaging()));
                println!("{name}\t{}\t{device}\t{}\t{}\t{}\t{:.4}\t{:.4}\t{:.6}\t{:.6}\t{:.4}", if sixteen { "16bit" } else { "f32" }, v.name(), hit[0], hit[1], at[0], at[1], secs / done as f64, pct(&g, 1000.0), g.ev_fast()[0]);
            }
        }
    }
}

/// Name, board, ranges, pots behind (`flop-default`): dry, two-tone, connected, paired, monotone and low flops.
const FLOP_DEFAULT: [(&str, &str, [&str; 2], f64); 8] = [
    ("dry", "Ks7d2c", [BB_DEF, BTN_OPEN], 1.0),
    ("two-tone", "QsJs7d", [BB_DEF, BTN_OPEN], 3.0),
    ("connected", "9s8d7h", [BB_DEF, BTN_OPEN], 6.0),
    ("paired", "KhKd7c", [BB_DEF, BTN_OPEN], 4.0),
    ("monotone", "9s7s4s", [BB_DEF, BTN_OPEN], 2.0),
    ("3bet pot", "AcTd6h", ["TT+,AQs+,AKo,A5s-A2s,K9s,K5s,76s,65s,T8s", "JJ-66,AJs-A9s,KQs-KTs,QJs,JTs,T9s,98s,AQo"], 1.5),
    ("low paired", "5c5d3h", [BB_DEF, BTN_OPEN], 10.0),
    ("dry, shallow", "Ks7d2c", [BB_DEF, BTN_OPEN], 0.5),
];

/// The flop default timed on one device (module docs).
fn flop_default(device: &str, target: f64) {
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    use theta_postflop::gpu_kernel::GpuRun;
    println!("spot\tpots_behind\tkernel\tweight\trepeat\titerations\tseconds\tpct\tdefault");
    for (name, board, ranges, behind) in FLOP_DEFAULT {
        let cfg = config(board, 1000.0, 1000.0 * behind, &[66.0], &[], 2);
        // One untimed run, then both weights in one order and in the other.
        for (repeat, v) in [CfrVariant::Dcfr, CfrVariant::Dcfr, CfrVariant::DcfrG4, CfrVariant::DcfrG4, CfrVariant::Dcfr].into_iter().enumerate() {
            let mut g = build(&cfg, ranges, true, false);
            g.set_kernel_options(opts(v));
            g.settle();
            let mut kernel = "cpu".to_string();
            #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
            let mut run = match (device == "gpu").then(|| GpuRun::start(&mut g)).transpose() {
                Ok(run) => run,
                Err(why) => {
                    println!("{name}\t{behind}\trefused: {why}");
                    break;
                }
            };
            #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
            if let Some(r) = &run {
                kernel = r.kernel().name().into();
            }
            #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
            assert_eq!(device, "cpu", "this build has no GPU kernel (--features gpu-cubecl-cuda, gpu-cubecl or gpu)");
            let (mut done, mut secs, mut e) = (0, 0.0, f64::INFINITY);
            let most = if repeat == 0 { 10 } else { 3000 };
            while done < most && e > target {
                let t = Instant::now();
                #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
                match run.as_mut() {
                    Some(r) => {
                        r.iterate(5).unwrap();
                        r.sync_strategy_sums(&mut g).unwrap();
                    }
                    None => (0..5).for_each(|_| g.iterate()),
                }
                #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
                (0..5).for_each(|_| g.iterate());
                secs += t.elapsed().as_secs_f64();
                done += 5;
                e = pct(&g, 1000.0);
            }
            #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
            if let Some(r) = run.take() {
                r.finish(&mut g).unwrap();
            }
            assert_eq!(Some(g.averaging()), v.averaging());
            if repeat > 0 {
                let reached = if e <= target { done.to_string() } else { format!(">{done}") };
                println!("{name}\t{behind}\t{kernel}\t{}\t{}\t{reached}\t{secs:.3}\t{e:.4}\t{}", v.name(), repeat.div_ceil(2), CfrVariant::automatic(3, 1000.0, 1000.0 * behind).name());
            }
            kernel.clear();
        }
    }
}

#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
fn gpu(_: u32) {
    panic!("this build has no GPU kernel (--features gpu-cubecl-cuda, gpu-cubecl or gpu)");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let header = |first: &str| println!("{first}\tweight\t{}", TARGETS.map(|t| format!("it_{t}")).join("\t"));
    match arg(0) {
        Some("cases") => {
            println!("case\tweight\ttarget\titerations\texploitability\tvalue_vs_t2\tvalue_vs_t4\thand_ev_vs_t2\thand_ev_vs_t4\tstrategy_vs_t2\tstrategy_vs_t4");
            cases().iter().filter(|c| c.name.contains(arg(1).unwrap_or(""))).for_each(run_case);
        }
        Some("fuzz") => {
            header("spot");
            fuzz(arg(1).unwrap().parse().unwrap(), arg(2).unwrap().parse().unwrap(), random);
        }
        Some("polar") => {
            header("spot");
            fuzz(arg(1).unwrap().parse().unwrap(), arg(2).unwrap().parse().unwrap(), polar);
        }
        Some("flops") => {
            header("spot");
            fuzz(arg(1).unwrap().parse().unwrap(), arg(2).unwrap().parse().unwrap(), flop);
        }
        Some("gpu") => gpu(arg(1).map_or(3000, |n| n.parse().unwrap())),
        Some("flop-default") => flop_default(arg(1).expect("gpu or cpu"), arg(2).map_or(0.3, |x| x.parse().unwrap())),
        Some("review") => review_run(arg(1).unwrap().parse().unwrap(), arg(2).unwrap().parse().unwrap()),
        Some("wide") => wide(arg(1) == Some("turn"), arg(2).unwrap().parse().unwrap(), arg(3).unwrap().parse().unwrap()),
        Some("starts") => starts(),
        Some("three") => {
            header("class");
            three(arg(1).unwrap_or(""));
        }
        Some("time") => {
            println!("spot\tstorage\tweight\trepeat\tplace\ttarget\titerations\tseconds\tcheck_seconds");
            time(arg(1).unwrap(), arg(2).unwrap().parse().unwrap(), arg(3).unwrap().parse().unwrap());
        }
        _ => panic!("cases | fuzz | polar | flops | wide | review | starts | three | gpu | flop-default | time (see the file's header)"),
    }
}
