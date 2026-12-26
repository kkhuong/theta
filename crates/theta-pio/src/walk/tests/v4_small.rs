//! Tests of `v4_small` (`auto`) and the tests of the walks in general.

use super::*;

#[test]
fn v4_set_strategy_hand_round_trip() {
    let mut one = [1.0f32];
    v4_set_strategy_hand(&mut one);
    assert_eq!(one[0].to_bits(), 1.0f32.to_bits());

    let mut check = [1.0f32, 0.0];
    v4_set_strategy_hand(&mut check);
    assert_eq!(check, [1.0, 0.0]);

    let mut bet = [0.0f32, 1.0];
    v4_set_strategy_hand(&mut bet);
    assert_eq!(bet, [0.0, 1.0]);

    // Both zero keeps the earlier action as the complement.
    let mut zeros = [0.0f32, 0.0];
    v4_set_strategy_hand(&mut zeros);
    assert_eq!(zeros, [1.0, 0.0]);

    let mut tied = [1.0f32, 1.0];
    v4_set_strategy_hand(&mut tied);
    let word = 65535u16;
    let x = f32::from_bits(0x3780_0080) * (word as f32);
    let packed = 0.5 * x * x;
    let rem = 1.0 - packed;
    let kept = if rem >= 0.0 { rem } else { 0.0 };
    assert_eq!(tied[0].to_bits(), kept.to_bits());
    assert_eq!(tied[1].to_bits(), packed.to_bits());
    assert!(tied[0] >= tied[1]);

    let mut neg = [1.0f32, -1.0];
    v4_set_strategy_hand(&mut neg);
    assert_eq!(neg, [1.0, 0.0]);

    let mut nan = [0.25f32, f32::NAN];
    v4_set_strategy_hand(&mut nan);
    assert_eq!(nan[0].to_bits(), 1.0f32.to_bits());
    assert_eq!(nan[1].to_bits(), 0.0f32.to_bits());

    let mut mid = [0.2f32, 0.1];
    v4_set_strategy_hand(&mut mid);
    let y = (2.0f32 * 0.1).sqrt();
    let scale = f32::from_bits(0x477f_ff00);
    let w = ((scale * y + 0.5).trunc() as i32) as u16;
    let z = f32::from_bits(0x3780_0080) * (w as f32);
    let t = 0.5 * z * z;
    let rest = 1.0 - t;
    assert_eq!(mid[1].to_bits(), t.to_bits());
    assert_eq!(mid[0].to_bits(), rest.to_bits());

    let mut three = [0.1f32, 0.1, 0.2];
    v4_set_strategy_hand(&mut three);
    let y3 = (2.0f32 * 0.1).sqrt();
    let w3 = ((scale * y3 + 0.5).trunc() as i32) as u16;
    let z3 = f32::from_bits(0x3780_0080) * (w3 as f32);
    let t3 = 0.5 * z3 * z3;
    let rest3 = 1.0 - (t3 + t3);
    let kept3 = if rest3 >= 0.0 { rest3 } else { 0.0 };
    assert_eq!(three[0].to_bits(), t3.to_bits());
    assert_eq!(three[1].to_bits(), t3.to_bits());
    assert_eq!(three[2].to_bits(), kept3.to_bits());
}

