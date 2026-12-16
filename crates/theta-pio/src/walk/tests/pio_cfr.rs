//! Tests of `pio_cfr`.

use super::*;

/// A zero `pio_cfr` regret block stores `1/count` on every lane. AA
/// against KK leaves a positive dot, so `+0 / dot` is +0. Three treys
/// that share 3c conflict on every pair, so that dot is +0 and the
/// quotient is NaN. The turn table keeps the same two results.
#[test]
fn pio_cfr_line_quotient_dots_the_regret_share() {
    let quot = |board: &str, street: usize, oop: &str, ip: &str| {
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
        let g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        pio_cfr_line_quotient(a, &g.game.t.hands).unwrap()
    };
    assert_eq!(
        quot("Ac Kd 2h", 0, "AA", "KK").to_bits(),
        0.0f64.to_bits()
    );
    assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
    assert_eq!(
        quot("Ac Kd 2h 4s", 1, "AA", "KK").to_bits(),
        0.0f64.to_bits()
    );
    assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
}

/// A zero regret block stores `1/count` on both rows, so every lane
/// counts. One hand whose first two regrets are 0 and whose third is
/// positive stores `+0` on both shares and drops. A river is not a
/// stored count.
#[test]
fn pio_cfr_diff_lane_count_drops_a_zero_share() {
    let mut cfg = TreeConfig {
        board: parse_board("Ac Kd 2h").unwrap(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = vec![100.0];
    let oop = Range::parse("AA").unwrap();
    let ip = Range::parse("KK").unwrap();
    let g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
    let Node::Action(a) = &g.game.root else { panic!("root") };
    assert_eq!(pio_cfr_diff_lane_count(a, &g.game.t.hands), Some(1326));

    let mut cfg = TreeConfig {
        board: parse_board("Ac Kd 2h").unwrap(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = vec![50.0, 100.0];
    let mut g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
    let Node::Action(a) = &mut g.game.root else { panic!("root") };
    let n = g.game.t.hands[a.player].len();
    a.regrets[2 * n] = 1.0;
    assert_eq!(pio_cfr_diff_lane_count(a, &g.game.t.hands), Some(1325));

    let mut cfg = TreeConfig {
        board: parse_board("Kc Qd 7h 4s 2c").unwrap(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    let g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
    let Node::Action(a) = &g.game.root else { panic!("root") };
    assert_eq!(pio_cfr_diff_lane_count(a, &g.game.t.hands), None);
}

/// `set_equal_strats` on `pio_cfr`: an unlocked flop stores `1/n` and sets
/// every regret from action 0. A lock stays as it was. A zero combo-mask
/// byte takes that rewrite. A nonzero byte keeps the old regrets and the
/// old strategy. A lock with a mask still stays. A river OOP root whose
/// last child does not have OOP below IP stores the same rows for combo
/// indexes below the width. An IP river node is the mask fill. Every
/// planted QQ shares a tie, so each counter is 0: fronts are `1/(n-1)`,
/// the last strategy is the residual, front regrets stay the planted
/// numerator, and the last regret is 0.
#[test]
fn pio_cfr_equal_tree_stores_uniform_on_flop() {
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
    let mut g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
    let n = g.game.t.hands[0].len();
    let n_act = 3;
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
        assert_eq!(a.actions.len(), n_act);
        assert_eq!(a.board.len(), 3);
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
        a.regrets[kd_kh] = 0.5;
        a.regrets[kd_ks] = 0.0;
        a.regrets[n + kd_ks] = -2.0;
    }
    pio_cfr_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let share = 1.0f32 / 3.0;
        let last = 1.0 - (share + share);
        assert_ne!(last.to_bits(), share.to_bits());
        for k in 0..2 {
            assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), share.to_bits());
            assert_eq!(a.strat_sum[k * n + kd_ks].to_bits(), share.to_bits());
            assert_eq!(a.regrets[k * n + kd_kh].to_bits(), 0.5f32.to_bits());
            assert_eq!(a.regrets[k * n + kd_ks].to_bits(), 1.0f32.to_bits());
        }
        assert_eq!(a.strat_sum[2 * n + kd_kh].to_bits(), last.to_bits());
        assert_eq!(a.regrets[2 * n + kd_kh].to_bits(), 0.5f32.to_bits());
        assert_eq!(a.regrets[2 * n + kd_ks].to_bits(), 1.0f32.to_bits());
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        assert_eq!(ipn.board.len(), 3);
        assert!(ipn.actions.len() >= 2);
        let qh_qs = find(&g.game.t.hands[1], 42, 43);
        let ip_share = 1.0f32 / ipn.actions.len() as f32;
        assert_eq!(ipn.strat_sum[qh_qs].to_bits(), ip_share.to_bits());
        assert_eq!(ipn.regrets[qh_qs].to_bits(), 1.0f32.to_bits());
    }

    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        a.locked = true;
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
    }
    pio_cfr_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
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
        g.nodes.slot(a.id).get_or_insert_with(Default::default).combo_lock = Some(mask);
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
        a.regrets[kd_kh] = 0.5;
        a.regrets[kd_ks] = 0.0;
    }
    pio_cfr_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let share = 1.0f32 / 3.0;
        let last = 1.0 - (share + share);
        for k in 0..2 {
            assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), share.to_bits());
            assert_eq!(a.regrets[k * n + kd_kh].to_bits(), 0.5f32.to_bits());
            assert_eq!(a.strat_sum[k * n + kd_ks].to_bits(), 0.2f32.to_bits());
        }
        assert_eq!(a.strat_sum[2 * n + kd_kh].to_bits(), last.to_bits());
        assert_eq!(a.regrets[2 * n + kd_kh].to_bits(), 0.5f32.to_bits());
        assert_eq!(a.strat_sum[2 * n + kd_ks].to_bits(), 0.2f32.to_bits());
        assert_eq!(a.regrets[kd_ks].to_bits(), 0.0f32.to_bits());
        assert_eq!(a.regrets[n + kd_ks].to_bits(), 4.0f32.to_bits());
        assert_eq!(a.regrets[2 * n + kd_ks].to_bits(), 4.0f32.to_bits());
    }
    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        a.locked = true;
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
    }
    pio_cfr_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        assert!(a.strat_sum.iter().all(|&x| x == 0.2));
        assert!(a.regrets.iter().all(|&x| x == 4.0));
    }

    let river_board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut river_cfg = TreeConfig {
        board: river_board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    river_cfg.sizes[0][2].bet = vec![50.0, 100.0];
    let mut river = PioGame::new(Game::new(river_cfg, [&oop, &ip]).unwrap());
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
        a.regrets.fill(4.0);
        a.regrets[r_low] = 0.5;
        a.regrets[r_high] = 0.25;
        let Node::Action(ipn) = &mut a.children[1] else {
            panic!("bet child");
        };
        assert_eq!(ipn.player, 1);
        assert!(river_equal_uses_mask(ipn.player, &ipn.children));
        ipn.strat_sum.fill(0.3);
        ipn.regrets.fill(9.0);
    }
    pio_cfr_set_equal_tree(&mut river.game.root, &river.nodes, &river.game.t.hands, false);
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
            assert_eq!(a.regrets[k * rn + r_low].to_bits(), 0.5f32.to_bits());
        }
        for k in 1..a.actions.len() {
            assert_eq!(a.regrets[k * rn + r_high].to_bits(), 4.0f32.to_bits());
        }
        assert_eq!(a.strat_sum[front * rn + r_low].to_bits(), last.to_bits());
        assert_eq!(a.strat_sum[front * rn + r_high].to_bits(), 0.2f32.to_bits());
        assert_eq!(a.regrets[r_high].to_bits(), 0.25f32.to_bits());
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
                assert_eq!(ipn.regrets[k * ip_n + h].to_bits(), 9.0f32.to_bits());
            }
            assert_eq!(ipn.strat_sum[(ip_act - 1) * ip_n + h].to_bits(), last.to_bits());
            assert_eq!(ipn.regrets[(ip_act - 1) * ip_n + h].to_bits(), 0.0f32.to_bits());
        }
    }
}

