//! The answers of today, written down before the clean-up (results/cleanup_2026-12-25): one small spot through every solve
//! loop and accuracy check of this crate, in every storage and payoff. A step of the clean-up that says "to the bit" leaves
//! this table alone; one that changes last bits records it again in a commit of its own, with the reason.
//!
//! `tests/data/pinned_answers.tsv`: a case, then `name=value` columns.
//! - `iterations`, `checks`: where the loop stopped and how often it measured. Compared exactly.
//! - numbers (gains, EVs): compared to 9 significant digits, as the goldens of theta-api.
//! - `strategies`: a hash of the bits of every decision's average strategy; `values`: of every hand's EV. Compared on Linux
//!   x86-64, where the table was written (`PINS_BITS=1`: anywhere): no other system has been shown to give the same bits.
//!
//! Record again: `PINS_UPDATE=1 cargo test --profile fast-test -p theta-postflop --test pinned_answers`.
//!
//! What theta-api's goldens hold already (`postflop_solve_node`, `postflop_multiway`, ...) is not repeated: they go through the
//! app's loop, to 9 digits, and know no strategy bits. Suit twins, the reduced tree and "what it reports is what it gives up"
//! have their own tests (`suit_twins_2way`, `twins_tests`, `theta-api/tests/multiway_iso_true_gain`).

use std::sync::Arc;

use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::convergence::GuardConfig;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::multiway;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::payoff::icm_equity;
use theta_postflop::range::Range;
use theta_postflop::realize::{self, FlopBets, FlopIcm, FlopRake};
use theta_postflop::solver::{BuildOptions, Rule, Target};
use theta_postflop::tree::{build_compact, build_compact_with, build_without_sums, CompactLevers, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

#[path = "common/two_way.rs"]
mod two_way;
#[path = "common/pins.rs"]
mod pins;
use pins::{Hash, Row, Table};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/pinned_answers.tsv");

// ---------------------------------------------------------------- two players

const OOP: &str = "TT+,AQs+,AQo+,KQs,A5s";
const IP: &str = "99+,AJs+,KQs,AKo,87s";
/// Kings, sevens and a deuce on two suits that swap and two that do not: a reduced turn, with dead-card rivers.
const TURN: &str = "Ks7s2c4c";

/// The spot in `storage` paid by `extra`. Pot 1,000, 2,500 behind, one bet and one raise a street.
fn two(board: &str, storage: &str, extra: &str) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 1000.0, eff_stack: 2500.0, cap: 2, ..Default::default() };
    for sizes in cfg.sizes.iter_mut().flatten() {
        *sizes = StreetSizes { bet: vec![75.0], raise: vec![60.0], allin: true, ..Default::default() };
    }
    let r = [OOP, IP].map(|x| Range::parse(x).unwrap());
    let mk = || Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed: storage == "16bit", isomorphic: true }).unwrap();
    let mut g = match storage {
        "low_memory" => build_without_sums(mk),
        "compact" => build_compact(mk),
        "compact_avg" => build_compact_with(CompactLevers::OFF, mk),
        _ => mk(),
    };
    if storage == "compact_avg" {
        g.enable_compact_sums().unwrap();
    }
    let bunch = |g: &mut Game, m| {
        let folds: Vec<Range> = ["22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+", "22+,A8s+,KTs+,AJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
        let b = Bunching::new(&folds, &g.cfg.board, m).unwrap();
        g.set_bunching(&b).unwrap();
    };
    match extra {
        "chips" => {}
        "rake" => (g.rake_fraction, g.rake_cap) = (0.05, 100.0),
        "icm" => g.set_icm([3000.0, 2500.0], &[4000.0, 900.0], &[50.0, 30.0, 20.0]).unwrap(),
        "marginal" => bunch(&mut g, BunchingMethod::Marginal),
        "separable" => bunch(&mut g, BunchingMethod::Separable),
        "exact" => bunch(&mut g, BunchingMethod::Exact),
        // Out of position checks half of every hand: suit twins alike, so the tree stays reduced.
        "nodelock" => lock(&mut g),
        x => panic!("{x}"),
    }
    g
}

