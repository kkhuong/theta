//! Tests of the Pio walks (moved from theta-postflop's solver in refactor phase 3).

use super::*;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::tree::TreeConfig;

/// Lowest-index argmax in `byte`. The two words are the other actions, in order.
fn encode3(p: [f32; 3]) -> (u16, u16, u8) {
    let mut words = [0u16; 2];
    let byte = encode_wide(&p, &mut words);
    (words[0], words[1], byte)
}

fn decode3(w0: u16, w1: u16, byte: u8) -> [f32; 3] {
    let mut w = [0.0; 3];
    decode_wide(&[w0, w1], byte, &mut w);
    w
}

fn mean_row(strat: &[f32], action: usize, n_act: usize) -> f32 {
    let n = strat.len() / n_act;
    let row = &strat[action * n..(action + 1) * n];
    row.iter().sum::<f32>() / n as f32
}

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
    let mut node = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 4].into(), vec![0.5; 4].into(), 100.0, [0.0, 0.0], flop.clone().into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4: Some(Box::new(theta_postflop::tree::V4Small {
            front_word: vec![7, 8],
            front_byte: vec![9, 9],
            anchor_word: vec![3, 4],
            anchor_byte: vec![5, 5],
            bf: vec![1, 2, 3, 4],
            g: 6.0,
        })), ..Default::default() }));
        a
    };
    v4_set_strategy_pack(&mut node, &hands, 0, &[0.0, 1.0]);
    v4_set_strategy_pack(&mut node, &hands, 1, &[1.0, 0.0]);
    let v4 = node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word, vec![0, 0]);
    assert_eq!(v4.anchor_word, vec![0, 0]);
    assert_eq!(v4.front_byte, vec![1, 0]);
    assert_eq!(v4.anchor_byte, vec![1, 0]);
    assert_eq!(v4.bf, vec![1, 2, 3, 4]);
    assert_eq!(v4.g.to_bits(), 6.0f32.to_bits());

    let mut three = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 3].into(), Default::default(), vec![0.0; 6].into(), vec![0.25; 6].into(), 100.0, [0.0, 0.0], flop.into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4: Some(Box::new(theta_postflop::tree::V4Small {
            front_word: vec![1; 4],
            front_byte: vec![9, 9],
            anchor_word: vec![2; 4],
            anchor_byte: vec![8, 8],
            bf: vec![9; 6],
            g: 3.0,
        })), ..Default::default() }));
        a
    };
    v4_set_strategy_pack(&mut three, &hands, 0, &[0.2, 0.1, 0.7]);
    v4_set_strategy_pack(&mut three, &hands, 1, &[0.4, 0.4, 0.1]);
    let w02 = pack_prob(0.2);
    let w01 = pack_prob(0.1);
    let w04 = pack_prob(0.4);
    let v4 = three.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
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
    let pos = theta_postflop::eval::river_strength_pos(&river);
    assert!(live >= 1081);
    assert!((pos[live] as usize) < 1081);
    assert_eq!(pos[blocked], u16::MAX);
    let river_hands = [(ks, kd), (kc, kd)];
    let mut river_node = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 4].into(), vec![0.5; 4].into(), 100.0, [0.0, 0.0], river.into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4: Some(Box::new(theta_postflop::tree::V4Small {
            front_word: vec![7, 8],
            front_byte: vec![9, 9],
            anchor_word: vec![3, 4],
            anchor_byte: vec![5, 5],
            bf: vec![1, 2, 3, 4],
            g: 1.5,
        })), ..Default::default() }));
        a
    };
    v4_set_strategy_pack(&mut river_node, &river_hands, 0, &[0.0, 1.0]);
    v4_set_strategy_pack(&mut river_node, &river_hands, 1, &[0.0, 1.0]);
    let v4 = river_node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word[0], 0);
    assert_eq!(v4.anchor_word[0], 0);
    assert_eq!(v4.front_byte[0], 1);
    assert_eq!(v4.anchor_byte[0], 1);
    assert_eq!(v4.front_word[1], 8);
    assert_eq!(v4.anchor_word[1], 4);
    assert_eq!(v4.front_byte[1], 9);
    assert_eq!(v4.anchor_byte[1], 5);
    assert_eq!(v4.bf, vec![1, 2, 3, 4]);

    node.actions.truncate(1);
    node.strat_sum.truncate(2);
    let before = node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word.clone();
    v4_set_strategy_pack(&mut node, &hands, 0, &[1.0]);
    assert_eq!(node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word, before);
    if let Some(p) = node.pio.as_mut() {
        p.v4 = None;
    }
    v4_set_strategy_pack(&mut node, &hands, 0, &[0.0, 1.0]);
    assert!(node.pio.as_ref().is_none_or(|p| p.v4.is_none()));
}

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
    let mut node = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 4].into(), vec![0.5; 4].into(), 100.0, [0.0, 0.0], flop.clone().into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4_large: Some(Box::new(theta_postflop::tree::V4Large { planes })), ..Default::default() }));
        a
    };
    assert!(v4l_set_strategy_pack(&mut node, &hands, 0, &[0.2, 0.9]));
    assert!(!v4l_set_strategy_pack(
        &mut node,
        &hands,
        1,
        &[0.8]
    ));
    let planes = &node.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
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
    let mut three = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 3].into(), Default::default(), vec![0.0; 3].into(), vec![0.25; 3].into(), 100.0, [0.0, 0.0], flop.into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4_large: Some(Box::new(theta_postflop::tree::V4Large { planes: planes3 })), ..Default::default() }));
        a
    };
    assert!(v4l_set_strategy_pack(
        &mut three,
        &hands[..1],
        0,
        &[0.6, 0.6, 0.1]
    ));
    let planes3 = &three.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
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
    let mut river_node = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 4].into(), vec![0.5; 4].into(), 100.0, [0.0, 0.0], river.into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4_large: Some(Box::new(theta_postflop::tree::V4Large {
            planes: river_planes,
        })), ..Default::default() }));
        a
    };
    assert!(v4l_set_strategy_pack(
        &mut river_node,
        &river_hands,
        0,
        &[0.25, 0.5]
    ));
    assert!(!v4l_set_strategy_pack(
        &mut river_node,
        &river_hands,
        1,
        &[0.25, 0.5]
    ));
    let river_planes = &river_node.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
    assert_eq!(river_planes[0].to_bits(), 0.25f32.to_bits());
    assert_eq!(river_planes[1].to_bits(), 1.0f32.to_bits());
    assert_eq!(river_planes[6].to_bits(), 0.25f32.to_bits());
    assert_eq!(river_planes[7].to_bits(), 1.0f32.to_bits());
    assert_eq!(river_planes[2].to_bits(), 1.0f32.to_bits());
    assert_eq!(river_node.strat_sum[1].to_bits(), 0.5f32.to_bits());
    if let Some(p) = river_node.pio.as_mut() {
        p.v4_large = None;
    }
    assert!(!v4l_set_strategy_pack(
        &mut river_node,
        &river_hands,
        0,
        &[0.25, 0.5]
    ));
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

    let mut pair = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 4].into(), vec![0.25; 4].into(), 100.0, [0.0, 0.0], flop.clone().into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { combo_lock: Some(mask.clone()), v4: Some(Box::new(theta_postflop::tree::V4Small {
            front_word: vec![0, 0],
            front_byte: vec![0, 1],
            anchor_word: vec![65535, 100],
            anchor_byte: vec![0, 1],
            bf: vec![9, 8, 7, 6],
            g: 4.0,
        })), ..Default::default() }));
        a
    };
    v4_lock_copy(&mut pair, &hands, 0x8000_0000);
    let v4 = pair.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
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
    pair.pio.get_or_insert_with(Default::default).combo_lock = Some(vec![0; 1326]);
    v4_lock_copy(&mut pair, &hands, 0x8000_0000);
    let v4 = pair.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert_eq!(v4.front_word, vec![65535, 100]);
    assert_eq!(v4.front_byte, vec![0, 1]);
    let (a0, a1) = decode_pair(100, 1);
    assert_eq!(pair.strat_sum[1].to_bits(), a0.to_bits());
    assert_eq!(pair.strat_sum[3].to_bits(), a1.to_bits());

    let mut three = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 3].into(), Default::default(), vec![0.0; 6].into(), vec![0.25; 6].into(), 100.0, [0.0, 0.0], flop.into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { combo_lock: Some(mask), v4: Some(Box::new(theta_postflop::tree::V4Small {
            front_word: vec![1, 2, 3, 4],
            front_byte: vec![1, 2],
            anchor_word: vec![100, 200, 300, 400],
            anchor_byte: vec![0, 1],
            bf: vec![9; 6],
            g: 4.0,
        })), ..Default::default() }));
        a
    };
    // front is action-major: k * n + h. Anchor the same.
    v4_lock_copy(&mut three, &hands, 0x8000_0000);
    let v4 = three.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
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
    let mut large = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 4].into(), vec![0.25; 4].into(), 100.0, [0.0, 0.0], parse_board("KcQd7h").unwrap().into());
        a.locked = true;
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { combo_lock: Some(vec![0; 1326]), v4: Some(Box::new(theta_postflop::tree::V4Small {
            front_word: vec![1, 1],
            front_byte: vec![0, 0],
            anchor_word: vec![65535, 65535],
            anchor_byte: vec![0, 0],
            bf: vec![0; 4],
            g: 0.0,
        })), v4_large: Some(Box::new(theta_postflop::tree::V4Large { planes })), ..Default::default() }));
        a
    };
    v4_lock_copy(&mut large, &hands, 0x4000_0000 | 0x8000_0000);
    let planes = &large.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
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
    assert_eq!(large.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word, vec![1, 1]);

    let mut planes3 = vec![0.0f32; 7];
    planes3[0] = 0.9;
    planes3[1] = 0.8;
    planes3[2] = 7.0;
    planes3[3] = 8.0;
    planes3[4] = 9.0;
    planes3[5] = 0.2;
    planes3[6] = 0.4;
    let mut large3 = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 3].into(), Default::default(), vec![0.0; 3].into(), vec![0.25; 3].into(), 100.0, [0.0, 0.0], parse_board("KcQd7h").unwrap().into());
        a.locked = true;
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4_large: Some(Box::new(theta_postflop::tree::V4Large { planes: planes3 })), ..Default::default() }));
        a
    };
    v4_lock_copy(&mut large3, &hands[..1], 0x4000_0000);
    let planes3 = &large3.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
    assert_eq!(planes3[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(planes3[1].to_bits(), 0.4f32.to_bits());
    assert_eq!(planes3[2].to_bits(), 7.0f32.to_bits());
    assert_eq!(planes3[3].to_bits(), 8.0f32.to_bits());
    assert_eq!(planes3[4].to_bits(), 9.0f32.to_bits());
    assert_eq!(large3.strat_sum[0].to_bits(), 0.2f32.to_bits());
    assert_eq!(large3.strat_sum[1].to_bits(), 0.4f32.to_bits());
    assert_eq!(large3.strat_sum[2].to_bits(), (1.0f32 - (0.2 + 0.4)).to_bits());

    if let Some(p) = large.pio.as_mut() {

        p.v4 = None;

    }
    large.locked = true;
    large.strat_sum = vec![0.25; 2].into();
    large.actions.truncate(1);
    let before = large.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes.clone();
    v4_lock_copy(&mut large, &hands[..1], 0x4000_0000);
    assert_eq!(large.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes, before);
    assert_eq!(large.strat_sum, vec![0.25; 2]);

    let front = three.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word.clone();
    three.locked = true;
    if let Some(p) = three.pio.as_mut() {
        p.combo_lock = None;
    }
    v4_lock_copy(&mut three, &hands, 0x0100_0000);
    assert_eq!(three.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().front_word, front);
    if let Some(p) = three.pio.as_mut() {
        p.v4 = None;
    }
    three.strat_sum = vec![0.25; 6].into();
    v4_lock_copy(&mut three, &hands, 0x8000_0000);
    assert!(three.pio.as_ref().is_none_or(|p| p.v4.is_none()));
    assert_eq!(three.strat_sum, vec![0.25; 6]);

    let river = parse_board("KcQd7h4s2c").unwrap();
    let ks = theta_postflop::cards::parse_card("Ks").unwrap();
    let kd = theta_postflop::cards::parse_card("Kd").unwrap();
    let kc = theta_postflop::cards::parse_card("Kc").unwrap();
    let live = theta_postflop::cards::combo_index(ks, kd);
    let blocked = theta_postflop::cards::combo_index(kc, kd);
    let pos = theta_postflop::eval::river_strength_pos(&river);
    assert!(live >= 1081);
    assert!((pos[live] as usize) < 1081);
    assert_eq!(pos[blocked], u16::MAX);
    let mut river_mask = vec![0u8; 1081];
    river_mask[pos[live] as usize] = 7;
    let river_hands = [(ks, kd), (kc, kd)];
    let mut river_node = {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 4].into(), vec![0.25; 4].into(), 100.0, [0.0, 0.0], river.into());
        a.pio = Some(Box::new(theta_postflop::tree::PioNode { combo_lock: Some(river_mask), v4: Some(Box::new(theta_postflop::tree::V4Small {
            front_word: vec![0, 0],
            front_byte: vec![0, 0],
            anchor_word: vec![65535, 50],
            anchor_byte: vec![1, 0],
            bf: vec![1, 2, 3, 4],
            g: 1.5,
        })), ..Default::default() }));
        a
    };
    v4_lock_copy(&mut river_node, &river_hands, 0x8000_0000);
    let v4 = river_node.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let n = g.t.hands[0].len();
    let n_act = 3;
    let mut row = vec![1.0 / n_act as f32; n_act];
    v4_set_strategy_hand(&mut row);
    assert_ne!(row[0].to_bits(), (1.0f32 / 3.0).to_bits());
    {
        let Node::Action(a) = &mut g.root else {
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
        a.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4));
    }
    {
        let Node::Action(root) = &mut g.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child");
        };
        ipn.locked = true;
        ipn.strat_sum.fill(0.25);
    }
    let frozen = {
        let Node::Action(root) = &g.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child");
        };
        ipn.strat_sum.clone()
    };
    v4_set_equal_tree(&mut g.root, &g.t.hands);
    let Node::Action(a) = &g.root else {
        panic!("root");
    };
    let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert!(v4.bf.iter().all(|&x| x == 7));
    let find = |c1: u8, c2: u8| {
        g.t.hands[0]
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
        let Node::Action(root) = &mut g.root else {
            panic!("root");
        };
        let mut mask = vec![1u8; NUM_COMBOS];
        let pos = river_strength_pos(&root.board);
        mask[pos[combo_index(45, 46)] as usize] = 0;
        root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        root.strat_sum.fill(0.25);
        let mut v4 = v4_fresh(n, n_act);
        v4.front_word.fill(1);
        v4.front_byte.fill(1);
        v4.anchor_word.fill(1);
        v4.anchor_byte.fill(1);
        v4.bf.fill(7);
        root.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4));
    }
    v4_set_equal_tree(&mut g.root, &g.t.hands);
    let Node::Action(a) = &g.root else {
        panic!("root");
    };
    let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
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
    let mut fg = Game::new(flop_cfg, [&oop, &ip]).unwrap();
    let flop_n = fg.t.hands[0].len();
    let flop_at = |c1: u8, c2: u8| {
        fg.t.hands[0]
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let f_kh = flop_at(45, 46);
    let f_ks = flop_at(45, 47);
    assert!(combo_index(45, 47) < 1326);
    {
        let Node::Action(root) = &mut fg.root else {
            panic!("flop");
        };
        assert_eq!(root.actions.len(), n_act);
        assert_eq!(root.board.len(), 3);
        let mut mask = vec![1u8; NUM_COMBOS];
        mask[combo_index(45, 46)] = 0;
        root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        root.strat_sum.fill(0.25);
        let mut v4 = v4_fresh(flop_n, n_act);
        v4.front_word.fill(1);
        v4.front_byte.fill(1);
        v4.anchor_word.fill(1);
        v4.anchor_byte.fill(1);
        v4.bf.fill(7);
        root.pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4));
    }
    v4_set_equal_tree(&mut fg.root, &fg.t.hands);
    let Node::Action(a) = &fg.root else {
        panic!("flop");
    };
    let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let Node::Action(before) = &g.root else {
        panic!("root");
    };
    assert!(before.pio.as_ref().is_none_or(|p| p.v4.is_none()));
    v4_install_build_payload(&mut g.root, &g.t.hands);
    let n = g.t.hands[0].len();
    let n_act = 3;
    let mut row = vec![1.0 / n_act as f32; n_act];
    v4_set_strategy_hand(&mut row);
    let find = |hands: &[(Card, Card)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let Node::Action(a) = &g.root else {
        panic!("root");
    };
    assert_eq!(a.actions.len(), n_act);
    assert!(a.regrets.iter().all(|&x| x == 0.0));
    let v4 = a.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    assert!(v4.bf.iter().all(|&x| x == 0));
    assert_eq!(v4.g.to_bits(), 0.0f32.to_bits());
    let kd_kh = find(&g.t.hands[0], 45, 46);
    let kd_ks = find(&g.t.hands[0], 45, 47);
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
    assert!(check.pio.as_ref().is_none_or(|p| p.v4.is_none()));
    let Node::Action(face) = &a.children[1] else {
        panic!("bet");
    };
    assert_eq!(face.actions.len(), 2);
    let face_v4 = face.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
    let qh = find(&g.t.hands[1], 42, 43);
    assert_eq!(face_v4.front_word[qh], 65535);
    assert_eq!(face_v4.anchor_word[qh], 65535);
    assert_eq!(face_v4.front_byte[qh], 0);
    assert_eq!(face_v4.anchor_byte[qh], 0);
    let ip_n = g.t.hands[1].len();
    assert_eq!(face.strat_sum[qh].to_bits(), 0.5f32.to_bits());
    assert_eq!(face.strat_sum[ip_n + qh].to_bits(), 0.5f32.to_bits());
    assert_eq!(v4_diff_lane_count(a), Some(1081));
    assert_eq!(v4_diff_lane_count(face), Some(1081));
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
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        v4_install_build_payload(&mut g.root, &g.t.hands);
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        v4_river_line_quotient(a, &g.t.hands).unwrap()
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
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        v4_install_build_payload(&mut g.root, &g.t.hands);
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        v4_flop_turn_line_quotient(a, &g.t.hands).unwrap()
    };
    assert_eq!(quot("Ac Kd 2h", 0, "AA", "KK").to_bits(), 0.0f64.to_bits());
    assert!(quot("Ac Kd 2h", 0, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
    assert_eq!(
        quot("Ac Kd 2h 4s", 1, "AA", "KK").to_bits(),
        0.0f64.to_bits()
    );
    assert!(quot("Ac Kd 2h 4s", 1, "3c3d,3c3h,3c3s", "3c3d,3c3h,3c3s").is_nan());
}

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
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        if fill {
            let Node::Action(a) = &mut g.root else {
                panic!("root");
            };
            let n = g.t.hands[a.player].len();
            for h in 0..n {
                a.strat_sum[h] = 0.5;
                a.strat_sum[n + h] = 0.5;
            }
        }
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        original_pio_line_quotient(a, &g.t.hands).unwrap()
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
        let g = Game::new(cfg, [&oop, &ip]).unwrap();
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        pio_cfr_line_quotient(a, &g.t.hands).unwrap()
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
        Game::new(cfg, [&oop, &ip]).unwrap()
    };
    let two = count("Ac Kd 2h", 0, &[100.0]);
    let Node::Action(a) = &two.root else { panic!("root") };
    assert_eq!(original_pio_diff_lane_count(a, &two.t.hands), Some(1326));
    let turn = count("Ac Kd 2h 4s", 1, &[100.0]);
    let Node::Action(a) = &turn.root else { panic!("root") };
    assert_eq!(original_pio_diff_lane_count(a, &turn.t.hands), Some(1326));

    let mut three = count("Ac Kd 2h", 0, &[50.0, 100.0]);
    let Node::Action(a) = &three.root else { panic!("root") };
    assert_eq!(original_pio_diff_lane_count(a, &three.t.hands), Some(0));
    let Node::Action(a) = &mut three.root else { panic!("root") };
    let n = three.t.hands[a.player].len();
    a.strat_sum[0] = 0.5;
    a.strat_sum[n] = 0.5;
    assert_eq!(original_pio_diff_lane_count(a, &three.t.hands), Some(1));

    let river = count("Kc Qd 7h 4s 2c", 2, &[100.0]);
    let Node::Action(a) = &river.root else { panic!("root") };
    assert_eq!(original_pio_diff_lane_count(a, &river.t.hands), None);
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
    let g = Game::new(cfg, [&oop, &ip]).unwrap();
    let Node::Action(a) = &g.root else { panic!("root") };
    assert_eq!(pio_cfr_diff_lane_count(a, &g.t.hands), Some(1326));

    let mut cfg = TreeConfig {
        board: parse_board("Ac Kd 2h").unwrap(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = vec![50.0, 100.0];
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let Node::Action(a) = &mut g.root else { panic!("root") };
    let n = g.t.hands[a.player].len();
    a.regrets[2 * n] = 1.0;
    assert_eq!(pio_cfr_diff_lane_count(a, &g.t.hands), Some(1325));

    let mut cfg = TreeConfig {
        board: parse_board("Kc Qd 7h 4s 2c").unwrap(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    let g = Game::new(cfg, [&oop, &ip]).unwrap();
    let Node::Action(a) = &g.root else { panic!("root") };
    assert_eq!(pio_cfr_diff_lane_count(a, &g.t.hands), None);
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
        Game::new(cfg, [&oop, &ip]).unwrap()
    };
    let flop = built("Ac Kd 2h", 0, &[100.0], "AA");
    let Node::Action(a) = &flop.root else { panic!("root") };
    assert_eq!(
        original_pio_strategy_pp(a, &flop.t.hands),
        Some(StrategyPpStop::Newline)
    );
    assert_eq!(
        pio_cfr_strategy_pp(a, &flop.t.hands),
        Some(StrategyPpStop::Printf)
    );
    let turn = built("Ac Kd 2h 4s", 1, &[100.0], "AA");
    let Node::Action(a) = &turn.root else { panic!("root") };
    assert_eq!(
        original_pio_strategy_pp(a, &turn.t.hands),
        Some(StrategyPpStop::Newline)
    );

    let mut front = built("Ac Kd 2h", 0, &[100.0], "AA");
    let Node::Action(a) = &mut front.root else { panic!("root") };
    let (c1, c2) = front.t.hands[a.player][0];
    assert!(combo_index(c1, c2) >= 245);
    a.strat_sum[0] = 0.5;
    assert_eq!(
        original_pio_strategy_pp(a, &front.t.hands),
        Some(StrategyPpStop::Printf)
    );

    let mut low = built("Ac Kd Qh", 0, &[100.0], "22");
    let Node::Action(a) = &mut low.root else { panic!("root") };
    let (c1, c2) = low.t.hands[a.player][0];
    assert!(combo_index(c1, c2) < 245);
    a.strat_sum[0] = 0.5;
    assert_eq!(original_pio_strategy_pp(a, &low.t.hands), None);

    let river = built("Kc Qd 7h 4s 2c", 2, &[100.0], "AA");
    let Node::Action(a) = &river.root else { panic!("root") };
    assert_eq!(original_pio_strategy_pp(a, &river.t.hands), None);
    assert_eq!(pio_cfr_strategy_pp(a, &river.t.hands), None);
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
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        v4l_set_equal_tree(&mut g.root, &g.t.hands);
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        v4l_line_quotient(a, &g.t.hands).unwrap()
    };
    assert_eq!(
        quot("Kc Qd 7h 4s 2c", 2, "KK", "QQ").to_bits(),
        0.0f64.to_bits()
    );
    assert_eq!(quot("Kc Qd 7h 4s 2c", 2, "33", "33").to_bits(), 0.0f64.to_bits());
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    v4l_set_equal_tree(&mut g.root, &g.t.hands);
    let Node::Action(a) = &mut g.root else {
        panic!("root");
    };
    let n = g.t.hands[0].len();
    a.pio.as_mut().and_then(|p| p.v4_large.as_mut()).unwrap().planes[(2 * 2 - 1) * n] = f32::NAN;
    assert!(v4l_line_quotient(a, &g.t.hands).is_none());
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    v4l_set_equal_tree(&mut g.root, &g.t.hands);
    let Node::Action(a) = &mut g.root else {
        panic!("root");
    };
    let width = hand_width(&a.board) as u32;
    assert_eq!(v4l_diff_lane_count(a, &g.t.hands), Some(width));
    let n = g.t.hands[0].len();
    let n_act = a.actions.len();
    assert!(n_act >= 3);
    let planes = &mut a.pio.as_mut().and_then(|p| p.v4_large.as_mut()).unwrap().planes;
    planes[(2 * n_act - 1) * n] = 0.0;
    planes[2 * n_act * n] = 0.0;
    assert_eq!(v4l_diff_lane_count(a, &g.t.hands), Some(width - 1));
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    v4_install_build_payload(&mut g.root, &g.t.hands);
    let Node::Action(a) = &mut g.root else {
        panic!("root");
    };
    let fresh = v4_action0_class_lanes(a, &g.t.hands).unwrap();
    assert!(fresh.iter().all(|v| v.to_bits() == 0.5f32.to_bits()));
    let pos = theta_postflop::eval::river_strength_pos(&a.board);
    let (c1, c2) = g.t.hands[0][0];
    let at = pos[combo_index(c1, c2)] as usize;
    // KK is near the strong end. Weakest-first puts it outside 0..168,
    // so clearing it must not move a class lane.
    assert!(at >= 169, "strength lane {at}");
    let v4 = a.pio.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
    v4.front_word[0] = 0;
    v4.front_byte[0] = 0;
    let lanes = v4_action0_class_lanes(a, &g.t.hands).unwrap();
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    v4_install_build_payload(&mut g.root, &g.t.hands);
    let Node::Action(a) = &mut g.root else {
        panic!("root");
    };
    let pos = theta_postflop::eval::river_strength_pos(&a.board);
    let h = g.t.hands[0]
        .iter()
        .position(|&(x, y)| (pos[combo_index(x, y)] as usize) < 169)
        .expect("a weak 35");
    let (x, y) = g.t.hands[0][h];
    let at = pos[combo_index(x, y)] as usize;
    let v4 = a.pio.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
    v4.front_word[h] = 0;
    v4.front_byte[h] = 0;
    let lanes = v4_action0_class_lanes(a, &g.t.hands).unwrap();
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    v4_install_build_payload(&mut g.root, &g.t.hands);
    let Node::Action(a) = &mut g.root else {
        panic!("root");
    };
    let h = g.t.hands[0]
        .iter()
        .position(|&(x, y)| combo_index(x, y) == 0)
        .unwrap();
    let v4 = a.pio.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
    v4.front_word[h] = 0;
    v4.front_byte[h] = 0;
    let lanes = v4_action0_class_lanes(a, &g.t.hands).unwrap();
    assert_eq!(lanes[0].to_bits(), 1.0f32.to_bits());
    assert_eq!(lanes[1].to_bits(), 0.5f32.to_bits());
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let n = g.t.hands[0].len();
    let n_act = 3;
    let share = 1.0f32 / n_act as f32;
    let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let kd_kh = find(&g.t.hands[0], 45, 46);
    let kd_ks = find(&g.t.hands[0], 45, 47);
    assert!(combo_index(45, 46) < 1081);
    assert!(combo_index(45, 47) >= 1081);

    {
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        assert_eq!(a.actions.len(), n_act);
        a.strat_sum.fill(0.0);
        for h in 0..n {
            a.strat_sum[n + h] = 1.0;
        }
        a.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(n, n_act)));
    }
    let ip_before = {
        let Node::Action(root) = &mut g.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child");
        };
        assert!(ipn.actions.len() >= 2);
        ipn.strat_sum.fill(0.2);
        ipn.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(g.t.hands[1].len(), ipn.actions.len())));
        ipn.strat_sum.clone()
    };
    v4l_set_equal_tree(&mut g.root, &g.t.hands);
    {
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        let planes = &a.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        assert_hand_filled(planes, &a.strat_sum, n_act, n, kd_kh, share);
        assert_hand_filled(planes, &a.strat_sum, n_act, n, kd_ks, share);
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let ip_n = g.t.hands[1].len();
        let ip_act = ipn.actions.len();
        let ip_share = 1.0f32 / ip_act as f32;
        let qh_qs = find(&g.t.hands[1], 42, 43);
        assert_hand_filled(
            &ipn.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes,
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
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = true;
        a.pio.get_or_insert_with(Default::default).combo_lock = Some(vec![0; NUM_COMBOS]);
        a.strat_sum.fill(0.25);
        a.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(n, n_act)));
    }
    v4l_set_equal_tree(&mut g.root, &g.t.hands);
    {
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        let planes = &a.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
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
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = false;
        let mut mask = vec![0u8; NUM_COMBOS];
        let pos = river_strength_pos(&a.board);
        mask[pos[combo_index(45, 46)] as usize] = 1;
        a.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        a.strat_sum.fill(0.25);
        a.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(n, n_act)));
    }
    v4l_set_equal_tree(&mut g.root, &g.t.hands);
    {
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        let planes = &a.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        assert_eq!(planes[kd_kh].to_bits(), 0.9f32.to_bits());
        assert_eq!(
            planes[(2 * n_act - 1) * n + kd_kh].to_bits(),
            0.7f32.to_bits()
        );
        assert_eq!(a.strat_sum[kd_kh].to_bits(), 0.25f32.to_bits());
        assert_eq!(planes[(n_act - 1) * n + kd_kh].to_bits(), 0);
        let kh_ks = find(&g.t.hands[0], 46, 47);
        assert!(combo_index(46, 47) >= 1081);
        assert_hand_filled(planes, &a.strat_sum, n_act, n, kh_ks, share);
    }
    {
        let Node::Action(root) = &mut g.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child");
        };
        let ip_n = g.t.hands[1].len();
        let ip_act = ipn.actions.len();
        let mut mask = vec![1u8; NUM_COMBOS];
        let pos = river_strength_pos(&ipn.board);
        mask[pos[combo_index(42, 43)] as usize] = 0;
        ipn.locked = false;
        ipn.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        ipn.strat_sum.fill(0.2);
        ipn.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(dirty_v4l(ip_n, ip_act)));
    }
    v4l_set_equal_tree(&mut g.root, &g.t.hands);
    {
        let Node::Action(root) = &g.root else {
            panic!("root");
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("bet child");
        };
        let ip_n = g.t.hands[1].len();
        let ip_act = ipn.actions.len();
        let qh_qs = find(&g.t.hands[1], 42, 43);
        let qc_qh = find(&g.t.hands[1], 40, 42);
        let planes = &ipn.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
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
    let mut wide = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 17].into(), Default::default(), vec![].into(), vec![0.25; 17 * 2].into(), 0.0, [0.0, 0.0], board.clone().into());
    let wide_hands = [(45u8, 46u8), (45, 47)];
    v4l_equal_action(&mut wide, &wide_hands);
    assert!(wide.pio.as_ref().is_none_or(|p| p.v4_large.is_none()));
    let wide_share = 1.0f32 / 17.0;
    for k in 0..17 {
        assert_eq!(wide.strat_sum[k * 2].to_bits(), wide_share.to_bits());
        assert_eq!(wide.strat_sum[k * 2 + 1].to_bits(), wide_share.to_bits());
    }
    wide.locked = true;
    wide.strat_sum.fill(0.25);
    v4l_equal_action(&mut wide, &wide_hands);
    assert!(wide.strat_sum.iter().all(|&x| x == 0.25));
}

