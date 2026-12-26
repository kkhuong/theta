//! Tests of `v4_large`.

use super::*;

/// `0x1401960c0`. Front and anchor get the source floats for every
/// action except the last. `x` stays. The last `strat_sum` is `1 - sum`
/// with no floor. A blocked river combo is not a lane.
#[test]
fn v4l_set_strategy_pack_writes_both_ends() {
    let flop = parse_board("KcQd7h").unwrap();
    let hands = [(1u8, 0u8), (3, 2)];
    let mut planes = vec![9.0f32; 8];
    planes[2] = 3.5;
    planes[4] = 4.5;
    let (mut node, mut node_pio) = {
        let a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 2].into(),
            Default::default(),
            vec![0.0; 4].into(),
            vec![0.5; 4].into(),
            100.0,
            [0.0, 0.0],
            flop.clone().into(),
        );
        let a_pio: PioSlot = Some(Box::new(PioNode {
            v4_large: Some(Box::new(V4Large { planes })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    assert!(v4l_set_strategy_pack(
        &mut node,
        &mut node_pio,
        &hands,
        0,
        &[0.2, 0.9]
    ));
    assert!(!v4l_set_strategy_pack(
        &mut node,
        &mut node_pio,
        &hands,
        1,
        &[0.8]
    ));
    let planes = &node_pio
        .as_ref()
        .and_then(|p| p.v4_large.as_ref())
        .unwrap()
        .planes;
    assert_eq!(planes[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(planes[1].to_bits(), 9.0f32.to_bits());
    assert_eq!(planes[2].to_bits(), 3.5f32.to_bits());
    assert_eq!(planes[4].to_bits(), 4.5f32.to_bits());
    assert_eq!(planes[6].to_bits(), 0.2f32.to_bits());
    assert_eq!(planes[7].to_bits(), 9.0f32.to_bits());
    assert_eq!(node.strat_sum[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(node.strat_sum[2].to_bits(), (1.0f32 - 0.2).to_bits());
    assert_eq!(node.strat_sum[1].to_bits(), 0.5f32.to_bits());

    let planes3 = vec![8.0f32; 7];
    let (mut three, mut three_pio) = {
        let a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 3].into(),
            Default::default(),
            vec![0.0; 3].into(),
            vec![0.25; 3].into(),
            100.0,
            [0.0, 0.0],
            flop.into(),
        );
        let a_pio: PioSlot = Some(Box::new(PioNode {
            v4_large: Some(Box::new(V4Large { planes: planes3 })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    assert!(v4l_set_strategy_pack(
        &mut three,
        &mut three_pio,
        &hands[..1],
        0,
        &[0.6, 0.6, 0.1]
    ));
    let planes3 = &three_pio
        .as_ref()
        .and_then(|p| p.v4_large.as_ref())
        .unwrap()
        .planes;
    assert_eq!(planes3[0].to_bits(), 0.6f32.to_bits());
    assert_eq!(planes3[5].to_bits(), 0.6f32.to_bits());
    assert_eq!(planes3[1].to_bits(), 0.6f32.to_bits());
    assert_eq!(planes3[6].to_bits(), 0.6f32.to_bits());
    assert_eq!(planes3[2].to_bits(), 8.0f32.to_bits());
    assert_eq!(planes3[3].to_bits(), 8.0f32.to_bits());
    assert_eq!(planes3[4].to_bits(), 8.0f32.to_bits());
    assert_eq!(three.strat_sum[0].to_bits(), 0.6f32.to_bits());
    assert_eq!(three.strat_sum[1].to_bits(), 0.6f32.to_bits());
    assert_eq!(
        three.strat_sum[2].to_bits(),
        (1.0f32 - (0.6 + 0.6)).to_bits()
    );

    let river = parse_board("KcQd7h4s2c").unwrap();
    let ks = theta_postflop::cards::parse_card("Ks").unwrap();
    let kd = theta_postflop::cards::parse_card("Kd").unwrap();
    let kc = theta_postflop::cards::parse_card("Kc").unwrap();
    let river_hands = [(ks, kd), (kc, kd)];
    let river_planes = vec![1.0f32; 8];
    let (mut river_node, mut river_node_pio) = {
        let a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 2].into(),
            Default::default(),
            vec![0.0; 4].into(),
            vec![0.5; 4].into(),
            100.0,
            [0.0, 0.0],
            river.into(),
        );
        let a_pio: PioSlot = Some(Box::new(PioNode {
            v4_large: Some(Box::new(V4Large {
                planes: river_planes,
            })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    assert!(v4l_set_strategy_pack(
        &mut river_node,
        &mut river_node_pio,
        &river_hands,
        0,
        &[0.25, 0.5]
    ));
    assert!(!v4l_set_strategy_pack(
        &mut river_node,
        &mut river_node_pio,
        &river_hands,
        1,
        &[0.25, 0.5]
    ));
    let river_planes = &river_node_pio
        .as_ref()
        .and_then(|p| p.v4_large.as_ref())
        .unwrap()
        .planes;
    assert_eq!(river_planes[0].to_bits(), 0.25f32.to_bits());
    assert_eq!(river_planes[1].to_bits(), 1.0f32.to_bits());
    assert_eq!(river_planes[6].to_bits(), 0.25f32.to_bits());
    assert_eq!(river_planes[7].to_bits(), 1.0f32.to_bits());
    assert_eq!(river_planes[2].to_bits(), 1.0f32.to_bits());
    assert_eq!(river_node.strat_sum[1].to_bits(), 0.5f32.to_bits());
    if let Some(p) = river_node_pio.as_mut() {
        p.v4_large = None;
    }
    assert!(!v4l_set_strategy_pack(
        &mut river_node,
        &mut river_node_pio,
        &river_hands,
        0,
        &[0.25, 0.5]
    ));
}

/// Bit 30's expand copies the anchor. An equal fill is `1/n` on every
/// lane below the width, and two actions rebuild row 1 as `1 - anchor`.
/// KK against QQ on this river, and AA against KK on the flop and the
/// turn, leave a positive dot, so `+0 / dot` is +0. Three treys that
/// share 3c conflict on every pair, and AA on this river sits past the
/// width, so those dots are +0 and the quotient is NaN. A NaN anchor
/// is not a finite expand.
#[test]
fn v4l_line_quotient_dots_the_anchor_planes() {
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
        let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
        v4l_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let q = v4l_line_quotient(a, &g.nodes.get(a.id), &g.game.t.hands).unwrap();
        q
    };
    assert_eq!(
        quot("Kc Qd 7h 4s 2c", 2, "KK", "QQ").to_bits(),
        0.0f64.to_bits()
    );
    assert_eq!(
        quot("Kc Qd 7h 4s 2c", 2, "33", "33").to_bits(),
        0.0f64.to_bits()
    );
    assert!(quot("Kc Qd 7h 4s 2c", 2, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
    assert!(quot("Kc Qd 7h 4s 2c", 2, "AA", "AA").is_nan());
    assert_eq!(quot("Ac Kd 2h", 0, "AA", "KK").to_bits(), 0.0f64.to_bits());
    assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
    assert_eq!(
        quot("Ac Kd 2h 4s", 1, "AA", "KK").to_bits(),
        0.0f64.to_bits()
    );
    assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());

    let board = parse_board("Ac Kd 2h").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = vec![100.0];
    let oop = Range::parse("AA").unwrap();
    let ip = Range::parse("KK").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    v4l_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
    let Node::Action(a) = &mut g.game.root else {
        panic!("root");
    };
    let n = g.game.t.hands[0].len();
    g.nodes
        .slot(a.id)
        .as_mut()
        .and_then(|p| p.v4_large.as_mut())
        .unwrap()
        .planes[(2 * 2 - 1) * n] = f32::NAN;
    assert!(v4l_line_quotient(a, &g.nodes.get(a.id), &g.game.t.hands).is_none());
}

/// Two actions count every lane below the width: row 1 is `1 - anchor`.
/// Three actions drop a lane only when both anchors on it are `+0`.
#[test]
fn v4l_diff_lane_count_drops_a_zero_pair() {
    let board = parse_board("Ac Kd 2h").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = vec![50.0, 100.0];
    let oop = Range::parse("AA").unwrap();
    let ip = Range::parse("KK").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    v4l_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
    let Node::Action(a) = &mut g.game.root else {
        panic!("root");
    };
    let width = hand_width(&a.board) as u32;
    assert_eq!(
        v4l_diff_lane_count(a, &g.nodes.get(a.id), &g.game.t.hands),
        Some(width)
    );
    let n = g.game.t.hands[0].len();
    let n_act = a.actions.len();
    assert!(n_act >= 3);
    let mut a_slot = g.nodes.slot(a.id);
    let planes = &mut a_slot
        .as_mut()
        .and_then(|p| p.v4_large.as_mut())
        .unwrap()
        .planes;
    planes[(2 * n_act - 1) * n] = 0.0;
    planes[2 * n_act * n] = 0.0;
    assert_eq!(
        v4l_diff_lane_count(a, &a_slot, &g.game.t.hands),
        Some(width - 1)
    );
}

/// `set_equal_strats` on `v4_large`: every live lane becomes f32 `1/n`
/// on the front, the anchor, and every `strat_sum` action, and `x` is 0.
/// A live combo past 1080 is still a lane. A lock zeros `x` only.
/// A nonzero mask byte keeps the front, the anchor, and `strat_sum`.
#[test]
fn v4l_equal_tree_fills_front_and_anchor() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board: board.clone(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    let n = g.game.t.hands[0].len();
    let n_act = 3;
    let share = 1.0f32 / n_act as f32;
    let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let kd_kh = find(&g.game.t.hands[0], 45, 46);
    let kd_ks = find(&g.game.t.hands[0], 45, 47);
    assert!(combo_index(45, 46) < 1081);
    assert!(combo_index(45, 47) >= 1081);

    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        assert_eq!(a.actions.len(), n_act);
        a.strat_sum.fill(0.0);
        for h in 0..n {
            a.strat_sum[n + h] = 1.0;
        }
        g.nodes
            .slot(a.id)
            .get_or_insert_with(Default::default)
            .v4_large = Some(Box::new(dirty_v4l(n, n_act)));
    }
    let ip_before = {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child");
        };
        assert!(ipn.actions.len() >= 2);
        ipn.strat_sum.fill(0.2);
        g.nodes
            .slot(ipn.id)
            .get_or_insert_with(Default::default)
            .v4_large = Some(Box::new(dirty_v4l(
            g.game.t.hands[1].len(),
            ipn.actions.len(),
        )));
        ipn.strat_sum.clone()
    };
    v4l_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let planes = &v4l_of(&g.nodes, a.id).unwrap().planes;
        assert_hand_filled(planes, &a.strat_sum, n_act, n, kd_kh, share);
        assert_hand_filled(planes, &a.strat_sum, n_act, n, kd_ks, share);
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let ip_n = g.game.t.hands[1].len();
        let ip_act = ipn.actions.len();
        let ip_share = 1.0f32 / ip_act as f32;
        let qh_qs = find(&g.game.t.hands[1], 42, 43);
        assert_hand_filled(
            &v4l_of(&g.nodes, ipn.id).unwrap().planes,
            &ipn.strat_sum,
            ip_act,
            ip_n,
            qh_qs,
            ip_share,
        );
        assert_ne!(ipn.strat_sum, ip_before);
    }

    // A locked node zeros `x` on every live lane, including a combo past 1080.
    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        a.locked = true;
        g.nodes
            .slot(a.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(vec![0; NUM_COMBOS]);
        a.strat_sum.fill(0.25);
        g.nodes
            .slot(a.id)
            .get_or_insert_with(Default::default)
            .v4_large = Some(Box::new(dirty_v4l(n, n_act)));
    }
    v4l_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let planes = &v4l_of(&g.nodes, a.id).unwrap().planes;
        assert!(a.strat_sum.iter().all(|&x| x == 0.25));
        assert_eq!(planes[kd_kh].to_bits(), 0.9f32.to_bits());
        assert_eq!(
            planes[(2 * n_act - 1) * n + kd_kh].to_bits(),
            0.7f32.to_bits()
        );
        assert_eq!(planes[(n_act - 1) * n + kd_kh].to_bits(), 0);
        assert_eq!(planes[kd_ks].to_bits(), 0.9f32.to_bits());
        assert_eq!(
            planes[(2 * n_act - 1) * n + kd_ks].to_bits(),
            0.7f32.to_bits()
        );
        assert_eq!(planes[(n_act - 1) * n + kd_ks].to_bits(), 0);
        assert_eq!(a.strat_sum[kd_ks].to_bits(), 0.25f32.to_bits());
    }

    // Nonzero mask bytes keep the front, the anchor, and `strat_sum`.
    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        a.locked = false;
        let mut mask = vec![0u8; NUM_COMBOS];
        let pos = river_strength_pos(&a.board);
        mask[pos[combo_index(45, 46)] as usize] = 1;
        g.nodes
            .slot(a.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(mask);
        a.strat_sum.fill(0.25);
        g.nodes
            .slot(a.id)
            .get_or_insert_with(Default::default)
            .v4_large = Some(Box::new(dirty_v4l(n, n_act)));
    }
    v4l_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
    {
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let planes = &v4l_of(&g.nodes, a.id).unwrap().planes;
        assert_eq!(planes[kd_kh].to_bits(), 0.9f32.to_bits());
        assert_eq!(
            planes[(2 * n_act - 1) * n + kd_kh].to_bits(),
            0.7f32.to_bits()
        );
        assert_eq!(a.strat_sum[kd_kh].to_bits(), 0.25f32.to_bits());
        assert_eq!(planes[(n_act - 1) * n + kd_kh].to_bits(), 0);
        let kh_ks = find(&g.game.t.hands[0], 46, 47);
        assert!(combo_index(46, 47) >= 1081);
        assert_hand_filled(planes, &a.strat_sum, n_act, n, kh_ks, share);
    }
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child");
        };
        let ip_n = g.game.t.hands[1].len();
        let ip_act = ipn.actions.len();
        let mut mask = vec![1u8; NUM_COMBOS];
        let pos = river_strength_pos(&ipn.board);
        mask[pos[combo_index(42, 43)] as usize] = 0;
        ipn.locked = false;
        g.nodes
            .slot(ipn.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(mask);
        ipn.strat_sum.fill(0.2);
        g.nodes
            .slot(ipn.id)
            .get_or_insert_with(Default::default)
            .v4_large = Some(Box::new(dirty_v4l(ip_n, ip_act)));
    }
    v4l_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
    {
        let Node::Action(root) = &g.game.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child");
        };
        let ip_n = g.game.t.hands[1].len();
        let ip_act = ipn.actions.len();
        let qh_qs = find(&g.game.t.hands[1], 42, 43);
        let qc_qh = find(&g.game.t.hands[1], 40, 42);
        let planes = &v4l_of(&g.nodes, ipn.id).unwrap().planes;
        assert_hand_filled(
            planes,
            &ipn.strat_sum,
            ip_act,
            ip_n,
            qh_qs,
            1.0 / ip_act as f32,
        );
        assert_eq!(planes[qc_qh].to_bits(), 0.9f32.to_bits());
        assert_eq!(
            planes[(2 * ip_act - 1) * ip_n + qc_qh].to_bits(),
            0.7f32.to_bits()
        );
        assert_eq!(planes[(ip_act - 1) * ip_n + qc_qh].to_bits(), 0);
        assert_eq!(ipn.strat_sum[qc_qh].to_bits(), 0.2f32.to_bits());
    }

    // Seventeen actions never allocate planes. A locked node stores nothing.
    let mut wide = theta_postflop::tree::ActionNode::new(
        0,
        vec![theta_postflop::tree::Action::Check; 17].into(),
        Default::default(),
        vec![].into(),
        vec![0.25; 17 * 2].into(),
        0.0,
        [0.0, 0.0],
        board.clone().into(),
    );
    let wide_hands = [(45u8, 46u8), (45, 47)];
    let mut wide_pio: PioSlot = None;
    v4l_equal_action(&mut wide, &mut wide_pio, &wide_hands);
    assert!(wide_pio.as_ref().is_none_or(|p| p.v4_large.is_none()));
    let wide_share = 1.0f32 / 17.0;
    for k in 0..17 {
        assert_eq!(wide.strat_sum[k * 2].to_bits(), wide_share.to_bits());
        assert_eq!(wide.strat_sum[k * 2 + 1].to_bits(), wide_share.to_bits());
    }
    wide.locked = true;
    wide.strat_sum.fill(0.25);
    v4l_equal_action(&mut wide, &mut wide_pio, &wide_hands);
    assert!(wide.strat_sum.iter().all(|&x| x == 0.25));
}

/// Check, half pot, pot. KK prefers the pot-sized bet. QQ still folds.
/// Regrets stay zero.
#[test]
fn v4_small_prefers_the_larger_bet() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 400.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0];
    cfg.sizes[1][2].bet = vec![50.0, 100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 3);
    assert!(g.nodes.has(root.id, |p| p.v4.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let check = mean_row(&root.strat_sum, 0, 3);
    let pot_bet = mean_row(&root.strat_sum, 2, 3);
    assert!(check < 0.25, "check {check}");
    assert!(pot_bet > 0.5, "pot bet {pot_bet}");
    let Node::Action(ipn) = &root.children[2] else {
        panic!("pot-bet child")
    };
    assert!(matches!(
        ipn.actions.first(),
        Some(theta_postflop::tree::Action::Fold)
    ));
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.6, "fold {fold}");
}

/// Check plus bets of 50, 100, and 150. Calling the largest wins the most,
/// so KK moves onto that action and QQ folds it. Regrets stay zero.
#[test]
fn v4_small_prefers_the_largest_bet() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 400.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0];
    cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 4);
    assert!(g.nodes.has(root.id, |p| p.v4.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let means: Vec<f32> = (0..4).map(|i| mean_row(&root.strat_sum, i, 4)).collect();
    assert!(means[0] < 0.25, "check {means:?}");
    assert!(means[3] > 0.4, "largest {means:?}");
    let Node::Action(ipn) = &root.children[3] else {
        panic!("largest-bet child")
    };
    assert!(matches!(
        ipn.actions.first(),
        Some(theta_postflop::tree::Action::Fold)
    ));
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.6, "fold {fold}");
}

/// Check plus bets of 50, 100, 150, and 200. The five-action scalar loop
/// moves KK onto the largest bet and QQ onto the fold. Regrets stay zero.
#[test]
fn v4_small_prefers_the_largest_of_five() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 500.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0, 200.0];
    cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0, 200.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 5);
    assert!(g.nodes.has(root.id, |p| p.v4.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let means: Vec<f32> = (0..5).map(|i| mean_row(&root.strat_sum, i, 5)).collect();
    assert!(means[0] < 0.25, "check {means:?}");
    assert!(means[4] > 0.35, "largest {means:?}");
    let Node::Action(ipn) = &root.children[4] else {
        panic!("largest-bet child")
    };
    assert!(matches!(
        ipn.actions.first(),
        Some(theta_postflop::tree::Action::Fold)
    ));
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.6, "fold {fold}");
}

/// Check plus seven bets. Eight actions take the vector body of
/// `0x1401728e0`. KK moves onto the largest bet and QQ folds it.
/// Regrets stay zero.
#[test]
fn v4_small_prefers_the_largest_of_eight() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 900.0,
        ..Default::default()
    };
    let bets: Vec<f64> = (1..=7).map(|i| i as f64 * 50.0).collect();
    cfg.sizes[0][2].bet = bets.clone();
    cfg.sizes[1][2].bet = bets;
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 8);
    assert!(g.nodes.has(root.id, |p| p.v4.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let means: Vec<f32> = (0..8).map(|i| mean_row(&root.strat_sum, i, 8)).collect();
    assert!(means[0] < 0.25, "check {means:?}");
    assert!(means[7] > 0.25, "largest {means:?}");
    let Node::Action(ipn) = &root.children[7] else {
        panic!("largest-bet child")
    };
    assert!(matches!(
        ipn.actions.first(),
        Some(theta_postflop::tree::Action::Fold)
    ));
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.5, "fold {fold}");
}

