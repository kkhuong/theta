//! Audit 2026-12-22 (area pio): UPI behaviours checked against a hand-solved reference or a round trip.

use theta_pio::{Outcome, Session};

fn run(s: &mut Session, line: &str) -> String {
    // (.cfr files are parked: from inside.)
    match s.execute_cfr(line) {
        Outcome::Reply(t) => t,
        _ => String::new(),
    }
}

fn nums(t: &str) -> Vec<Vec<f64>> {
    t.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            l.split_whitespace()
                .map(|x| x.parse::<f64>().unwrap_or(f64::NAN))
                .collect()
        })
        .collect()
}

fn tmp(name: &str) -> theta_runtime::tempdir::TempDir {
    theta_runtime::tempdir::TempDir::new(&format!("audit-pio-{name}"))
}

fn river(s: &mut Session) {
    for l in [
        "set_threads 2",
        "set_range OOP KK,QQ,AK,AQ,65s,76s,T9s",
        "set_range IP QQ,JJ,AQ,KQ,KJ,98s",
        "set_board KcQd7h4s2c",
        "set_pot 0 0 100",
        "set_eff_stack 200",
        "set_bet_sizes oop,river,bet,50",
        "set_bet_sizes ip,river,bet,50",
        "set_bet_sizes oop,river,raise,100",
        "set_bet_sizes ip,river,raise,100",
    ] {
        let r = run(s, l);
        assert!(r.contains("ok"), "{l}: {r}");
    }
    let r = run(s, "build_tree");
    assert!(r.starts_with("build_tree ok"), "{r}");
}

/// The root record's two range planes (OOP, IP): 1326 floats each, right after the 0x40-byte root record.
fn file_planes(bytes: &[u8]) -> [Vec<f32>; 2] {
    let at = 0x1000 + 0x40;
    let plane = |k: usize| {
        (0..1326)
            .map(|c| {
                let o = at + (k * 1326 + c) * 4;
                f32::from_le_bytes(bytes[o..o + 4].try_into().unwrap())
            })
            .collect::<Vec<f32>>()
    };
    [plane(0), plane(1)]
}

fn solved_river() -> Session {
    let mut s = Session::new();
    river(&mut s);
    run(&mut s, "go 30 steps");
    run(&mut s, "wait_for_solver");
    s
}

/// The tree's ranges are the ones `build_tree` copied; a later `set_range` (for the next spot) must not
/// change what `dump_tree` writes. Pio's save writes the planes its root copied at build time.
#[test]
fn dump_tree_writes_the_ranges_the_tree_was_built_with() {
    let d = tmp("dump_ranges");
    let f = d.join("a.cfr");
    let mut s = solved_river();
    let built = [
        nums(&run(&mut s, "show_range OOP"))[0].clone(),
        nums(&run(&mut s, "show_range IP"))[0].clone(),
    ];
    assert_eq!(run(&mut s, "set_range OOP KK"), "set_range ok!\n");
    assert!(run(&mut s, &format!("dump_tree {}", f.display())).starts_with("dump_tree ok!"));
    let planes = file_planes(&std::fs::read(&f).unwrap());
    for p in 0..2 {
        let got: Vec<f64> = planes[p].iter().map(|&x| f64::from(x)).collect();
        let differ = got.iter().zip(&built[p]).filter(|(a, b)| a != b).count();
        assert_eq!(
            differ, 0,
            "player {p}: {differ} combos of the file's range are not the tree's"
        );
    }
}

/// A `.cfr` carries its ranges: loading it where other ranges are set reads the file's spot, not a mix of the
/// file's strategies with the session's ranges.
#[test]
fn load_tree_uses_the_files_ranges() {
    let d = tmp("load_ranges");
    let f = d.join("a.cfr");
    let mut s = solved_river();
    assert!(run(&mut s, &format!("dump_tree {}", f.display())).starts_with("dump_tree ok!"));
    let mut same = solved_river();
    assert!(run(&mut same, &format!("load_tree {}", f.display())).starts_with("load_tree ok!"));
    let want = run(&mut same, "calc_results");
    let want_ev = run(&mut same, "calc_ev OOP r:0");
    let mut other = solved_river();
    run(&mut other, "set_range OOP KK");
    run(&mut other, "set_range IP JJ");
    assert!(run(&mut other, &format!("load_tree {}", f.display())).starts_with("load_tree ok!"));
    assert_eq!(run(&mut other, "calc_results"), want);
    assert_eq!(run(&mut other, "calc_ev OOP r:0"), want_ev);
    assert_eq!(
        run(&mut other, "show_range OOP r:0"),
        run(&mut same, "show_range OOP r:0")
    );
}

