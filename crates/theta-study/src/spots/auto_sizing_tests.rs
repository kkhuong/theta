//! postflop_auto_sizing: a toy spot whose best size brute force finds, a rich tree the simplified one matches, raise
//! sizes against a bet, and the slot walk's chip arithmetic. Synthetic river spots, no ante.

use super::*;

fn chosen(out: &Output, street: &str, player: &str, kind: &str) -> Vec<String> {
    out.json["chosen"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["street"] == street && c["player"] == player && c["kind"] == kind)
        .map(|c| {
            c["sizes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// OOP holds the nuts (sets of kings) or air (QJs), IP only bluff catchers (AK): a polar range against bluff catchers
/// wins more with every bigger bet, so of b33 / b75 / b150 / all-in (200 %) the best single OOP bet is the all-in.
/// Brute force: each size alone in its own solve; the size postflop_auto_sizing keeps has the highest OOP EV.
#[test]
fn toy_polar_spot_keeps_the_size_brute_force_finds() {
    let spot = json!({"board": "Ks7d2c4h9s", "pot": 20, "ante": 0, "stack": 40, "oop_range": "KK,QJs", "ip_range": "AK", "threads": 2, "accuracy": 0.1, "max_iterations": 2000});
    let out = run(&json!({"spot": spot, "bets": "33,75,150,a", "raises": "a", "max_bets": 1, "max_raises": 1, "rounds": 2, "allin": "choose"})).unwrap();
    let pick = chosen(&out, "river", "OOP", "bet");
    assert_eq!(pick.len(), 1, "{}", out.text);
    let ip_pick = chosen(&out, "river", "IP", "bet");
    let ip_menu = ip_pick
        .iter()
        .map(|s| {
            if s == "allin" {
                "a".to_string()
            } else {
                s.trim_start_matches('b').to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    let mut best = (String::new(), f64::NEG_INFINITY);
    let mut evs = vec![];
    for (size, name) in [
        ("33", "b33"),
        ("75", "b75"),
        ("150", "b150"),
        ("a", "allin"),
    ] {
        let mut s = spot.clone();
        s["bets"] = json!({"oop": {"river": {"bet": size, "raise": "a"}}, "ip": {"river": {"bet": ip_menu, "raise": "a"}}});
        s["chip_unit"] = json!(0.01);
        let a: SolveArgs = crate::parse(&s).unwrap();
        let (sp, _) = build_and_solve(&a, None).unwrap();
        evs.push((name, sp.results.ev[0]));
        if sp.results.ev[0] > best.1 {
            best = (name.to_string(), sp.results.ev[0]);
        }
    }
    let picked_ev = evs.iter().find(|e| e.0 == pick[0]).unwrap().1;
    // Within the solves' accuracy (0.1 % of the pot each) of the best.
    assert!(
        best.1 - picked_ev <= 0.05,
        "picked {pick:?} ({picked_ev}) vs best {best:?}; {evs:?}\n{}",
        out.text
    );
    assert_eq!(pick[0], "allin", "{evs:?}\n{}", out.text);
}

/// b70 / b75 / b80 are nearly one size: keeping two of three loses next to nothing, and the EV lost the output reports
/// (rich solve minus simplified solve) is within both solves' exploitability.
#[test]
fn near_sizes_simplify_within_the_tolerance() {
    let spot = json!({"board": "Kh7d2c5s9h", "pot": 20, "ante": 0, "stack": 40, "threads": 2, "accuracy": 0.2, "max_iterations": 1500,
                      "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s"});
    let out = run(&json!({"spot": spot, "bets": "70,75,80", "raises": "a", "max_bets": 2, "rounds": 1, "choose_raises": false, "single": [], "allin": "choose"})).unwrap();
    assert_eq!(chosen(&out, "river", "OOP", "bet").len(), 2, "{}", out.text);
    let tol = out.json["rich"]["exploitability_pct"].as_f64().unwrap()
        + out.json["simplified"]["exploitability_pct"]
            .as_f64()
            .unwrap()
        + 0.1;
    for p in ["oop_pct_pot", "ip_pct_pot"] {
        let lost = out.json["ev_lost"][p].as_f64().unwrap();
        assert!(lost.abs() <= tol, "{p}: {lost} > {tol}\n{}", out.text);
    }
    // The nodelocked measure of every slot is small too.
    for r in out.json["stages"][0]["rounds"][0]["slots"]
        .as_array()
        .unwrap()
    {
        assert!(r["nodelocked_loss_pct_pot"].as_f64().unwrap() <= 0.5, "{r}");
    }
}

/// The river keeps one dynamic size per slot by default (GTO Wizard's river), beside an all-in that is always there
/// and not counted: max_bets 2 still keeps one % size.
#[test]
fn river_is_single_size_with_the_all_in_beside_it() {
    let spot = json!({"board": "Kh7d2c5s9h", "pot": 20, "ante": 0, "stack": 40, "threads": 2, "accuracy": 0.3, "max_iterations": 800,
                      "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s"});
    let out = run(&json!({"spot": spot, "bets": "33,75,125", "raises": "a", "max_bets": 2, "rounds": 1, "choose_raises": false})).unwrap();
    for who in ["OOP", "IP"] {
        let pick = chosen(&out, "river", who, "bet");
        let pcts = pick.iter().filter(|s| s.as_str() != "allin").count();
        assert!(pcts <= 1, "{who}: {pick:?}\n{}", out.text);
    }
    let menus = &out.json["settings"]["menus"][0];
    assert_eq!(menus["single_size"], json!(true));
    assert_eq!(menus["bets"], json!(["b33", "b75", "b125", "allin"]));
}

/// The presets' menus: GTO Wizard's deep raise menu, the 20bb 3-bet pot's small raises, the river single-size.
#[test]
fn presets_hold_the_library_menus() {
    let p = preset_menus("gtow_mtt8_100", "srp").unwrap();
    assert_eq!(p[0].bet, "33,66,100,150");
    assert_eq!(p[0].raise, "33,55,83,120");
    assert!(!p[0].single && !p[1].single && p[2].single);
    assert_eq!(
        preset_menus("gtow_mtt8_20", "3bp").unwrap()[0].raise,
        "25,40"
    );
    let t = preset_menus("theta", "srp").unwrap();
    assert_eq!(t[0].raise, "33,55,83,120,a");
    assert!(t[0].bet.contains("70") && t[0].bet.contains("80"));
    assert!(preset_menus("gtow_mtt8_40", "4bp").is_err());
    assert!(preset_menus("nope", "srp").is_err());
    for name in PRESETS {
        for pt in ["srp", "3bp"] {
            if let Ok(m) = preset_menus(name, pt) {
                for st in m {
                    for menu in [st.bet, st.lead, st.raise] {
                        parse_menu(&json!(menu), name).unwrap();
                    }
                }
            }
        }
    }
}

/// Raises against a bet: OOP's only bet is b50 (10 into 20); IP's first raise is chosen from r33 / r55 / r100 /
/// all-in. The kept raise is in the simplified tree at the chips the convention gives: the call (10) plus the % of
/// the pot after calling (40): r33 = 23.2, r55 = 32, r100 = 50, all-in 40.
#[test]
fn raise_sizes_against_a_bet() {
    let spot = json!({"board": "Kh7d2c5s9h", "pot": 20, "ante": 0, "stack": 100, "threads": 2, "accuracy": 0.3, "max_iterations": 1500,
                      "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s,65s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s"});
    let out = run(&json!({"spot": spot, "bets": "50", "raises": "33,55,100,a", "max_bets": 1, "max_raises": 1, "rounds": 1, "handle": "auto-raise-test", "allin": "choose"})).unwrap();
    let ip_raise = chosen(&out, "river", "IP", "raise");
    assert_eq!(ip_raise.len(), 1, "{}", out.text);
    let stage = out.json["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["stage"] == "raises")
        .unwrap();
    let slot = stage["rounds"][0]["slots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["slot"] == "river IP raise")
        .unwrap();
    assert_eq!(slot["dropped"].as_array().unwrap().len(), 3, "{slot}");
    assert_eq!(slot["menu"], json!(["r33", "r55", "r100", "allin"]));
    let want = match ip_raise[0].as_str() {
        "r33" => 23.2,
        "r55" => 32.0,
        "r100" => 50.0,
        _ => 100.0,
    };
    let (_, h) = spot_for(&Some("auto-raise-test".into()), &None).unwrap();
    let mut sp = h.lock().unwrap();
    let kids = sp.children("r:0:b10").unwrap();
    let totals: Vec<f64> = kids
        .iter()
        .filter_map(|k| k.strip_prefix('b')?.parse::<f64>().ok())
        .collect();
    assert!(
        totals.iter().any(|t| (t - want).abs() < 1e-6),
        "{kids:?} want {want}"
    );
    drop(sp);
    let _ = close(&json!({"handle": "auto-raise-test"}));
}

/// The slot walk's chip arithmetic: a decision's bets map back to the menu sizes they came from (bets on the pot,
/// raises on the pot after calling), the all-in by the stack.
#[test]
fn classify_maps_actions_back_to_menu_sizes() {
    let spot = json!({"board": "Kh7d2c5s9h", "pot": 600, "ante": 0, "stack": 9000, "threads": 1, "max_iterations": 1, "storage": "f32",
                      "oop_range": "AA,KK", "ip_range": "QQ,JJ", "bets": {"river": {"bet": "20,33,75,a", "raise": "33,55 | a"}}});
    let a: SolveArgs = crate::parse(&spot).unwrap();
    let (sp, _) = build_and_solve(&a, None).unwrap();
    let mut menus = BTreeMap::new();
    let bet = vec![
        Size::Pct(20.0),
        Size::Pct(33.0),
        Size::Pct(75.0),
        Size::AllIn,
    ];
    let raise = vec![Size::Pct(33.0), Size::Pct(55.0), Size::AllIn];
    for p in 0..2 {
        menus.insert(
            Slot {
                street: 2,
                player: p,
                kind: Kind::Bet,
            },
            bet.clone(),
        );
        menus.insert(
            Slot {
                street: 2,
                player: p,
                kind: Kind::Raise,
            },
            raise.clone(),
        );
    }
    let seen = sp.engine.with_game(|g| collect(g, &menus)).unwrap();
    // OOP's bet at the root, IP's bet after a check, and IP's raise against each of OOP's four bets but the all-in
    // (three), OOP's raise against IP's three bets: 1 + 1 + 3 + 3.
    assert_eq!(seen.len(), 8);
    assert_eq!(
        seen[0].slot,
        Slot {
            street: 2,
            player: 0,
            kind: Kind::Bet
        }
    );
    assert_eq!(
        seen[0].sizes,
        vec![
            None,
            Some(Size::Pct(20.0)),
            Some(Size::Pct(33.0)),
            Some(Size::Pct(75.0)),
            Some(Size::AllIn)
        ]
    );
    let raises: Vec<&Seen> = seen.iter().filter(|s| s.slot.kind == Kind::Raise).collect();
    assert_eq!(raises.len(), 6);
    for r in raises {
        assert_eq!(
            r.sizes,
            vec![
                None,
                None,
                Some(Size::Pct(33.0)),
                Some(Size::Pct(55.0)),
                Some(Size::AllIn)
            ]
        );
    }
}

#[test]
fn neighbours_of_the_kept_sizes() {
    let m = vec![
        Size::Pct(20.0),
        Size::Pct(33.0),
        Size::Pct(50.0),
        Size::Pct(75.0),
        Size::AllIn,
    ];
    assert_eq!(
        with_neighbours(&[Size::Pct(50.0)], &m),
        vec![Size::Pct(33.0), Size::Pct(50.0), Size::Pct(75.0)]
    );
    assert_eq!(
        with_neighbours(&[Size::Pct(20.0), Size::AllIn], &m),
        vec![
            Size::Pct(20.0),
            Size::Pct(33.0),
            Size::Pct(75.0),
            Size::AllIn
        ]
    );
    // The all-in kept from a size over the stack, in a menu without it.
    let small = [Size::Pct(20.0), Size::Pct(75.0)];
    assert_eq!(with_neighbours(&[Size::AllIn], &small), vec![Size::AllIn]);
}

/// Facing a bet with every size dropped, the sizes' share goes to the call, never the fold; first to act, to the check.
#[test]
fn a_dropped_size_with_nothing_kept_goes_to_the_call() {
    let facing = [
        Action::Fold,
        Action::Call,
        Action::Bet(30.0),
        Action::Bet(100.0),
    ];
    assert_eq!(passive_action(&facing), 1);
    assert_eq!(passive_action(&[Action::Check, Action::Bet(10.0)]), 0);
    // Two hands, actions fold / call / r55 / all-in, action-major.
    let seen = Seen {
        slot: Slot {
            street: 2,
            player: 1,
            kind: Kind::Raise,
        },
        actions: facing.to_vec(),
        sizes: vec![None, None, Some(Size::Pct(55.0)), Some(Size::AllIn)],
        allin_pct: 200.0,
        passive: passive_action(&facing),
        weight: 1.0,
        avg: vec![0.1, 0.2, 0.3, 0.4, 0.2, 0.1, 0.4, 0.3],
        reach: vec![1.0, 1.0],
    };
    let row = reduced_row(&seen, 2, &[Size::Pct(55.0), Size::AllIn]);
    let want = [0.1, 0.2, 0.9, 0.8, 0.0, 0.0, 0.0, 0.0];
    for (g, w) in row.iter().zip(want) {
        assert!((g - w).abs() < 1e-6, "{row:?}");
    }
    // One size kept: the other's share goes to it.
    let row = reduced_row(&seen, 2, &[Size::Pct(55.0)]);
    assert!(
        (row[6] - 0.6).abs() < 1e-6 && (row[7] - 0.4).abs() < 1e-6 && row[0] == 0.1,
        "{row:?}"
    );
}

/// A decision a player never gets to with a hand (OOP nodelocked to bet everything, so nothing checks): that player's
/// EV, EQ and EQR are null, never a made-up number, and the decision before it is still read.
#[test]
fn a_player_with_no_hands_left_has_no_figures() {
    let spot = json!({"board": "Kh7d2c5s9h", "pot": 20, "ante": 0, "stack": 40, "threads": 1, "max_iterations": 20, "storage": "f32", "device": "cpu",
                      "oop_range": "AA,KK,QJs", "ip_range": "QQ,JJ,AKs", "bets": {"river": {"bet": "75", "raise": ""}}});
    let a: SolveArgs = crate::parse(&spot).unwrap();
    let (mut sp, _) = build_and_solve(&a, None).unwrap();
    let kids = sp.children("r:0").unwrap();
    let rows: Vec<Vec<f64>> = kids
        .iter()
        .map(|k| vec![f64::from(u8::from(k.starts_with('b'))); NUM_COMBOS])
        .collect();
    lock::door::nodelock_unasked(&mut sp, "r:0", &rows, None).unwrap();
    let d = decisions_json(&mut sp, &BTreeMap::new(), 1.0).unwrap();
    let freq = |i: usize, k: usize| d[i]["actions"][k]["frequency"].as_f64();
    assert_eq!((freq(0, 0), freq(0, 1)), (Some(0.0), Some(1.0)), "{d:?}");
    assert!(
        d[0]["oop"]["eqr"].is_number() && d[0]["ip"]["ev_bb"].is_number(),
        "{d:?}"
    );
    assert_eq!(d[1]["path"], "r:0:c");
    for k in ["ev_bb", "ev_pct_pot", "eq", "eqr"] {
        assert!(d[1]["oop"][k].is_null(), "{k}: {d:?}");
        assert!(
            d[1]["ip"][k].is_null(),
            "{k}: against no hands there is nothing to win or realise: {d:?}"
        );
    }
}

/// A slot whose player has no reach has no split: no division by zero, and the other slots keep theirs.
#[test]
fn a_slot_without_reach_has_no_split() {
    let slot = |player| Slot {
        street: 2,
        player,
        kind: Kind::Bet,
    };
    let seen = |player, reach: Vec<f32>, weight| Seen {
        slot: slot(player),
        actions: vec![Action::Check, Action::Bet(15.0)],
        sizes: vec![None, Some(Size::Pct(75.0))],
        allin_pct: 200.0,
        passive: 0,
        weight,
        avg: vec![0.75, 0.25, 0.25, 0.75],
        reach,
    };
    let s = shares(&[
        seen(0, vec![0.0, 0.0], 0.0),
        seen(1, vec![1.0, 0.0], 1.0),
        seen(1, vec![0.0, 1.0], 3.0),
    ]);
    assert!(!s.contains_key(&slot(0)));
    // The two decisions weighted 1 to 3: bets 25 % and 75 % of the time.
    let split = s[&slot(1)].split_json(Kind::Bet);
    assert_eq!(split, json!({"b75": 0.625, "check": 0.375}));
}

/// The progress of a solve: exploitability half way (on a log scale) from the first check to the target is half done;
/// a spike does not take it back; the iteration cap counts where it is nearer.
#[test]
fn a_solves_progress_follows_its_exploitability() {
    let mut d = SolveDone {
        accuracy: 0.5,
        first: None,
        done: 0.0,
    };
    let mut at =
        |pct: f64, share: f64| d.after(&At { exploitability_pct: Some(pct), fraction: Some(share), ..At::default() });
    assert_eq!(at(50.0, 0.0), 0.0);
    assert!((at(5.0, 0.01) - 0.5).abs() < 1e-9);
    assert!((at(20.0, 0.02) - 0.5).abs() < 1e-9);
    assert_eq!(at(3.0, 0.9), 0.9);
    assert_eq!(at(0.4, 0.95), 1.0);
}

/// What a size plays under caps is what the tree has, also in steps with no end in decimals (a chip of a third, a sixtieth of a blind).
#[test]
fn sizes_under_caps_are_the_trees() {
    use theta_postflop::tree::{Node, StreetCaps, StreetSizes, TreeConfig};
    let r = theta_postflop::range::Range::parse("AA").unwrap();
    let menu = [Size::Pct(13.0), Size::Pct(71.0)];
    let mut seen = 0;
    for step in [1.0 / 3.0, 1.0 / 60.0, 0.05] {
        for (pot, stack) in [(2.0, 40.0), (5.0, 97.0)] {
            let mut cfg = TreeConfig { board: theta_postflop::cards::parse_board("Kh 9h 5d 2d 3s").unwrap(), pot, eff_stack: stack, chip_unit: step, ..Default::default() };
            cfg.caps = StreetCaps { min_bet: Some(1.0), max_bet: Some(7.0), ..Default::default() };
            for sizes in cfg.sizes.iter_mut().flatten() {
                *sizes = StreetSizes { bet: vec![13.0, 71.0], raise: vec![13.0, 71.0], ..Default::default() };
            }
            let g = theta_postflop::solver::Game::new(cfg.clone(), [&r, &r]).unwrap();
            let mut left = vec![&g.root];
            while let Some(n) = left.pop() {
                let Node::Action(a) = n else { continue };
                left.extend(a.children.iter());
                let [mine, theirs] = [a.invested[a.player], a.invested[1 - a.player]];
                let at = Chips { mine, theirs, pot: pot + mine + theirs, all_in: stack };
                // (A raise of a raise needs its last increment, which `Chips` does not have: the first two decisions of a line.)
                if mine > 0.0 {
                    continue;
                }
                for t in a.actions.iter().filter_map(|x| if let Action::Bet(t) = x { Some(*t) } else { None }) {
                    seen += 1;
                    assert!(menu.iter().any(|s| (at.played(&cfg, *s) - t).abs() < 2e-6), "step {step}, pot {pot}, {theirs} bet: {t} is none of {:?}", menu.map(|s| at.played(&cfg, s)));
                }
            }
        }
    }
    assert!(seen > 20, "{seen}");
}

/// A largest bet with an all-in threshold: 20 of a pot of 100 leaves 70 of 90 behind, which the threshold would make the all-in, but the largest bet
/// of 30 allows none, so 20 stays and the 30 is the b50 cut down (it was named b20 until 2026-12-26).
#[test]
fn a_threshold_names_no_size_as_the_largest_bet() {
    let spot = json!({"board": "Kh7d2c5s9h", "pot": 100, "ante": 0, "stack": 90, "threads": 1, "max_iterations": 1, "storage": "f32", "allin_threshold": 0.67, "caps": {"max_bet": 30},
                      "oop_range": "AA,KK", "ip_range": "QQ,JJ", "bets": {"river": {"bet": "20,50,a", "raise": "a"}}});
    let a: SolveArgs = crate::parse(&spot).unwrap();
    let (sp, _) = build_and_solve(&a, None).unwrap();
    let slot = Slot { street: 2, player: 0, kind: Kind::Bet };
    let menus = BTreeMap::from([(slot, vec![Size::Pct(20.0), Size::Pct(50.0), Size::AllIn])]);
    let seen = sp.engine.with_game(|g| collect(g, &menus)).unwrap();
    assert_eq!(seen[0].actions[1..], [Action::Bet(20.0), Action::Bet(30.0)]);
    assert_eq!(seen[0].sizes, vec![None, Some(Size::Pct(20.0)), Some(Size::Pct(50.0))]);
}