/// `0x14017f350`. Both copies get the compacted pack. A river combo past
/// 1080 is written when its strength position is inside 1081. A blocked
/// combo is not. `bf` and `g` stay. One child and a missing row store
/// nothing.
#[test]
fn v4_set_strategy_pack_writes_both_copies() {
    let flop = parse_board("KcQd7h").unwrap();
    let hands = [(1u8, 0u8), (3, 2)];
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
            v4: Some(Box::new(V4Small {
                front_word: vec![7, 8],
                front_byte: vec![9, 9],
                anchor_word: vec![3, 4],
                anchor_byte: vec![5, 5],
                bf: vec![1, 2, 3, 4],
                g: 6.0,
            })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    v4_set_strategy_pack(&mut node, &mut node_pio, &hands, 0, &[0.0, 1.0]);
    v4_set_strategy_pack(&mut node, &mut node_pio, &hands, 1, &[1.0, 0.0]);
    let v4 = node_pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word, vec![0, 0]);
    assert_eq!(v4.anchor_word, vec![0, 0]);
    assert_eq!(v4.front_byte, vec![1, 0]);
    assert_eq!(v4.anchor_byte, vec![1, 0]);
    assert_eq!(v4.bf, vec![1, 2, 3, 4]);
    assert_eq!(v4.g.to_bits(), 6.0f32.to_bits());

    let (mut three, mut three_pio) = {
        let a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 3].into(),
            Default::default(),
            vec![0.0; 6].into(),
            vec![0.25; 6].into(),
            100.0,
            [0.0, 0.0],
            flop.into(),
        );
        let a_pio: PioSlot = Some(Box::new(PioNode {
            v4: Some(Box::new(V4Small {
                front_word: vec![1; 4],
                front_byte: vec![9, 9],
                anchor_word: vec![2; 4],
                anchor_byte: vec![8, 8],
                bf: vec![9; 6],
                g: 3.0,
            })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    v4_set_strategy_pack(&mut three, &mut three_pio, &hands, 0, &[0.2, 0.1, 0.7]);
    v4_set_strategy_pack(&mut three, &mut three_pio, &hands, 1, &[0.4, 0.4, 0.1]);
    let w02 = pack_prob(0.2);
    let w01 = pack_prob(0.1);
    let w04 = pack_prob(0.4);
    let v4 = three_pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word[0], w02);
    assert_eq!(v4.front_word[2], w01);
    assert_eq!(v4.anchor_word[0], w02);
    assert_eq!(v4.anchor_word[2], w01);
    assert_eq!(v4.front_byte[0], 2);
    assert_eq!(v4.anchor_byte[0], 2);
    assert_eq!(v4.front_word[1], w04);
    assert_eq!(v4.front_word[3], w01);
    assert_eq!(v4.anchor_word[1], w04);
    assert_eq!(v4.anchor_word[3], w01);
    assert_eq!(v4.front_byte[1], 0);
    assert_eq!(v4.anchor_byte[1], 0);
    assert_eq!(v4.bf, vec![9; 6]);
    assert_eq!(v4.g.to_bits(), 3.0f32.to_bits());

    let river = parse_board("KcQd7h4s2c").unwrap();
    let ks = theta_postflop::cards::parse_card("Ks").unwrap();
    let kd = theta_postflop::cards::parse_card("Kd").unwrap();
    let kc = theta_postflop::cards::parse_card("Kc").unwrap();
    let live = theta_postflop::cards::combo_index(ks, kd);
    let blocked = theta_postflop::cards::combo_index(kc, kd);
    let pos = crate::river_order::river_strength_pos(&river);
    assert!(live >= 1081);
    assert!((pos[live] as usize) < 1081);
    assert_eq!(pos[blocked], u16::MAX);
    let river_hands = [(ks, kd), (kc, kd)];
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
            v4: Some(Box::new(V4Small {
                front_word: vec![7, 8],
                front_byte: vec![9, 9],
                anchor_word: vec![3, 4],
                anchor_byte: vec![5, 5],
                bf: vec![1, 2, 3, 4],
                g: 1.5,
            })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    v4_set_strategy_pack(
        &mut river_node,
        &mut river_node_pio,
        &river_hands,
        0,
        &[0.0, 1.0],
    );
    v4_set_strategy_pack(
        &mut river_node,
        &mut river_node_pio,
        &river_hands,
        1,
        &[0.0, 1.0],
    );
    let v4 = river_node_pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word[0], 0);
    assert_eq!(v4.anchor_word[0], 0);
    assert_eq!(v4.front_byte[0], 1);
    assert_eq!(v4.anchor_byte[0], 1);
    assert_eq!(v4.front_word[1], 8);
    assert_eq!(v4.anchor_word[1], 4);
    assert_eq!(v4.front_byte[1], 9);
    assert_eq!(v4.anchor_byte[1], 5);
    assert_eq!(v4.bf, vec![1, 2, 3, 4]);

    node.actions = node.actions[..1].to_vec().into();
    node.strat_sum.truncate(2);
    let before = node_pio
        .as_ref()
        .and_then(|p| p.v4.as_ref())
        .unwrap()
        .front_word
        .clone();
    v4_set_strategy_pack(&mut node, &mut node_pio, &hands, 0, &[1.0]);
    assert_eq!(
        node_pio
            .as_ref()
            .and_then(|p| p.v4.as_ref())
            .unwrap()
            .front_word,
        before
    );
    if let Some(p) = node_pio.as_mut() {
        p.v4 = None;
    }
    v4_set_strategy_pack(&mut node, &mut node_pio, &hands, 0, &[0.0, 1.0]);
    assert!(node_pio.as_ref().is_none_or(|p| p.v4.is_none()));
}

/// `0x14013ed30`. A nonzero mask byte copies that lane. A zero byte
/// leaves it. Bit 0 copies every in-width lane, including over a zero
/// mask. Bit 30 wins and does not touch the halfwords. A flag with
/// neither bit stores nothing. One child stores nothing. A river combo
/// past 1080 is still a lane when its strength position is inside 1081.
/// A blocked combo is not.
#[test]
fn v4_lock_copy_snaps_the_anchor_onto_the_front() {
    let flop = parse_board("KcQd7h").unwrap();
    let hands = [(1u8, 0u8), (3, 2)];
    let lane0 = theta_postflop::cards::combo_index(1, 0);
    let mut mask = vec![0u8; 1326];
    mask[lane0] = 1;

    let (mut pair, mut pair_pio) = {
        let a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 2].into(),
            Default::default(),
            vec![0.0; 4].into(),
            vec![0.25; 4].into(),
            100.0,
            [0.0, 0.0],
            flop.clone().into(),
        );
        let a_pio: PioSlot = Some(Box::new(PioNode {
            combo_lock: Some(mask.clone()),
            v4: Some(Box::new(V4Small {
                front_word: vec![0, 0],
                front_byte: vec![0, 1],
                anchor_word: vec![65535, 100],
                anchor_byte: vec![0, 1],
                bf: vec![9, 8, 7, 6],
                g: 4.0,
            })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    v4_lock_copy(&mut pair, &mut pair_pio, &hands, 0x8000_0000);
    let v4 = pair_pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word[0], 65535);
    assert_eq!(v4.front_byte[0], 0);
    assert_eq!(v4.front_word[1], 0);
    assert_eq!(v4.front_byte[1], 1);
    assert_eq!(v4.bf, vec![9, 8, 7, 6]);
    assert_eq!(v4.g.to_bits(), 4.0f32.to_bits());
    let (w0, w1) = decode_pair(65535, 0);
    assert_eq!(pair.strat_sum[0].to_bits(), w0.to_bits());
    assert_eq!(pair.strat_sum[2].to_bits(), w1.to_bits());
    assert_eq!(pair.strat_sum[1].to_bits(), 0.25f32.to_bits());
    assert_eq!(pair.strat_sum[3].to_bits(), 0.25f32.to_bits());

    pair.locked = true;
    pair_pio.get_or_insert_with(Default::default).combo_lock = Some(vec![0; 1326]);
    v4_lock_copy(&mut pair, &mut pair_pio, &hands, 0x8000_0000);
    let v4 = pair_pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word, vec![65535, 100]);
    assert_eq!(v4.front_byte, vec![0, 1]);
    let (a0, a1) = decode_pair(100, 1);
    assert_eq!(pair.strat_sum[1].to_bits(), a0.to_bits());
    assert_eq!(pair.strat_sum[3].to_bits(), a1.to_bits());

    let (mut three, mut three_pio) = {
        let a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 3].into(),
            Default::default(),
            vec![0.0; 6].into(),
            vec![0.25; 6].into(),
            100.0,
            [0.0, 0.0],
            flop.into(),
        );
        let a_pio: PioSlot = Some(Box::new(PioNode {
            combo_lock: Some(mask),
            v4: Some(Box::new(V4Small {
                front_word: vec![1, 2, 3, 4],
                front_byte: vec![1, 2],
                anchor_word: vec![100, 200, 300, 400],
                anchor_byte: vec![0, 1],
                bf: vec![9; 6],
                g: 4.0,
            })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    // front is action-major: k * n + h. Anchor the same.
    v4_lock_copy(&mut three, &mut three_pio, &hands, 0x8000_0000);
    let v4 = three_pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word[0], 100);
    assert_eq!(v4.front_word[1], 2);
    assert_eq!(v4.front_word[2], 300);
    assert_eq!(v4.front_word[3], 4);
    assert_eq!(v4.front_byte, vec![0, 2]);
    assert_eq!(v4.bf, vec![9; 6]);
    let mut expect = [0.0f32; 3];
    decode_wide(&[100, 300], 0, &mut expect);
    assert_eq!(three.strat_sum[0].to_bits(), expect[0].to_bits());
    assert_eq!(three.strat_sum[2].to_bits(), expect[1].to_bits());
    assert_eq!(three.strat_sum[4].to_bits(), expect[2].to_bits());
    assert_eq!(three.strat_sum[1].to_bits(), 0.25f32.to_bits());

    let mut planes = vec![0.0f32; 8];
    planes[0] = 0.9;
    planes[1] = 0.8;
    planes[2] = 3.0;
    planes[3] = 4.0;
    planes[4] = 5.0;
    planes[5] = 6.0;
    planes[6] = 1.2;
    planes[7] = 0.3;
    let (mut large, mut large_pio) = {
        let mut a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 2].into(),
            Default::default(),
            vec![0.0; 4].into(),
            vec![0.25; 4].into(),
            100.0,
            [0.0, 0.0],
            parse_board("KcQd7h").unwrap().into(),
        );
        a.locked = true;
        let a_pio: PioSlot = Some(Box::new(PioNode {
            combo_lock: Some(vec![0; 1326]),
            v4: Some(Box::new(V4Small {
                front_word: vec![1, 1],
                front_byte: vec![0, 0],
                anchor_word: vec![65535, 65535],
                anchor_byte: vec![0, 0],
                bf: vec![0; 4],
                g: 0.0,
            })),
            v4_large: Some(Box::new(V4Large { planes })),
        }));
        (a, a_pio)
    };
    v4_lock_copy(
        &mut large,
        &mut large_pio,
        &hands,
        0x4000_0000 | 0x8000_0000,
    );
    let planes = &large_pio
        .as_ref()
        .and_then(|p| p.v4_large.as_ref())
        .unwrap()
        .planes;
    assert_eq!(planes[0].to_bits(), 1.2f32.to_bits());
    assert_eq!(planes[1].to_bits(), 0.3f32.to_bits());
    assert_eq!(planes[2].to_bits(), 3.0f32.to_bits());
    assert_eq!(planes[3].to_bits(), 4.0f32.to_bits());
    assert_eq!(planes[4].to_bits(), 5.0f32.to_bits());
    assert_eq!(planes[5].to_bits(), 6.0f32.to_bits());
    assert_eq!(large.strat_sum[0].to_bits(), 1.2f32.to_bits());
    assert_eq!(large.strat_sum[2].to_bits(), (1.0f32 - 1.2).to_bits());
    assert_eq!(large.strat_sum[1].to_bits(), 0.3f32.to_bits());
    assert_eq!(large.strat_sum[3].to_bits(), (1.0f32 - 0.3).to_bits());
    assert_eq!(
        large_pio
            .as_ref()
            .and_then(|p| p.v4.as_ref())
            .unwrap()
            .front_word,
        vec![1, 1]
    );

    let mut planes3 = vec![0.0f32; 7];
    planes3[0] = 0.9;
    planes3[1] = 0.8;
    planes3[2] = 7.0;
    planes3[3] = 8.0;
    planes3[4] = 9.0;
    planes3[5] = 0.2;
    planes3[6] = 0.4;
    let (mut large3, mut large3_pio) = {
        let mut a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 3].into(),
            Default::default(),
            vec![0.0; 3].into(),
            vec![0.25; 3].into(),
            100.0,
            [0.0, 0.0],
            parse_board("KcQd7h").unwrap().into(),
        );
        a.locked = true;
        let a_pio: PioSlot = Some(Box::new(PioNode {
            v4_large: Some(Box::new(V4Large { planes: planes3 })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    v4_lock_copy(&mut large3, &mut large3_pio, &hands[..1], 0x4000_0000);
    let planes3 = &large3_pio
        .as_ref()
        .and_then(|p| p.v4_large.as_ref())
        .unwrap()
        .planes;
    assert_eq!(planes3[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(planes3[1].to_bits(), 0.4f32.to_bits());
    assert_eq!(planes3[2].to_bits(), 7.0f32.to_bits());
    assert_eq!(planes3[3].to_bits(), 8.0f32.to_bits());
    assert_eq!(planes3[4].to_bits(), 9.0f32.to_bits());
    assert_eq!(large3.strat_sum[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(large3.strat_sum[1].to_bits(), 0.4f32.to_bits());
    assert_eq!(
        large3.strat_sum[2].to_bits(),
        (1.0f32 - (0.2 + 0.4)).to_bits()
    );

    if let Some(p) = large_pio.as_mut() {
        p.v4 = None;
    }
    large.locked = true;
    large.strat_sum = vec![0.25; 2].into();
    large.actions = large.actions[..1].to_vec().into();
    let before = large_pio
        .as_ref()
        .and_then(|p| p.v4_large.as_ref())
        .unwrap()
        .planes
        .clone();
    v4_lock_copy(&mut large, &mut large_pio, &hands[..1], 0x4000_0000);
    assert_eq!(
        large_pio
            .as_ref()
            .and_then(|p| p.v4_large.as_ref())
            .unwrap()
            .planes,
        before
    );
    assert_eq!(large.strat_sum, vec![0.25; 2]);

    let front = three_pio
        .as_ref()
        .and_then(|p| p.v4.as_ref())
        .unwrap()
        .front_word
        .clone();
    three.locked = true;
    if let Some(p) = three_pio.as_mut() {
        p.combo_lock = None;
    }
    v4_lock_copy(&mut three, &mut three_pio, &hands, 0x0100_0000);
    assert_eq!(
        three_pio
            .as_ref()
            .and_then(|p| p.v4.as_ref())
            .unwrap()
            .front_word,
        front
    );
    if let Some(p) = three_pio.as_mut() {
        p.v4 = None;
    }
    three.strat_sum = vec![0.25; 6].into();
    v4_lock_copy(&mut three, &mut three_pio, &hands, 0x8000_0000);
    assert!(three_pio.as_ref().is_none_or(|p| p.v4.is_none()));
    assert_eq!(three.strat_sum, vec![0.25; 6]);

    let river = parse_board("KcQd7h4s2c").unwrap();
    let ks = theta_postflop::cards::parse_card("Ks").unwrap();
    let kd = theta_postflop::cards::parse_card("Kd").unwrap();
    let kc = theta_postflop::cards::parse_card("Kc").unwrap();
    let live = theta_postflop::cards::combo_index(ks, kd);
    let blocked = theta_postflop::cards::combo_index(kc, kd);
    let pos = crate::river_order::river_strength_pos(&river);
    assert!(live >= 1081);
    assert!((pos[live] as usize) < 1081);
    assert_eq!(pos[blocked], u16::MAX);
    let mut river_mask = vec![0u8; 1081];
    river_mask[pos[live] as usize] = 7;
    let river_hands = [(ks, kd), (kc, kd)];
    let (mut river_node, mut river_node_pio) = {
        let a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 2].into(),
            Default::default(),
            vec![0.0; 4].into(),
            vec![0.25; 4].into(),
            100.0,
            [0.0, 0.0],
            river.into(),
        );
        let a_pio: PioSlot = Some(Box::new(PioNode {
            combo_lock: Some(river_mask),
            v4: Some(Box::new(V4Small {
                front_word: vec![0, 0],
                front_byte: vec![0, 0],
                anchor_word: vec![65535, 50],
                anchor_byte: vec![1, 0],
                bf: vec![1, 2, 3, 4],
                g: 1.5,
            })),
            ..Default::default()
        }));
        (a, a_pio)
    };
    v4_lock_copy(
        &mut river_node,
        &mut river_node_pio,
        &river_hands,
        0x8000_0000,
    );
    let v4 = river_node_pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word[0], 65535);
    assert_eq!(v4.front_byte[0], 1);
    assert_eq!(v4.front_word[1], 0);
    assert_eq!(v4.front_byte[1], 0);
    assert_eq!(v4.bf, vec![1, 2, 3, 4]);
    let (r0, r1) = decode_pair(65535, 1);
    assert_eq!(river_node.strat_sum[0].to_bits(), r0.to_bits());
    assert_eq!(river_node.strat_sum[2].to_bits(), r1.to_bits());
    assert_eq!(river_node.strat_sum[1].to_bits(), 0.25f32.to_bits());
}

/// `set_equal_strats` on `auto`: every live lane becomes the even
/// halfword row. A live combo past 1080 is still a lane. A locked
/// node stays, a nonzero mask byte stays, and `bf` is not cleared.
#[test]
// Indexed on purpose: the index also addresses the flat `action * hands + hand` rows.
#[allow(clippy::needless_range_loop)]
fn v4_equal_tree_stores_the_even_row() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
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
    let mut row = vec![1.0 / n_act as f32; n_act];
    v4_set_strategy_hand(&mut row);
    assert_ne!(row[0].to_bits(), (1.0f32 / 3.0).to_bits());
    {
        let Node::Action(a) = &mut g.game.root else {
            panic!("root");
        };
        assert_eq!(a.actions.len(), n_act);
        a.strat_sum.fill(0.0);
        for h in 0..n {
            a.strat_sum[n + h] = 1.0;
        }
        let mut v4 = v4_fresh(n, n_act);
        v4.front_word.fill(1);
        v4.front_byte.fill(1);
        v4.anchor_word.fill(1);
        v4.anchor_byte.fill(1);
        v4.bf.fill(7);
        g.nodes.slot(a.id).get_or_insert_with(Default::default).v4 = Some(Box::new(v4));
    }
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child");
        };
        ipn.locked = true;
        ipn.strat_sum.fill(0.25);
    }
    let frozen = {
        let Node::Action(root) = &g.game.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child");
        };
        ipn.strat_sum.clone()
    };
    v4_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
    let Node::Action(a) = &g.game.root else {
        panic!("root");
    };
    let v4 = v4_of(&g.nodes, a.id).unwrap();
    assert!(v4.bf.iter().all(|&x| x == 7));
    let find = |c1: u8, c2: u8| {
        g.game.t.hands[0]
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let kd_kh = find(45, 46);
    let kd_ks = find(45, 47);
    for k in 0..n_act {
        assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), row[k].to_bits());
        assert_eq!(a.strat_sum[k * n + kd_ks].to_bits(), row[k].to_bits());
    }
    let n_word = n_act - 1;
    let w = pack_prob(1.0 / n_act as f32);
    for k in 0..n_word {
        assert_eq!(v4.front_word[k * n + kd_kh], w);
        assert_eq!(v4.anchor_word[k * n + kd_kh], w);
        assert_eq!(v4.front_word[k * n + kd_ks], w);
        assert_eq!(v4.anchor_word[k * n + kd_ks], w);
    }
    assert_eq!(v4.front_byte[kd_kh], 0);
    assert_eq!(v4.anchor_byte[kd_kh], 0);
    assert_eq!(v4.front_byte[kd_ks], 0);
    assert_eq!(v4.anchor_byte[kd_ks], 0);
    let Node::Action(ipn) = &a.children[1] else {
        panic!("bet child");
    };
    assert_eq!(ipn.strat_sum, frozen);

    // A nonzero mask byte keeps the halfword row. A zero byte takes the fill.
    // On a river the byte is the strength position.
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root");
        };
        let mut mask = vec![1u8; NUM_COMBOS];
        let pos = river_strength_pos(&root.board);
        mask[pos[combo_index(45, 46)] as usize] = 0;
        g.nodes
            .slot(root.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(mask);
        root.strat_sum.fill(0.25);
        let mut v4 = v4_fresh(n, n_act);
        v4.front_word.fill(1);
        v4.front_byte.fill(1);
        v4.anchor_word.fill(1);
        v4.anchor_byte.fill(1);
        v4.bf.fill(7);
        g.nodes
            .slot(root.id)
            .get_or_insert_with(Default::default)
            .v4 = Some(Box::new(v4));
    }
    v4_set_equal_tree(&mut g.game.root, &g.nodes, &g.game.t.hands);
    let Node::Action(a) = &g.game.root else {
        panic!("root");
    };
    let v4 = v4_of(&g.nodes, a.id).unwrap();
    for k in 0..n_act {
        assert_eq!(a.strat_sum[k * n + kd_kh].to_bits(), row[k].to_bits());
        assert_eq!(a.strat_sum[k * n + kd_ks].to_bits(), 0.25f32.to_bits());
    }
    let kh_ks = find(46, 47);
    for k in 0..n_act {
        assert_eq!(a.strat_sum[k * n + kh_ks].to_bits(), 0.25f32.to_bits());
    }
    for k in 0..n_word {
        assert_eq!(v4.front_word[k * n + kd_kh], w);
        assert_eq!(v4.anchor_word[k * n + kd_kh], w);
        assert_eq!(v4.front_word[k * n + kh_ks], 1);
    }
    assert_eq!(v4.front_byte[kd_kh], 0);
    assert_eq!(v4.front_byte[kh_ks], 1);
    assert!(v4.bf.iter().all(|&x| x == 7));

    // Flop width is 1326 and the mask byte is the combo index. The
    // river mask above keeps KhKs because its strength byte is 1.
    let flop = parse_board("Kc Qd 7h").unwrap();
    let mut flop_cfg = TreeConfig {
        board: flop,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    flop_cfg.sizes[0][0].bet = vec![50.0, 100.0];
    let mut fg = pio_game(Game::new(flop_cfg, [&oop, &ip]).unwrap());
    let flop_n = fg.game.t.hands[0].len();
    let flop_at = |c1: u8, c2: u8| {
        fg.game.t.hands[0]
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let f_kh = flop_at(45, 46);
    let f_ks = flop_at(45, 47);
    assert!(combo_index(45, 47) < 1326);
    {
        let Node::Action(root) = &mut fg.game.root else {
            panic!("flop");
        };
        assert_eq!(root.actions.len(), n_act);
        assert_eq!(root.board.len(), 3);
        let mut mask = vec![1u8; NUM_COMBOS];
        mask[combo_index(45, 46)] = 0;
        fg.nodes
            .slot(root.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(mask);
        root.strat_sum.fill(0.25);
        let mut v4 = v4_fresh(flop_n, n_act);
        v4.front_word.fill(1);
        v4.front_byte.fill(1);
        v4.anchor_word.fill(1);
        v4.anchor_byte.fill(1);
        v4.bf.fill(7);
        fg.nodes
            .slot(root.id)
            .get_or_insert_with(Default::default)
            .v4 = Some(Box::new(v4));
    }
    v4_set_equal_tree(&mut fg.game.root, &fg.nodes, &fg.game.t.hands);
    let Node::Action(a) = &fg.game.root else {
        panic!("flop");
    };
    let v4 = v4_of(&fg.nodes, a.id).unwrap();
    for k in 0..n_act {
        assert_eq!(a.strat_sum[k * flop_n + f_kh].to_bits(), row[k].to_bits());
        assert_eq!(a.strat_sum[k * flop_n + f_ks].to_bits(), 0.25f32.to_bits());
    }
    for k in 0..n_word {
        assert_eq!(v4.front_word[k * flop_n + f_kh], w);
        assert_eq!(v4.anchor_word[k * flop_n + f_kh], w);
        assert_eq!(v4.front_word[k * flop_n + f_ks], 1);
        assert_eq!(v4.anchor_word[k * flop_n + f_ks], 1);
    }
    assert_eq!(v4.front_byte[f_kh], 0);
    assert_eq!(v4.front_byte[f_ks], 1);
    assert!(v4.bf.iter().all(|&x| x == 7));
}

/// `0x140172220` on a fresh `auto` build. Two actions store 65535 and
/// selector byte 0 in both copies. Three actions store the pack of
/// `1/3`. A one-child decision stays null. A live combo past 1080 is
/// still a lane. `bf` stays 0.
#[test]
// Indexed on purpose: the index also addresses the flat `action * hands + hand` rows.
#[allow(clippy::needless_range_loop)]
fn v4_build_packs_the_even_row() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    let Node::Action(before) = &g.game.root else {
        panic!("root");
    };
    assert!(!g.nodes.has(before.id, |p| p.v4.is_some()));
    v4_install_build_payload(&mut g.game.root, &g.nodes, &g.game.t.hands);
    let n = g.game.t.hands[0].len();
    let n_act = 3;
    let mut row = vec![1.0 / n_act as f32; n_act];
    v4_set_strategy_hand(&mut row);
    let find = |hands: &[(Card, Card)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let Node::Action(a) = &g.game.root else {
        panic!("root");
    };
    assert_eq!(a.actions.len(), n_act);
    assert!(a.regrets.iter().all(|&x| x == 0.0));
    let v4 = v4_of(&g.nodes, a.id).unwrap();
    assert!(v4.bf.iter().all(|&x| x == 0));
    assert_eq!(v4.g.to_bits(), 0.0f32.to_bits());
    let kd_kh = find(&g.game.t.hands[0], 45, 46);
    let kd_ks = find(&g.game.t.hands[0], 45, 47);
    assert!(combo_index(45, 47) >= 1081);
    let n_word = n_act - 1;
    let w = pack_prob(1.0 / n_act as f32);
    for h in [kd_kh, kd_ks] {
        for k in 0..n_act {
            assert_eq!(a.strat_sum[k * n + h].to_bits(), row[k].to_bits());
        }
        for k in 0..n_word {
            assert_eq!(v4.front_word[k * n + h], w);
            assert_eq!(v4.anchor_word[k * n + h], w);
        }
        assert_eq!(v4.front_byte[h], 0);
        assert_eq!(v4.anchor_byte[h], 0);
    }
    let Node::Action(check) = &a.children[0] else {
        panic!("check");
    };
    assert_eq!(check.actions.len(), 1);
    assert!(!g.nodes.has(check.id, |p| p.v4.is_some()));
    let Node::Action(face) = &a.children[1] else {
        panic!("bet");
    };
    assert_eq!(face.actions.len(), 2);
    let face_v4 = v4_of(&g.nodes, face.id).unwrap();
    let qh = find(&g.game.t.hands[1], 42, 43);
    assert_eq!(face_v4.front_word[qh], 65535);
    assert_eq!(face_v4.anchor_word[qh], 65535);
    assert_eq!(face_v4.front_byte[qh], 0);
    assert_eq!(face_v4.anchor_byte[qh], 0);
    let ip_n = g.game.t.hands[1].len();
    assert_eq!(face.strat_sum[qh].to_bits(), 0.5f32.to_bits());
    assert_eq!(face.strat_sum[ip_n + qh].to_bits(), 0.5f32.to_bits());
    assert_eq!(v4_diff_lane_count(a, &g.nodes.get(a.id)), Some(1081));
    assert_eq!(v4_diff_lane_count(face, &g.nodes.get(face.id)), Some(1081));
}

/// `0x1400128d0` on the gathered river planes. KK against QQ has a
/// positive dot, so `+0 / dot` is +0. Three treys that share 3c
/// conflict on every pair, and every ace combo sits past the width,
/// so both of those dots are +0 and the quotient is NaN. Six treys
/// still have three card-disjoint pairings, so that dot stays positive.
#[test]
fn v4_river_line_quotient_dots_the_gathered_planes() {
    let quot = |oop: &str, ip: &str| {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][2].bet = vec![100.0];
        let oop = Range::parse(oop).unwrap();
        let ip = Range::parse(ip).unwrap();
        let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
        v4_install_build_payload(&mut g.game.root, &g.nodes, &g.game.t.hands);
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let q = v4_river_line_quotient(a, &g.nodes.get(a.id), &g.game.t.hands).unwrap();
        q
    };
    assert_eq!(quot("KK", "QQ").to_bits(), 0.0f64.to_bits());
    assert_eq!(quot("33", "33").to_bits(), 0.0f64.to_bits());
    assert!(quot("3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
    assert!(quot("AA", "AA").is_nan());
}

/// Streets 3 and 4 of `0x1400128d0` mask by the deal-record `+2`.
/// AA against KK on `AcKd2h` leaves two ranks that share no card, so
/// the dot is positive and `+0 / dot` is +0. Three treys that share
/// 3c conflict on every pair, so that dot is +0 and the quotient is
/// NaN. The turn table adds the fourth board card and the same two
/// spots stay +0 and NaN.
#[test]
fn v4_flop_turn_line_quotient_dots_the_masked_planes() {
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
        v4_install_build_payload(&mut g.game.root, &g.nodes, &g.game.t.hands);
        let Node::Action(a) = &g.game.root else {
            panic!("root");
        };
        let q = v4_flop_turn_line_quotient(a, &g.nodes.get(a.id), &g.game.t.hands).unwrap();
        q
    };
    assert_eq!(quot("Ac Kd 2h", 0, "AA", "KK").to_bits(), 0.0f64.to_bits());
    assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
    assert_eq!(
        quot("Ac Kd 2h 4s", 1, "AA", "KK").to_bits(),
        0.0f64.to_bits()
    );
    assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
}

/// A zero `original_pio` front compares equal to 0, so every record
/// skips and the reply is the newline. A stored `0.5` on an ace is a
/// lane at or above 245 with a positive sum, so `ja` calls the
/// printer. A deuce front stays below that lane. A river is not the
/// stored width. A zero `pio_cfr` block stores `1/count` on action 0
/// of every lane and takes the same `ja`.
#[test]
fn strategy_pp_stop_follows_the_loaded_action0() {
    let built = |board: &str, street: usize, bets: &[f64], oop: &str| {
        let board = parse_board(board).unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][street].bet = bets.to_vec();
        let oop = Range::parse(oop).unwrap();
        let ip = Range::parse("KK").unwrap();
        pio_game(Game::new(cfg, [&oop, &ip]).unwrap())
    };
    let flop = built("Ac Kd 2h", 0, &[100.0], "AA");
    let Node::Action(a) = &flop.game.root else {
        panic!("root")
    };
    assert_eq!(
        original_pio_strategy_pp(a, &flop.game.t.hands),
        Some(StrategyPpStop::Newline)
    );
    assert_eq!(
        pio_cfr_strategy_pp(a, &flop.game.t.hands),
        Some(StrategyPpStop::Printf)
    );
    let turn = built("Ac Kd 2h 4s", 1, &[100.0], "AA");
    let Node::Action(a) = &turn.game.root else {
        panic!("root")
    };
    assert_eq!(
        original_pio_strategy_pp(a, &turn.game.t.hands),
        Some(StrategyPpStop::Newline)
    );

    let mut front = built("Ac Kd 2h", 0, &[100.0], "AA");
    let Node::Action(a) = &mut front.game.root else {
        panic!("root")
    };
    let (c1, c2) = front.game.t.hands[a.player][0];
    assert!(combo_index(c1, c2) >= 245);
    a.strat_sum[0] = 0.5;
    assert_eq!(
        original_pio_strategy_pp(a, &front.game.t.hands),
        Some(StrategyPpStop::Printf)
    );

    let mut low = built("Ac Kd Qh", 0, &[100.0], "22");
    let Node::Action(a) = &mut low.game.root else {
        panic!("root")
    };
    let (c1, c2) = low.game.t.hands[a.player][0];
    assert!(combo_index(c1, c2) < 245);
    a.strat_sum[0] = 0.5;
    assert_eq!(original_pio_strategy_pp(a, &low.game.t.hands), None);

    let river = built("Kc Qd 7h 4s 2c", 2, &[100.0], "AA");
    let Node::Action(a) = &river.game.root else {
        panic!("root")
    };
    assert_eq!(original_pio_strategy_pp(a, &river.game.t.hands), None);
    assert_eq!(pio_cfr_strategy_pp(a, &river.game.t.hands), None);
}

/// `0x1401881a0` writes action 0 at `dest + 4 * L`. A fresh two-action
/// pack is `decode_pair(65535, 0)`, which is 0.5. A river `L` is the
/// strength position: KK sits past lane 168, and a weak `35` inside
/// that window becomes 1 when its word is cleared. A flop `L` is the
/// combo index, so clearing `2d2c` moves lane 0 only.
#[test]
fn v4_action0_class_lanes_reads_the_expanded_row() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board: board.clone(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    v4_install_build_payload(&mut g.game.root, &g.nodes, &g.game.t.hands);
    let Node::Action(a) = &mut g.game.root else {
        panic!("root");
    };
    let fresh = v4_action0_class_lanes(a, &g.nodes.get(a.id), &g.game.t.hands).unwrap();
    assert!(fresh.iter().all(|v| v.to_bits() == 0.5f32.to_bits()));
    let pos = crate::river_order::river_strength_pos(&a.board);
    let (c1, c2) = g.game.t.hands[0][0];
    let at = pos[combo_index(c1, c2)] as usize;
    // KK is near the strong end. Weakest-first puts it outside 0..168,
    // so clearing it must not move a class lane.
    assert!(at >= 169, "strength lane {at}");
    let mut a_slot = g.nodes.slot(a.id);
    let v4 = a_slot.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
    v4.front_word[0] = 0;
    v4.front_byte[0] = 0;
    let lanes = v4_action0_class_lanes(a, &a_slot, &g.game.t.hands).unwrap();
    assert!(lanes.iter().all(|v| v.to_bits() == 0.5f32.to_bits()));

    let mut cfg = TreeConfig {
        board: board.clone(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    let oop = Range::parse("35o").unwrap();
    let ip = Range::parse("KK").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    v4_install_build_payload(&mut g.game.root, &g.nodes, &g.game.t.hands);
    let Node::Action(a) = &mut g.game.root else {
        panic!("root");
    };
    let pos = crate::river_order::river_strength_pos(&a.board);
    let h = g.game.t.hands[0]
        .iter()
        .position(|&(x, y)| (pos[combo_index(x, y)] as usize) < 169)
        .expect("a weak 35");
    let (x, y) = g.game.t.hands[0][h];
    let at = pos[combo_index(x, y)] as usize;
    let mut a_slot = g.nodes.slot(a.id);
    let v4 = a_slot.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
    v4.front_word[h] = 0;
    v4.front_byte[h] = 0;
    let lanes = v4_action0_class_lanes(a, &a_slot, &g.game.t.hands).unwrap();
    assert_eq!(lanes[at].to_bits(), 1.0f32.to_bits());
    let other = if at == 0 { 1 } else { 0 };
    assert_eq!(lanes[other].to_bits(), 0.5f32.to_bits());

    let flop = parse_board("Ac Kd 2h").unwrap();
    let mut cfg = TreeConfig {
        board: flop,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = vec![100.0];
    let oop = Range::parse("22").unwrap();
    let ip = Range::parse("KK").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    v4_install_build_payload(&mut g.game.root, &g.nodes, &g.game.t.hands);
    let Node::Action(a) = &mut g.game.root else {
        panic!("root");
    };
    let h = g.game.t.hands[0]
        .iter()
        .position(|&(x, y)| combo_index(x, y) == 0)
        .unwrap();
    let mut a_slot = g.nodes.slot(a.id);
    let v4 = a_slot.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
    v4.front_word[h] = 0;
    v4.front_byte[h] = 0;
    let lanes = v4_action0_class_lanes(a, &a_slot, &g.game.t.hands).unwrap();
    assert_eq!(lanes[0].to_bits(), 1.0f32.to_bits());
    assert_eq!(lanes[1].to_bits(), 0.5f32.to_bits());
}

/// A nonzero removal counter stores `1/n` on every row. KdKs is past
/// combo 1080 and still takes the zero-counter store.
#[test]
fn river_mask_blend_counts_the_shared_king() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0];
    let oop = Range::parse("AA").unwrap();
    let ip = Range::parse("KdKh,KdKs,KsQc,KdQc").unwrap();
    let mut river = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
    let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let kd_kh = find(&river.game.t.hands[1], 45, 46);
    let kd_ks = find(&river.game.t.hands[1], 45, 47);
    let kd_qc = find(&river.game.t.hands[1], 45, 40);
    let ks_qc = find(&river.game.t.hands[1], 47, 40);
    assert!(combo_index(45, 47) >= 1081);
    {
        let Node::Action(a) = &mut river.game.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &mut a.children[1] else {
            panic!("bet child");
        };
        assert_eq!(ipn.player, 1);
        assert!(river_equal_uses_mask(ipn.player, &ipn.children));
        ipn.strat_sum.fill(0.3);
        ipn.regrets.fill(9.0);
    }
    pio_cfr_set_equal_tree(
        &mut river.game.root,
        &river.nodes,
        &river.game.t.hands,
        false,
    );
    {
        let Node::Action(a) = &river.game.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let n = river.game.t.hands[1].len();
        let n_act = ipn.actions.len();
        let nm1 = 1.0f32 / (n_act - 1) as f32;
        let mut acc_nm1 = 0.0f32;
        for _ in 0..n_act - 1 {
            acc_nm1 += nm1;
        }
        let last_nm1 = 1.0 - acc_nm1;
        let share = 1.0f32 / n_act as f32;
        let mut acc_n = 0.0f32;
        for _ in 0..n_act - 1 {
            acc_n += share;
        }
        let last_n = 1.0 - acc_n;
        for h in [kd_kh, kd_ks, kd_qc] {
            for k in 0..n_act - 1 {
                assert_eq!(ipn.strat_sum[k * n + h].to_bits(), nm1.to_bits());
                assert_eq!(ipn.regrets[k * n + h].to_bits(), 9.0f32.to_bits());
            }
            assert_eq!(
                ipn.strat_sum[(n_act - 1) * n + h].to_bits(),
                last_nm1.to_bits()
            );
            assert_eq!(ipn.regrets[(n_act - 1) * n + h].to_bits(), 0.0f32.to_bits());
        }
        for k in 0..n_act - 1 {
            assert_eq!(ipn.strat_sum[k * n + ks_qc].to_bits(), share.to_bits());
            assert_eq!(ipn.regrets[k * n + ks_qc].to_bits(), 9.0f32.to_bits());
        }
        assert_eq!(
            ipn.strat_sum[(n_act - 1) * n + ks_qc].to_bits(),
            last_n.to_bits()
        );
        assert_eq!(
            ipn.regrets[(n_act - 1) * n + ks_qc].to_bits(),
            9.0f32.to_bits()
        );
    }

    let mut flag0 = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    {
        let Node::Action(a) = &mut flag0.game.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &mut a.children[1] else {
            panic!("bet child");
        };
        ipn.strat_sum.fill(0.3);
        ipn.regrets.fill(9.0);
    }
    original_pio_set_equal_tree(
        &mut flag0.game.root,
        &flag0.nodes,
        &flag0.game.t.hands,
        false,
    );
    {
        let Node::Action(a) = &flag0.game.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let n = flag0.game.t.hands[1].len();
        let n_act = ipn.actions.len();
        let nm1 = 1.0f32 / (n_act - 1) as f32;
        let mut acc_nm1 = 0.0f32;
        for _ in 0..n_act - 1 {
            acc_nm1 += nm1;
        }
        let share = 1.0f32 / n_act as f32;
        let mut acc_n = 0.0f32;
        for _ in 0..n_act - 1 {
            acc_n += share;
        }
        for h in [kd_kh, kd_ks, kd_qc] {
            for k in 0..n_act - 1 {
                assert_eq!(ipn.strat_sum[k * n + h].to_bits(), nm1.to_bits());
            }
            assert_eq!(
                ipn.strat_sum[(n_act - 1) * n + h].to_bits(),
                (1.0 - acc_nm1).to_bits()
            );
        }
        for k in 0..n_act - 1 {
            assert_eq!(ipn.strat_sum[k * n + ks_qc].to_bits(), share.to_bits());
        }
        assert_eq!(
            ipn.strat_sum[(n_act - 1) * n + ks_qc].to_bits(),
            (1.0 - acc_n).to_bits()
        );
        assert!(ipn.regrets.iter().all(|&x| x == 9.0));
    }
}

/// The mask byte is the published index. AA plus two kings puts those
/// kings in the last two records. Byte 0 on KdKh rewrites that row.
/// KdKs stays on the stored row.
#[test]
fn river_mask_byte_uses_the_published_index() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board: board.clone(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0];
    let oop = Range::parse("AA").unwrap();
    let ip = Range::parse("KdKh,KdKs").unwrap();
    let mut river = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    let mut live = [false; NUM_COMBOS];
    for side in &river.game.t.hands {
        for &(c1, c2) in side {
            live[combo_index(c1, c2)] = true;
        }
    }
    let order = river_published_order(&board, &live);
    let kd_kh = combo_index(45, 46);
    let kd_ks = combo_index(45, 47);
    let at_kh = order.iter().position(|&c| c == kd_kh as u16).unwrap();
    let at_ks = order.iter().position(|&c| c == kd_ks as u16).unwrap();
    assert_eq!(order.len(), 8);
    assert!(at_kh == 6 || at_kh == 7);
    assert!(at_ks == 6 || at_ks == 7);
    assert_ne!(at_kh, at_ks);
    assert!(river_strength_pos(&board)[kd_kh] as usize > 7);
    {
        let Node::Action(a) = &mut river.game.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &mut a.children[1] else {
            panic!("bet child");
        };
        assert_eq!(ipn.player, 1);
        assert!(river_equal_uses_mask(ipn.player, &ipn.children));
        ipn.strat_sum.fill(0.3);
        ipn.regrets.fill(9.0);
        let mut mask = vec![1u8; NUM_COMBOS];
        mask[at_kh] = 0;
        river
            .nodes
            .slot(ipn.id)
            .get_or_insert_with(Default::default)
            .combo_lock = Some(mask);
    }
    pio_cfr_set_equal_tree(
        &mut river.game.root,
        &river.nodes,
        &river.game.t.hands,
        false,
    );
    let Node::Action(a) = &river.game.root else {
        panic!("river");
    };
    let Node::Action(ipn) = &a.children[1] else {
        panic!("bet child");
    };
    let n = river.game.t.hands[1].len();
    let n_act = ipn.actions.len();
    let h_kh = river.game.t.hands[1]
        .iter()
        .position(|&h| h == (45, 46) || h == (46, 45))
        .unwrap();
    let h_ks = river.game.t.hands[1]
        .iter()
        .position(|&h| h == (45, 47) || h == (47, 45))
        .unwrap();
    let share = 1.0f32 / (n_act - 1) as f32;
    for k in 0..n_act - 1 {
        assert_eq!(ipn.strat_sum[k * n + h_kh].to_bits(), share.to_bits());
        assert_eq!(ipn.strat_sum[k * n + h_ks].to_bits(), 0.3f32.to_bits());
    }
}

#[test]
fn halfword_round_trip_of_the_even_row() {
    let (word, byte) = encode_pair(0.5, 0.5);
    assert_eq!((word, byte), (65535, 0));
    let (w0, w1) = decode_pair(word, byte);
    assert!(
        (w0 - 0.5).abs() < 1e-5 && (w1 - 0.5).abs() < 1e-5,
        "{w0} {w1}"
    );
    assert_eq!(pack_half(0.0), 0);
    assert_eq!(unpack_half(0), 0.0);
    assert_eq!(v4_slots(1.0), (0.0, f32::from_bits(0x3e75c28f)));
    assert_eq!(v4_slots(30.0), (1.0, f32::from_bits(0x3e75c28f)));
    assert_eq!(v4_slots(30.25), (1.0, f32::from_bits(0x3df5c28f)));
    let even = encode3([
        f32::from_bits(0x3eaaaaab),
        f32::from_bits(0x3eaaaaab),
        f32::from_bits(0x3eaaaaab),
    ]);
    assert_eq!(even.2, 0);
    assert_eq!(even.0, even.1);
    let back = decode3(even.0, even.1, even.2);
    for w in back {
        assert!((w - 1.0 / 3.0).abs() < 1e-3, "{w}");
    }
    let (a, b, byte) = encode3([0.2, 0.5, 0.3]);
    assert_eq!(byte, 1);
    let got = decode3(a, b, byte);
    assert!((got[0] - 0.2).abs() < 1e-3, "{}", got[0]);
    assert!((got[1] - 0.5).abs() < 1e-3, "{}", got[1]);
    assert!((got[2] - 0.3).abs() < 1e-3, "{}", got[2]);
    let (a, b, byte) = encode3([0.2, 0.3, 0.5]);
    assert_eq!(byte, 2);
    let got = decode3(a, b, byte);
    assert!((got[2] - 0.5).abs() < 1e-3, "{}", got[2]);
    let even4 = [
        f32::from_bits(0x3e800000),
        f32::from_bits(0x3e800000),
        f32::from_bits(0x3e800000),
        f32::from_bits(0x3e800000),
    ];
    let mut words = [0u16; 3];
    let byte = encode_wide(&even4, &mut words);
    assert_eq!(byte, 0);
    assert_eq!(words[0], words[1]);
    assert_eq!(words[1], words[2]);
    let mut back = [0.0f32; 4];
    decode_wide(&words, byte, &mut back);
    for w in &back {
        assert!((w - 0.25).abs() < 1e-3, "{w}");
    }
    let tilted = [0.1, 0.4, 0.2, 0.3];
    let byte = encode_wide(&tilted, &mut words);
    assert_eq!(byte, 1);
    decode_wide(&words, byte, &mut back);
    assert!((back[1] - 0.4).abs() < 1e-3, "{}", back[1]);
    assert!((back[0] - 0.1).abs() < 1e-3, "{}", back[0]);
    let even5 = [0.2f32; 5];
    let mut words5 = [0u16; 4];
    let byte = encode_wide(&even5, &mut words5);
    assert_eq!(byte, 0);
    let mut back5 = [0.0f32; 5];
    decode_wide(&words5, byte, &mut back5);
    for w in &back5 {
        assert!((w - 0.2).abs() < 1e-3, "{w}");
    }
}

/// River KK vs QQ, one pot-sized bet. The front row moves on the first
/// iteration: KK prefers the bet, QQ prefers the fold. Regrets stay zero.
/// A locked root keeps the row it had.
#[test]
fn v4_small_bets_the_nuts_and_folds() {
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
    g.iterate_v4_small();
    let (bet, fold) = {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child")
        };
        assert!(matches!(
            ipn.actions.first(),
            Some(theta_postflop::tree::Action::Fold)
        ));
        let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
        (bet, fold)
    };
    assert!(bet > 0.6, "bet {bet}");
    assert!(fold > 0.6, "fold {fold}");
    for _ in 0..20 {
        g.iterate_v4_small();
    }
    let frozen = {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        assert!(bet > 0.8, "bet after 21 {bet}");
        root.strat_sum.clone()
    };
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root")
        };
        root.locked = true;
    }
    let ip_before = {
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("ip")
        };
        v4_of(&g.nodes, ipn.id).unwrap().bf.clone()
    };
    for _ in 0..4 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.strat_sum, frozen);
    let Node::Action(ipn) = &root.children[1] else {
        panic!("ip")
    };
    assert_ne!(v4_of(&g.nodes, ipn.id).unwrap().bf, ip_before);
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.8, "fold after 21 {fold}");
}