/// River KK vs QQ, one pot-sized bet, two-action v4 large.
/// The front row moves on the first iteration. Regrets stay zero.
/// A locked root keeps its row. The two EVs sum to the pot.
#[test]
fn v4_large_bets_the_nuts_and_folds() {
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
    g.iterate_v4_large();
    let (bet, fold) = {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        assert!(g.nodes.has(root.id, |p| p.v4_large.is_some()));
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child")
        };
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        (bet, fold)
    };
    assert!(bet > 0.6, "bet {bet}");
    assert!(fold > 0.6, "fold {fold}");
    for _ in 0..20 {
        g.iterate_v4_large();
    }
    let (frozen, ev) = {
        let ev = g.ev();
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        assert!(bet > 0.8, "bet after 21 {bet}");
        (root.strat_sum.clone(), ev)
    };
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root")
        };
        root.locked = true;
    }
    for _ in 0..4 {
        g.iterate_v4_large();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.strat_sum, frozen);
    assert!(root.regrets.iter().all(|&r| r == 0.0));
}

/// Fronts the inline body writes, and which actions it computes.
///
/// Seventeen stores `0..11` only. Eighteen also stores 16. Twenty stores
/// 16, 17, and 18. Twenty-one stores `0..11` only. Twenty-four computes
/// `0..15` and stores `0..11`. The four-wide remainder uses `vrcpps`;
/// a low-three-bit count of 1, 2, or 3 uses the exact divide.
#[test]
fn v4l_over_store_mask_matches_the_unrolled_tail() {
    for k in 0..12 {
        assert!(v4l_over_stores(k, 17), "{k}");
        assert!(v4l_over_stores(k, 21), "{k}");
        assert!(v4l_over_stores(k, 24), "{k}");
    }
    for k in 12..17 {
        assert!(!v4l_over_stores(k, 17), "{k}");
    }
    for k in 12..21 {
        assert!(!v4l_over_stores(k, 21), "{k}");
    }
    assert!(v4l_over_stores(16, 18));
    assert!(!v4l_over_stores(12, 18));
    assert!(!v4l_over_stores(17, 18));
    assert!(v4l_over_stores(16, 19) && v4l_over_stores(17, 19));
    assert!(!v4l_over_stores(18, 19));
    assert!(v4l_over_stores(16, 20));
    assert!(v4l_over_stores(17, 20));
    assert!(v4l_over_stores(18, 20));
    assert!(!v4l_over_stores(12, 20));
    assert!(!v4l_over_stores(19, 20));
    assert!(v4l_over_stores(20, 22));
    assert!(!v4l_over_stores(16, 22));
    for k in 0..16 {
        assert!(v4l_over_computed(k, 24), "{k}");
    }
    for k in 16..24 {
        assert!(!v4l_over_computed(k, 24), "{k}");
        assert!(!v4l_over_stores(k, 24), "{k}");
    }
    assert!(!v4l_over_computed(16, 25));
    assert!(!v4l_over_computed(23, 25));
    assert!(v4l_over_computed(24, 25));
    assert!(!v4l_over_stores(24, 25));
    assert!(v4l_over_vector_rcp(0, 17));
    assert!(!v4l_over_vector_rcp(16, 17));
    assert!(v4l_over_vector_rcp(19, 20));
    assert!(v4l_over_vector_rcp(16, 21));
    assert!(!v4l_over_vector_rcp(20, 21));
}