/// Bit `0x2000` packs the same `1/n` fronts through `0x14014a630`.
/// Five actions make `1/5` miss the raw f32. Regrets stay the clear-arm
/// numerator. An IP river packs the unscaled `1/(n-1)` fronts.
#[test]
fn pio_cfr_equal_tree_small_strats_packs_the_front() {
    let board = parse_board("Kc Qd 7h").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = vec![20.0, 40.0, 60.0, 80.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
    let n = g.game.t.hands[0].len();
    let kd_kh = g.game.t.hands[0]
        .iter()
        .position(|&h| h == (45, 46) || h == (46, 45))
        .unwrap();
    let n_act = {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        assert_eq!(a.actions.len(), 5);
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
        a.regrets[kd_kh] = 0.5;
        a.actions.len()
    };
    pio_cfr_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands, true);
    let share = 1.0f32 / n_act as f32;
    let mut row = vec![share; n_act];
    quantize_pio_cfr_small(&mut row);
    assert_ne!(row[0].to_bits(), share.to_bits());
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        for k in 0..n_act {
            assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), row[k].to_bits());
            assert_eq!(a.regrets[k * n + kd_kh].to_bits(), 0.5f32.to_bits());
        }
    }

    let river_board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut river_cfg = TreeConfig {
        board: river_board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    river_cfg.sizes[0][2].bet = vec![50.0, 100.0];
    let mut river = PioGame::new(Game::new(river_cfg, [&oop, &ip]).unwrap());
    {
        let Node::Action(a) = &mut river.game.root else {
            panic!("river");
        };
        assert_eq!(a.player, 0);
        let Node::Action(ipn) = &mut a.children[1] else {
            panic!("bet child");
        };
        assert_eq!(ipn.player, 1);
        assert!(river_equal_uses_mask(ipn.player, &ipn.children));
        ipn.strat_sum.fill(0.3);
        ipn.regrets.fill(9.0);
    }
    pio_cfr_set_equal_tree(&mut river.game.root, &river.nodes, &river.game.t.hands, true);
    let Node::Action(a) = &river.game.root else {
        panic!("river");
    };
    let Node::Action(ipn) = &a.children[1] else {
        panic!("bet child");
    };
    let ip_n = river.game.t.hands[1].len();
    let ip_act = ipn.actions.len();
    let mut row = vec![1.0f32 / (ip_act - 1) as f32; ip_act];
    quantize_pio_cfr_small(&mut row);
    for h in 0..ip_n {
        for k in 0..ip_act {
            assert_eq!(ipn.strat_sum[k * ip_n + h].to_bits(), row[k].to_bits());
        }
        for k in 0..ip_act - 1 {
            assert_eq!(ipn.regrets[k * ip_n + h].to_bits(), 9.0f32.to_bits());
        }
        assert_eq!(ipn.regrets[(ip_act - 1) * ip_n + h].to_bits(), 0.0f32.to_bits());
    }
}