/// The first decision played with the same mix by every hand (its actions in turn 1, 2, 3, ... parts).
fn lock(g: &mut Game) {
    let (p, st) = g.strategy_at("r:0").unwrap();
    let n = g.t.hands[p].len();
    let row: Vec<f32> = (0..st.len()).map(|i| (1 + i / n) as f32).collect();
    g.lock_strategy("r:0", &row, None).unwrap();
}

fn options(storage: &str) -> KernelOptions {
    match storage {
        "f32" | "16bit" => KernelOptions::default(),
        s => KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: s != "compact_avg" },
    }
}

/// Every decision's average strategy, bit for bit, in the order of the tree as it is stored.
fn strategies(g: &Game) -> String {
    fn go(g: &Game, n: &Node, h: &mut Hash) {
        match n {
            Node::Action(a) => {
                h.strategy(&a.sums(), a.children.len(), g.t.hands[a.player].len());
                a.children.iter().for_each(|c| go(g, c, h));
            }
            // (`child`: shared river subtrees too.)
            Node::Chance(c) => (0..c.cards.len()).for_each(|i| c.child(i).with(|n| go(g, n, h))),
            _ => {}
        }
    }
    let mut h = Hash::default();
    go(g, &g.root, &mut h);
    h.text()
}

/// Every accuracy check this crate has for two players, on the same answer.
fn measures(row: &mut Row, g: &Game) {
    let (e, br) = g.exploitability_fast();
    row.num("fast", e).nums("fast_br", &br).nums("fast_ev", &g.ev_fast()).nums("gain", &g.exploitability_per_player());
    let now = g.gains(Rule::Average, true);
    assert_eq!(e.to_bits(), now.average.to_bits(), "with EVs or without");
    if g.payoff.is_some() {
        row.nums("gaps", &now.gain);
    }
    // The f64 walks (chips, f32 rows; elsewhere they answer by the fast one).
    row.num("f64", g.exploitability().0).nums("f64_ev", &g.ev());
    if !g.is_compressed() && !g.is_compact() {
        row.nums("line", &g.results_line());
    }
    let mut h = Hash::default();
    (0..2).for_each(|p| g.hand_evs_fast(p).iter().for_each(|x| h.add(x.to_bits())));
    row.text("values", h.text());
}

/// Every solve by both rules. The rows of the mean are those from before the setting (until 2026-12-28): it answers to the bit as then.
fn by_both<T: Copy>(x: T) -> [(T, Rule); 2] {
    [Rule::Average, Rule::Worst].map(|r| (x, r))
}

fn name(rule: Rule) -> &'static str {
    if rule == Rule::Average { "" } else { "/largest-gain" }
}

/// The solve loop on two players: stops at the target, or at the count with the spike guard for a last iterate. (The rows are named by
/// the engine's own loop of before 2026-12-28.)
#[test]
fn two_players_solve() {
    let mut t = Table::open(FILE, "2way/solve_with");
    for ((storage, extra), rule) in [
        ("f32", "chips"), ("16bit", "chips"), ("low_memory", "chips"), ("compact", "chips"), ("compact_avg", "chips"),
        ("f32", "rake"), ("f32", "icm"), ("f32", "marginal"), ("f32", "separable"), ("f32", "exact"), ("f32", "nodelock"),
        // Pairs that meet nowhere else in the table.
        ("16bit", "icm"), ("16bit", "marginal"), ("low_memory", "icm"), ("low_memory", "nodelock"), ("compact", "marginal"), ("compact_avg", "separable"),
    ].into_iter().flat_map(by_both) {
        let mut g = two(TURN, storage, extra);
        assert!(g.is_isomorphic(), "{storage} {extra}: a reduced tree");
        // (The loop reads a gain in payout units as if it were chips: under ICM the pot is worth about 4.4 of the 100 paid out,
        // so its 0.02 "%" is 0.2, 4.6 % of that.)
        let r = two_way::solve(&mut g, options(storage), Target { pct: if extra == "icm" { 0.02 } else { 1.0 }, rule }, 200).unwrap();
        let mut row = Row::new(&format!("2way/solve_with/{storage}/{extra}{}", name(rule)));
        row.count("iterations", r.iterations as u64).count("checks", r.guard.checks.len() as u64).num("pct", r.exploitability_pct);
        measures(&mut row, &g);
        row.text("strategies", strategies(&g));
        t.row(row);
    }
    t.done();
}