/// Check plus sixteen bets. The walk allocates planes and stores fronts
/// `0..11`. Actions `12..15` stay at `1/17`. Regrets stay zero.
/// `set_equal` still does not allocate this width.
#[test]
fn v4_large_seventeen_stores_the_first_twelve_fronts() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 500.0,
        ..Default::default()
    };
    let bets: Vec<f64> = (1..=16).map(|i| i as f64 * 10.0).collect();
    cfg.sizes[0][2].bet = bets.clone();
    cfg.sizes[1][2].bet = bets;
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    g.iterate_v4_large();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    let n_act = root.actions.len();
    assert_eq!(n_act, 17, "{:?}", root.actions);
    assert!(g.nodes.has(root.id, |p| p.v4_large.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let n = g.game.t.hands[0].len();
    let planes = &v4l_of(&g.nodes, root.id).unwrap().planes;
    let share = 1.0f32 / 17.0;
    let mut moved = false;
    for h in 0..n {
        for k in 12..16 {
            assert_eq!(
                planes[k * n + h].to_bits(),
                share.to_bits(),
                "hole action {k} hand {h}"
            );
        }
        if root.strat_sum[h] != 0.0 && planes[h].to_bits() != share.to_bits() {
            assert_ne!(planes[(n_act - 1) * n + h], 0.0);
            moved = true;
        }
    }
    assert!(moved, "no live front moved off 1/17");
}

/// A nonzero mask byte leaves that combo on the fresh row. Another
/// combo in the same node moves. The node itself is not locked.
#[test]
// Indexed on purpose: the index also addresses the flat `action * hands + hand` rows.
#[allow(clippy::needless_range_loop)]
fn v4_large_partial_lock_keeps_the_frozen_combo() {
    let board = parse_board("Kc 7h 2d 9s").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][1].bet = vec![100.0];
    cfg.sizes[1][1].bet = vec![100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
    let (c1, c2) = g.game.t.hands[0][0];
    let frozen = combo_index(c1, c2);
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root")
        };
        let mut mask = vec![0u8; NUM_COMBOS];
        mask[frozen] = 1;
        g.nodes
            .slot(root.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(mask);
        root.locked = false;
    }
    g.iterate_v4_large();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert!(!root.locked);
    assert_eq!(root.actions.len(), 2);
    let n = g.game.t.hands[0].len();
    let planes = &v4l_of(&g.nodes, root.id).unwrap().planes;
    let share = 0.5f32;
    assert_eq!(planes[0].to_bits(), share.to_bits(), "frozen front");
    assert_eq!(planes[n].to_bits(), 0, "frozen x");
    let mut moved = false;
    for h in 1..n {
        if root.strat_sum[h] != 0.0 && planes[h].to_bits() != share.to_bits() {
            moved = true;
        }
    }
    assert!(moved, "no unlocked combo moved");

    let mut small = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    {
        let Node::Action(root) = &mut small.game.root else {
            panic!("root")
        };
        let mut mask = vec![0u8; NUM_COMBOS];
        mask[frozen] = 1;
        small
            .nodes
            .slot(root.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(mask);
    }
    small.iterate_v4_small();
    let Node::Action(root) = &small.game.root else {
        panic!("root")
    };
    let row = v4_of(&small.nodes, root.id).unwrap();
    assert_eq!(row.front_word[0], 65535);
    assert_eq!(row.front_byte[0], 0);
    assert_eq!(row.bf[0], 0);
    assert!(
        row.front_word[1..].iter().any(|&w| w != 65535) || row.bf[1] != 0,
        "unlocked small hand stayed even"
    );
}

/// A free hand on a partially locked node uses the inline body, so its
/// front is not the callee's front. Check/bet is two actions. Check
/// plus four bets is five. Hand 0 stays frozen in the locked tree.
#[test]
fn v4_large_partial_lock_free_hand_uses_the_inline_body() {
    fn front(bets: &[f64], lock: bool) -> u32 {
        let board = parse_board("Kc 7h 2d 9s").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 500.0,
            ..Default::default()
        };
        cfg.sizes[0][1].bet = bets.to_vec();
        cfg.sizes[1][1].bet = bets.to_vec();
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
        if lock {
            let (c1, c2) = g.game.t.hands[0][0];
            let frozen = combo_index(c1, c2);
            let Node::Action(root) = &mut g.game.root else {
                panic!("root")
            };
            let mut mask = vec![0u8; NUM_COMBOS];
            mask[frozen] = 1;
            g.nodes
                .slot(root.id)
                .get_or_insert_with(Default::default)
                .combo_lock = Some(mask);
            root.locked = false;
        }
        g.iterate_v4_large();
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert!(!root.locked);
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let n = g.game.t.hands[0].len();
        assert!(n > 1, "hand count {n}");
        let planes = &v4l_of(&g.nodes, root.id).unwrap().planes;
        if lock {
            let share = 1.0 / root.actions.len() as f32;
            assert_eq!(planes[0].to_bits(), share.to_bits(), "frozen front");
        }
        planes[1].to_bits()
    }
    let two = [100.0];
    let five = [10.0, 20.0, 30.0, 40.0];
    assert_ne!(front(&two, false), front(&two, true), "two-action callee");
    assert_ne!(
        front(&five, false),
        front(&five, true),
        "five-action callee"
    );
}