/// The `pio_cfr` hand step. `t < 25` clamps at 0.15 pot, `25 <= t < 75`
/// at 0.35 pot, and `t >= 75` does not clamp. A zero side-weight sum is
/// uniform. A zero stored row plays the last action.
#[test]
fn pio_cfr_hand_matches_the_cap_and_the_alt() {
    let mut reg = [0.0f32; 2];
    let mut strat = [0.0f32; 2];
    let lo = f32::from_bits(0x3e19999a);
    let hi = f32::from_bits(0x3eb33333);
    pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 1, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg[0], lo * 100.0);
    assert_eq!(reg[1], 0.0);
    assert_eq!(strat, [1.0, 0.0]);
    pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 24, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg[0], lo * 100.0);
    pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 25, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg[0], hi * 100.0);
    pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 30, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg[0], hi * 100.0);
    pio_cfr_hand(&[0.0, 0.0], &[100.0, 0.0], 0.0, 74, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg[0], hi * 100.0);
    pio_cfr_hand(&[0.0, 0.0], &[100.0, -100.0], 0.0, 75, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg[0], 100.0);
    assert_eq!(reg[1], 0.0);
    assert_eq!(strat, [1.0, 0.0]);
    pio_cfr_hand(&[0.0, 0.0], &[100.0, -100.0], 0.0, 80, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg[0], 100.0);
    let alt = 100.0 + f32::from_bits(0x3d99999a) * 100.0;
    assert!((alt - 107.5).abs() < 1e-3, "{alt}");
    pio_cfr_hand(&[0.0, 0.0], &[0.0, 0.0], 0.0, 80, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg, [0.0, 0.0]);
    assert_eq!(strat, [0.5, 0.5]);
    pio_cfr_hand(&[-4.0, 2.0], &[0.0, 0.0], 0.0, 80, 100.0, 1.0, false, &mut reg, &mut strat);
    assert_eq!(reg[0], 0.0);
    assert_eq!(reg[1], 2.0);
    let played = pio_cfr_played(&[0.0, 0.0, 0.0, 0.0], 2, 2, false);
    assert_eq!(played, vec![0.0, 0.0, 1.0, 1.0]);
    let floored = pio_cfr_played(&[1.2, 9.0], 2, 1, true);
    assert_eq!(floored, vec![1.2, 0.0]);
    let open = pio_cfr_played(&[1.2, 9.0], 2, 1, false);
    assert!(open[1] < 0.0);
}