/// `Game::iterate`, a fixed count: the plain loop everything else is built on, with what only it runs ("trust the read") and
/// the averaging weights and variants a call can ask for. A river as well as the turn.
#[test]
fn two_players_iterate() {
    let mut t = Table::open(FILE, "2way/iterate");
    for (board, variant) in [("Ks7s2c4c9h", "dcfr"), (TURN, "dcfr"), (TURN, "dcfr-g3"), (TURN, "dcfr-g4"), (TURN, "dcfr+"), (TURN, "pcfr+")] {
        let mut g = two(board, "f32", "chips");
        g.set_cfr_variant(CfrVariant::parse(variant).unwrap());
        (0..30).for_each(|_| g.iterate());
        let mut row = Row::new(&format!("2way/iterate/{board}/{variant}"));
        measures(&mut row, &g);
        row.text("strategies", strategies(&g));
        t.row(row);
    }
    let mut g = two(TURN, "f32", "nodelock");
    g.set_trust(1, 0.6).unwrap();
    (0..30).for_each(|_| g.iterate());
    let r = g.trust_readout().unwrap();
    let mut row = Row::new("2way/iterate/trust");
    row.num("exploitability", r.exploitability).nums("ev", &[r.ev_vs_read, r.ev_vs_free, r.ev_vs_mix]).nums("gap", &[r.gap_hero, r.gap_read]);
    row.text("strategies", strategies(&g));
    t.row(row);
    t.done();
}

/// `realize`: one flop of the preflop engine's postflop values, 16 bits, its own loop and its own rule of when to stop (under
/// ICM the larger of the two players' shares; in chips the mean).
#[test]
fn realize_flops() {
    let mut t = Table::open(FILE, "realize");
    let bets = FlopBets { flop: vec![75.0], turn: vec![75.0], river: vec![], raise: vec![], donk: vec![], allin: false, cap: 1, min_bet: None };
    let (a, b) = (Range::parse("AA,KK,AKs,QJs").unwrap().0, Range::parse("QQ,AQs,KQs,JTs").unwrap().0);
    let (board, r) = ("Ks7s2c", [&a[..], &b[..]]);
    let icm = FlopIcm { behind: [25.0, 30.0], others: vec![40.0, 9.0], payouts: vec![50.0, 30.0, 20.0] };
    let rake = FlopRake { fraction: 0.05, cap: 1.0 };
    for ((what, x), rule) in [Rule::Average, Rule::Worst].into_iter().flat_map(|rule| { let to = Target { pct: 1.0, rule }; [
        ("chips", realize::solve_flop_evs(board, 10.0, 25.0, &bets, r, to, 200)),
        ("icm", realize::solve_flop_evs_icm(board, 10.0, 25.0, &bets, r, to, 200, &icm)),
        ("rake", realize::solve_flop_evs_raked(board, 10.0, 25.0, &bets, r, to, 200, rake)),
    ].map(|x| (x, rule)) }) {
        let x = x.unwrap();
        let mut h = Hash::default();
        x.hands.iter().flatten().for_each(|&(c, p, d)| [c as u64, p.to_bits(), d.to_bits()].into_iter().for_each(|v| h.add(v)));
        let mut row = Row::new(&format!("realize/2way/{what}{}", name(rule)));
        row.count("iterations", x.iterations as u64).num("exploitability", x.exploitability).text("values", h.text());
        t.row(row);
    }
    let c = Range::parse("99,A5s,T9s").unwrap().0;
    let bets = FlopBets { flop: vec![75.0], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: false, cap: 1, min_bet: None };
    let x = theta_postflop::realize3::solve_flop_evs3(board, 9.0, [20.0; 3], &bets, [&a, &b, &c], 2.0, 40, 10, 1 << 30, &|| {}).unwrap();
    let mut h = Hash::default();
    x.hands.iter().flatten().for_each(|&(c, p, d)| [c as u64, p.to_bits(), d.to_bits()].into_iter().for_each(|v| h.add(v)));
    let mut row = Row::new("realize/3way/chips");
    row.count("iterations", x.iterations as u64).count("checks", x.checks.len() as u64).num("exploitability", x.exploitability).text("values", h.text());
    t.row(row);
    t.done();
}

