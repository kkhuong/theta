//! Tests of `original_pio`.

use super::*;

/// A zero `original_pio` front dots to +0, so the quotient is NaN.
/// `1/2` on AA against KK leaves a positive dot, and `+0 / dot` is +0.
/// Three treys that share 3c conflict on every pair, so that dot stays
/// +0. The turn table adds the fourth board card and the same spots
/// stay NaN, +0, and NaN.
#[test]
fn original_pio_line_quotient_dots_the_loaded_front() {
    let quot = |board: &str, street: usize, oop: &str, ip: &str, fill: bool| {
        let board = parse_board(board).unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][street].bet = vec![100.0];
        let oop = Range::parse(oop).unwrap();
        let ip = Range::parse(ip).unwrap();
        let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
        if fill {
            let Node::Action(a) = &mut g.game.root else {
                panic!("root");
            };
            let n = g.game.t.hands[a.player].len();
            for h in 0..n {
                a.strat_sum[h] = 0.5;
                a.strat_sum[n + h] = 0.5;
            }
        }
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        original_pio_line_quotient(a, &g.game.t.hands).unwrap()
    };
    assert!(quot("Ac Kd 2h", 0, "AA", "KK", false).is_nan());
    assert_eq!(
        quot("Ac Kd 2h", 0, "AA", "KK", true).to_bits(),
        0.0f64.to_bits()
    );
    assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s", true).is_nan());
    assert!(quot("Ac Kd 2h 4s", 1, "AA", "KK", false).is_nan());
    assert_eq!(
        quot("Ac Kd 2h 4s", 1, "AA", "KK", true).to_bits(),
        0.0f64.to_bits()
    );
    assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s", true).is_nan());
}

/// Two actions rebuild row 1, so a zero front still counts every lane.
/// Three actions copy row 1, so an all-zero block counts nothing and
/// one live pair counts that lane. A river is not a stored count.
#[test]
fn original_pio_diff_lane_count_keeps_a_two_action_front() {
    let count = |board: &str, street: usize, bets: &[f64]| {
        let board = parse_board(board).unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][street].bet = bets.to_vec();
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KK").unwrap();
        pio_game(Game::new(cfg, [&oop, &ip]).unwrap())
    };
    let two = count("Ac Kd 2h", 0, &[100.0]);
    let Node::Action(a) = &two.game.root else {
        panic!("root")
    };
    assert_eq!(
        original_pio_diff_lane_count(a, &two.game.t.hands),
        Some(1326)
    );
    let turn = count("Ac Kd 2h 4s", 1, &[100.0]);
    let Node::Action(a) = &turn.game.root else {
        panic!("root")
    };
    assert_eq!(
        original_pio_diff_lane_count(a, &turn.game.t.hands),
        Some(1326)
    );

    let mut three = count("Ac Kd 2h", 0, &[50.0, 100.0]);
    let Node::Action(a) = &three.game.root else {
        panic!("root")
    };
    assert_eq!(
        original_pio_diff_lane_count(a, &three.game.t.hands),
        Some(0)
    );
    let Node::Action(a) = &mut three.game.root else {
        panic!("root")
    };
    let n = three.game.t.hands[a.player].len();
    a.strat_sum[0] = 0.5;
    a.strat_sum[n] = 0.5;
    assert_eq!(
        original_pio_diff_lane_count(a, &three.game.t.hands),
        Some(1)
    );

    let river = count("Kc Qd 7h 4s 2c", 2, &[100.0]);
    let Node::Action(a) = &river.game.root else {
        panic!("root")
    };
    assert_eq!(original_pio_diff_lane_count(a, &river.game.t.hands), None);
}

