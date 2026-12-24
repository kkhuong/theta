//! The compact storage's memory levers (`Game::compact_levers`) and what `expand_isomorphic` makes of them: the gain and EVs a
//! suit-reduced compact solve reports are those of the full tree, under tournament payoffs, with every set of levers.
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::KernelOptions;
use theta_postflop::range::Range;
use theta_postflop::solver::{BuildOptions, Game};
use theta_postflop::tree::{build_compact_with, build_without_sums, CompactLevers, TreeConfig};

const OOP: &str = "AA,AK,AQ,KQ,QJ,JT,99,T9s,65s,A5s,77";
const IP: &str = "KQ,QJ,JT,T9,77,AJ,AK,88,66,QT,A8s,54s,KJ";

fn plain(board: &str, stack: f64) -> Game {
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 10.0,
        eff_stack: stack,
        cap: 2,
        ..Default::default()
    };
    let flop = cfg.board.len() == 3;
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = if flop { vec![75.0] } else { vec![33.0, 100.0] };
            cfg.sizes[p][st].raise = if flop { vec![] } else { vec![100.0] };
            cfg.sizes[p][st].allin = !flop;
        }
    }
    let (o, i) = (Range::parse(OOP).unwrap(), Range::parse(IP).unwrap());
    Game::with_options(
        cfg,
        [&o, &i],
        BuildOptions {
            compressed: false,
            isomorphic: true,
        },
    )
    .unwrap()
}

/// `levers` None: low-memory f32.
fn tree(board: &str, stack: f64, levers: Option<CompactLevers>) -> Game {
    let build = || plain(board, stack);
    let mut g = match levers {
        Some(l) => build_compact_with(l, build),
        None => build_without_sums(build),
    };
    g.set_kernel_options(KernelOptions {
        last_iterate: true,
        ..Default::default()
    });
    g
}

/// (Before 2026-12-24 the `trim` lever alone on the 8s 6s 5s 2s turn copied rows of the wrong length: a panic in debug builds.)
#[test]
fn a_reduced_compact_solve_reports_its_true_gain() {
    let on = CompactLevers::ON;
    let spots = [
        ("Ks8s4s7s", 100.0, 0.5, CompactLevers::OFF, 60),
        ("Ks8s4d7d", 50.0, 1.2, on, 60),
        (
            "8s6s5s2s",
            12.0,
            3.0,
            CompactLevers {
                trim: true,
                share: false,
            },
            60,
        ),
        (
            "KsKh4d7c",
            25.0,
            1.2,
            CompactLevers {
                trim: false,
                share: true,
            },
            60,
        ),
        ("Qh9c5d2s", 25.0, 1.2, on, 60),
        ("As9s4s", 100.0, 1.2, on, 10),
        ("9s7s5d", 12.0, 1.2, CompactLevers::OFF, 10),
        ("8s8h3d", 50.0, 0.5, on, 10),
    ];
    for (board, stack, cover, levers, iters) in spots {
        for pays in [&[40.0, 25.0, 15.0, 10.0, 6.0, 4.0][..], &[100.0; 4]] {
            let mut g = tree(board, stack, Some(levers));
            let start = if cover >= 1.0 {
                [stack, cover * stack]
            } else {
                [stack / cover, stack]
            };
            g.set_icm(start, &[20.0, 45.0, 110.0, 35.0], pays).unwrap();
            (0..iters).for_each(|_| g.iterate());
            let worth = (0..2)
                .map(|p| g.payoff.as_ref().unwrap().swing(p))
                .fold(0.0, f64::max);
            let read = |g: &Game| (g.exploitability_per_player(), g.ev_fast());
            let said = read(&g);
            g.expand_isomorphic();
            let truly = read(&g);
            for p in 0..2 {
                let (gain, ev) = (
                    (said.0[p] - truly.0[p]).abs() / worth,
                    (said.1[p] - truly.1[p]).abs() / worth,
                );
                assert!(gain < 1e-3 && ev < 1e-3, "{board} {} places {}, player {p}: gain {:?} said, {:?} true; EVs {:?}, {:?} (the pot is worth {worth})", levers.name(), pays.len(), said.0, truly.0, said.1, truly.1);
            }
        }
    }
}

/// The levers are read off the whole tree: a river card that blocks no hand (a deuce here) has whole rows with `trim` too.
/// (Before 2026-12-24 only the first river card was read, `expand_isomorphic` built whole rows and copied trimmed ones.)
#[test]
fn the_levers_are_read_with_a_river_card_that_blocks_no_hand() {
    for board in ["Ks8s4s7s", "Ks8s4d7d"] {
        for levers in CompactLevers::ALL {
            assert_eq!(
                tree(board, 25.0, Some(levers)).compact_levers(),
                levers,
                "{board} {}",
                levers.name()
            );
        }
        assert_eq!(tree(board, 25.0, None).compact_levers(), CompactLevers::OFF);
    }
}
