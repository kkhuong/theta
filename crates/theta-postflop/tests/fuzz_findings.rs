//! The engine bugs the randomised search found (results/reference_fuzz_2026-12-23), each on its smallest failing spot.
//! Every test here failed before its fix. No ante: the pot is dead money at the root; chip EV.

use theta_runtime::error::Error;
use theta_runtime::fault::Code;
use std::io::Cursor;
use std::sync::Arc;
use theta_postflop::cards::{combo_index, parse_board};
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::multiway;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_compact_with, CompactLevers, StreetCaps, TreeConfig};
use theta_postflop::Game;

/// Single combos, e.g. `AhKh,7c7d`.
fn combos(text: &str) -> Range {
    let mut r = Range(vec![0.0; 1326]);
    for h in text.split(',') {
        let c = parse_board(h).unwrap();
        r.0[combo_index(c[0], c[1])] = 1.0;
    }
    r
}

fn config(board: &str, pot: f64, stack: f64, cap: u32) -> TreeConfig {
    TreeConfig { board: parse_board(board).unwrap(), pot, eff_stack: stack, cap, ..Default::default() }
}

/// Seed 137: both players can only hold Jd4c, so no hand is ever dealt and every EV is 0 / 0. The game was built and
/// solved to NaN; the multiway engine refuses the same ranges. (`Game::new` still builds it: theta-pio needs that.)
#[test]
fn ranges_that_share_every_card_are_refused() {
    let (a, b) = (combos("Jd4c"), combos("Jd4c,Jd9h"));
    let e = Game::with_options(config("Ts4d5h7cJs", 100.0, 50.0, 1), [&a, &b], BuildOptions::default()).err().expect("refused");
    assert!(e.to_string().contains("no deal"), "{e}");
    // One pair of hands that can be dealt together is enough.
    let c = combos("Jd4c,Qh9h");
    let g = Game::with_options(config("Ts4d5h7cJs", 100.0, 50.0, 1), [&a, &c], BuildOptions::default()).unwrap();
    assert!(g.ev().iter().all(|x| x.is_finite()));
}

/// A range without hands and one whose hands the board takes are two things, for the builder and for the estimate.
#[test]
fn a_range_with_no_hand_on_the_board_says_which_it_is() {
    let (good, none, taken) = (combos("QhQd"), Range(vec![0.0; 1326]), combos("Ts9s"));
    let cfg = config("Ts4d5h7cJs", 100.0, 50.0, 1);
    for (range, code) in [(&none, Code::RangeEmpty), (&taken, Code::RangeOffBoard)] {
        let built = Game::new(cfg.clone(), [&good, range]).err().unwrap();
        let estimated = theta_postflop::estimate::estimate_with(&cfg, [&good, range], 1, 1.0, true).err().unwrap();
        assert!(built.is(code) && built == estimated && built.to_string().starts_with("IP's range"), "{built:?}");
    }
}

/// Seed 96: with hundredths of a chip a cap of 5 on top of a bet of 9.29 is 14.29, and the smallest full raise
/// 9.29 + (9.29 - 4.29) = 14.290000000000001: the only legal raise was dropped.
#[test]
fn a_capped_raise_in_fractional_chips_is_offered() {
    let mut cfg = config("QcQdQhQsJs", 6.5, 20.25, 3);
    cfg.chip_unit = 0.01;
    cfg.caps = StreetCaps { max_bet: Some(5.0), min_bet: Some(1.0), ..Default::default() };
    cfg.sizes[1][2].bet = vec![66.0];
    cfg.sizes[0][2].raise = vec![60.0];
    cfg.sizes[1][2].raise = vec![5.0];
    let (a, b) = (combos("Jh9h"), combos("Th3c"));
    let g = Game::new(cfg, [&a, &b]).unwrap();
    assert_eq!(g.children_at("r:0:c:b4.29").unwrap(), ["f", "c", "b9.29"]);
    assert_eq!(g.children_at("r:0:c:b4.29:b9.29").unwrap(), ["f", "c", "b14.29"]);
}

fn river(compressed: bool) -> Game {
    let mut cfg = config("Kh7d2c4s9h", 100.0, 150.0, 2);
    for p in 0..2 {
        cfg.sizes[p][2].bet = vec![75.0];
        cfg.sizes[p][2].raise = vec![100.0];
    }
    let a = Range::parse("AA,KQs,QJs,JTs,87s,A5s").unwrap();
    let b = Range::parse("KK,QQ,AKs,T9s,66").unwrap();
    Game::with_options(cfg, [&a, &b], BuildOptions { compressed, isomorphic: true }).unwrap()
}