/// `set_equal_strats` on `original_pio`: an unlocked flop stores `1/n`
/// in the first actions and the residual in the last. A lock stays as
/// it was. A river OOP root on the uniform arm does the same for combo
/// indexes below the width. An IP river node is the mask fill. Every
/// planted QQ shares a tie, so each counter is 0: fronts are `1/(n-1)`
/// and the last strategy is the residual. Regrets stay.
#[test]
fn original_pio_equal_tree_stores_uniform_on_flop() {
    let board = parse_board("Kc Qd 7h").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = vec![50.0, 100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    let n = g.game.t.hands[0].len();
    let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let kd_kh = find(&g.game.t.hands[0], 45, 46);
    let kd_ks = find(&g.game.t.hands[0], 45, 47);
    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        assert_eq!(a.actions.len(), 3);
        assert_eq!(a.board.len(), 3);
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
    }
    original_pio_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let share = 1.0f32 / 3.0;
        let last = 1.0 - (share + share);
        assert_ne!(last.to_bits(), share.to_bits());
        for h in [kd_kh, kd_ks] {
            assert_eq!(a.strat_sum[h].to_bits(), share.to_bits());
            assert_eq!(a.strat_sum[n + h].to_bits(), share.to_bits());
            assert_eq!(a.strat_sum[2 * n + h].to_bits(), last.to_bits());
        }
        assert!(a.regrets.iter().all(|&x| x == 4.0));
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        assert_eq!(ipn.board.len(), 3);
        assert!(ipn.actions.len() >= 2);
        let qh_qs = find(&g.game.t.hands[1], 42, 43);
        let ip_share = 1.0f32 / ipn.actions.len() as f32;
        let mut acc = 0.0f32;
        for _ in 0..ipn.actions.len() - 1 {
            acc += ip_share;
        }
        assert_eq!(ipn.strat_sum[qh_qs].to_bits(), ip_share.to_bits());
        let ip_n = g.game.t.hands[1].len();
        assert_eq!(
            ipn.strat_sum[(ipn.actions.len() - 1) * ip_n + qh_qs].to_bits(),
            (1.0 - acc).to_bits()
        );
    }

    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        a.locked = true;
        a.strat_sum.fill(0.2);
    }
    original_pio_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        assert!(a.strat_sum.iter().all(|&x| x == 0.2));
        assert!(a.regrets.iter().all(|&x| x == 4.0));
    }

    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        a.locked = false;
        let mut mask = vec![1u8; NUM_COMBOS];
        mask[combo_index(45, 46)] = 0;
        g.nodes
            .slot(a.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(mask);
        a.strat_sum.fill(0.2);
    }
    original_pio_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let share = 1.0f32 / 3.0;
        let last = 1.0 - (share + share);
        assert_eq!(a.strat_sum[kd_kh].to_bits(), share.to_bits());
        assert_eq!(a.strat_sum[n + kd_kh].to_bits(), share.to_bits());
        assert_eq!(a.strat_sum[2 * n + kd_kh].to_bits(), last.to_bits());
        assert_eq!(a.strat_sum[kd_ks].to_bits(), 0.2f32.to_bits());
        assert_eq!(a.strat_sum[n + kd_ks].to_bits(), 0.2f32.to_bits());
        assert_eq!(a.strat_sum[2 * n + kd_ks].to_bits(), 0.2f32.to_bits());
        assert!(a.regrets.iter().all(|&x| x == 4.0));
    }
    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        a.locked = true;
        a.strat_sum.fill(0.2);
    }
    original_pio_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        assert!(a.strat_sum.iter().all(|&x| x == 0.2));
    }

    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        a.locked = false;
        a.strat_sum.fill(0.2);
    }
    original_pio_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, true);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let packed = original_pio_f16(1.0 / 3.0);
        let rem = 1.0 - (packed + packed);
        let last = if rem > 0.0 { rem } else { 0.0 };
        assert_ne!(packed.to_bits(), (1.0f32 / 3.0).to_bits());
        assert_eq!(a.strat_sum[kd_kh].to_bits(), packed.to_bits());
        assert_eq!(a.strat_sum[n + kd_kh].to_bits(), packed.to_bits());
        assert_eq!(a.strat_sum[2 * n + kd_kh].to_bits(), last.to_bits());
        assert_eq!(a.strat_sum[kd_ks].to_bits(), 0.2f32.to_bits());
        assert_eq!(a.strat_sum[n + kd_ks].to_bits(), 0.2f32.to_bits());
        assert_eq!(a.strat_sum[2 * n + kd_ks].to_bits(), 0.2f32.to_bits());
    }

    let river_board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut river_cfg = TreeConfig {
        board: river_board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    river_cfg.sizes[0][2].bet = vec![50.0, 100.0];
    let mut river = pio_game(Game::new(river_cfg, [&oop, &ip]).unwrap());
    let rn = river.game.t.hands[0].len();
    let r_low = find(&river.game.t.hands[0], 45, 46);
    let r_high = find(&river.game.t.hands[0], 45, 47);
    assert!(combo_index(45, 46) < 1081);
    assert!(combo_index(45, 47) >= 1081);
    {
        let Node::Action(a) = &mut river.game.root else {
            panic!("river");
        };
        assert_eq!(a.board.len(), 5);
        assert_eq!(a.player, 0);
        assert!(a.actions.len() >= 3);
        assert!(!river_equal_uses_mask(a.player, &a.children));
        a.strat_sum.fill(0.2);
        a.regrets.fill(7.0);
        let Node::Action(ipn) = &mut a.children[1] else {
            panic!("bet child");
        };
        assert_eq!(ipn.player, 1);
        assert!(river_equal_uses_mask(ipn.player, &ipn.children));
        ipn.strat_sum.fill(0.3);
        ipn.regrets.fill(9.0);
    }
    original_pio_set_equal_tree(
        &mut river.game.root,
        &river.nodes,
        &river.game.t.hands,
        false,
    );
    {
        let Node::Action(a) = &river.game.root else {
            panic!("river");
        };
        let share = 1.0f32 / a.actions.len() as f32;
        let front = a.actions.len() - 1;
        let last = 1.0 - share * front as f32;
        for k in 0..front {
            assert_eq!(a.strat_sum[k * rn + r_low].to_bits(), share.to_bits());
            assert_eq!(a.strat_sum[k * rn + r_high].to_bits(), 0.2f32.to_bits());
        }
        assert_eq!(a.strat_sum[front * rn + r_low].to_bits(), last.to_bits());
        assert_eq!(a.strat_sum[front * rn + r_high].to_bits(), 0.2f32.to_bits());
        assert!(a.regrets.iter().all(|&x| x == 7.0));
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let ip_n = river.game.t.hands[1].len();
        let ip_act = ipn.actions.len();
        let share = 1.0f32 / (ip_act - 1) as f32;
        let mut acc = 0.0f32;
        for _ in 0..ip_act - 1 {
            acc += share;
        }
        let last = 1.0 - acc;
        for h in 0..ip_n {
            for k in 0..ip_act - 1 {
                assert_eq!(ipn.strat_sum[k * ip_n + h].to_bits(), share.to_bits());
            }
            assert_eq!(
                ipn.strat_sum[(ip_act - 1) * ip_n + h].to_bits(),
                last.to_bits()
            );
        }
        assert!(ipn.regrets.iter().all(|&x| x == 9.0));
    }
}