/// Width at least 8 stores every lane with raw `vrsqrtps` and `vrcpps`.
/// A flop lane is the combo index. A river lane is the strength
/// position, so KsKh (combo index past 1081) is stored. The exact
/// `1/sqrt` and `q_adjust` product is a different bit pattern.
#[test]
fn v4_large_raw_lane_uses_vrsqrtps() {
    fn raw_and_exact(v0: f32, v1: f32) -> (u32, u32) {
        let c02 = f32::from_bits(0x3e4ccccc);
        let c01 = f32::from_bits(0x3c23d70a);
        let c099 = f32::from_bits(0x3f7d70a4);
        let add = f32::from_bits(0x3ba3d70a);
        let scale = f32::from_bits(0x3e75c28f);
        let div = 0.5f32;
        let w = 0.5f32;
        let dot = w * v0 + w * v1;
        let mut sum_raw = 0.0f32;
        let mut sum_exact = 0.0f32;
        let mut adj_raw = [0.0f32; 2];
        let mut adj_exact = [0.0f32; 2];
        for (k, v) in [v0, v1].into_iter().enumerate() {
            let d = v - dot;
            let x = c02 * d * d;
            let q_raw = c099 * w * (1.0 + scale * d * rsqrt_raw(x + c01)) + add;
            let q_exact = c099 * w * (1.0 + scale * d * rsqrt_approx(x + c01)) + add;
            adj_raw[k] = bitlog(q_raw, div * rcp_raw(q_raw));
            adj_exact[k] = q_adjust(q_exact);
            sum_raw += adj_raw[k];
            sum_exact += adj_exact[k];
        }
        (
            (adj_raw[0] * rcp_raw(sum_raw)).to_bits(),
            (adj_exact[0] / sum_exact).to_bits(),
        )
    }
    fn run(board: &[u8], oop: (u8, u8), ip: (u8, u8), v0: f32, v1: f32) -> u32 {
        let (mut a, mut a_pio) = {
            let a = theta_postflop::tree::ActionNode::new(
                0,
                vec![theta_postflop::tree::Action::Check; 2].into(),
                Default::default(),
                vec![0.0; 2].into(),
                vec![0.25; 2].into(),
                100.0,
                [0.0, 0.0],
                board.to_vec().into(),
            );
            let a_pio: PioSlot = Some(Box::new(PioNode {
                v4_large: Some(Box::new(v4l_fresh(1, 2))),
                ..Default::default()
            }));
            (a, a_pio)
        };
        let g = Tables {
            hands: [vec![oop], vec![ip]],
            weights: [vec![1.0], vec![1.0]],
            same: [vec![-1], vec![-1]],
            card_hands: [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]],
            suit_perm: [vec![], vec![]],
            sym: [false; 6],
            root_cards: 5,
            fast_iso: false,
            bunching: None,
        };
        v4l_update(
            &mut a,
            &mut a_pio,
            &[vec![f64::from(v0)], vec![f64::from(v1)]],
            &g,
            &[1.0],
            1.0,
            &[1.0],
        );
        a.strat_sum[0].to_bits()
    }
    let (raw, exact) = raw_and_exact(1.0, 5.0);
    assert_ne!(raw, exact);
    let flop = parse_board("Kc Qd 7h").unwrap();
    assert_eq!(hand_width(&flop), 1326);
    assert!(combo_index(1, 0) < 1326);
    assert_eq!(run(&flop, (1, 0), (3, 2), 1.0, 5.0), raw);

    let river = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let ks_kh = (47u8, 46u8);
    let width = hand_width(&river) as usize;
    let at = river_strength_pos(&river)[combo_index(ks_kh.0, ks_kh.1)] as usize;
    assert!(combo_index(ks_kh.0, ks_kh.1) >= width);
    assert!(at < width);
    assert_eq!(run(&river, ks_kh, (3, 2), 1.0, 5.0), raw);
    assert_ne!(run(&river, ks_kh, (3, 2), 1.0, 5.0), exact);
}