/// The 1326 combo names in Pio's order (`show_hand_order`).
fn hand_order(s: &mut Session) -> Vec<String> {
    run(s, "show_hand_order")
        .split_whitespace()
        .map(String::from)
        .collect()
}

/// A river solved by hand: OOP holds one bluff catcher (AcQh), IP one nut hand (KhKs, a set) and one air hand
/// (6c5d), pot 100, IP may bet the pot, OOP may only check, call or fold. At the equilibrium IP bets the set
/// always and the air half the time (one bluff per two value bets), OOP calls half the time; EVs (share of the
/// pot, Pio's convention): OOP 25, IP 75; per combo the set 150, the air 0. Checked on `pio_cfr` and the v4 walks
/// (`original_pio`: `walks_converge_on_a_river`); this guards the output side: which row is
/// which action, which column which combo, EV units.
#[test]
fn polar_river_matches_the_hand_solution() {
    for alg in ["pio_cfr", "auto", "v4_small", "v4_large"] {
        let mut s = polar(alg);
        let res = run(&mut s, "calc_results");
        let val = |key: &str| -> f64 {
            res.lines()
                .find(|l| l.starts_with(key))
                .unwrap()
                .rsplit(':')
                .next()
                .unwrap()
                .trim()
                .parse()
                .unwrap()
        };
        assert!((val("EV OOP") - 25.0).abs() < 1.0, "{alg}: {res}");
        assert!((val("EV IP") - 75.0).abs() < 1.0, "{alg}: {res}");
        let names = hand_order(&mut s);
        let at = |n: &str| {
            names
                .iter()
                .position(|x| x == n)
                .unwrap_or_else(|| panic!("{n} not in hand order"))
        };
        assert_eq!(
            run(&mut s, "show_children r:0:c").trim(),
            "r:0:c:c\nr:0:c:b100",
            "{alg}"
        );
        let strat = nums(&run(&mut s, "show_strategy r:0:c"));
        assert_eq!(strat.len(), 2, "{alg}");
        let (kk, air, aq) = (at("KsKh"), at("6c5d"), at("AcQh"));
        assert!(strat[1][kk] > 0.97, "{alg}: the set bets {}", strat[1][kk]);
        assert!(
            (strat[1][air] - 0.5).abs() < 0.05,
            "{alg}: the air bluffs {}",
            strat[1][air]
        );
        let call = nums(&run(&mut s, "show_strategy r:0:c:b100"));
        assert_eq!(
            run(&mut s, "show_children r:0:c:b100").trim(),
            "r:0:c:b100:f\nr:0:c:b100:c",
            "{alg}"
        );
        assert!(
            (call[1][aq] - 0.5).abs() < 0.05,
            "{alg}: OOP calls {}; {res}",
            call[1][aq]
        );
        let ev_ip = nums(&run(&mut s, "calc_ev IP r:0:c"));
        assert!(
            (ev_ip[0][kk] - 150.0).abs() < 3.0,
            "{alg}: the set's EV {}",
            ev_ip[0][kk]
        );
        assert!(
            ev_ip[0][air].abs() < 3.0,
            "{alg}: the air's EV {}",
            ev_ip[0][air]
        );
        let ev_oop = nums(&run(&mut s, "calc_ev OOP r:0"));
        assert!(
            (ev_oop[0][aq] - 25.0).abs() < 1.5,
            "{alg}: AcQh's EV {}",
            ev_oop[0][aq]
        );
    }
}

fn polar(alg: &str) -> Session {
    let mut s = Session::new();
    for l in [
        "set_threads 2",
        "set_range OOP AcQh",
        "set_range IP KhKs,6c5d",
        "set_board KcQd7h4s2c",
        "set_pot 0 0 100",
        "set_eff_stack 100",
        "set_bet_sizes oop,river,bet,",
        "set_bet_sizes ip,river,bet,100",
        "set_bet_sizes oop,river,raise,",
        "set_bet_sizes ip,river,raise,",
        &format!("set_algorithm {alg}"),
    ] {
        assert!(run(&mut s, l).contains("ok"), "{alg} {l}");
    }
    let r = run(&mut s, "build_tree");
    assert!(r.starts_with("build_tree ok"), "{alg} {r}");
    run(&mut s, "go 3000 steps");
    run(&mut s, "wait_for_solver");
    s
}