/// Width 1326 keeps 1324 and 1325 on `vdivss`. Every earlier lane,
/// and a river lane below 1080, multiplies by one `vrcpps` step.
/// The last action is the residual of that product.
#[test]
fn pio_cfr_vector_lane_takes_the_newton_step() {
    assert!(pio_cfr_newton_lane(1326, 1323));
    assert!(!pio_cfr_newton_lane(1326, 1324));
    assert!(!pio_cfr_newton_lane(1326, 1325));
    assert!(pio_cfr_newton_lane(1081, 1079));
    assert!(!pio_cfr_newton_lane(1081, 1080));

    let mut reg = [0.0f32; 2];
    let mut exact = [0.0f32; 2];
    let mut approx = [0.0f32; 2];
    // `2` and `0.23` are a pair whose `vrcpps` step is not `1/sum`.
    pio_cfr_hand(&[0.0, 0.0], &[2.0, 0.23], 0.0, 80, 100.0, 1.0, false, &mut reg, &mut exact);
    pio_cfr_hand(&[0.0, 0.0], &[2.0, 0.23], 0.0, 80, 100.0, 1.0, true, &mut reg, &mut approx);
    assert_ne!(approx[0].to_bits(), exact[0].to_bits());
    assert_eq!(approx[1].to_bits(), (1.0 - approx[0]).to_bits());
    let alt0 = 2.0 + PIO_CFR_ALT * 2.0;
    let sum = alt0 + (0.23 + PIO_CFR_ALT * 0.23);
    let r = rcp_raw(sum);
    let inv = (r + r) - r * (sum * r);
    assert_eq!(approx[0].to_bits(), (alt0 * inv).to_bits());
    assert_ne!(inv.to_bits(), (1.0f32 / sum).to_bits());
}