/// Five actions. Lanes below `width & !7` take raw `vrsqrtps` and
/// `vrcpps` of the sum. The lanes from there to the width take the
/// Newton remainder. KsKh's combo index is past 1081 and its strength
/// position is the remainder lane.
#[test]
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn v4_large_wide_lane_splits_on_width() {
    let vals = [1.0f32, 2.0, 3.0, 4.0, 8.0];
    let scale = f32::from_bits(0x3e75c28f);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c01 = f32::from_bits(0x3c23d70a);
    let c099 = f32::from_bits(0x3f7d70a4);
    let floor_w = f32::from_bits(0x358637bd);
    let tiny = f32::from_bits(0x2b8cbccc);
    let share = 1.0f32 / 5.0;
    let add = c01 * share;
    let mut dot = 0.0f32;
    for &v in &vals {
        dot += share * v;
    }
    let front = |vector: bool| {
        let mut sum = 0.0f32;
        let mut adj0 = 0.0f32;
        for (k, &v) in vals.iter().enumerate() {
            let d = v - dot;
            let x = c02 * d * d;
            let y = if vector {
                rsqrt_raw(x + c01)
            } else {
                rsqrt_newton(x + c01)
            };
            let inner = if vector {
                scale.mul_add(d * y, 1.0)
            } else if k < 4 {
                (d * scale).mul_add(y, 1.0)
            } else {
                d.mul_add(scale * y, 1.0)
            };
            let weighed = share * inner;
            let q = if vector {
                weighed.mul_add(c099, add)
            } else {
                weighed.max(floor_w).mul_add(c099, add)
            };
            let adj = if vector {
                bitlog(q, share * rcp_raw(q))
            } else if !(q > tiny) {
                q.max(tiny)
            } else if k < 4 {
                bitlog(q, rcp_newton(q * 5.0)).max(tiny)
            } else {
                bitlog(q, 1.0 / (q * 5.0)).max(tiny)
            };
            if k == 0 {
                adj0 = adj;
            }
            sum += adj;
        }
        if vector {
            adj0 * rcp_raw(sum)
        } else {
            adj0 / sum
        }
    };
    let raw = front(true);
    let tail = front(false);
    assert_ne!(raw.to_bits(), tail.to_bits());
    let run = |board: &[u8], oop: (u8, u8)| {
        let (mut a, mut a_pio) = {
            let a = theta_postflop::tree::ActionNode::new(
                0,
                vec![theta_postflop::tree::Action::Check; 5].into(),
                Default::default(),
                vec![0.0; 5].into(),
                vec![0.25; 5].into(),
                100.0,
                [0.0, 0.0],
                board.to_vec().into(),
            );
            let a_pio: PioSlot = Some(Box::new(PioNode {
                v4_large: Some(Box::new(v4l_fresh(1, 5))),
                ..Default::default()
            }));
            (a, a_pio)
        };
        let g = Tables {
            hands: [vec![oop], vec![(3, 2)]],
            weights: [vec![1.0], vec![1.0]],
            same: [vec![-1], vec![-1]],
            card_hands: [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]],
            suit_perm: [vec![], vec![]],
            sym: [false; 6],
            root_cards: 5,
            fast_iso: false,
            bunching: None,
        };
        let cols: Vec<Vec<f64>> = vals.iter().map(|&v| vec![f64::from(v)]).collect();
        v4l_update_wide(&mut a, &mut a_pio, &cols, &g, &[1.0], 1.0, &[1.0]);
        a.strat_sum[0].to_bits()
    };
    let flop = parse_board("Kc Qd 7h").unwrap();
    assert_eq!(hand_width(&flop) & !7, 1320);
    assert!(combo_index(1, 0) < 1320);
    assert!(combo_index(51, 50) >= 1320);
    assert_eq!(run(&flop, (1, 0)), raw.to_bits());
    assert_eq!(run(&flop, (51, 50)), tail.to_bits());

    let river = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let width = hand_width(&river) as usize;
    let strength = river_strength_pos(&river);
    let kd_kh = (46u8, 45u8);
    let ks_kh = (47u8, 46u8);
    let at_vec = strength[combo_index(kd_kh.0, kd_kh.1)] as usize;
    let at_tail = strength[combo_index(ks_kh.0, ks_kh.1)] as usize;
    assert!(at_vec < width & !7);
    assert!(at_tail >= width & !7 && at_tail < width);
    assert!(combo_index(ks_kh.0, ks_kh.1) >= width);
    assert_eq!(run(&river, kd_kh), raw.to_bits());
    assert_eq!(run(&river, ks_kh), tail.to_bits());
}