fn dirty_v4l(n: usize, n_act: usize) -> V4Large {
    let mut planes = vec![0.4f32; (3 * n_act - 2) * n];
    for h in 0..n {
        for k in 0..n_act - 1 {
            planes[k * n + h] = 0.9;
            planes[(2 * n_act - 1 + k) * n + h] = 0.7;
        }
    }
    V4Large { planes }
}

fn assert_hand_filled(
    planes: &[f32],
    strat: &[f32],
    n_act: usize,
    n: usize,
    h: usize,
    share: f32,
) {
    for k in 0..n_act - 1 {
        assert_eq!(planes[k * n + h].to_bits(), share.to_bits());
        assert_eq!(planes[(2 * n_act - 1 + k) * n + h].to_bits(), share.to_bits());
    }
    for k in 0..n_act {
        assert_eq!(planes[(n_act - 1 + k) * n + h].to_bits(), 0);
        assert_eq!(strat[k * n + h].to_bits(), share.to_bits());
    }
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let n = g.t.hands[0].len();
    let n_act = 3;
    let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let kd_kh = find(&g.t.hands[0], 45, 46);
    let kd_ks = find(&g.t.hands[0], 45, 47);
    {
        let Node::Action(a) = &mut g.root else {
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
    pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, false);
    {
        let Node::Action(a) = &g.root else {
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
        let qh_qs = find(&g.t.hands[1], 42, 43);
        let ip_share = 1.0f32 / ipn.actions.len() as f32;
        assert_eq!(ipn.strat_sum[qh_qs].to_bits(), ip_share.to_bits());
        assert_eq!(ipn.regrets[qh_qs].to_bits(), 1.0f32.to_bits());
    }

    {
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = true;
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
    }
    pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, false);
    {
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        assert!(a.strat_sum.iter().all(|&x| x == 0.2));
        assert!(a.regrets.iter().all(|&x| x == 4.0));
    }

    {
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = false;
        let mut mask = vec![1u8; NUM_COMBOS];
        mask[combo_index(45, 46)] = 0;
        a.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
        a.regrets[kd_kh] = 0.5;
        a.regrets[kd_ks] = 0.0;
    }
    pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, false);
    {
        let Node::Action(a) = &g.root else {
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
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = true;
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
    }
    pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, false);
    {
        let Node::Action(a) = &g.root else {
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
    let mut river = Game::new(river_cfg, [&oop, &ip]).unwrap();
    let rn = river.t.hands[0].len();
    let r_low = find(&river.t.hands[0], 45, 46);
    let r_high = find(&river.t.hands[0], 45, 47);
    assert!(combo_index(45, 46) < 1081);
    assert!(combo_index(45, 47) >= 1081);
    {
        let Node::Action(a) = &mut river.root else {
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
    pio_cfr_set_equal_tree(&mut river.root, &river.t.hands, false);
    {
        let Node::Action(a) = &river.root else {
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
        let ip_n = river.t.hands[1].len();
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let n = g.t.hands[0].len();
    let kd_kh = g.t.hands[0]
        .iter()
        .position(|&h| h == (45, 46) || h == (46, 45))
        .unwrap();
    let n_act = {
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        assert_eq!(a.actions.len(), 5);
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
        a.regrets[kd_kh] = 0.5;
        a.actions.len()
    };
    pio_cfr_set_equal_tree(&mut g.root, &g.t.hands, true);
    let share = 1.0f32 / n_act as f32;
    let mut row = vec![share; n_act];
    quantize_pio_cfr_small(&mut row);
    assert_ne!(row[0].to_bits(), share.to_bits());
    {
        let Node::Action(a) = &g.root else {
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
    let mut river = Game::new(river_cfg, [&oop, &ip]).unwrap();
    {
        let Node::Action(a) = &mut river.root else {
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
    pio_cfr_set_equal_tree(&mut river.root, &river.t.hands, true);
    let Node::Action(a) = &river.root else {
        panic!("river");
    };
    let Node::Action(ipn) = &a.children[1] else {
        panic!("bet child");
    };
    let ip_n = river.t.hands[1].len();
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let n = g.t.hands[0].len();
    let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let kd_kh = find(&g.t.hands[0], 45, 46);
    let kd_ks = find(&g.t.hands[0], 45, 47);
    {
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        assert_eq!(a.actions.len(), 3);
        assert_eq!(a.board.len(), 3);
        a.strat_sum.fill(0.2);
        a.regrets.fill(4.0);
    }
    original_pio_set_equal_tree(&mut g.root, &g.t.hands, false);
    {
        let Node::Action(a) = &g.root else {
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
        let qh_qs = find(&g.t.hands[1], 42, 43);
        let ip_share = 1.0f32 / ipn.actions.len() as f32;
        let mut acc = 0.0f32;
        for _ in 0..ipn.actions.len() - 1 {
            acc += ip_share;
        }
        assert_eq!(ipn.strat_sum[qh_qs].to_bits(), ip_share.to_bits());
        let ip_n = g.t.hands[1].len();
        assert_eq!(
            ipn.strat_sum[(ipn.actions.len() - 1) * ip_n + qh_qs].to_bits(),
            (1.0 - acc).to_bits()
        );
    }

    {
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = true;
        a.strat_sum.fill(0.2);
    }
    original_pio_set_equal_tree(&mut g.root, &g.t.hands, false);
    {
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        assert!(a.strat_sum.iter().all(|&x| x == 0.2));
        assert!(a.regrets.iter().all(|&x| x == 4.0));
    }

    {
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = false;
        let mut mask = vec![1u8; NUM_COMBOS];
        mask[combo_index(45, 46)] = 0;
        a.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        a.strat_sum.fill(0.2);
    }
    original_pio_set_equal_tree(&mut g.root, &g.t.hands, false);
    {
        let Node::Action(a) = &g.root else {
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
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = true;
        a.strat_sum.fill(0.2);
    }
    original_pio_set_equal_tree(&mut g.root, &g.t.hands, false);
    {
        let Node::Action(a) = &g.root else {
            panic!("root");
        };
        assert!(a.strat_sum.iter().all(|&x| x == 0.2));
    }

    {
        let Node::Action(a) = &mut g.root else {
            panic!("root");
        };
        a.locked = false;
        a.strat_sum.fill(0.2);
    }
    original_pio_set_equal_tree(&mut g.root, &g.t.hands, true);
    {
        let Node::Action(a) = &g.root else {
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
    let mut river = Game::new(river_cfg, [&oop, &ip]).unwrap();
    let rn = river.t.hands[0].len();
    let r_low = find(&river.t.hands[0], 45, 46);
    let r_high = find(&river.t.hands[0], 45, 47);
    assert!(combo_index(45, 46) < 1081);
    assert!(combo_index(45, 47) >= 1081);
    {
        let Node::Action(a) = &mut river.root else {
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
    original_pio_set_equal_tree(&mut river.root, &river.t.hands, false);
    {
        let Node::Action(a) = &river.root else {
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
        let ip_n = river.t.hands[1].len();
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
            assert_eq!(ipn.strat_sum[(ip_act - 1) * ip_n + h].to_bits(), last.to_bits());
        }
        assert!(ipn.regrets.iter().all(|&x| x == 9.0));
    }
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
    let mut river = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    let find = |hands: &[(u8, u8)], c1: u8, c2: u8| {
        hands
            .iter()
            .position(|&h| h == (c1, c2) || h == (c2, c1))
            .unwrap()
    };
    let kd_kh = find(&river.t.hands[1], 45, 46);
    let kd_ks = find(&river.t.hands[1], 45, 47);
    let kd_qc = find(&river.t.hands[1], 45, 40);
    let ks_qc = find(&river.t.hands[1], 47, 40);
    assert!(combo_index(45, 47) >= 1081);
    {
        let Node::Action(a) = &mut river.root else {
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
    pio_cfr_set_equal_tree(&mut river.root, &river.t.hands, false);
    {
        let Node::Action(a) = &river.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let n = river.t.hands[1].len();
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
            assert_eq!(ipn.strat_sum[(n_act - 1) * n + h].to_bits(), last_nm1.to_bits());
            assert_eq!(ipn.regrets[(n_act - 1) * n + h].to_bits(), 0.0f32.to_bits());
        }
        for k in 0..n_act - 1 {
            assert_eq!(ipn.strat_sum[k * n + ks_qc].to_bits(), share.to_bits());
            assert_eq!(ipn.regrets[k * n + ks_qc].to_bits(), 9.0f32.to_bits());
        }
        assert_eq!(ipn.strat_sum[(n_act - 1) * n + ks_qc].to_bits(), last_n.to_bits());
        assert_eq!(ipn.regrets[(n_act - 1) * n + ks_qc].to_bits(), 9.0f32.to_bits());
    }

    let mut flag0 = Game::new(cfg, [&oop, &ip]).unwrap();
    {
        let Node::Action(a) = &mut flag0.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &mut a.children[1] else {
            panic!("bet child");
        };
        ipn.strat_sum.fill(0.3);
        ipn.regrets.fill(9.0);
    }
    original_pio_set_equal_tree(&mut flag0.root, &flag0.t.hands, false);
    {
        let Node::Action(a) = &flag0.root else {
            panic!("river");
        };
        let Node::Action(ipn) = &a.children[1] else {
            panic!("bet child");
        };
        let n = flag0.t.hands[1].len();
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
    let mut river = Game::new(cfg, [&oop, &ip]).unwrap();
    let mut live = [false; NUM_COMBOS];
    for side in &river.t.hands {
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
        let Node::Action(a) = &mut river.root else {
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
        ipn.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
    }
    pio_cfr_set_equal_tree(&mut river.root, &river.t.hands, false);
    let Node::Action(a) = &river.root else {
        panic!("river");
    };
    let Node::Action(ipn) = &a.children[1] else {
        panic!("bet child");
    };
    let n = river.t.hands[1].len();
    let n_act = ipn.actions.len();
    let h_kh = river.t.hands[1]
        .iter()
        .position(|&h| h == (45, 46) || h == (46, 45))
        .unwrap();
    let h_ks = river.t.hands[1]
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    g.iterate_v4_small();
    let (bet, fold) = {
        let Node::Action(root) = &g.root else {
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
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        assert!(bet > 0.8, "bet after 21 {bet}");
        root.strat_sum.clone()
    };
    {
        let Node::Action(root) = &mut g.root else {
            panic!("root")
        };
        root.locked = true;
    }
    let ip_before = {
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let Node::Action(ipn) = &root.children[1] else {
            panic!("ip")
        };
        ipn.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().bf.clone()
    };
    for _ in 0..4 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(root.strat_sum, frozen);
    let Node::Action(ipn) = &root.children[1] else {
        panic!("ip")
    };
    assert_ne!(ipn.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap().bf, ip_before);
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
    let mut plain = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    plain.iterate_v4_small();
    let bet0 = {
        let Node::Action(root) = &plain.root else {
            panic!("root")
        };
        mean_row(&root.strat_sum, 1, root.actions.len())
    };
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    {
        let Node::Action(root) = &mut g.root else {
            panic!("root")
        };
        root.pio.get_or_insert_with(Default::default).incentives = Some(vec![10_000.0, 0.0]);
    }
    g.iterate_v4_small();
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let bet = mean_row(&root.strat_sum, 1, root.actions.len());
    assert!(bet < bet0, "check bonus left the bet at {bet} (was {bet0})");
    assert!(bet < 0.5, "check bonus bet {bet}");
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
    let mut full = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    let mut small = Game::new(cfg, [&oop, &ip]).unwrap();
    full.iterate_pio_cfr();
    small.iterate_pio_cfr_mode(true);
    let Node::Action(a) = &full.root else { panic!("root") };
    let Node::Action(b) = &small.root else { panic!("root") };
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
    let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    pio_cfr_init(&mut g.root, &g.t.hands, false);
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    let n_act = root.actions.len();
    let n = root.strat_sum.len() / n_act;
    let share = 1.0f32 / n_act as f32;
    let width = hand_width(&root.board) as usize;
    let mut inside = 0;
    let mut past = 0;
    for (h, &(c1, c2)) in g.t.hands[0].iter().enumerate() {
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
    let mut primed = Game::new(cfg, [&wide, &ip]).unwrap();
    {
        let Node::Action(root) = &mut primed.root else {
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
    pio_cfr_init(&mut primed.root, &primed.t.hands, false);
    let Node::Action(root) = &primed.root else {
        panic!("root")
    };
    assert!(root.strat_sum.iter().all(|&s| s == 0.0));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    {
        let Node::Action(root) = &mut primed.root else {
            panic!("root")
        };
        root.locked = false;
    }
    pio_cfr_init(&mut primed.root, &primed.t.hands, false);
    let Node::Action(root) = &primed.root else {
        panic!("root")
    };
    let n = root.strat_sum.len() / 2;
    let mut kings = 0;
    let mut deuces = 0;
    for (h, &hand) in primed.t.hands[0].iter().enumerate() {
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    {
        let Node::Action(root) = &mut g.root else {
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
    let Node::Action(root) = &g.root else {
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
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            if let Some(b) = root_bonus {
                root.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
            }
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            assert!(matches!(ipn.actions.first(), Some(theta_postflop::tree::Action::Fold)));
            if let Some(b) = call_bonus {
                ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
            }
        }
        g.iterate_pio_cfr();
        let Node::Action(root) = &g.root else {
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
    let mut gcheck = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    {
        let Node::Action(root) = &mut gcheck.root else {
            panic!("root")
        };
        root.pio.get_or_insert_with(Default::default).incentives = Some(vec![10_000.0, 0.0]);
    }
    gcheck.iterate_pio_cfr();
    let Node::Action(root) = &gcheck.root else {
        panic!("root")
    };
    let bet_moved = mean_row(&root.strat_sum, 1, root.actions.len());
    assert!(bet_moved < bet0, "check bonus left the bet at {bet_moved}");
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    {
        let Node::Action(root) = &mut g.root else {
            panic!("root")
        };
        let Node::Action(ipn) = &mut root.children[1] else {
            panic!("bet child")
        };
        ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, 120.0]);
    }
    g.iterate_pio_cfr();
    g.iterate_pio_cfr();
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    let Node::Action(ipn) = &root.children[1] else {
        panic!("bet child")
    };
    let call2 = mean_row(&ipn.strat_sum, 1, ipn.actions.len());
    assert!(call2 > 0.5, "second pass {call2}");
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

/// River KK vs QQ. The OOP root does not take the mask. The one combo
/// below the width starts at `1/n` and stays there: check and the
/// uncalled bet pay the same pot. A combo past the width is not a lane,
/// stays 0, and plays the last action. IP takes the mask and starts at
/// the zero-counter fold.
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    g.iterate_original_pio();
    assert_eq!(g.iteration, 1);
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let n_act = root.actions.len();
    let n = root.strat_sum.len() / n_act;
    let width = hand_width(&root.board) as usize;
    let mut inside = 0;
    let mut past = 0;
    for (h, &(c1, c2)) in g.t.hands[0].iter().enumerate() {
        let idx = combo_index(c1, c2);
        let bet = root.strat_sum[n + h];
        if idx >= width {
            past += 1;
            assert_eq!(root.strat_sum[h].to_bits(), 0.0f32.to_bits());
            assert_eq!(bet.to_bits(), 1.0f32.to_bits());
        } else {
            inside += 1;
            assert_eq!(root.strat_sum[h].to_bits(), 0.5f32.to_bits());
            assert_eq!(bet.to_bits(), 0.5f32.to_bits());
        }
    }
    assert_eq!(inside, 1);
    assert_eq!(past, 2);
    let Node::Action(faced) = &root.children[1] else {
        panic!("bet child")
    };
    let call = mean_row(&faced.strat_sum, 1, faced.actions.len());
    assert_eq!(call.to_bits(), 0.0f32.to_bits(), "call {call}");
}

/// `0x14013df40` after the load in `0x14013b4f0`. The OOP root's last
/// child is the bet, so `0x1400295e0` returns 0 and each combo below
/// the width stores `1/n`. A combo past the width stays 0. IP always
/// takes the mask. A zero stored front gathers as 0, so the
/// counter is 0: `1/(n-1)` on the fronts and the residual on the last.
/// A two-action OOP node whose last child has OOP behind is primed with
/// last-action `1` first. The nuts have nothing stronger, so their
/// counter stays 0 and the row is pure action 0. A weaker hand that
/// does not share a card takes the nonzero counter and stores `1/n`.
#[test]
fn original_pio_river_init_uses_the_mask() {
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
    let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    let ip_n = {
        let Node::Action(root) = &g.root else {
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
    original_pio_init(&mut g.root, &g.t.hands, false);
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    let n_act = root.actions.len();
    let n = root.strat_sum.len() / n_act;
    let share = 1.0f32 / n_act as f32;
    let width = hand_width(&root.board) as usize;
    let mut inside = 0;
    let mut past = 0;
    for (h, &(c1, c2)) in g.t.hands[0].iter().enumerate() {
        let want = if combo_index(c1, c2) >= width {
            past += 1;
            0.0f32
        } else {
            inside += 1;
            share
        };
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
    let front = 1.0f32 / (ip_n - 1) as f32;
    let mut acc = 0.0f32;
    for _ in 0..ip_n - 1 {
        acc += front;
    }
    let last = 1.0 - acc;
    assert_ne!(front.to_bits(), (1.0 / ip_n as f32).to_bits());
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
    let mut primed = Game::new(cfg, [&wide, &ip]).unwrap();
    {
        let Node::Action(root) = &mut primed.root else {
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
    original_pio_init(&mut primed.root, &primed.t.hands, false);
    let Node::Action(root) = &primed.root else {
        panic!("root")
    };
    let n = root.strat_sum.len() / 2;
    let mut kings = 0;
    let mut deuces = 0;
    for (h, &hand) in primed.t.hands[0].iter().enumerate() {
        let pair = (hand.0 / 4, hand.1 / 4);
        let (a0, a1) = if pair == (11, 11) {
            kings += 1;
            (1.0f32, 0.0f32)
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
    let mut full = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    let mut small = Game::new(cfg, [&oop, &ip]).unwrap();
    for g in [&mut full, &mut small] {
        let Node::Action(root) = &mut g.root else {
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
    let Node::Action(a) = &full.root else { panic!("root") };
    let Node::Action(b) = &small.root else { panic!("root") };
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

/// A zero-counter fold plays the call at 0, so that action's weight is
/// 0 and `acc` stays 0: a call bonus, even one that covers the showdown
/// loss, does not move it. A row that already plays the call at `1/2`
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
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            if let Some(b) = root_bonus {
                root.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
            }
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            assert!(matches!(ipn.actions.first(), Some(theta_postflop::tree::Action::Fold)));
            if let Some(b) = call_bonus {
                ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
            }
        }
        g.iterate_original_pio();
        let Node::Action(root) = &g.root else {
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
    assert_eq!(call0.to_bits(), 0.0f32.to_bits());
    assert_eq!(call_pos.to_bits(), 0.0f32.to_bits());
    assert_eq!(call_neg.to_bits(), 0.0f32.to_bits());
    assert_eq!(call_cover.to_bits(), 0.0f32.to_bits());
    assert!(
        (bet_root - bet0).abs() > 1e-4,
        "bet bonus did not move {bet_root} vs {bet0}"
    );
    assert_eq!(call_root.to_bits(), call0.to_bits());
    let mixed = |bonus: f32| {
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            ipn.strat_sum.fill(0.5);
            ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, bonus]);
        }
        g.iterate_original_pio();
        let Node::Action(root) = &g.root else {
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
    let mut gcheck = Game::new(cfg, [&oop, &ip]).unwrap();
    {
        let Node::Action(root) = &mut gcheck.root else {
            panic!("root")
        };
        root.pio.get_or_insert_with(Default::default).incentives = Some(vec![10_000.0, 0.0]);
    }
    gcheck.iterate_original_pio();
    let Node::Action(root) = &gcheck.root else {
        panic!("root")
    };
    let bet_check = mean_row(&root.strat_sum, 1, root.actions.len());
    assert!(bet_check < bet0, "check bonus left the bet at {bet_check} base {bet0}");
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    {
        let Node::Action(root) = &mut g.root else {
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
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        root.strat_sum.clone()
    };
    g.iterate_original_pio();
    let Node::Action(root) = &g.root else {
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
    assert_eq!(original_pio_leads(&one.root), 1);
    assert_eq!(original_pio_chip_ratio(&one.root).to_bits(), 0);
    assert_eq!(original_pio_range_lanes(&one.t.hands), 6);
    assert_eq!(
        original_pio_root_step(3, &one.root, &one.t.hands).to_bits(),
        0x3f9a2d0f
    );
    let two = flop_game(&[50.0, 100.0]);
    assert!(original_pio_leads(&two.root) > 1);
    assert_eq!(original_pio_chip_ratio(&two.root).to_bits(), 0);
    assert_eq!(
        original_pio_root_step(3, &two.root, &two.t.hands).to_bits(),
        0x3f82e2eb
    );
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
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.suit_iso = on;
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            let mut inc = vec![0.0f32; root.actions.len()];
            inc[0] = 10_000.0;
            root.pio.get_or_insert_with(Default::default).incentives = Some(inc);
        }
        if walk == 0 {
            g.iterate_pio_cfr();
        } else {
            g.iterate_original_pio();
        }
        let find = |cards: (u8, u8)| {
            g.t.hands[0]
                .iter()
                .position(|&p| p == cards || p == (cards.1, cards.0))
                .expect("hand")
        };
        // AcKd blocks AcKc. AdKs does not. Both are offsuit AK.
        let blocked = find((48, 45));
        let clear = find((49, 47));
        let Node::Action(root) = &g.root else {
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
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        g.suit_iso = on;
        if large {
            g.iterate_v4_large();
        } else {
            g.iterate_v4_small();
        }
        let find = |cards: (u8, u8)| {
            g.t.hands[0]
                .iter()
                .position(|&p| p == cards || p == (cards.1, cards.0))
                .expect("hand")
        };
        let blocked = find((48, 45));
        let clear = find((49, 47));
        let Node::Action(root) = &g.root else {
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
    assert_ne!(large_off.0, large_off.1, "v4_large did not split {large_off:?}");
    assert_eq!(large_on.0, large_on.1, "v4_large class mean {large_on:?}");
}

fn flop_game(bets: &[f64]) -> Game {
    let board = parse_board("Kc Qd 7h").unwrap();
    let mut cfg = TreeConfig {
        board,
        pot: 100.0,
        eff_stack: 400.0,
        ..Default::default()
    };
    cfg.sizes[0][0].bet = bets.to_vec();
    cfg.sizes[1][0].bet = bets.to_vec();
    let oop = Range::parse("KK").unwrap();
    let ip = Range::parse("QQ").unwrap();
    Game::new(cfg, [&oop, &ip]).unwrap()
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 3);
    assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 4);
    assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 5);
    assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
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
            (
                rsqrt_newton(x0 + c_street),
                rsqrt_newton(x1 + c_street),
            )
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
        decode_pair(encode_pair(a0 * inv, a1 * inv).0, encode_pair(a0 * inv, a1 * inv).1).0.to_bits()
    };
    let run = |board: &[u8], oop: (u8, u8)| -> u32 {
        let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 2].into(), vec![0.25; 2].into(), 100.0, [0.0, 0.0], board.to_vec().into());
        let g = Tables {
            hands: [vec![oop], vec![(3, 2)]],
            weights: [vec![1.0], vec![1.0]],
            same: [vec![-1], vec![-1]],
            card_hands: [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]],
            suit_perm: [vec![], vec![]],
            fast_iso: false,
            bunching: None,
        };
        v4_update(&mut a, &[vec![1.0f64], vec![5.0]], &g, &[1.0], 1.0);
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.root else {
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 8);
    assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let n = g.t.hands[0].len();
    assert!(n < 8, "hand count {n}");
    for _ in 0..40 {
        g.iterate_v4_small();
    }
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 16);
    assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    g.iterate_v4_small();
    let ex0 = g.exploitability().0;
    for _ in 0..24 {
        g.iterate_v4_small();
    }
    let (ex, _) = g.exploitability();
    let ev = g.ev();
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 2);
    assert!(root.pio.as_ref().is_some_and(|p| p.v4.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let bet = mean_row(&root.strat_sum, 1, 2);
    assert!(bet > 0.6, "bet {bet} ex0 {ex0} ex {ex}");
    assert!(ex < ex0, "ex {ex} !< {ex0}");
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    g.iterate_v4_large();
    let (bet, fold) = {
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        assert!(root.pio.as_ref().is_some_and(|p| p.v4_large.is_some()));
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
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let bet = mean_row(&root.strat_sum, 1, root.actions.len());
        assert!(bet > 0.8, "bet after 21 {bet}");
        (root.strat_sum.clone(), ev)
    };
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
    {
        let Node::Action(root) = &mut g.root else {
            panic!("root")
        };
        root.locked = true;
    }
    for _ in 0..4 {
        g.iterate_v4_large();
    }
    let Node::Action(root) = &g.root else {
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    g.iterate_v4_large();
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    let n_act = root.actions.len();
    assert_eq!(n_act, 17, "{:?}", root.actions);
    assert!(root.pio.as_ref().is_some_and(|p| p.v4_large.is_some()));
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let n = g.t.hands[0].len();
    let planes = &root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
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
    let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    let (c1, c2) = g.t.hands[0][0];
    let frozen = combo_index(c1, c2);
    {
        let Node::Action(root) = &mut g.root else {
            panic!("root")
        };
        let mut mask = vec![0u8; NUM_COMBOS];
        mask[frozen] = 1;
        root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
        root.locked = false;
    }
    g.iterate_v4_large();
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert!(!root.locked);
    assert_eq!(root.actions.len(), 2);
    let n = g.t.hands[0].len();
    let planes = &root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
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

    let mut small = Game::new(cfg, [&oop, &ip]).unwrap();
    {
        let Node::Action(root) = &mut small.root else {
            panic!("root")
        };
        let mut mask = vec![0u8; NUM_COMBOS];
        mask[frozen] = 1;
        root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
    }
    small.iterate_v4_small();
    let Node::Action(root) = &small.root else {
        panic!("root")
    };
    let row = root.pio.as_ref().and_then(|p| p.v4.as_ref()).unwrap();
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
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        if lock {
            let (c1, c2) = g.t.hands[0][0];
            let frozen = combo_index(c1, c2);
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            let mut mask = vec![0u8; NUM_COMBOS];
            mask[frozen] = 1;
            root.pio.get_or_insert_with(Default::default).combo_lock = Some(mask);
            root.locked = false;
        }
        g.iterate_v4_large();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(!root.locked);
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        let n = g.t.hands[0].len();
        assert!(n > 1, "hand count {n}");
        let planes = &root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        if lock {
            let share = 1.0 / root.actions.len() as f32;
            assert_eq!(planes[0].to_bits(), share.to_bits(), "frozen front");
        }
        planes[1].to_bits()
    }
    let two = [100.0];
    let five = [10.0, 20.0, 30.0, 40.0];
    assert_ne!(front(&two, false), front(&two, true), "two-action callee");
    assert_ne!(front(&five, false), front(&five, true), "five-action callee");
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let n = g.t.hands[0].len();
    let n_opp = g.t.hands[1].len();
    let Node::Action(root) = &mut g.root else {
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
        root.pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(v4l_fresh(n, 2)));
        root.pio.as_mut().and_then(|p| p.v4_large.as_mut()).unwrap().planes[n] = old_x;
        root.pio.as_mut().and_then(|p| p.v4_large.as_mut()).unwrap().planes[2 * n] = old_x;
        let vals = vec![vec![f64::from(c0); n], vec![f64::from(c1); n]];
        v4l_update_over(root, &vals, &g.t, &reach, 1.0, &gate);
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
        let planes = &root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap().planes;
        assert_eq!(planes[0].to_bits(), p.to_bits(), "{c0} {c1} {old_x}");
        assert_eq!(root.strat_sum[0].to_bits(), p.to_bits());
        assert_eq!(planes[(4 - 1) * n].to_bits(), share.to_bits());
        if p.to_bits() != p_exact.to_bits() {
            differed = true;
        }
    }
    assert!(differed, "exact sqrt stored the same front on every pair");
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
        let mut a = {
            let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 2].into(), Default::default(), vec![0.0; 2].into(), vec![0.25; 2].into(), 100.0, [0.0, 0.0], board.to_vec().into());
            a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4_large: Some(Box::new(v4l_fresh(1, 2))), ..Default::default() }));
            a
        };
        let g = Tables {
            hands: [vec![oop], vec![ip]],
            weights: [vec![1.0], vec![1.0]],
            same: [vec![-1], vec![-1]],
            card_hands: [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]],
            suit_perm: [vec![], vec![]],
            fast_iso: false,
            bunching: None,
        };
        v4l_update(
            &mut a,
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
        let mut a = {
            let mut a = theta_postflop::tree::ActionNode::new(0, vec![theta_postflop::tree::Action::Check; 5].into(), Default::default(), vec![0.0; 5].into(), vec![0.25; 5].into(), 100.0, [0.0, 0.0], board.to_vec().into());
            a.pio = Some(Box::new(theta_postflop::tree::PioNode { v4_large: Some(Box::new(v4l_fresh(1, 5))), ..Default::default() }));
            a
        };
        let g = Tables {
            hands: [vec![oop], vec![(3, 2)]],
            weights: [vec![1.0], vec![1.0]],
            same: [vec![-1], vec![-1]],
            card_hands: [vec![vec![]; NUM_CARDS], vec![vec![]; NUM_CARDS]],
            suit_perm: [vec![], vec![]],
            fast_iso: false,
            bunching: None,
        };
        let cols: Vec<Vec<f64>> = vals.iter().map(|&v| vec![f64::from(v)]).collect();
        v4l_update_wide(&mut a, &cols, &g, &[1.0], 1.0, &[1.0]);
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
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        if let Some(b) = bonus {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            root.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
        }
        g.iterate_v4_large();
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert!(root.regrets.iter().all(|&r| r == 0.0));
        mean_row(&root.strat_sum, 1, root.actions.len())
    };
    let bets = |bonus: Option<f32>| {
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        if let Some(b) = bonus {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            root.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
        }
        g.iterate_v4_large();
        let hands = g.t.hands[0].clone();
        let Node::Action(root) = &g.root else {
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
        let mut g = Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        {
            let Node::Action(root) = &mut g.root else {
                panic!("root")
            };
            let Node::Action(ipn) = &mut root.children[1] else {
                panic!("bet child")
            };
            ipn.locked = lock;
            if let Some(b) = bonus {
                ipn.pio.get_or_insert_with(Default::default).incentives = Some(vec![0.0, b]);
            }
        }
        g.iterate_v4_large();
        let Node::Action(root) = &g.root else {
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..29 {
        g.iterate_v4_large();
    }
    {
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 3);
        let n = root.strat_sum.len() / 3;
        let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
        assert_eq!(row.planes.len(), 7 * n);
        let third = f32::from_bits(0x3eaaaaab);
        assert!(row.planes[5 * n..].iter().all(|&x| x.to_bits() == third.to_bits()));
    }
    g.iterate_v4_large();
    {
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let n = root.strat_sum.len() / 3;
        let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
        let third = f32::from_bits(0x3eaaaaab);
        assert!(row.planes[5 * n..]
            .iter()
            .zip(row.planes[..2 * n].iter())
            .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
        assert!(row.planes[5 * n..].iter().any(|&x| x.to_bits() != third.to_bits()));
    }
    for _ in 0..10 {
        g.iterate_v4_large();
    }
    let ev = g.ev();
    let Node::Action(root) = &g.root else {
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..29 {
        g.iterate_v4_large();
    }
    {
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 4);
        let n = root.strat_sum.len() / 4;
        let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
        assert_eq!(row.planes.len(), 10 * n);
        let quarter = 0.25f32;
        assert!(row.planes[7 * n..].iter().all(|&x| x.to_bits() == quarter.to_bits()));
    }
    for _ in 0..11 {
        g.iterate_v4_large();
    }
    let Node::Action(root) = &g.root else {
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..29 {
        g.iterate_v4_large();
    }
    {
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 5);
        let n = root.strat_sum.len() / 5;
        let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
        assert_eq!(row.planes.len(), 13 * n);
        let share = 1.0f32 / 5.0;
        assert!(row.planes[9 * n..].iter().all(|&x| x.to_bits() == share.to_bits()));
    }
    g.iterate_v4_large();
    {
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        let n = root.strat_sum.len() / 5;
        let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
        let share = 1.0f32 / 5.0;
        assert!(row.planes[9 * n..]
            .iter()
            .zip(row.planes[..4 * n].iter())
            .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
        assert!(row.planes[9 * n..].iter().any(|&x| x.to_bits() != share.to_bits()));
    }
    for _ in 0..10 {
        g.iterate_v4_large();
    }
    let ev = g.ev();
    let Node::Action(root) = &g.root else {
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..30 {
        g.iterate_v4_large();
    }
    {
        let Node::Action(root) = &g.root else {
            panic!("root")
        };
        assert_eq!(root.actions.len(), 8);
        let n = root.strat_sum.len() / 8;
        let row = root.pio.as_ref().and_then(|p| p.v4_large.as_ref()).unwrap();
        assert_eq!(row.planes.len(), 22 * n);
        let share = 0.125f32;
        assert!(row.planes[15 * n..]
            .iter()
            .zip(row.planes[..7 * n].iter())
            .all(|(anchor, front)| anchor.to_bits() == front.to_bits()));
        assert!(row.planes[15 * n..].iter().any(|&x| x.to_bits() != share.to_bits()));
        assert!(root.regrets.iter().all(|&r| r == 0.0));
    }
    for _ in 0..10 {
        g.iterate_v4_large();
    }
    let Node::Action(root) = &g.root else {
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..8 {
        g.iterate_v4_large();
    }
    let ev = g.ev();
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(root.actions.len(), 2);
    assert!(root.pio.as_ref().is_some_and(|p| p.v4_large.is_some()));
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
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    g.iterate_v4_large();
    let Node::Action(root) = &g.root else {
        panic!("root")
    };
    assert_eq!(g.t.hands[0].len(), 6);
    assert_eq!(g.t.hands[1].len(), 3);
    assert!(root.regrets.iter().all(|&r| r == 0.0));
    let bet = mean_row(&root.strat_sum, 1, root.actions.len());
    assert!(bet > 0.6, "bet {bet}");
    let ev = g.ev();
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4, "{ev:?}");
}

/// The turn spot of theta-postflop's kernel tests (`fast.rs`).
fn turn_game() -> Game {
    let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s").unwrap(), pot: 1000.0, eff_stack: 2000.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 1..3 {
            cfg.sizes[p][st].bet = vec![33.0, 75.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let oop = Range::parse("99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o").unwrap();
    let ip = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo").unwrap();
    Game::new(cfg, [&oop, &ip]).unwrap()
}

/// The v4 walk splits across threads but sums in a fixed order: same bits on 1 and 4 threads (the Pio half
/// of theta-postflop's `results_do_not_depend_on_the_thread_count`, moved here in refactor phase 3).
#[test]
fn v4_small_does_not_depend_on_the_thread_count() {
    let run = |threads: usize| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
        pool.install(|| {
            let mut b = turn_game();
            for _ in 0..4 {
                b.iterate_v4_small();
            }
            let Node::Action(y) = &b.root else { panic!() };
            (y.strat_sum.iter().map(|f| f.to_bits()).collect::<Vec<_>>(), b.ev()[0].to_bits())
        })
    };
    assert!(run(1) == run(4));
}

/// The Pio walks expand an isomorphic build first and run on the full tree (was the end of theta-postflop's
/// `isomorphic_build_matches_the_full_tree`).
#[test]
fn pio_walks_run_on_an_expanded_isomorphic_tree() {
    let mut cfg = TreeConfig { board: parse_board("Ks 7s 2h").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![75.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s").unwrap();
    let opts = theta_postflop::solver::BuildOptions { compressed: false, isomorphic: true };
    let mut iso = Game::with_options(cfg, [&r, &r], opts).unwrap();
    assert!(iso.is_isomorphic());
    for _ in 0..3 {
        iso.iterate();
    }
    iso.iterate_v4_small();
    assert!(!iso.is_isomorphic());
    assert!(iso.ev().iter().all(|x| x.is_finite()));
}