fn exploitable(s: &mut Session) -> f64 {
    let res = run(s, "calc_results");
    res.lines()
        .find(|l| l.starts_with("Exploitable for"))
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// Every Pio walk drives a 2-combo river to equilibrium (3000 iterations; pot 100). Before the v4 walks showed their
/// average (the anchor) instead of the last iterate (audit-pio bug 3): auto / v4_small 2.133, v4_large 2.471; after:
/// 0.001 each; pio_cfr 0.000, original_pio 0.033.
#[test]
fn walks_converge_on_a_river() {
    let mut bad = vec![];
    for alg in ["auto", "v4_small", "v4_large", "pio_cfr", "original_pio"] {
        let mut s = polar(alg);
        let e = exploitable(&mut s);
        if e > 0.1 {
            bad.push(format!("{alg}: exploitable for {e} of a 100 pot"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `original_pio` on a river: it started every river decision at pure rows it could never leave (exploitable
/// for 25 % of the pot here whatever the iteration count; 23 % on the golden river spot). After the fix the
/// polar river converges like `pio_cfr`.
#[test]
fn original_pio_solves_a_river() {
    let mut s = polar("original_pio");
    let e = exploitable(&mut s);
    assert!(e < 0.5, "original_pio: exploitable for {e} of a 100 pot");
}

/// `set_accuracy F fraction` stops at F times the pot. A one-number `set_pot` does not write Pio's pot words, so
/// the words of an earlier three-number `set_pot` (1000 here) scaled the target: the 100-chip river stopped as
/// soon as it was within 0.2 % of 1000 chips (2 chips), ten times the asked 0.2 chips.
#[test]
fn fraction_accuracy_scales_by_the_trees_pot() {
    let mut s = Session::new();
    assert_eq!(run(&mut s, "set_pot 0 0 1000"), "set_pot ok!\n");
    river(&mut s); // set_pot 0 0 100: the words are 0 0 100 again
    run(&mut s, "free_tree");
    assert_eq!(run(&mut s, "set_pot 0 0 1000"), "set_pot ok!\n");
    assert_eq!(run(&mut s, "set_pot 100"), "set_pot ok!\n");
    assert_eq!(run(&mut s, "set_algorithm pio_cfr"), "set_algorithm ok!\n");
    assert!(run(&mut s, "build_tree").starts_with("build_tree ok"));
    assert_eq!(
        run(&mut s, "set_accuracy 0.002 fraction"),
        "set_accuracy ok!\n"
    );
    run(&mut s, "set_info_freq 10");
    run(&mut s, "go 2000 steps");
    run(&mut s, "wait_for_solver");
    let e = exploitable(&mut s);
    assert!(
        e <= 0.2 + 1e-6,
        "stopped at {e} chips, asked 0.2 (0.2 % of the 100-chip pot)"
    );
}

/// `show_strategy` prints the tree's strategy: a `set_range` for the next spot (or a `load_tree` in a session
/// with other ranges) must not zero combos the tree holds. The old code masked by the session's latest ranges:
/// after `set_range OOP KK` every OOP combo but KK printed 0.
#[test]
fn show_strategy_masks_by_the_trees_ranges() {
    let mut s = solved_river();
    let before = run(&mut s, "show_strategy r:0");
    assert_eq!(run(&mut s, "set_range OOP KK"), "set_range ok!\n");
    let after = run(&mut s, "show_strategy r:0");
    assert_eq!(before, after);
    // And after a load_tree in a session whose ranges differ from the file's.
    // (The file packs strategies in 16 bits, so compare which entries are nonzero.)
    let dir = tmp("show_strategy");
    let path = dir.join("t.cfr");
    assert!(run(&mut s, &format!("dump_tree {}", path.display())).starts_with("dump_tree ok!"));
    assert!(run(&mut s, &format!("load_tree {}", path.display())).starts_with("load_tree ok!"));
    let live = |t: &str| {
        nums(t)
            .iter()
            .map(|r| r.iter().filter(|x| **x != 0.0).count())
            .collect::<Vec<_>>()
    };
    assert_eq!(live(&before), live(&run(&mut s, "show_strategy r:0")));
}

/// `calc_global_freq` on a solved river: OOP checks (its only action) and IP bets the set and half its air, so
/// the line r:0:c:b100 is reached 75 % of the time (both combos of IP hold no card of OOP's AcQh). On origin/main
/// (2026-12-22) it printed `nan` under auto/v4_small, "frequency is undefined" under v4_large, and under pio_cfr
/// and original_pio it panicked ("PioSOLVER itself crashes here"), which in theta-upi resets the whole session and
/// drops the solved tree. `calc_line_freq` and `calc_matchups_line` behave the same. The code reproduces traces of
/// Pio's internals (zero reach planes, null tables); see audit-pio.md. Fixed: a real reach computation.
#[test]
fn global_freq_on_a_solved_river() {
    let mut bad = vec![];
    for alg in ["auto", "v4_large", "pio_cfr", "original_pio"] {
        let mut s = polar(alg);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(&mut s, "calc_global_freq r:0:c:b100")
        }));
        match r {
            Ok(t) => match t.trim().parse::<f64>() {
                Ok(x) if (x - 0.75).abs() < 0.03 => {}
                _ => bad.push(format!("{alg}: {}", t.trim())),
            },
            Err(_) => bad.push(format!("{alg}: panic")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `kill_branch` takes an action out of the solve: Pio's solver never plays a dead branch. On origin/main
/// (2026-12-22) it answered "kill_branch ok!" and only set a flag no walk reads: IP still bet 75 % at r:0:c.
#[test]
fn kill_branch_takes_the_action_out_of_the_solve() {
    let mut bad = vec![];
    for alg in ["auto", "v4_large", "pio_cfr", "original_pio"] {
        let mut s = Session::new();
        for l in [
            "set_threads 2",
            "set_range OOP AcQh",
            "set_range IP KhKs,6c5d",
            "set_board KcQd7h4s2c",
            "set_pot 0 0 100",
            "set_eff_stack 100",
            "set_bet_sizes oop,river,bet,",
            "set_bet_sizes ip,river,bet,100",
            "set_bet_sizes oop,river,raise,",
            "set_bet_sizes ip,river,raise,",
            &format!("set_algorithm {alg}"),
        ] {
            run(&mut s, l);
        }
        assert!(run(&mut s, "build_tree").starts_with("build_tree ok"));
        assert_eq!(run(&mut s, "kill_branch r:0:c:b100"), "kill_branch ok!\n");
        run(&mut s, "go 300 steps");
        run(&mut s, "wait_for_solver");
        let st = nums(&run(&mut s, "show_strategy r:0:c"));
        let bet: f64 = st[1].iter().sum();
        if bet > 0.01 {
            bad.push(format!("{alg}: IP still bets (sum of bet column {bet:.3})"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `kill_branch` on the root or on a runout card: no walk can take either out of the solve (neither is a decision's
/// action), so the command says so. Until 2026-12-22 both answered "kill_branch ok!", flagged the node, and the solve
/// went on unchanged (the turn's 5h runout was still dealt and played).
#[test]
fn kill_branch_refuses_the_root_and_a_runout_card() {
    let mut s = Session::new();
    for l in [
        "set_threads 2",
        "set_range OOP AA",
        "set_range IP KK",
        "set_board AcKd2h4s",
        "set_pot 0 0 100",
        "set_eff_stack 100",
        "set_bet_sizes oop,turn,bet,100",
        "set_bet_sizes oop,river,bet,100",
    ] {
        run(&mut s, l);
    }
    assert!(run(&mut s, "build_tree").starts_with("build_tree ok"));
    for path in ["r:0", "r:0:c:c:5h"] {
        let r = run(&mut s, &format!("kill_branch {path}"));
        assert!(
            !r.starts_with("kill_branch ok!") && r.contains("not one"),
            "kill_branch {path}: {r}"
        );
    }
    assert_eq!(
        run(&mut s, "list_nodes_with_flag_on DEAD_BRANCH 5"),
        "\nTotal: 0\n"
    );
    // A decision's action still is taken out.
    assert_eq!(
        run(&mut s, "kill_branch r:0:c:c:5h:b100"),
        "kill_branch ok!\n"
    );
}

/// A nodelock holds: IP's r:0:c locked to bet every combo (also the air), then OOP's best answer is to call
/// AcQh every time (+50 against half value, half air, vs 0 for a fold). Every walk, and the lock still reads back.
#[test]
fn locked_bet_all_makes_oop_call() {
    let mut bad = vec![];
    for alg in ["auto", "v4_large", "pio_cfr", "original_pio"] {
        let mut s = Session::new();
        for l in [
            "set_threads 2",
            "set_range OOP AcQh",
            "set_range IP KhKs,6c5d",
            "set_board KcQd7h4s2c",
            "set_pot 0 0 100",
            "set_eff_stack 100",
            "set_bet_sizes oop,river,bet,",
            "set_bet_sizes ip,river,bet,100",
            "set_bet_sizes oop,river,raise,",
            "set_bet_sizes ip,river,raise,",
            &format!("set_algorithm {alg}"),
        ] {
            run(&mut s, l);
        }
        assert!(run(&mut s, "build_tree").starts_with("build_tree ok"));
        let mut line = String::from("set_strategy r:0:c");
        for k in 0..2 {
            for _ in 0..1326 {
                line.push_str(if k == 0 { " 0" } else { " 1" });
            }
        }
        assert!(run(&mut s, &line).starts_with("set_strategy ok"), "{alg}");
        assert!(
            run(&mut s, "lock_node r:0:c").starts_with("lock_node ok"),
            "{alg}"
        );
        run(&mut s, "go 500 steps");
        run(&mut s, "wait_for_solver");
        let names = hand_order(&mut s);
        let at = |n: &str| names.iter().position(|x| x == n).unwrap();
        let ip = nums(&run(&mut s, "show_strategy r:0:c"));
        let oop = nums(&run(&mut s, "show_strategy r:0:c:b100"));
        if ip[1][at("KsKh")] < 0.999 || ip[1][at("6c5d")] < 0.999 {
            bad.push(format!(
                "{alg}: the lock moved: kk {} air {}",
                ip[1][at("KsKh")],
                ip[1][at("6c5d")]
            ));
        }
        if oop[1][at("AcQh")] < 0.98 {
            bad.push(format!("{alg}: OOP calls only {}", oop[1][at("AcQh")]));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A mixed row stays too (a pure one stood still by itself in `original_pio`), for the whole decision (`lock_node`) and
/// for one hand of it (`combo_lock_node`): IP bets the air 30 % of the time after the solve, in every walk. The hand beside
/// it learns: the nuts bet more (any bet from 60 % on is as good as a check: OOP folds). Its combo index is past 1080, and
/// until 2026-12-26 such hands of a river were locked with any hand beside them.
#[test]
fn a_mixed_lock_holds_for_a_decision_and_for_a_hand() {
    let mut bad = vec![];
    for alg in ["auto", "v4_small", "v4_large", "pio_cfr", "original_pio"] {
        for whole in [true, false] {
            let mut s = polar(alg);
            let names = hand_order(&mut s);
            let at = |n: &str| names.iter().position(|x| x == n).unwrap();
            let mut line = String::from("set_strategy r:0:c");
            for p in ["0.7", "0.3"] {
                line.push_str(&format!(" {p}").repeat(1326));
            }
            assert!(run(&mut s, &line).starts_with("set_strategy ok"), "{alg}");
            let lock = if whole {
                "lock_node r:0:c".to_string()
            } else {
                let mut mask = vec!["0"; 1326];
                mask[at("6c5d")] = "1";
                format!("combo_lock_node r:0:c {}", mask.join(" "))
            };
            assert!(run(&mut s, &lock).contains("ok!"), "{alg}");
            run(&mut s, "go 500 steps");
            run(&mut s, "wait_for_solver");
            let ip = nums(&run(&mut s, "show_strategy r:0:c"));
            let (nuts, air) = (ip[1][at("KsKh")], ip[1][at("6c5d")]);
            if (air - 0.3).abs() > 1e-3 || (whole && (nuts - 0.3).abs() > 1e-3) || (!whole && nuts < 0.5) {
                bad.push(format!("{alg}, whole {whole}: the nuts bet {nuts}, the air {air}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Only the spades of a hand held on Kh7h2c, whose spades and diamonds are twins: the suit average Pio makes there by default goes
/// off by itself (until 2026-12-26 it stayed: IP's gain stood still at 0.06 % of the pot), and stays on where both suits are held.
#[test]
fn a_lock_on_one_suit_of_a_flop_ends_the_suit_average() {
    let mut bad = vec![];
    for alg in ["auto", "v4_small", "v4_large", "pio_cfr", "original_pio"] {
        for held in [vec!["As5s", "KsQs", "QsJs"], vec!["As5s", "Ad5d"]] {
            let mut s = Session::new();
            for l in [
                "set_threads 2",
                "set_range OOP A5s,KQs,QJs,99",
                "set_range IP AKs,QTs,JTs,88",
                "set_board Kh7h2c",
                "set_pot 0 0 100",
                "set_eff_stack 60",
                "set_bet_sizes oop,flop,bet,60",
                "set_bet_sizes ip,flop,bet,60",
                &format!("set_algorithm {alg}"),
            ] {
                assert!(run(&mut s, l).contains("ok"), "{alg} {l}");
            }
            assert!(run(&mut s, "build_tree").starts_with("build_tree ok"));
            let names = hand_order(&mut s);
            let mut mask = vec!["0"; 1326];
            for x in &held {
                mask[names.iter().position(|n| n == x).unwrap()] = "1";
            }
            assert!(run(&mut s, &format!("set_strategy r:0{}{}", " 0.4".repeat(1326), " 0.6".repeat(1326))).contains("ok!"));
            assert!(run(&mut s, &format!("combo_lock_node r:0 {}", mask.join(" "))).contains("ok!"));
            run(&mut s, "go 600 steps");
            run(&mut s, "wait_for_solver");
            let show = nums(&run(&mut s, "show_strategy r:0"));
            for (i, _) in mask.iter().enumerate().filter(|x| *x.1 == "1") {
                assert!((show[0][i] - 0.4).abs() < 1e-3, "{alg}: {} plays {}", names[i], show[0][i]);
            }
            let e = s
                .with_game(|g| {
                    let (br, ev) = (g.exploitability_fast().1, g.ev_fast());
                    [br[0] - ev[0], br[1] - ev[1]]
                })
                .unwrap();
            println!("{alg}, held {held:?}: gains {e:?}");
            if e.iter().any(|&x| x > 0.05) {
                bad.push(format!("{alg}, held {held:?}: gains {e:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// `kill_branch` beside a held hand: its row keeps its numbers, as a locked decision's does, so they are there when the lock is read.
#[test]
fn a_dead_action_leaves_a_held_row() {
    for alg in ["auto", "v4_small", "v4_large", "pio_cfr", "original_pio"] {
        let mut s = polar(alg);
        let names = hand_order(&mut s);
        let air = names.iter().position(|x| x == "6c5d").unwrap();
        let mut mask = vec!["0"; 1326];
        mask[air] = "1";
        run(&mut s, &format!("set_strategy r:0:c{}{}", " 0.7".repeat(1326), " 0.3".repeat(1326)));
        assert!(run(&mut s, &format!("combo_lock_node r:0:c {}", mask.join(" "))).contains("ok!"));
        assert!(run(&mut s, "kill_branch r:0:c:b100").contains("ok!"));
        run(&mut s, "go 60 steps");
        run(&mut s, "wait_for_solver");
        let now = nums(&run(&mut s, "show_strategy r:0:c"));
        assert!((now[1][air] - 0.3).abs() < 1e-3, "{alg}: the held row bets {}", now[1][air]);
    }
}

/// The golden river spot (tests/golden/river.upi: two sizes and a raise, 6-7 hand classes a side) after 5000
/// iterations. Before the v4 walks showed their average (bug 3): auto / v4_small 0.90 % of the pot, v4_large 1.70 %;
/// after: 0.013 each; pio_cfr 0.000.
#[test]
fn walks_converge_on_the_golden_river() {
    let mut bad = vec![];
    for alg in ["auto", "v4_small", "v4_large", "pio_cfr"] {
        let mut s = Session::new();
        for l in [
            "set_threads 2",
            "set_range OOP KK,QQ,AK,AQ,65s,76s,T9s",
            "set_range IP QQ,JJ,AQ,KQ,KJ,98s",
            "set_board KcQd7h4s2c",
            "set_pot 0 0 100",
            "set_eff_stack 200",
            "set_bet_sizes oop,river,bet,50,100",
            "set_bet_sizes ip,river,bet,50,100",
            "set_bet_sizes oop,river,raise,100",
            "set_bet_sizes ip,river,raise,100",
            &format!("set_algorithm {alg}"),
        ] {
            assert!(run(&mut s, l).contains("ok"), "{alg} {l}");
        }
        assert!(
            run(&mut s, "build_tree").starts_with("build_tree ok"),
            "{alg}"
        );
        run(&mut s, "go 5000 steps");
        run(&mut s, "wait_for_solver");
        let e = exploitable(&mut s);
        if e > 0.1 {
            bad.push(format!("{alg}: exploitable for {e} of a 100 pot"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