/// `t < 6` with a per-action incentive shifts each child by
/// `gate * incentive` before the strategy store, then the inline body
/// stores the row. The no-incentive row is the raw callee, so a
/// negative bonus is compared with a positive bonus on each hand
/// rather than with that other store. The acting arm is the node
/// whose player is the traveller, so a root bonus moves the root and
/// a call bonus moves the bet-child. A locked bet-child writes no
/// front. Its bonus does not move the parent, because that parent
/// walks while the child is not the traveller.
#[test]
fn v4_large_incentive_shifts_the_first_bet() {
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
    let bet_of = |bonus: Option<f32>| {
        let mut g = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
        if let Some(b) = bonus {
            let Node::Action(root) = &mut g.game.root else {
                panic!("root")
            };
            root.set_incentives_row(Some(vec![0.0, b]));
        }
        g.iterate_v4_large();
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        mean_row(&root.strat_sum, 1, root.actions.len())
    };
    let bets = |bonus: Option<f32>| {
        let mut g = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
        if let Some(b) = bonus {
            let Node::Action(root) = &mut g.game.root else {
                panic!("root")
            };
            root.set_incentives_row(Some(vec![0.0, b]));
        }
        g.iterate_v4_large();
        let hands = g.game.t.hands[0].clone();
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let n = root.strat_sum.len() / root.actions.len();
        let bits = (0..n)
            .map(|h| root.strat_sum[n + h].to_bits())
            .collect::<Vec<_>>();
        (hands, bits)
    };
    let (hands, none_b) = bets(None);
    let (_, pos_b) = bets(Some(8.0));
    let (_, neg_b) = bets(Some(-8.0));
    // No incentive takes the raw callee. A bonus takes the inline body.
    // Those stores differ by more than the -8 shift, so the direction
    // is read per hand inside the inline body. KsKd and KsKh have
    // combo indexes past 1081 and strength positions inside the width;
    // the raw callee stores them with the same bet as KdKh.
    let strength = river_strength_pos(&cfg.board);
    let width = hand_width(&cfg.board) as usize;
    let mut saw_past = false;
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let combo = combo_index(c1, c2);
        assert!((strength[combo] as usize) < width);
        if combo >= width {
            saw_past = true;
        }
        assert_eq!(none_b[h], none_b[0]);
        assert!(f32::from_bits(pos_b[h]) > f32::from_bits(neg_b[h]));
    }
    assert!(saw_past);
    assert_ne!(none_b[0], 0.5f32.to_bits());
    let bet_none = bet_of(None);
    let bet_pos = bet_of(Some(8.0));
    let bet_neg = bet_of(Some(-8.0));
    assert!(bet_pos > bet_none, "pos {bet_pos} none {bet_none}");
    assert!(bet_pos < 0.99, "pos saturated {bet_pos}");
    assert!(bet_neg > 0.05, "neg saturated {bet_neg}");

    let ip_call = |bonus: Option<f32>, lock: bool| {
        let mut g = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
        {
            let Node::Action(root) = &mut g.game.root else {
                panic!("root")
            };
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            ipn.locked = lock;
            if let Some(b) = bonus {
                ipn.set_incentives_row(Some(vec![0.0, b]));
            }
        }
        g.iterate_v4_large();
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child")
        };
        assert!(ipn.regrets.iter().all(|&r| r == 0.0));
        let call = mean_row(&ipn.strat_sum, 1, ipn.actions.len());
        let frozen = ipn.strat_sum.iter().all(|&s| s == 0.0);
        (bet, call, frozen)
    };
    let (bet_open, _, _) = ip_call(None, false);
    let (_, call_pos, _) = ip_call(Some(8.0), false);
    let (_, call_neg, _) = ip_call(Some(-8.0), false);
    // Both bonuses take the inline body. The unlocked call with no
    // bonus is the raw callee, so it is not the baseline.
    assert!(call_pos > call_neg, "call pos {call_pos} neg {call_neg}");
    assert!(call_pos < 0.95, "call saturated {call_pos}");
    assert!(call_neg > 0.05, "call floor {call_neg}");
    let (bet_locked, _, frozen) = ip_call(None, true);
    let (bet_locked_bonus, _, frozen_bonus) = ip_call(Some(30.0), true);
    assert!(frozen && frozen_bonus);
    assert_eq!(bet_locked.to_bits(), bet_open.to_bits());
    assert_eq!(bet_locked_bonus.to_bits(), bet_locked.to_bits());
}