/// Flag-0 `set_strategy` keeps source rows `0 .. n-2` and rebuilds the last
/// action as `1 - sum` with no floor. `small` is `0x140131370`: those
/// fronts take the biased float16 map and the remainder floors at 0.
/// Fewer than two actions stores nothing.
#[test]
fn original_pio_set_strategy_keeps_the_source_fronts() {
    let mut raw = [0.2f32, 0.3, 0.9];
    original_pio_set_strategy_hand(&mut raw, false);
    assert_eq!(raw[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(raw[1].to_bits(), 0.3f32.to_bits());
    let sum = 0.2f32 + 0.3f32;
    assert_eq!(raw[2].to_bits(), (1.0 - sum).to_bits());

    let mut two = [0.2f32, 0.3];
    original_pio_set_strategy_hand(&mut two, false);
    assert_eq!(two[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(two[1].to_bits(), (1.0 - 0.2f32).to_bits());

    let mut over = [0.6f32, 0.6, 0.1];
    original_pio_set_strategy_hand(&mut over, false);
    assert_eq!(over[0].to_bits(), 0.6f32.to_bits());
    assert_eq!(over[1].to_bits(), 0.6f32.to_bits());
    assert_eq!(over[2].to_bits(), (1.0 - (0.6f32 + 0.6f32)).to_bits());

    let mut one = [0.4f32];
    original_pio_set_strategy_hand(&mut one, false);
    assert_eq!(one[0].to_bits(), 0.4f32.to_bits());
    let mut empty = [0.0f32; 0];
    original_pio_set_strategy_hand(&mut empty, true);

    let mut packed = [0.6f32, 0.2, 0.9];
    original_pio_set_strategy_hand(&mut packed, true);
    let a = original_pio_f16(0.6);
    let b = original_pio_f16(0.2);
    assert_ne!(a.to_bits(), 0.6f32.to_bits());
    assert_eq!(packed[0].to_bits(), a.to_bits());
    assert_eq!(packed[1].to_bits(), b.to_bits());
    let rem = 1.0 - (a + b);
    let last = if rem > 0.0 { rem } else { 0.0 };
    assert_eq!(packed[2].to_bits(), last.to_bits());

    let mut floored = [0.9f32, 0.9, 0.1];
    original_pio_set_strategy_hand(&mut floored, true);
    assert_eq!(floored[0].to_bits(), original_pio_f16(0.9).to_bits());
    assert_eq!(floored[1].to_bits(), original_pio_f16(0.9).to_bits());
    assert_eq!(floored[2].to_bits(), 0.0f32.to_bits());
}

/// The blend. A reach at or below f64 `5e-5` leaves the row alone. A larger
/// reach moves the stored front toward the positive part and rebuilds the
/// last action as the residual.
#[test]
fn original_pio_hand_blends_toward_the_better_action() {
    let mut s = [0.0f32; 2];
    // Width at most 7 stays on the exact tail.
    original_pio_hand(&[0.25, 0.0], &[0.0, 10.0], 1.0, 0.5, 0, 0, &mut s);
    assert_eq!(s[0].to_bits(), 0x3d99999a);
    assert_eq!(s[1].to_bits(), 0x3f6ccccd);
    original_pio_hand(&[0.25, 0.0], &[0.0, 10.0], 1e-8, 0.5, 0, 0, &mut s);
    assert_eq!(s[0].to_bits(), 0.25f32.to_bits());
    assert_eq!(s[1].to_bits(), 0.75f32.to_bits());
    let mut t = [0.0f32; 3];
    original_pio_hand(&[0.5, 0.5, 0.0], &[3.0, 1.0, 0.0], 2.0, 0.25, 0, 0, &mut t);
    assert_eq!(t[0].to_bits(), 0x3f1c11f7);
    assert_eq!(t[1].to_bits(), 0x3ec7dc12);
    assert_eq!(t[2].to_bits(), 0);
}

/// Width 1326 lane 0 takes `vrcpps` on every divide. Lane 1320 divides
/// action 0 with `vdivps` and takes `vrcpps` on the later actions, the
/// reach, and `sum_pos`. Lane 1324 is `vdivss` throughout. The three
/// stored rows differ.
#[test]
fn original_pio_vector_lane_takes_the_newton_step() {
    assert!(original_pio_weight_newton(1326, 0, 0));
    assert!(original_pio_weight_newton(1326, 1319, 1));
    assert!(!original_pio_weight_newton(1326, 1320, 0));
    assert!(original_pio_weight_newton(1326, 1320, 1));
    assert!(original_pio_weight_newton(1326, 1323, 2));
    assert!(!original_pio_weight_newton(1326, 1324, 1));
    assert!(!original_pio_weight_newton(1326, 1325, 0));
    assert!(original_pio_weight_newton(1081, 1079, 0));
    assert!(!original_pio_weight_newton(1081, 1080, 0));
    assert!(!original_pio_weight_newton(1081, 1080, 1));
    assert!(!original_pio_weight_newton(1081, 1126, 0));
    assert!(original_pio_alpha_newton(1326, 1323));
    assert!(!original_pio_alpha_newton(1326, 1324));
    assert!(original_pio_alpha_newton(1081, 1079));
    assert!(!original_pio_alpha_newton(1081, 1080));
    assert!(original_pio_target_newton(1326, 1323));
    assert!(!original_pio_target_newton(1326, 1324));
    assert!(original_pio_target_newton(1081, 1079));
    assert!(!original_pio_target_newton(1081, 1080));

    let old = [0.45f32, 0.3, 0.0];
    let av = [3.0f32, 1.0, 0.0];
    let mut ymm = [0.0f32; 3];
    let mut tail4 = [0.0f32; 3];
    let mut scalar = [0.0f32; 3];
    original_pio_hand(&old, &av, 0.25, 0.05, 1326, 0, &mut ymm);
    original_pio_hand(&old, &av, 0.25, 0.05, 1326, 1320, &mut tail4);
    original_pio_hand(&old, &av, 0.25, 0.05, 1326, 1324, &mut scalar);
    assert_eq!(ymm[0].to_bits(), 0x3f47_3d53);
    assert_eq!(ymm[1].to_bits(), 0x3df7_ae9b);
    assert_eq!(ymm[2].to_bits(), 0x3dce_66d0);
    assert_eq!(tail4[0].to_bits(), 0x3f47_3d54);
    assert_eq!(tail4[1].to_bits(), 0x3df7_ae99);
    assert_eq!(tail4[2].to_bits(), 0x3dce_66c8);
    assert_eq!(scalar[0].to_bits(), 0x3f47_3d53);
    assert_eq!(scalar[1].to_bits(), 0x3df7_ae96);
    assert_eq!(scalar[2].to_bits(), 0x3dce_66d0);

    let x = 0.45 + ORIGINAL_PIO_WEIGHT;
    let r = rcp_raw(x);
    let inv = (r + r) - r * (x * r);
    assert_ne!((0.45f32 * inv).to_bits(), (0.45f32 / x).to_bits());
}

/// River KK vs QQ. Every combo starts at `1/n`, also the combos whose index is 1081 or more, which
/// Pio's fill as read left at 0: a pure row `original_pio` never leaves (audit 2026-12-22). After one
/// step every combo has moved: IP starts at `1/n` too and calls part of the time.
#[test]
fn original_pio_inits_uniform_then_blends() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    cfg.sizes[1][2].bet = vec![100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    g.iterate_original_pio();
    assert_eq!(g.iteration, 1);
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let n_act = root.actions.len();
    let n = root.strat_sum.len() / n_act;
    let width = hand_width(&root.board) as usize;
    let mut inside = 0;
    let mut past = 0;
    for (h, &(c1, c2)) in g.game.t.hands[0].iter().enumerate() {
        let idx = combo_index(c1, c2);
        let bet = root.strat_sum[n + h];
        if idx >= width {
            past += 1;
        } else {
            inside += 1;
        }
        // Every combo starts at 1/2 (`original_pio_river_init_is_uniform`) and has moved after one step,
        // the combos past the width too (Pio's fill left them pure: they never moved).
        assert!((root.strat_sum[h] + bet - 1.0).abs() < 1e-6);
        assert!(bet > 0.0 && bet < 1.0 && bet != 0.5, "bet {bet}");
    }
    assert_eq!(inside, 1);
    assert_eq!(past, 2);
    let Node::Action(faced) = &root.children[1] else {
        panic!("bet child")
    };
    let call = mean_row(&faced.strat_sum, 1, faced.actions.len());
    assert!(call > 0.0 && call < 0.5, "call {call}");
}

/// The solve's start on the river is `1/n` for every combo on every decision, whether or not the node
/// takes Pio's mask fill (`river_equal_uses_mask`; that fill, `set_equal_strats`, stores `1/(n-1)` = a pure
/// first action on a two-action node, and 0 on combos past the width: rows `original_pio` never leaves).
#[test]
fn original_pio_river_init_is_uniform() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    cfg.sizes[1][2].bet = vec![100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
    let ip_n = {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert!(root.strat_sum.iter().all(|&s| s == 0.0));
        assert!(!river_equal_uses_mask(root.player, &root.children));
        let Node::Action(faced) = &root.children[1] else {
            panic!("bet child")
        };
        assert_eq!(faced.player, 1);
        assert!(faced.strat_sum.iter().all(|&s| s == 0.0));
        assert!(river_equal_uses_mask(faced.player, &faced.children));
        faced.actions.len()
    };
    original_pio_init(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    let n_act = root.actions.len();
    let n = root.strat_sum.len() / n_act;
    let share = 1.0f32 / n_act as f32;
    let width = hand_width(&root.board) as usize;
    let mut inside = 0;
    let mut past = 0;
    for (h, &(c1, c2)) in g.game.t.hands[0].iter().enumerate() {
        if combo_index(c1, c2) >= width {
            past += 1;
        } else {
            inside += 1;
        }
        let want = share;
        for k in 0..n_act {
            assert_eq!(root.strat_sum[k * n + h].to_bits(), want.to_bits());
        }
    }
    assert_eq!(inside, 1);
    assert_eq!(past, 2);
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let Node::Action(faced) = &root.children[1] else {
        panic!("bet child")
    };
    assert_eq!(faced.actions.len(), ip_n);
    let n = faced.strat_sum.len() / ip_n;
    let front = 1.0f32 / ip_n as f32;
    let mut acc = 0.0f32;
    for _ in 0..ip_n - 1 {
        acc += front;
    }
    let last = 1.0 - acc;
    for h in 0..n {
        for k in 0..ip_n - 1 {
            assert_eq!(
                faced.strat_sum[k * n + h].to_bits(),
                front.to_bits(),
                "hand {h} action {k}"
            );
        }
        assert_eq!(
            faced.strat_sum[(ip_n - 1) * n + h].to_bits(),
            last.to_bits()
        );
    }
    assert!(faced.regrets.iter().all(|&r| r == 0.0));

    let wide = Range::parse("KK,22").unwrap();
    let mut primed = pio_game(Game::new(cfg, [&wide, &ip]).unwrap());
    {
        let Node::Action(root) = &mut primed.game.root else {
            panic!("root")
        };
        assert_eq!(root.player, 0);
        assert_eq!(root.actions.len(), 2);
        match root.children.last_mut() {
            Some(Node::Action(a)) => a.invested = [0.0, 50.0],
            Some(Node::Fold { invested, .. } | Node::Showdown { invested, .. }) => {
                *invested = [0.0, 50.0];
            }
            _ => panic!("last child"),
        }
        assert!(river_equal_uses_mask(root.player, &root.children));
    }
    original_pio_init(
        &mut primed.game.root,
        &primed.nodes,
        &primed.game.t.hands,
        false,
    );
    let Node::Action(root) = &primed.game.root else {
        panic!("root")
    };
    let n = root.strat_sum.len() / 2;
    let mut kings = 0;
    let mut deuces = 0;
    for (h, &hand) in primed.game.t.hands[0].iter().enumerate() {
        let pair = (hand.0 / 4, hand.1 / 4);
        let (a0, a1) = if pair == (11, 11) {
            kings += 1;
            (0.5f32, 0.5f32)
        } else if pair == (0, 0) {
            deuces += 1;
            (0.5, 0.5)
        } else {
            panic!("hand {hand:?}");
        };
        assert_eq!(root.strat_sum[h].to_bits(), a0.to_bits(), "{hand:?}");
        assert_eq!(root.strat_sum[n + h].to_bits(), a1.to_bits(), "{hand:?}");
    }
    assert_eq!(kings, 3);
    assert_eq!(deuces, 3);
}

/// `small_strats on` packs each front probability through the biased
/// float16 map. `0.5` and `1` survive. `0.3` does not, and a second
/// pack leaves it there. A root that already holds `0.3` is left by
/// the tie, then the small walk packs that front.
#[test]
// Indexed on purpose: the index also addresses the flat `action * hands + hand` rows.
#[allow(clippy::needless_range_loop)]
fn original_pio_small_strats_packs_the_stored_row() {
    assert_eq!(original_pio_f16(0.0).to_bits(), 0.0f32.to_bits());
    assert_eq!(original_pio_f16(0.5).to_bits(), 0.5f32.to_bits());
    assert_eq!(original_pio_f16(1.0).to_bits(), 1.0f32.to_bits());
    let q = original_pio_f16(0.3);
    assert_ne!(q.to_bits(), 0.3f32.to_bits());
    assert_eq!(original_pio_f16(q).to_bits(), q.to_bits());

    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    cfg.sizes[1][2].bet = vec![100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut full = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
    let mut small = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for g in [&mut full, &mut small] {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 2);
        let n = root.strat_sum.len() / 2;
        for h in 0..n {
            root.strat_sum[h] = 0.3;
            root.strat_sum[n + h] = 0.7;
        }
    }
    full.iterate_original_pio();
    small.iterate_original_pio_mode(true);
    let Node::Action(a) = &full.game.root else {
        panic!("root")
    };
    let Node::Action(b) = &small.game.root else {
        panic!("root")
    };
    assert_ne!(a.strat_sum, b.strat_sum);
    let n_act = a.actions.len();
    let n = a.strat_sum.len() / n_act;
    for h in 0..n {
        let mut packed = vec![0.0f32; n_act];
        for i in 0..n_act {
            packed[i] = a.strat_sum[i * n + h];
        }
        quantize_original_pio_small(&mut packed);
        for i in 0..n_act {
            assert_eq!(
                b.strat_sum[i * n + h].to_bits(),
                packed[i].to_bits(),
                "action {i} hand {h}"
            );
        }
    }
}

/// The facing node starts at `1/2` (not Pio's zero-counter fold, a pure row the update could never leave),
/// so a call bonus moves it: +4 raises the call, -4 lowers it. A row that already plays the call at `1/2`
/// has weight on both actions, and +4 raises the call. The root starts
/// at `1/2`, so a bet bonus breaks the tie. The child walk finishes
/// first. A check bonus pulls the root the other way.
#[test]
fn original_pio_facing_incentive_moves_the_call() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    cfg.sizes[1][2].bet = vec![100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let once = |call_bonus: Option<f32>, root_bonus: Option<f32>| {
        let mut g = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
        {
            let Node::Action(root) = &mut g.game.root else {
                panic!("root")
            };
            if let Some(b) = root_bonus {
                root.set_incentives_row(Some(vec![0.0, b]));
            }
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            assert!(matches!(
                ipn.actions.first(),
                Some(theta_postflop::tree::Action::Fold)
            ));
            if let Some(b) = call_bonus {
                ipn.set_incentives_row(Some(vec![0.0, b]));
            }
        }
        g.iterate_original_pio();
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child")
        };
        let call = mean_row(&ipn.strat_sum, 1, ipn.actions.len());
        (bet, call)
    };
    let (bet0, call0) = once(None, None);
    let (bet_root, call_root) = once(None, Some(8.0));
    let (_, call_pos) = once(Some(4.0), None);
    let (_, call_neg) = once(Some(-4.0), None);
    let (_, call_cover) = once(Some(120.0), None);
    assert!(call0 > 0.0 && call0 < 0.5, "call {call0}");
    assert!(call_pos > call0, "+4 {call_pos} base {call0}");
    assert!(call_neg < call0, "-4 {call_neg} base {call0}");
    assert!(call_cover > call_pos, "+120 {call_cover} +4 {call_pos}");
    assert!(
        (bet_root - bet0).abs() > 1e-4,
        "bet bonus did not move {bet_root} vs {bet0}"
    );
    assert_eq!(call_root.to_bits(), call0.to_bits());
    let mixed = |bonus: f32| {
        let mut g = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
        {
            let Node::Action(root) = &mut g.game.root else {
                panic!("root")
            };
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            ipn.strat_sum.fill(0.5);
            ipn.set_incentives_row(Some(vec![0.0, bonus]));
        }
        g.iterate_original_pio();
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child")
        };
        mean_row(&ipn.strat_sum, 1, ipn.actions.len())
    };
    let call_mix = mixed(0.0);
    let call_up = mixed(4.0);
    let call_down = mixed(-4.0);
    assert!((call_mix - 0.5).abs() > 1e-4, "mix stayed {call_mix}");
    assert!(call_up > call_mix, "up {call_up} base {call_mix}");
    assert!(call_down < call_mix, "down {call_down} base {call_mix}");
    let mut gcheck = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    {
        let Node::Action(root) = &mut gcheck.game.root else {
            panic!("root")
        };
        root.set_incentives_row(Some(vec![10_000.0, 0.0]));
    }
    gcheck.iterate_original_pio();
    let Node::Action(root) = &gcheck.game.root else {
        panic!("root")
    };
    let bet_check = mean_row(&root.strat_sum, 1, root.actions.len());
    assert!(
        bet_check < bet0,
        "check bonus left the bet at {bet_check} base {bet0}"
    );
}

/// A pure strategy whose played action is the only one with weight has
/// alpha 0. Two lines that pay the same pot do too. One pass leaves both.
#[test]
fn original_pio_stays_put_on_a_tie() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    cfg.sizes[1][2].bet = vec![100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root")
        };
        root.strat_sum.fill(0.5);
        let Node::Action(ip_check) = &mut root.children[0] else {
            panic!("check")
        };
        let n = ip_check.strat_sum.len() / ip_check.actions.len();
        ip_check.strat_sum.fill(0.0);
        for h in 0..n {
            ip_check.strat_sum[h] = 1.0;
        }
        let Node::Action(ip_bet) = &mut root.children[1] else {
            panic!("bet")
        };
        let n = ip_bet.strat_sum.len() / ip_bet.actions.len();
        ip_bet.strat_sum.fill(0.0);
        for h in 0..n {
            ip_bet.strat_sum[h] = 1.0;
        }
    }
    let before = {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        root.strat_sum.clone()
    };
    g.iterate_original_pio();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.strat_sum, before);
    let Node::Action(ip_bet) = &root.children[1] else {
        panic!("bet")
    };
    let fold = mean_row(&ip_bet.strat_sum, 0, ip_bet.actions.len());
    assert!((fold - 1.0).abs() < 1e-6, "fold {fold}");
}

/// One flop size reverses the lead once, so the low polynomial runs.
/// Two sizes reverse it twice, so the high arm runs. Child 0 is check
/// or fold, so the chip ratio stays 0 and the multiplier is 1.5.
/// KK and QQ on `Kc Qd 7h` are six live combos.
#[test]
fn original_pio_flop_step_follows_the_lead_arm() {
    let one = flop_game(&[100.0]);
    assert_eq!(original_pio_leads(&one.game.root), 1);
    assert_eq!(original_pio_chip_ratio(&one.game.root).to_bits(), 0);
    assert_eq!(original_pio_range_lanes(&one.game.t.hands), 6);
    assert_eq!(
        original_pio_root_step(3, &one.game.root, &one.game.t.hands).to_bits(),
        0x3f9a2d0f
    );
    let two = flop_game(&[50.0, 100.0]);
    assert!(original_pio_leads(&two.game.root) > 1);
    assert_eq!(original_pio_chip_ratio(&two.game.root).to_bits(), 0);
    assert_eq!(
        original_pio_root_step(3, &two.game.root, &two.game.t.hands).to_bits(),
        0x3f82e2eb
    );
}