/// A check incentive of 10_000 is added onto the check lane before the
/// packed update, so the root leaves the pure bet.
#[test]
fn v4_small_check_incentive_moves_off_the_bet() {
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
    let mut plain = pio_game(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
    plain.iterate_v4_small();
    let bet0 = {
        let Node::Action(root) = &plain.game.root else {
            panic!("root")
        };
        mean_row(&root.strat_sum, 1, root.actions.len())
    };
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    {
        let Node::Action(root) = &mut g.game.root else {
            panic!("root")
        };
        root.set_incentives_row(Some(vec![10_000.0, 0.0]));
    }
    g.iterate_v4_small();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let bet = mean_row(&root.strat_sum, 1, root.actions.len());
    assert!(bet < bet0, "check bonus left the bet at {bet} (was {bet0})");
    assert!(bet < 0.5, "check bonus bet {bet}");
}

/// A missing class member contributes 0 and still divides. On `AhKhQh`
/// the three off-suit deuce pairs are one class.
#[test]
fn suit_class_average_divides_by_the_full_class() {
    let board = parse_board("AhKhQh").unwrap();
    let map = suit_iso(&board).unwrap();
    let hands = [(1u8, 0u8), (3, 1)];
    let mut row = vec![3.0f64, 9.0];
    average_suit_class(&mut row, &hands, &map);
    assert_eq!(row[0].to_bits(), 4.0f64.to_bits());
    assert_eq!(row[1].to_bits(), 4.0f64.to_bits());
    let mut kept = vec![5.0f64, 9.0];
    let rainbow = parse_board("KcQd7h").unwrap();
    average_suit_class_rows(true, &rainbow, &hands, &mut [kept.clone()], &mut kept);
    assert_eq!(kept[0], 5.0);
    assert_eq!(kept[1], 9.0);
}

/// `v4_small` and `v4_large` average on the same build bit. The type-4
/// root is what stores it, and a hiros root stands in for that store.
/// `AcKd` has no matchup against `AcKc`, so its row stays the zero fill.
/// `AdKs` is updated. The class mean writes both rows.
#[test]
fn v4_suit_iso_averages_a_monotone_flop() {
    let rows = |board: &str, on: bool, large: bool| {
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
        let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
        g.suit_iso = on;
        if large {
            g.iterate_v4_large();
        } else {
            g.iterate_v4_small();
        }
        let find = |cards: (u8, u8)| {
            g.game.t.hands[0]
                .iter()
                .position(|&p| p == cards || p == (cards.1, cards.0))
                .expect("hand")
        };
        let blocked = find((48, 45));
        let clear = find((49, 47));
        let Node::Action(root) = &g.game.root else {
            panic!("root")
        };
        let n_act = root.actions.len();
        let h = root.strat_sum.len() / n_act;
        let row = |hand: usize| -> Vec<f32> {
            (0..n_act).map(|a| root.strat_sum[a * h + hand]).collect()
        };
        (row(blocked), row(clear))
    };
    let off = rows("AhKhQh", false, false);
    let on = rows("AhKhQh", true, false);
    assert_ne!(off.0, off.1, "v4_small did not split {off:?}");
    assert_eq!(on.0, on.1, "v4_small class mean {on:?}");
    assert_ne!(on.0, off.0, "v4_small left the dead combo");
    let river_off = rows("AhKhQh2c3d", false, false);
    let river_on = rows("AhKhQh2c3d", true, false);
    assert_eq!(river_off, river_on);
    let large_off = rows("AhKhQh", false, true);
    let large_on = rows("AhKhQh", true, true);
    assert_ne!(
        large_off.0, large_off.1,
        "v4_large did not split {large_off:?}"
    );
    assert_eq!(large_on.0, large_on.1, "v4_large class mean {large_on:?}");
}

/// Two actions. A lane below `width & !7` stores raw `vrsqrtps` and
/// `vrcpps` of the sum. A lane at that index stores the Newton tail.
/// The stored word is the sqrt-pack, so the check compares the
/// decoded front. KsKh is past combo 1081 and still in the width.
#[test]
fn v4_small_lane_splits_on_width() {
    let scale = f32::from_bits(0x3e75c28f);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c099 = f32::from_bits(0x3f7d70a4);
    let c001 = f32::from_bits(0x3c23d70a);
    let (fw0, fw1) = decode_pair(65535, 0);
    let v0 = 1.0f32;
    let v1 = 5.0f32;
    let dot = fw0 * v0 + fw1 * v1;
    let d0 = v0 - dot;
    let d1 = v1 - dot;
    let packed = |vector: bool, c_street: f32| -> u32 {
        let x0 = c02 * d0 * d0;
        let x1 = c02 * d1 * d1;
        let (y0, y1) = if vector {
            (rsqrt_raw(x0 + c_street), rsqrt_raw(x1 + c_street))
        } else {
            (rsqrt_newton(x0 + c_street), rsqrt_newton(x1 + c_street))
        };
        let q0 = c099 * fw0 * (1.0 + scale * d0 * y0) + c001 * fw0;
        let q1 = c099 * fw1 * (1.0 + scale * d1 * y1) + c001 * fw1;
        let (a0, a1) = if vector {
            (bitlog(q0, 0.5 * rcp_raw(q0)), bitlog(q1, 0.5 * rcp_raw(q1)))
        } else {
            (bitlog(q0, 0.5 / q0), bitlog(q1, 0.5 / q1))
        };
        let inv = if vector {
            rcp_raw(a0 + a1)
        } else {
            1.0 / (a0 + a1)
        };
        decode_pair(
            encode_pair(a0 * inv, a1 * inv).0,
            encode_pair(a0 * inv, a1 * inv).1,
        )
        .0
        .to_bits()
    };
    let run = |board: &[u8], oop: (u8, u8)| -> u32 {
        let mut a = theta_postflop::tree::ActionNode::new(
            0,
            vec![theta_postflop::tree::Action::Check; 2].into(),
            Default::default(),
            vec![0.0; 2].into(),
            vec![0.25; 2].into(),
            100.0,
            [0.0, 0.0],
            board.to_vec().into(),
        );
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
        v4_update(
            &mut a,
            &mut None,
            &[vec![1.0f64], vec![5.0]],
            &g,
            &[1.0],
            1.0,
        );
        a.strat_sum[0].to_bits()
    };
    let flop_c = f32::from_bits(0x3c23d70a);
    let flop = parse_board("Kc Qd 7h").unwrap();
    let raw = packed(true, flop_c);
    let tail = packed(false, flop_c);
    assert_ne!(raw, tail);
    assert_eq!(run(&flop, (1, 0)), raw);
    assert_eq!(run(&flop, (51, 50)), tail);

    let river_c = f32::from_bits(0x358637bd);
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
    let raw_r = packed(true, river_c);
    let tail_r = packed(false, river_c);
    assert_ne!(raw_r, tail_r);
    assert_eq!(run(&river, kd_kh), raw_r);
    assert_eq!(run(&river, ks_kh), tail_r);
}

/// Same five-action river, with enough combos that lanes below
/// `width & !7` take the raw eight-hand chunk of `0x1401728e0`.
/// JJ+ moves onto the largest bet and the small pairs fold it.
#[test]
fn v4_small_wide_range_uses_the_eight_hand_chunk() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 500.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![50.0, 100.0, 150.0, 200.0];
    cfg.sizes[1][2].bet = vec![50.0, 100.0, 150.0, 200.0];
    let oop = Range::parse("JJ+").unwrap();
    let ip = Range::parse("33,44,55,66").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 5);
    let n = root.strat_sum.len() / 5;
    assert!(n >= 8, "hand count {n}");
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let means: Vec<f32> = (0..5).map(|i| mean_row(&root.strat_sum, i, 5)).collect();
    assert!(means[0] < 0.25, "check {means:?}");
    assert!(means[4] > 0.35, "largest {means:?}");
    let Node::Action(ipn) = &root.children[4] else {
        panic!("largest-bet child")
    };
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.6, "fold {fold}");
}