/// Check, half pot, pot. The anchor stays `1/3` through iteration 29.
/// Iteration 30 copies each stored anchor from the front. KK prefers
/// the pot bet.
#[test]
fn v4_large_three_actions_prefer_the_pot_bet() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 400.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0];
    cfg.sizes[1][2].bet = vec![50.0, 100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..29 {
        g.iterate_v4_large();
    }
    {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 3);
        let n = root.strat_sum.len() / 3;
        let row = v4l_of(&g.nodes, root.id).unwrap();
        assert_eq!(row.planes.len(), 7 * n);
        let third = f32::from_bits(0x3eaaaaab);
        assert!(row.planes[5 * n..]
            .iter()
            .all(|&x| x.to_bits() == third.to_bits()));
    }
    g.iterate_v4_large();
    {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let n = root.strat_sum.len() / 3;
        let row = v4l_of(&g.nodes, root.id).unwrap();
        let third = f32::from_bits(0x3eaaaaab);
        assert!(row.planes[5 * n..]
            .iter()
            .zip(row.planes[..2 * n].iter())
            .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
        assert!(row.planes[5 * n..]
            .iter()
            .any(|&x| x.to_bits() != third.to_bits()));
    }
    for _ in 0..10 {
        g.iterate_v4_large();
    }
    let ev = g.ev();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let check = mean_row(&root.strat_sum, 0, 3);
    let pot_bet = mean_row(&root.strat_sum, 2, 3);
    assert!(check < 0.3, "check {check}");
    assert!(pot_bet > 0.4, "pot bet {pot_bet}");
    let Node::Action(ipn) = &root.children[2] else {
        panic!("pot-bet child")
    };
    assert!(matches!(
        ipn.actions.first(),
        Some(theta_postflop::tree::Action::Fold)
    ));
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.5, "fold {fold}");
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
}