/// `small_strats on` stores `trunc(x * 65520)` and plays the expansion.
/// The first pass still sees the zero row, so the regrets match the
/// full-precision pass and the stored rows are that result packed.
#[test]
fn pio_cfr_small_strats_packs_the_stored_row() {
    let y = {
        let packed = (0.5f32 * f32::from_bits(0x477f_f000)).trunc() as i32 as u16;
        (packed as f32) * f32::from_bits(0x3780_0801)
    };
    let mut row = [0.5f32, 0.5];
    quantize_pio_cfr_small(&mut row);
    assert_eq!(row[0].to_bits(), y.to_bits());
    let rem = 1.0 - y;
    assert_eq!(row[1].to_bits(), rem.max(0.0).to_bits());
    assert_eq!(y.to_bits(), 0.5f32.to_bits());
    let mut odd = [0.1f32, 0.2, 0.7];
    quantize_pio_cfr_small(&mut odd);
    assert_ne!(odd[0].to_bits(), 0.1f32.to_bits());
    assert_eq!(odd[0].to_bits(), 0x3dcc_ccce);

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
    let mut full = PioGame::new(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
    let mut small = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
    full.iterate_pio_cfr();
    small.iterate_pio_cfr_mode(true);
    let Node::Action(a) = &full.game.root else { panic!("root") };
    let Node::Action(b) = &small.game.root else { panic!("root") };
    assert_eq!(a.regrets, b.regrets);
    let n_act = a.actions.len();
    let n = a.strat_sum.len() / n_act;
    for h in 0..n {
        let mut packed = vec![0.0f32; n_act];
        for i in 0..n_act {
            packed[i] = a.strat_sum[i * n + h];
        }
        quantize_pio_cfr_small(&mut packed);
        for i in 0..n_act {
            assert_eq!(
                b.strat_sum[i * n + h].to_bits(),
                packed[i].to_bits(),
                "action {i} hand {h}"
            );
        }
    }
}

/// `0x140141050` on a fresh river. The OOP root's last child is the bet,
/// so an in-width combo stores `1/n` and regret `1`. A combo index at
/// or past the width is not a lane on that arm and stays 0. IP gathers a zero
/// front, so the counter is 0: regrets `1` on the fronts and `0` on the
/// last, strategy `1/(n-1)` on the fronts. A two-action OOP node whose
/// last child has OOP behind gathers the rebuilt last action. The nuts
/// stay on the zero counter. A weaker unblocked hand stores `1/n` and
/// `1` in every regret lane. A lock is not filled.
#[test]
fn pio_cfr_river_init_uses_the_mask() {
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
    let mut g = PioGame::new(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
    pio_cfr_init(&mut g.game.root, &g.nodes, &g.game.t.hands, false);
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
        let idx = combo_index(c1, c2);
        let (want, regret) = if idx >= width {
            past += 1;
            (0.0f32, 0.0f32)
        } else {
            inside += 1;
            (share, 1.0)
        };
        for k in 0..n_act {
            assert_eq!(root.strat_sum[k * n + h].to_bits(), want.to_bits());
            assert_eq!(root.regrets[k * n + h].to_bits(), regret.to_bits());
        }
    }
    assert_eq!(inside, 1);
    assert_eq!(past, 2);
    let Node::Action(faced) = &root.children[1] else {
        panic!("bet child")
    };
    let ip_n = faced.actions.len();
    let n = faced.strat_sum.len() / ip_n;
    let front = 1.0f32 / (ip_n - 1) as f32;
    let mut acc = 0.0f32;
    for _ in 0..ip_n - 1 {
        acc += front;
    }
    let last = 1.0 - acc;
    for h in 0..n {
        for k in 0..ip_n - 1 {
            assert_eq!(faced.strat_sum[k * n + h].to_bits(), front.to_bits());
            assert_eq!(faced.regrets[k * n + h].to_bits(), 1.0f32.to_bits());
        }
        assert_eq!(faced.strat_sum[(ip_n - 1) * n + h].to_bits(), last.to_bits());
        assert_eq!(faced.regrets[(ip_n - 1) * n + h].to_bits(), 0.0f32.to_bits());
    }

    let wide = Range::parse("KK,22").unwrap();
    let mut primed = PioGame::new(Game::new(cfg, [&wide, &ip]).unwrap());
    {
        let Node::Action(root) = &mut primed.game.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 2);
        match root.children.last_mut() {
            Some(Node::Action(a)) => a.invested = [0.0, 50.0],
            Some(Node::Fold { invested, .. } | Node::Showdown { invested, .. }) => {
                *invested = [0.0, 50.0];
            }
            _ => panic!("last child"),
        }
        root.locked = true;
    }
    pio_cfr_init(&mut primed.game.root, &primed.nodes, &primed.game.t.hands, false);
    let Node::Action(root) = &primed.game.root else {
        panic!("root")
    };
    assert!(root.strat_sum.iter().all(|&s| s == 0.0));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    {
        let Node::Action(root) = &mut primed.game.root else {
            panic!("root")
        };
        root.locked = false;
    }
    pio_cfr_init(&mut primed.game.root, &primed.nodes, &primed.game.t.hands, false);
    let Node::Action(root) = &primed.game.root else {
        panic!("root")
    };
    let n = root.strat_sum.len() / 2;
    let mut kings = 0;
    let mut deuces = 0;
    for (h, &hand) in primed.game.t.hands[0].iter().enumerate() {
        let pair = (hand.0 / 4, hand.1 / 4);
        let zero = pair == (11, 11);
        let (a0, a1, r1) = if zero {
            kings += 1;
            (1.0f32, 0.0f32, 0.0f32)
        } else if pair == (0, 0) {
            deuces += 1;
            (0.5, 0.5, 1.0)
        } else {
            panic!("hand {hand:?}");
        };
        assert_eq!(root.strat_sum[h].to_bits(), a0.to_bits(), "{hand:?}");
        assert_eq!(root.strat_sum[n + h].to_bits(), a1.to_bits(), "{hand:?}");
        assert_eq!(root.regrets[h].to_bits(), 1.0f32.to_bits(), "{hand:?}");
        assert_eq!(root.regrets[n + h].to_bits(), r1.to_bits(), "{hand:?}");
    }
    assert_eq!(kings, 3);
    assert_eq!(deuces, 3);
}