/// Seed 13: a last-iterate solve (`last_iterate`, or IREG-PRM+, which has nothing else) on 16-bit rows kept the sums it no
/// longer updated, all 0, and every reader showed the uniform strategy.
#[test]
fn the_last_iterate_is_the_answer_on_16_bit_rows() {
    for (variant, last_iterate) in [(CfrVariant::DcfrPlus, true), (CfrVariant::IregPrmPlus, false)] {
        let mut g = river(true);
        g.set_kernel_options(KernelOptions { variant, prune: None, last_iterate });
        for _ in 0..600 {
            g.iterate();
        }
        let x = g.exploitability_fast().0;
        assert!(x < 0.5, "{}: exploitability {x} chips of a 100-chip pot", variant.name());
        // Saved and reloaded: the same answer, and solving on the same bits.
        let mut file = Cursor::new(vec![]);
        theta_postflop::save::save(&g, "{}", &mut file, Default::default()).unwrap();
        let mut b = river(true);
        b.set_kernel_options(KernelOptions { variant, prune: None, last_iterate });
        file.set_position(0);
        theta_postflop::save::install(&mut b, &mut file).unwrap();
        assert_eq!(g.strategy_at("r:0").unwrap(), b.strategy_at("r:0").unwrap(), "{}", variant.name());
        g.iterate();
        b.iterate();
        assert_eq!(g.strategy_at("r:0").unwrap(), b.strategy_at("r:0").unwrap(), "{}", variant.name());
    }
}

/// The predictive variants' state between iterations is in an exact save (2-way): a loaded solve goes on with the
/// same bits. Before, its next iteration predicted nothing.
#[test]
fn a_saved_predictive_solve_goes_on_as_if_never_saved() {
    for variant in theta_postflop::support::variants(theta_postflop::support::Solver::Cpu) {
        let mut g = river(false);
        let o = KernelOptions { variant, prune: None, last_iterate: false };
        g.set_kernel_options(o);
        for _ in 0..7 {
            g.iterate();
        }
        let mut file = Cursor::new(vec![]);
        theta_postflop::save::save(&g, "{}", &mut file, Default::default()).unwrap();
        let mut b = river(false);
        b.set_kernel_options(o);
        file.set_position(0);
        theta_postflop::save::install(&mut b, &mut file).unwrap();
        for _ in 0..3 {
            g.iterate();
            b.iterate();
        }
        for path in ["r:0", "r:0:c", "r:0:c:b75"] {
            assert_eq!(g.strategy_at(path).unwrap(), b.strategy_at(path).unwrap(), "{} {path}", variant.name());
        }
    }
}

/// Seed 59: a compact tree whose shared rivers were built for good (a river node was read or nodelocked) told whether its rows
/// leave out blocked hands by its first river card alone. When that card blocks nobody, the full tree was built with rows of
/// another width and `expand_isomorphic` panicked.
#[test]
fn a_compact_tree_with_built_rivers_expands() {
    let (a, b) = (combos("6s5s"), combos("As7s"));
    let mut g = build_compact_with(CompactLevers::ON, || {
        Game::with_options(config("JhJsJcJd", 4.0, 13.0, 1), [&a, &b], BuildOptions { compressed: false, isomorphic: true })
    })
    .unwrap();
    g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
    g.iterate();
    assert!(g.is_isomorphic());
    let levers = g.compact_levers();
    assert!(levers.trim);
    let before = g.exploitability_fast();
    g.unshare_rivers();
    assert!(g.compact_levers().trim, "the 5s, 6s, 7s and As rivers block hands");
    g.expand_isomorphic();
    assert_eq!(g.exploitability_fast(), before);
}