/// Check plus three bets. Four actions use `0.01/4` and the bit-log of
/// `(1/4)/q`. The anchor stays `1/4` through iteration 29.
#[test]
fn v4_large_four_actions_prefer_the_largest_bet() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 400.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0];
    cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..29 {
        g.iterate_v4_large();
    }
    {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 4);
        let n = root.strat_sum.len() / 4;
        let row = v4l_of(&g.nodes, root.id).unwrap();
        assert_eq!(row.planes.len(), 10 * n);
        let quarter = 0.25f32;
        assert!(row.planes[7 * n..]
            .iter()
            .all(|&x| x.to_bits() == quarter.to_bits()));
    }
    for _ in 0..11 {
        g.iterate_v4_large();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let means: Vec<f32> = (0..4).map(|i| mean_row(&root.strat_sum, i, 4)).collect();
    assert!(means[0] < means[3], "check vs largest {means:?}");
    assert!(means[3] > 0.3, "largest {means:?}");
    let Node::Action(ipn) = &root.children[3] else {
        panic!("largest-bet child")
    };
    assert!(matches!(
        ipn.actions.first(),
        Some(theta_postflop::tree::Action::Fold)
    ));
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.5, "fold {fold}");
}

/// Action split of the five-through-sixteen tail (`0x14018f155`,
/// `0x14018f504`, `0x14018f681`).
#[test]
fn v4l_wide_tail_splits_like_the_remainder() {
    for k in 0..5 {
        assert_eq!(v4l_wide_tail_vector_rcp(k, 5), k < 4, "{k}");
    }
    for k in 0..7 {
        assert_eq!(v4l_wide_tail_vector_rcp(k, 7), k < 4, "{k}");
    }
    for k in 0..8 {
        assert!(v4l_wide_tail_vector_rcp(k, 8), "{k}");
    }
    assert!(v4l_wide_tail_vector_rcp(7, 9));
    assert!(!v4l_wide_tail_vector_rcp(8, 9));
    for k in 0..12 {
        assert!(v4l_wide_tail_vector_rcp(k, 12), "{k}");
    }
    assert!(v4l_wide_tail_vector_rcp(11, 13));
    assert!(!v4l_wide_tail_vector_rcp(12, 13));
    for k in 0..16 {
        assert!(v4l_wide_tail_vector_rcp(k, 16), "{k}");
    }
    assert!(!v4l_wide_tail_vector_rcp(16, 16));
}

/// Check plus four bets. A river KK-vs-QQ row is shorter than eight
/// hands, so every hand takes the remainder: Newton `vrsqrtps`, the
/// `~1e-6` floor, and `vrcpps(q * 5)` on the first four actions. The
/// anchor stays `1/5` through iteration 29. Iteration 30 copies each
/// stored anchor from the front.
#[test]
fn v4_large_five_actions_prefer_the_largest_bet() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 500.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0, 200.0];
    cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0, 200.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..29 {
        g.iterate_v4_large();
    }
    {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 5);
        let n = root.strat_sum.len() / 5;
        let row = v4l_of(&g.nodes, root.id).unwrap();
        assert_eq!(row.planes.len(), 13 * n);
        let share = 1.0f32 / 5.0;
        assert!(row.planes[9 * n..]
            .iter()
            .all(|&x| x.to_bits() == share.to_bits()));
    }
    g.iterate_v4_large();
    {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let n = root.strat_sum.len() / 5;
        let row = v4l_of(&g.nodes, root.id).unwrap();
        let share = 1.0f32 / 5.0;
        assert!(row.planes[9 * n..]
            .iter()
            .zip(row.planes[..4 * n].iter())
            .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
        assert!(row.planes[9 * n..]
            .iter()
            .any(|&x| x.to_bits() != share.to_bits()));
    }
    for _ in 0..10 {
        g.iterate_v4_large();
    }
    let ev = g.ev();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let means: Vec<f32> = (0..5).map(|i| mean_row(&root.strat_sum, i, 5)).collect();
    assert!(means[0] < means[4], "check vs largest {means:?}");
    assert!(means[4] > 0.3, "largest {means:?}");
    let Node::Action(ipn) = &root.children[4] else {
        panic!("largest-bet child")
    };
    assert!(matches!(
        ipn.actions.first(),
        Some(theta_postflop::tree::Action::Fold)
    ));
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.5, "fold {fold}");
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
}

/// Eight actions still allocate `(3A - 2)` planes. Iteration 30 copies
/// each stored anchor from the front. The largest bet then leads the check.
#[test]
fn v4_large_eight_actions_snap_the_anchor_at_iteration_30() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 800.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0, 200.0, 250.0, 300.0, 400.0];
    cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0, 200.0, 250.0, 300.0, 400.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..30 {
        g.iterate_v4_large();
    }
    {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 8);
        let n = root.strat_sum.len() / 8;
        let row = v4l_of(&g.nodes, root.id).unwrap();
        assert_eq!(row.planes.len(), 22 * n);
        let share = 0.125f32;
        assert!(row.planes[15 * n..]
            .iter()
            .zip(row.planes[..7 * n].iter())
            .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
        assert!(row.planes[15 * n..]
            .iter()
            .any(|&x| x.to_bits() != share.to_bits()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
    }
    for _ in 0..10 {
        g.iterate_v4_large();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    let means: Vec<f32> = (0..8).map(|i| mean_row(&root.strat_sum, i, 8)).collect();
    assert!(means[0] < means[7], "check vs largest {means:?}");
    assert!(root.regrets.iter().all(|&r| r == 0.0));
}

/// One pot-sized bet on the turn and the river. The two EVs sum to the pot.
#[test]
fn v4_large_turn_ev_sums_to_the_pot() {
    let board = parse_board("Ah 9d 5c 2s").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 200.0,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 1..3 {
            cfg.sizes[p][st].bet = vec![100.0];
        }
    }
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..8 {
        g.iterate_v4_large();
    }
    let ev = g.ev();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 2);
    assert!(g.nodes.has(root.id, |p| p.v4_large.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
}

/// AA has six live combos and QQ has three on this board. The acting
/// update still moves the bet row.
#[test]
fn v4_large_unequal_ranges_still_bet() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    cfg.sizes[1][2].bet = vec![100.0];
    let oop = Range::parse("AA").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    g.iterate_v4_large();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(g.game.t.hands[0].len(), 6);
    assert_eq!(g.game.t.hands[1].len(), 3);
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let bet = mean_row(&root.strat_sum, 1, root.actions.len());
    assert!(bet > 0.6, "bet {bet}");
    let ev = g.ev();
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
}