/// Check plus fifteen bets. Sixteen actions. Lanes below `width & !7`
/// take the raw chunk. The lane at that bound takes the tail:
/// `vrcpps` Newton of `q * 16` for every action, then an exact divide.
/// KK moves onto the largest bet and QQ folds it. Regrets stay zero.
#[test]
fn v4_small_sixteen_actions_use_the_tail_newton() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 900.0,
        ..Default::default()
    };
    let bets: Vec<f64> = (1..=15).map(|i| i as f64 * 10.0).collect();
    cfg.sizes[0][2].bet = bets.clone();
    cfg.sizes[1][2].bet = bets;
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = pio_game(Game::new(cfg, [&oop, &ip]).unwrap());
    let n = g.game.t.hands[0].len();
    assert!(n < 8, "hand count {n}");
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 16);
    assert!(g.nodes.has(root.id, |p| p.v4.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let means: Vec<f32> = (0..16).map(|i| mean_row(&root.strat_sum, i, 16)).collect();
    assert!(means[0] < 0.2, "check {means:?}");
    assert!(means[15] > means[0], "largest {means:?}");
    let Node::Action(ipn) = &root.children[15] else {
        panic!("largest-bet child")
    };
    let fold = mean_row(&ipn.strat_sum, 0, ipn.actions.len());
    assert!(fold > 0.5, "fold {fold}");
}

/// One pot-sized bet on the turn and the river. The chance scale is
/// `1 / (48 - board_len)`. KK moves onto the bet, regrets stay zero, the
/// two EVs sum to the pot, and exploitability falls.
#[test]
fn v4_small_turn_bets_and_ev_sums_to_the_pot() {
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
    g.iterate_v4_small();
    let ex0 = g.exploitability().0;
    for _ in 0..24 {
        g.iterate_v4_small();
    }
    let (ex, _) = g.exploitability();
    let ev = g.ev();
    let Node::Action(root) = &g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 2);
    assert!(g.nodes.has(root.id, |p| p.v4.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let bet = mean_row(&root.strat_sum, 1, 2);
    assert!(bet > 0.6, "bet {bet} ex0 {ex0} ex {ex}");
    assert!(ex < ex0, "ex {ex} !< {ex0}");
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
}

/// Scalar tail of the inline body (`vrsqrtss` at `0x140330fb0`).
/// Two actions take that tail. The seed is `vrsqrtss`, then a separate
/// multiply and add of `-0.5` and `-3`. An exact `1/sqrt` seed stores
/// a different front. `t = 1` keeps the anchor at the fill.
#[test]
fn incentive_scalar_newton_matches_the_inline_body() {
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
    let n = g.game.t.hands[0].len();
    let n_opp = g.game.t.hands[1].len();
    let Node::Action(root) = &mut g.game.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 2);
    if root.strat_sum.len() != n * 2 {
        root.strat_sum = vec![0.0; n * 2].into();
    }
    let gate = vec![1.0; n];
    let reach = vec![1.0; n_opp];
    let share = 0.5f32;
    let scale = f32::from_bits(0x3e75c28f);
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c01 = f32::from_bits(0x3c23d70a);
    let c099 = f32::from_bits(0x3f7d70a4);
    let eps = f32::from_bits(0x358637bd);
    let tiny = f32::from_bits(0x2b8cbccc);
    let mut differed = false;
    for (c0, c1, old_x) in [
        (1.0f32, 4.0, 0.0),
        (0.0, 1.0, 0.0),
        (0.0, 100.0, 0.0),
        (-3.0, 9.0, 0.0),
        (1.0e-4, 50.0, 0.0),
        (2.0, 2.5, 0.0),
        (0.01, 0.02, 0.0),
        (8.0, -8.0, 0.0),
        (1.0, 4.0, 1.0),
        (0.0, 100.0, f32::from_bits(0x4b000000)),
    ] {
        g.nodes
            .slot(root.id)
            .get_or_insert_with(Default::default)
            .v4_large = Some(Box::new(v4l_fresh(n, 2)));
        g.nodes
            .slot(root.id)
            .as_mut()
            .and_then(|p| p.v4_large.as_mut())
            .unwrap()
            .planes[n] = old_x;
        g.nodes
            .slot(root.id)
            .as_mut()
            .and_then(|p| p.v4_large.as_mut())
            .unwrap()
            .planes[2 * n] = old_x;
        let vals = vec![vec![f64::from(c0); n], vec![f64::from(c1); n]];
        let root_id = root.id;
        v4l_update_over(
            root,
            &mut g.nodes.slot(root_id),
            &vals,
            &g.game.t,
            &reach,
            1.0,
            &gate,
        );
        let dot = share * c0 + share * c1;
        let mut sum = 0.0f32;
        let mut exact_sum = 0.0f32;
        let mut adj0 = 0.0f32;
        let mut exact0 = 0.0f32;
        for k in 0..2 {
            let child = if k == 0 { c0 } else { c1 };
            let d = child - dot;
            let x = c08 * old_x + c02 * d * d;
            let y = rsqrt_newton_sep(x + c01);
            let inner = (scale * y) * d + 1.0;
            let q = c099 * (share * inner).max(eps) + c01 * share;
            let adj_k = if q > tiny {
                bitlog_sep(q, 1.0 / (q * 2.0))
            } else {
                q
            };
            let adj_k = adj_k.max(tiny);
            if k == 0 {
                adj0 = adj_k;
            }
            sum += adj_k;
            let y_exact = rsqrt_approx(x + c01);
            let inner_e = scale.mul_add(d * y_exact, 1.0);
            let q_e = (share * inner_e).max(eps).mul_add(c099, c01 * share);
            let adj_e = if q_e > tiny {
                q_adjust_over_a(q_e, 2)
            } else {
                q_e
            };
            let adj_e = adj_e.max(tiny);
            if k == 0 {
                exact0 = adj_e;
            }
            exact_sum += adj_e;
        }
        // `vdivss` of 1.0 by the sum at `0x1403325c0`, then `vmulss`
        // of the adjusted weight at `0x1403325ce`.
        let p = adj0 * (1.0 / sum);
        let p_exact = exact0 * (1.0 / exact_sum);
        let planes = &v4l_of(&g.nodes, root.id).unwrap().planes;
        assert_eq!(planes[0].to_bits(), p.to_bits(), "{c0} {c1} {old_x}");
        assert_eq!(root.strat_sum[0].to_bits(), p.to_bits());
        assert_eq!(planes[(4 - 1) * n].to_bits(), share.to_bits());
        if p.to_bits() != p_exact.to_bits() {
            differed = true;
        }
    }
    assert!(differed, "exact sqrt stored the same front on every pair");
}

/// `0x140319b1b` stores `0x140360e60` when scalar `q == 0` and `d > 0`.
/// Bit-logging `0x140361050` by `0.25` (`0x140360e64`) is that dword.
#[test]
fn four_action_scalar_floor_matches_the_loaded_constant() {
    let eps = f32::from_bits(0x358637bd);
    let quarter = f32::from_bits(0x3e800000);
    assert_eq!(q_adjust_div(eps, quarter).to_bits(), 0x358e8c2d);
    let third = f32::from_bits(0x3eaaaaab);
    assert_eq!(q_adjust_div(eps, third).to_bits(), 0x358eb78d);
}

/// The v4 walk splits across threads but sums in a fixed order: same bits on 1 and 4 threads (the Pio half
/// of theta-postflop's `results_do_not_depend_on_the_thread_count`, moved here in refactor phase 3).
#[test]
fn v4_small_does_not_depend_on_the_thread_count() {
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        pool.install(|| {
            let mut b = turn_game();
            for _ in 0..4 {
                b.iterate_v4_small();
            }
            let Node::Action(y) = &b.game.root else {
                panic!()
            };
            (
                y.strat_sum.iter().map(|f| f.to_bits()).collect::<Vec<_>>(),
                b.ev()[0].to_bits(),
            )
        })
    };
    assert!(run(1) == run(4));
}

/// The Pio walks expand an isomorphic build first and run on the full tree (was the end of theta-postflop's
/// `isomorphic_build_matches_the_full_tree`).
#[test]
fn pio_walks_run_on_an_expanded_isomorphic_tree() {
    let mut cfg = TreeConfig {
        board: parse_board("Ks 7s 2h").unwrap(),
        pot: 100.0,
        eff_stack: 150.0,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![75.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s").unwrap();
    let opts = theta_postflop::solver::BuildOptions {
        compressed: false,
        isomorphic: true,
    };
    let mut iso = pio_game(Game::with_options(cfg, [&r, &r], opts).unwrap());
    assert!(iso.is_isomorphic());
    for _ in 0..3 {
        iso.iterate();
    }
    iso.iterate_v4_small();
    assert!(!iso.is_isomorphic());
    assert!(iso.ev().iter().all(|x| x.is_finite()));
}