// ---------------------------------------------------------------- three players and more

/// Chips, or Malmuth-Harville over the hand's players and one more stack.
struct Pays {
    chip: i64,
    icm: bool,
}

impl EndValue for Pays {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, theta_runtime::error::Error> {
        let mut s: Vec<f64> = end.stacks.iter().map(|&s| s as f64 / self.chip as f64).collect();
        if self.icm {
            let n = s.len();
            s.push(45.0);
            s = icm_equity(&s, &[50.0, 30.0, 20.0]);
            s.truncate(n);
        }
        Ok(s)
    }
    fn chip_ev(&self) -> bool {
        !self.icm
    }
}

/// `n` players, pot 10, 20 to 35 behind, one bet and one raise a street. `iso`: suits reduced.
fn many(board: &str, n: usize, sixteen: bool, icm: bool, rake: bool, iso: bool) -> multiway::solver::Game {
    use multiway::tree::{TreeConfig, UNIT};
    use theta_postflop::tree::StreetSizes;
    let u = |x: f64| (x * UNIT as f64).round() as i64;
    let stacks: Vec<i64> = [20.0, 25.0, 30.0, 35.0][..n].iter().map(|&s| u(s)).collect();
    let menu = StreetSizes { bet: vec![75.0], raise: vec![], allin: false, ..Default::default() };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(), pot: u(10.0), stacks: stacks.clone(), menus: vec![[menu.clone(), menu.clone(), menu]; n], cap: 1,
        allin_threshold: 0.0, allin_commit: [0.0; 3], caps: Default::default(), round_to: UNIT, chip: UNIT, sit_out: vec![false; n], iso_swaps: [iso; 6],
    };
    let rake = rake.then(|| RakeRule { fraction: 0.05, cap: u(1.0) });
    let pay = PayoffModel::new(Arc::new(Pays { chip: UNIT, icm }), (0..n).collect(), stacks, u(10.0), Default::default(), rake, UNIT).unwrap();
    let r: Vec<Vec<f32>> = ["AA,KK,AKs,QJs", "QQ,AQs,KQs,JTs", "99,A5s,T9s,AJs", "88,ATs,98s"][..n].iter().map(|r| Range::parse(r).unwrap().0).collect();
    multiway::solver::Game::new_with(cfg, &r, &pay, Kind::Fast, 1 << 30, Some(sixteen)).unwrap()
}

fn plan(target: Option<f64>, iterations: u32, last_iterate: bool) -> multiway::run::Plan {
    multiway::run::Plan {
        iterations, every: 10, target_pct: target.unwrap_or(0.0), stop_at_target: target.is_some(), pot: 10.0, mccfr_samples: 50, unlock_at: vec![],
        guard: GuardConfig::for_last_iterate(last_iterate),
    }
}

fn many_strategies(g: &multiway::solver::Game) -> String {
    use multiway::tree::Node;
    fn go(g: &multiway::solver::Game, n: &Node, h: &mut Hash) {
        match n {
            Node::Action(a) => {
                a.average_strategy(g.ctx.hands[a.player].len()).iter().for_each(|x| h.add(x.to_bits() as u64));
                a.children.iter().for_each(|c| go(g, c, h));
            }
            Node::Chance(c) => c.children.iter().for_each(|c| go(g, c, h)),
            Node::Terminal(_) => {}
        }
    }
    let mut h = Hash::default();
    go(g, &g.root, &mut h);
    h.text()
}