struct Chips;
impl multiway::payoff::EndValue for Chips {
    fn value(&self, end: &multiway::payoff::HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn three(compress: bool) -> multiway::solver::Game {
    use multiway::tree::{Caps, TreeConfig, UNIT};
    use theta_postflop::tree::StreetSizes;
    let menu = StreetSizes { bet: vec![75.0], raise: vec![100.0], allin: false, ..Default::default() };
    let cfg = TreeConfig {
        board: parse_board("Ks7d2c9h4s").unwrap(),
        pot: 30 * UNIT,
        stacks: vec![60 * UNIT; 3],
        menus: vec![[menu.clone(), menu.clone(), menu]; 3],
        cap: 2,
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: Caps::default(),
        round_to: UNIT,
        chip: UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [false; 6],
    };
    let ranges: Vec<Vec<f32>> = ["KQs,77,QJs,A5s", "AK,98s,88,Q9s", "K8s,A9s,22,J9s"].iter().map(|t| Range::parse(t).unwrap().0).collect();
    let payoff = multiway::payoff::PayoffModel {
        value: Arc::new(Chips),
        seat: vec![0, 1, 2],
        behind: cfg.stacks.clone(),
        pot: cfg.pot,
        before: Default::default(),
        rake: None,
        baseline: vec![60.0 * UNIT as f64; 3],
    };
    multiway::solver::Game::new_with(cfg, &ranges, &payoff, multiway::showdown::Kind::Fast, 1 << 30, Some(compress)).unwrap()
}

/// Seed 429 (multiway): APCFR+ and APDCFR+ take their prediction's step from sums kept per hand, which were not in the save.
#[test]
fn a_saved_3way_predictive_solve_goes_on_as_if_never_saved() {
    use theta_postflop::method::CfrVariant;
    for variant in theta_postflop::support::variants(theta_postflop::support::Solver::ManyCpu).filter(|&v| v != CfrVariant::Mccfr) {
        for compress in [false, true] {
            let (mut g, mut b) = (three(compress), three(compress));
            g.algorithm = variant;
            b.algorithm = g.algorithm;
            for _ in 0..7 {
                g.iterate();
            }
            let mut file = Cursor::new(vec![]);
            multiway::save::save(&g, &serde_json::json!({}), &mut file, Default::default()).unwrap();
            file.set_position(0);
            multiway::save::install(&mut b, &mut file).unwrap();
            for _ in 0..3 {
                g.iterate();
                b.iterate();
            }
            assert_eq!(g.exploitability(), b.exploitability(), "{variant:?}, 16-bit {compress}");
        }
    }
}

/// Seed 37 (multiway): MCCFR reads the f32 rows; on 16-bit storage or without sums it panicked (theta-api refuses both
/// before it gets there). Now an error, as its other refusals.
#[test]
fn mccfr_refuses_storage_it_cannot_sample() {
    let mut g = three(true);
    g.algorithm = theta_postflop::method::CfrVariant::Mccfr;
    assert!(g.mccfr(1, &mut 1).unwrap_err().to_string().contains("f32"));
    let mut g = three(false);
    g.set_last_iterate();
    assert!(g.mccfr(1, &mut 1).unwrap_err().to_string().contains("sums"));
}

/// Seed 51902: `iro-prm+`'s walk skipped the subtrees the opponent had stopped entering, so our strategy sums there stood
/// still, the opponent's best response went there, and the solve stayed at 3.6 % of the pot however long it ran (the
/// zero-reach bug of results/b200_stall_2026-12-23, in the one walk that fix had left out).
#[test]
fn iro_prm_plus_learns_below_lines_the_opponent_left() {
    let mut cfg = config("5c5d3h6s", 4400.0, 3000.0, 1);
    cfg.sizes[1][1].bet = vec![50.0];
    cfg.sizes[1][2].bet = vec![100.0];
    let mut g = Game::with_options(cfg, [&combos("Ad7s"), &combos("AhQs")], BuildOptions::default()).unwrap();
    g.set_kernel_options(KernelOptions { variant: CfrVariant::IroPrmPlus, ..Default::default() });
    for _ in 0..1000 {
        g.iterate();
    }
    let pct = 100.0 * g.exploitability_fast().0 / 4400.0;
    assert!(pct < 0.05, "{pct:.3} % of the pot after 1000 iterations");
}

/// Edge seed 7: two folded players who always hold two aces each leave no ace for the river. Those boards weigh 0; they
/// were divided by, and every EV of the game was NaN (marginal and separable weights, 2-way and 3-way).
#[test]
fn a_river_the_folded_hands_rule_out_weighs_nothing() {
    use theta_postflop::bunching::{Bunching, BunchingMethod, Counting};
    let aces = Range::parse("AA").unwrap();
    for method in [BunchingMethod::Marginal, BunchingMethod::Separable, BunchingMethod::Exact] {
        for counting in [Counting::Groups(2), Counting::Sampled(20_000)] {
            if method == BunchingMethod::Exact && counting != Counting::Groups(2) {
                continue;
            }
            let cfg = config("KcJd7s2h", 100.0, 100.0, 1);
            let b = Bunching::build(&[aces.clone(), aces.clone()], &cfg.board, method, counting).unwrap();
            let mut g = Game::new(cfg, [&combos("KsQs,Ts9s"), &combos("QdTd,7c7h")]).unwrap();
            g.set_bunching(&b).unwrap();
            for _ in 0..5 {
                g.iterate();
            }
            let ev = g.ev_fast();
            // The exact weights of the rivers add up to the turn's; the two approximations' only nearly.
            let bar = if method == BunchingMethod::Exact { 1e-2 } else { 0.5 };
            assert!((ev[0] + ev[1] - 100.0).abs() < bar, "{method:?} {counting:?}: {ev:?}");
        }
    }
}