/// River KK vs QQ, all-in. The root and the facing node are locked, so
/// the build fill does not run. A zero row plays the last action, and
/// the first pass calls and bets. QQ folds and checks back. The vector
/// call is the residual `2^-24`, so the two KK lines are not the same
/// pot. After 40 passes three root regrets are `2^-15`, one combo
/// pure-bets, and the other two pure-check. The fold regret on the
/// locked facing node is `0x41b40026`.
#[test]
fn pio_cfr_bets_the_nuts_and_folds() {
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
    let mut g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root")
        };
        root.locked = true;
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child")
        };
        ipn.locked = true;
    }
    for _ in 0..40 {
        g.iterate_pio_cfr();
    }
    assert_eq!(g.iteration, 40);
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert!(root.locked);
    // QQ's vector lanes leave a residual call, so the two lines are
    // not the same pot. After 40 passes the root regrets are these bits.
    assert_eq!(
        root.regrets.iter().map(|r| r.to_bits()).collect::<Vec<_>>(),
        vec![0, 0x3800_0000, 0x3800_0000, 0x3800_0000, 0, 0]
    );
    let n = root.regrets.len() / root.actions.len();
    for h in 0..n {
        let mut sum = 0.0f32;
        for a in 0..root.actions.len() {
            sum += root.strat_sum[a * n + h];
        }
        assert!((sum - 1.0).abs() < 1e-5, "row {h} sums to {sum}");
    }
    let rows: Vec<Vec<u32>> = (0..n)
        .map(|h| {
            (0..root.actions.len())
                .map(|a| root.strat_sum[a * n + h].to_bits())
                .collect()
        })
        .collect();
    // One combo pure-bets and the other two pure-check. The mean bet
    // is `1/3` (`0x3eaaaaab`).
    assert_eq!(
        rows,
        vec![
            vec![0, 0x3f80_0000],
            vec![0x3f80_0000, 0],
            vec![0x3f80_0000, 0],
        ]
    );
    let Node::Action(ipn) = &root.children[1] else {
        panic!("bet child")
    };
    assert!(ipn.locked);
    assert!(matches!(ipn.actions.first(), Some(theta_postflop::tree::Action::Fold)));
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!((fold - 1.0).abs() < 1e-5, "fold {fold}");
    let nh = ipn.regrets.len() / ipn.actions.len();
    // The first cap is `0.15 * pot * mass`. Later passes see the
    // pure root, so the fold regret is not that single product.
    for h in 0..nh {
        assert_eq!(ipn.regrets[h].to_bits(), 0x41b4_0026);
        assert_eq!(ipn.regrets[nh + h], 0.0);
    }
    assert!(ipn.regrets.iter().all(|&r| r >= 0.0));
    let Node::Action(chk) = &root.children[0] else {
        panic!("check child")
    };
    let check = mean_row(&chk.strat_sum, 0, chk.actions.len());
    assert!((check - 1.0).abs() < 1e-5, "check back {check}");
}

/// The fresh facing row is the zero-counter fold. +80 does not cover
/// the showdown loss, so the call is the vector residual `2^-24`.
/// +120 does call. The fold regret
/// is already 1, so the side weights are not both 0 and the row is not
/// the `1/2` fallback. The root's in-width hand starts at `1/2`, so a
/// bet bonus moves it. The child walk finishes first. A check bonus
/// pulls the root the other way.
#[test]
fn pio_cfr_facing_incentive_moves_the_call() {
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
        let mut g = PioGame::new(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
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
            assert!(matches!(ipn.actions.first(), Some(theta_postflop::tree::Action::Fold)));
            if let Some(b) = call_bonus {
                ipn.set_incentives_row(Some(vec![0.0, b]));
            }
        }
        g.iterate_pio_cfr();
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
    let (_, call_low) = once(Some(80.0), None);
    let (_, call_hi) = once(Some(120.0), None);
    let (_, call_neg) = once(Some(-50.0), None);
    // The call is the last action. A zero side weight does not store
    // 0 there: the vector lane writes `1 -` the fold product.
    assert_eq!(call0.to_bits(), 0x3380_0000);
    assert_eq!(call_low.to_bits(), 0x3380_0000, "low {call_low:e}");
    assert!(call_hi > 0.5 && call_hi < 1.0, "call {call_hi}");
    assert_eq!(call_neg.to_bits(), 0x3380_0000);
    assert!(
        (bet_root - bet0).abs() > 1e-4,
        "bet bonus did not move {bet_root} vs {bet0}"
    );
    assert_eq!(call_root.to_bits(), call0.to_bits());
    let mut gcheck = PioGame::new(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
    {
        let Node::Action(root) = &mut gcheck.game.root else {
            panic!("root")
        };
        root.set_incentives_row(Some(vec![10_000.0, 0.0]));
    }
    gcheck.iterate_pio_cfr();
    let Node::Action(root) = &gcheck.game.root else {
        panic!("root")
    };
    let bet_moved = mean_row(&root.strat_sum, 1, root.actions.len());
    assert!(bet_moved < bet0, "check bonus left the bet at {bet_moved}");
    let mut g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root")
        };
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child")
        };
        ipn.set_incentives_row(Some(vec![0.0, 120.0]));
    }
    g.iterate_pio_cfr();
    g.iterate_pio_cfr();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    let Node::Action(ipn) = &root.children[1] else {
        panic!("bet child")
    };
    let call2 = mean_row(&ipn.strat_sum, 1, ipn.actions.len());
    assert!(call2 > 0.5, "second pass {call2}");
}

