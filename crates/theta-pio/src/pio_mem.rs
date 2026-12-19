//! Byte size of one Pio node, from `sub_14013d4a0`.
//!
//! Only a decision with two or more actions depends on the algorithm flag.
//! Chance nodes and terminals are the same size under every flag, so a rebuild
//! estimate ignores them. The flag values are the ones `build_tree` ORs into a
//! root: `auto` and `v4_small` are `0x80000000`, not the 0 that `set_algorithm auto`
//! stores.

use theta_postflop::cards::Card;
use theta_postflop::tree::Node;

/// Memory-target flag for an algorithm id. `auto` is 0 and `v4_small` is 4.
pub fn rebuild_flag(algorithm_id: i32) -> u64 {
    match algorithm_id {
        1 => 0x0100_0000,
        2 => 0x8000,
        3 => 0x4000_0000,
        _ => 0x8000_0000,
    }
}

/// Live-hand width stored at node+0x2a. A 5-card board blocks 245 combos
/// (`1326 - C(47, 2)`), and the river strength table starts at that index.
/// Shorter boards keep the full 1326.
pub fn hand_width(board: &[Card]) -> i32 {
    if board.len() == 5 {
        1081
    } else {
        1326
    }
}

/// Bytes of a decision node. `n_actions` is the child count. `flags` bit 15 is
/// `pio_cfr`, bit 30 is `v4_large`, bit 31 is `v4_small` / `auto`. Anything else,
/// including a stored `auto` flag of 0, is the original layout.
pub fn decision_bytes(n_actions: u32, width: i32, flags: u64) -> u64 {
    if n_actions < 2 {
        return if n_actions == 0 { 0x50 } else { 0x70 };
    }
    let n = n_actions as u64;
    let strat = if flags & (1u64 << 33) != 0 {
        0
    } else if flags & 0x8000 != 0 {
        (n * 2 - 1) * width as u64 * 4
    } else if flags & 0x4000_0000 != 0 {
        (v4_large_count(width, n_actions as i32) as u64) << 2
    } else if flags & 0x8000_0000 != 0 {
        (v4_small_count(width, n_actions as i32) as u64) << 2
    } else {
        (n - 1) * width as u64 * 4
    };
    let child = align_add(n * 8, 0x6f);
    if strat == 0 {
        child
    } else {
        strat + child + 0x1f - ((strat as i32 - 1) as u32 & 0xf) as u64
    }
}

fn align_add(x: u64, add: u64) -> u64 {
    (x + add) - ((x as i32 - 1) as u32 & 0xf) as u64
}

/// Float count. `width * (1 + 3 * (n - 1))` when `n >= 2`.
fn v4_large_count(width: i32, n: i32) -> i32 {
    if n < 2 {
        0
    } else {
        width + (n - 1) * width * 3
    }
}

/// Float count from `sub_140188120`. Zero when `n < 2`.
fn v4_small_count(width: i32, n: i32) -> i32 {
    if n <= 1 {
        return 0;
    }
    let i2 = (n - 1) * width;
    let i1 = if width + 3 >= 0 { width + 3 } else { width + 6 };
    (i2 + 1 + width) / 2 + 1 + (i1 >> 2) * 2 + (((i2 + 1) - ((i2 + 1) >> 31)) >> 1) * 2
}

/// Type-4 root in front of the played tree. `sub_1400523c0` sets the child
/// count to 1, and the strategy blob is the fixed `0x2970` bytes. One child
/// and two children land on this same aligned size.
pub fn root_bytes() -> u64 {
    let base = 0x3cu64;
    let n = 1u64;
    let mask = |x: u64| u64::from((x.wrapping_sub(1) as u32) & 0xf);
    let header = (base - mask(base)) + ((n * 8 + 0x8e) - mask(n * 8));
    let strat = 0x2970u64;
    (strat + 0x1f + header) - mask(strat)
}

/// Header bytes for a chance node (`0x5338`) or a terminal (`0x18`).
/// These two bases are the table at `0x14035fd40`. The alignment is the
/// type 2/3 path of `sub_14013d4a0`.
fn structural_bytes(base: u64, n_children: u32) -> u64 {
    let mask = |x: u64| (x.wrapping_sub(1) as u32) & 0xf;
    if n_children == 0 {
        (base + 0x6f) - u64::from(mask(base))
    } else {
        let pointers = u64::from(n_children) * 8;
        (pointers - u64::from(mask(pointers))) + ((base + 0x8e) - u64::from(mask(base)))
    }
}