fn many_row(name: &str, g: &multiway::solver::Game, out: &multiway::run::Outcome) -> Row {
    let mut row = Row::new(name);
    row.count("iterations", g.iterations as u64).count("checks", out.guard.checks.len() as u64).nums("gain", &out.gain).nums("ev", &out.ev);
    // The check in one walk and in two, and each player's EV on its own.
    let (ev, gain) = g.exploitability_two_walks();
    row.nums("two_walks_gain", &gain).nums("two_walks_ev", &ev);
    let mut h = Hash::default();
    (0..g.ctx.n).for_each(|p| g.hand_evs(p).iter().for_each(|x| h.add(x.to_bits())));
    row.text("values", h.text()).text("strategies", many_strategies(g));
    row
}

/// `multiway::run::run`, 3-way and 4-way.
#[test]
fn many_players_run() {
    let mut t = Table::open(FILE, "3+way");
    const RIVER: &str = "Ks7s2c4c9h";
    // (name, board, players, 16 bits, ICM, rake, last iterate, target %)
    for (name, board, n, sixteen, icm, rake, last, target) in [
        ("turn/f32/chips", TURN, 3, false, false, false, false, Some(1.0)),
        ("turn/16bit/chips", TURN, 3, true, false, false, false, Some(1.0)),
        ("turn/low_memory/chips", TURN, 3, false, false, false, true, Some(1.0)),
        ("turn/f32/icm", TURN, 3, false, true, false, false, None),
        ("turn/16bit/icm", TURN, 3, true, true, false, false, None),
        ("river/f32/rake", RIVER, 3, false, false, true, false, Some(0.5)),
        ("river/f32/chips-4way", RIVER, 4, false, false, false, false, Some(1.0)),
        ("river/16bit/icm-4way", RIVER, 4, true, true, false, false, None),
    ] {
        let mut g = many(board, n, sixteen, icm, rake, true);
        assert_eq!(g.is_reduced(), board == TURN, "{name}");
        if last {
            g.set_last_iterate();
        }
        // (Under ICM the pot is not in the payoff's unit: a fixed count.)
        let out = multiway::run::run(&mut g, &plan(target, if icm { 30 } else { 200 }, last), &mut |_| {}).unwrap();
        t.row(many_row(&format!("3+way/run/{name}"), &g, &out));
    }
    // A nodelock lifted at iteration 20, on the full tree as theta-api builds it; bunching; Monte Carlo.
    let mut g = many(TURN, 3, false, false, false, false);
    let na = match &g.root { multiway::tree::Node::Action(a) => a.actions.len(), _ => panic!("a decision") };
    g.lock("", 0, &(0..na).map(|i| vec![(1 + i) as f32; 1326]).collect::<Vec<_>>(), &[true; 1326]).unwrap();
    let out = multiway::run::run(&mut g, &multiway::run::Plan { unlock_at: vec![(20, String::new())], ..plan(None, 30, false) }, &mut |_| {}).unwrap();
    t.row(many_row("3+way/run/turn/f32/unlocked-at-20", &g, &out));
    let mut g = many(TURN, 3, false, false, false, true);
    let folds: Vec<Range> = ["22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
    let b = Bunching::new(&folds, &parse_board(TURN).unwrap(), BunchingMethod::Marginal).unwrap();
    g.set_bunching(1, &|dead| b.rho_mask(dead)).unwrap();
    let out = multiway::run::run(&mut g, &plan(None, 30, false), &mut |_| {}).unwrap();
    t.row(many_row("3+way/run/turn/f32/marginal", &g, &out));
    let mut g = many(RIVER, 3, false, false, false, false);
    g.algorithm = theta_postflop::method::CfrVariant::Mccfr;
    let out = multiway::run::run(&mut g, &plan(None, 40, false), &mut |_| {}).unwrap();
    t.row(many_row("3+way/run/river/f32/mccfr", &g, &out));
    t.done();
}