/// `0x140134d8b`. A lane whose regret sum is ordered and not 0 is
/// action 0 over that sum. +0, −0, and NaN store `1/count`.
#[test]
fn pio_cfr_regret_share_divides_a_nonzero_sum() {
    let rows = [
        3.0f32,
        -0.0,
        f32::NAN,
        1.0,
        1.0,
        0.0,
        1.0,
        -1.0,
    ];
    let out = pio_cfr_regret_share(&rows, 2, 4);
    assert_eq!(out[0].to_bits(), 0.75f32.to_bits());
    assert_eq!(out[1].to_bits(), 0.5f32.to_bits());
    assert_eq!(out[2].to_bits(), 0.5f32.to_bits());
    assert_eq!(out[3].to_bits(), 0.5f32.to_bits());
}

/// Bit 15 scales every regret row by the winning lane and keeps the
/// unscaled fronts as the strategy. A tie stays on action 0. A
/// non-positive numerator becomes 1. A zero max skips the divide.
#[test]
fn pio_cfr_set_strategy_scales_the_regrets() {
    let mut regrets = [1.0f32, 7.0];
    let mut strat = [9.0f32, 9.0];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.2, 0.3], false);
    let scale = 7.0f32 / 0.3f32;
    assert_eq!(regrets[0].to_bits(), (0.2f32 * scale).to_bits());
    assert_eq!(regrets[1].to_bits(), 7.0f32.to_bits());
    assert_eq!(strat[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(strat[1].to_bits(), (1.0 - 0.2f32).to_bits());

    let mut regrets = [2.0f32, 9.0];
    let mut strat = [0.0f32, 0.0];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.4, 0.4], false);
    assert_eq!(regrets[0].to_bits(), 2.0f32.to_bits());
    assert_eq!(regrets[1].to_bits(), 2.0f32.to_bits());
    assert_eq!(strat[0].to_bits(), 0.4f32.to_bits());
    assert_eq!(strat[1].to_bits(), (1.0 - 0.4f32).to_bits());

    let mut regrets = [0.0f32, -1.0];
    let mut strat = [0.0f32, 0.0];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.2, 0.5], false);
    assert_eq!(regrets[0].to_bits(), 0.4f32.to_bits());
    assert_eq!(regrets[1].to_bits(), 1.0f32.to_bits());

    let mut regrets = [f32::NAN, 2.0];
    let mut strat = [0.0f32, 0.0];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.5, 0.1], false);
    assert!(regrets[0].is_nan());
    assert!(regrets[1].is_nan());
    assert_eq!(strat[0].to_bits(), 0.5f32.to_bits());
    assert_eq!(strat[1].to_bits(), (1.0 - 0.5f32).to_bits());

    let mut regrets = [3.0f32, 4.0];
    let mut strat = [1.0f32, 1.0];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.0, -0.5], false);
    assert_eq!(regrets[0].to_bits(), (0.0f32 * 0.0f32).to_bits());
    assert_eq!(regrets[1].to_bits(), (0.0f32 * -0.5f32).to_bits());
    assert_eq!(strat[0].to_bits(), 0.0f32.to_bits());
    assert_eq!(strat[1].to_bits(), 1.0f32.to_bits());

    let mut regrets = [0.25f32, 8.0, 8.0];
    let mut strat = [0.0f32; 3];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.6, 0.6, 0.1], false);
    let scale = 0.25f32 / 0.6f32;
    assert_eq!(regrets[0].to_bits(), (0.6f32 * scale).to_bits());
    assert_eq!(regrets[1].to_bits(), (0.6f32 * scale).to_bits());
    assert_eq!(regrets[2].to_bits(), (0.1f32 * scale).to_bits());
    assert_eq!(strat[0].to_bits(), 0.6f32.to_bits());
    assert_eq!(strat[1].to_bits(), 0.6f32.to_bits());
    assert_eq!(strat[2].to_bits(), (1.0 - (0.6f32 + 0.6f32)).to_bits());

    let mut regrets = [5.0f32, 1.5, 5.0, 4.0];
    let mut strat = [9.0f32; 4];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 2, 1, &[0.2, 0.8], false);
    assert_eq!(regrets[0].to_bits(), 5.0f32.to_bits());
    assert_eq!(regrets[2].to_bits(), 5.0f32.to_bits());
    let scale = 4.0f32 / 0.8f32;
    assert_eq!(regrets[1].to_bits(), (0.2f32 * scale).to_bits());
    assert_eq!(regrets[3].to_bits(), 4.0f32.to_bits());
    assert_eq!(strat[1].to_bits(), 0.2f32.to_bits());
    assert_eq!(strat[3].to_bits(), (1.0 - 0.2f32).to_bits());
    assert_eq!(strat[0].to_bits(), 9.0f32.to_bits());

    let mut regrets = [1.0f32, 3.0];
    let mut strat = [0.0f32, 0.0];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.2, 0.6], true);
    let scale = 3.0f32 / 0.6f32;
    assert_eq!(regrets[0].to_bits(), (0.2f32 * scale).to_bits());
    assert_eq!(regrets[1].to_bits(), (0.6f32 * scale).to_bits());
    let mut packed = [0.2f32, 0.6];
    quantize_pio_cfr_small(&mut packed);
    assert_ne!(packed[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(strat[0].to_bits(), packed[0].to_bits());
    assert_eq!(strat[1].to_bits(), packed[1].to_bits());

    let mut regrets = [1.0f32];
    let mut strat = [1.0f32];
    pio_cfr_set_strategy_hand(&mut regrets, &mut strat, 1, 0, &[0.4], false);
    assert_eq!(regrets[0].to_bits(), 1.0f32.to_bits());
    assert_eq!(strat[0].to_bits(), 1.0f32.to_bits());
}

/// The acting update averages before it stores. `AcKd` shares a card
/// with `AcKc`, so its matchup is 0 and a check incentive does not
/// move it. `AdKs` does not share a card, so the same incentive does.
/// On `AhKhQh` those two combos are one suit class and the stored rows
/// match. A five-card board never enters, so the rows stay split.
#[test]
fn pio_cfr_suit_iso_averages_a_monotone_flop() {
    // `walk` 0 is `pio_cfr`, 1 is `original_pio`.
    let rows = |board: &str, on: bool, walk: u8| {
        let board = parse_board(board).unwrap();
        let street = board.len() - 3;
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][street].bet = vec![100.0];
        cfg.sizes[1][street].bet = vec![100.0];
        let oop = Range::parse("AK").unwrap();
        let ip = Range::parse("AcKc").unwrap();
        let mut g = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
        g.suit_iso = on;
        {
            let Node::Action(root) = &mut g.game.root else {
                panic!("root")
            };
            let mut inc = vec![0.0f32; root.actions.len()];
            inc[0] = 10_000.0;
            root.set_incentives_row(Some(inc));
        }
        if walk == 0 {
            g.iterate_pio_cfr();
        } else {
            g.iterate_original_pio();
        }
        let find = |cards: (u8, u8)| {
            g.game.t.hands[0]
                .iter()
                .position(|&p| p == cards || p == (cards.1, cards.0))
                .expect("hand")
        };
        // AcKd blocks AcKc. AdKs does not. Both are offsuit AK.
        let blocked = find((48, 45));
        let clear = find((49, 47));
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let n_act = root.actions.len();
        let h = root.strat_sum.len() / n_act;
        let row = |hand: usize| -> Vec<f32> {
            (0..n_act)
                .map(|a| root.strat_sum[a * h + hand])
                .collect()
        };
        (row(blocked), row(clear))
    };
    let off = rows("AhKhQh", false, 0);
    let on = rows("AhKhQh", true, 0);
    assert_ne!(off.0, off.1, "blocker did not split the cfr row {off:?}");
    assert_eq!(on.0, on.1, "cfr class mean {on:?}");
    assert_ne!(on.0, off.0, "averaging a dead combo left it unchanged");
    let river_off = rows("AhKhQh2c3d", false, 0);
    let river_on = rows("AhKhQh2c3d", true, 0);
    assert_eq!(river_off, river_on);
    assert_ne!(river_off.0, river_off.1, "river split {river_off:?}");
    let blend_off = rows("AhKhQh", false, 1);
    let blend_on = rows("AhKhQh", true, 1);
    assert_ne!(
        blend_off.0, blend_off.1,
        "blocker did not split the blend {blend_off:?}"
    );
    assert_eq!(blend_on.0, blend_on.1, "blend class mean {blend_on:?}");
}