/// `(nodes and stores, strategies)` from the per-node stride.
/// Pio's `show_tree_memory` split is a pair of 4 MB slab counters. This is the
/// stride sum instead: chance and terminal headers, then decision nodes.
pub fn tree_bytes(root: &Node, flags: u64) -> (u64, u64) {
    fn walk(node: &Node, flags: u64, nodes: &mut u64, strats: &mut u64) {
        match node {
            Node::Action(a) => {
                *strats += decision_bytes(a.children.len() as u32, hand_width(&a.board), flags);
                for c in &a.children {
                    walk(c, flags, nodes, strats);
                }
            }
            Node::Chance(c) => {
                *nodes += structural_bytes(0x5338, c.cards.len() as u32);
                // The compact storage's shared river subtrees (theta-postflop `rivers`): every card's is the shape.
                if let Some(shape) = c.shape() {
                    let (mut n, mut s) = (0, 0);
                    walk(shape, flags, &mut n, &mut s);
                    *nodes += n * c.cards.len() as u64;
                    *strats += s * c.cards.len() as u64;
                    return;
                }
                for ch in c.children().iter() {
                    walk(ch, flags, nodes, strats);
                }
            }
            Node::Fold { .. } | Node::Showdown { .. } => {
                *nodes += structural_bytes(0x18, 0);
            }
        }
    }
    let (mut nodes, mut strats) = (0, 0);
    walk(root, flags, &mut nodes, &mut strats);
    (nodes, strats)
}

/// `max(0, size(new flag) - size(old flag))` over the decision nodes.
pub fn rebuild_extra(root: &Node, old_flags: u64, new_flags: u64) -> u64 {
    fn walk(node: &Node, old_flags: u64, new_flags: u64) -> i64 {
        match node {
            Node::Action(a) => {
                let n = a.children.len() as u32;
                let width = hand_width(&a.board);
                let delta = decision_bytes(n, width, new_flags) as i64
                    - decision_bytes(n, width, old_flags) as i64;
                delta
                    + a.children
                        .iter()
                        .map(|c| walk(c, old_flags, new_flags))
                        .sum::<i64>()
            }
            Node::Chance(c) => c
                .children()
                .iter()
                .map(|ch| walk(ch, old_flags, new_flags))
                .sum(),
            Node::Fold { .. } | Node::Showdown { .. } => 0,
        }
    }
    walk(root, old_flags, new_flags).max(0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_sizes() {
        let w = 1081;
        assert_eq!(decision_bytes(0, w, 0), 0x50);
        assert_eq!(decision_bytes(1, w, 0), 0x70);
        assert_eq!(decision_bytes(2, w, 0x8000), 13104);
        assert_eq!(decision_bytes(2, w, 0x8000_0000), 10960);
        assert_eq!(decision_bytes(2, w, 0x0100_0000), 4464);
        assert_eq!(decision_bytes(2, w, 0), 4464);
        assert_eq!(decision_bytes(2, w, 0x4000_0000), 17424);
        assert_eq!(v4_small_count(w, 2), 2706);
        assert_eq!(v4_large_count(w, 2), 4324);
    }

    #[test]
    fn flags() {
        assert_eq!(rebuild_flag(0), 0x8000_0000);
        assert_eq!(rebuild_flag(4), 0x8000_0000);
        assert_eq!(rebuild_flag(1), 0x0100_0000);
        assert_eq!(rebuild_flag(2), 0x8000);
        assert_eq!(rebuild_flag(3), 0x4000_0000);
        assert_eq!(hand_width(&[1, 2, 3, 4, 5]), 1081);
        assert_eq!(hand_width(&[1, 2, 3]), 1326);
        assert_eq!(structural_bytes(0x18, 0), 0x80);
        assert_eq!(structural_bytes(0x5338, 0), 0x53a0);
        assert_eq!(structural_bytes(0x5338, 1), 0x53c0);
        assert_eq!(root_bytes(), 0x2a40);
    }
}
