//! Preflop schematic stored by `add_preflop_line`.
//!
//! This is the street-0 node at `0x140340218`, not the postflop chip trie.
//! A type-4 root starts with a child count of 1 and a null child pointer.
//! The insert tests that pointer. Widths stay 0 except on the type-4 root,
//! and no node here is a dealt flop.

use theta_postflop::cards::{combo_cards, rank, suit, NUM_COMBOS};

/// Nine ushorts at `+0x2e` through `+0x3e`.
const POTS: usize = 9;

#[derive(Clone, Debug)]
pub struct PfNode {
    pub ty: u8,
    pub street: u8,
    pub pot: [u16; POTS],
    pub nchild: u16,
    pub width: u16,
    /// The byte at `+0x27` (2 in every node Pio builds); kept for the layout, read by the tests.
    #[allow(dead_code)]
    pub byte27: u8,
    /// Qword at `+0x18`. The schematic leaves it 0.
    pub flags: u64,
    /// The `0x18` bytes at `+8`. `None` is a null pointer.
    pub side: Option<[u8; 0x18]>,
    /// `None` is a null `+0x10`. `Some` stays live after the last child is
    /// unlinked, including when the vec is empty.
    pub kids: Option<Vec<PfNode>>,
    /// Rows `0 .. nchild-2` of a built street-0 decision, `width` floats each.
    /// The schematic leaves this empty. The clone does not copy it.
    pub strat: Vec<f32>,
}

fn blank() -> PfNode {
    PfNode {
        ty: 0,
        street: 0,
        pot: [0; POTS],
        nchild: 0,
        width: 0,
        byte27: 2,
        flags: 0,
        side: None,
        kids: None,
        strat: Vec::new(),
    }
}

/// Type-4 root. Child count is 1 and the child pointer is null.
pub fn alloc_type4(pot: [u16; POTS]) -> PfNode {
    PfNode {
        ty: 4,
        street: 0,
        pot,
        nchild: 1,
        width: 0x52e,
        byte27: 2,
        flags: 0,
        side: None,
        kids: None,
        strat: Vec::new(),
    }
}

/// `0x140056df0`. Copies the source street onto `dest`, then switches on
/// `dest.ty`. The caller sets that type, and a type-4 root's width, before
/// the call. This does not store the tree on the session.
pub fn clone_schematic(dest: &mut PfNode, source: &PfNode) {
    dest.street = source.street;
    match dest.ty {
        0 | 1 => clone_decisions(dest, source),
        2 => clone_chance(dest, source),
        3 => clone_terminal(dest, source),
        4 => clone_root(dest, source),
        _ => {}
    }
}

fn clone_decisions(dest: &mut PfNode, source: &PfNode) {
    let src_kids = source.kids.as_deref().unwrap_or(&[]);
    let n = usize::from(source.nchild).min(src_kids.len());
    dest.nchild = source.nchild;
    let mut kids = Vec::with_capacity(n);
    for child in src_kids.iter().take(n) {
        kids.push(spawn_cloned(child));
    }
    dest.kids = Some(kids);
}

fn clone_root(dest: &mut PfNode, source: &PfNode) {
    dest.nchild = 1;
    match source.kids.as_deref().and_then(|kids| kids.first()) {
        Some(child) => dest.kids = Some(vec![spawn_cloned(child)]),
        None => dest.kids = Some(Vec::new()),
    }
}

fn clone_terminal(dest: &mut PfNode, source: &PfNode) {
    if source.street == 0 {
        dest.width = 0xa9;
    }
    dest.flags = source.flags;
    dest.side = source.side;
    dest.nchild = 0;
    dest.kids = None;
}

fn clone_chance(dest: &mut PfNode, source: &PfNode) {
    if dest.street == 0 {
        return;
    }
    let count = 52u16.wrapping_sub(u16::from(dest.street));
    dest.nchild = count;
    let Some(child0) = source.kids.as_deref().and_then(|kids| kids.first()) else {
        return;
    };
    let mut shells = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let mut shell = blank();
        shell.pot = dest.pot;
        shell.pot[6] = 0;
        shell.pot[7] = 0;
        shell.pot[8] = 0;
        clone_schematic(&mut shell, child0);
        shells.push(shell);
    }
    dest.kids = Some(shells);
}

/// A new child. Width is `0x52e` only when the source type is 4.
/// Pots `+0x3a` through `+0x3e` are stored as 0.
fn spawn_cloned(source: &PfNode) -> PfNode {
    let mut node = blank();
    node.ty = source.ty;
    node.width = if source.ty == 4 { 0x52e } else { 0 };
    node.pot = source.pot;
    node.pot[6] = 0;
    node.pot[7] = 0;
    node.pot[8] = 0;
    clone_schematic(&mut node, source);
    node
}

/// `0x140055bb0`. `stack_word` is the ushort the caller passes as the limit.
/// Returns 0, 2, 4, or 5. Nodes already linked are left in place.
pub fn insert(root: &mut PfNode, chips: &[i32], stack_word: u16) -> u32 {
    insert_at(root, chips, 0, stack_word)
}

fn insert_at(node: &mut PfNode, chips: &[i32], index: usize, stack_word: u16) -> u32 {
    if node.kids.is_some() {
        node.street = 0;
        if index == chips.len() {
            if node.ty == 4 {
                return insert_at(first_child(node), chips, index, stack_word);
            }
            return 0;
        }
        if node.ty == 2 {
            return 0;
        }
        if node.ty > 2 {
            if node.ty == 3 {
                return 4;
            }
            if node.ty == 4 {
                return insert_at(first_child(node), chips, index, stack_word);
            }
            // Type above 4 prints `INCORRECT NODE TYPE` and exits. This
            // insert never stores that type.
            return 0;
        }
        let chip = chips[index];
        let actor = node.ty as usize;
        if node.nchild != 0 {
            let n = node.nchild as usize;
            let hit = node.kids.as_ref().unwrap()[..n]
                .iter()
                .position(|c| i32::from(c.pot[actor]) == chip);
            if let Some(hit) = hit {
                return insert_at(
                    &mut node.kids.as_mut().unwrap()[hit],
                    chips,
                    index + 1,
                    stack_word,
                );
            }
            if node.nchild > 15 {
                return 2;
            }
        }
        if attach_bet(node, chip) != 0 {
            return 5;
        }
        let last = node.kids.as_ref().unwrap().len() - 1;
        return insert_at(
            &mut node.kids.as_mut().unwrap()[last],
            chips,
            index + 1,
            stack_word,
        );
    }

    let ty = node.ty;
    if ty == 2 || ty == 3 {
        node.street = 0;
        if index == chips.len() {
            return 0;
        }
        return if ty == 2 { 0 } else { 4 };
    }
    if ty == 4 {
        spawn_type4_child(node);
        return insert_at(node, chips, index, stack_word);
    }
    scaffold(node, chips, index, stack_word);
    insert_at(node, chips, index, stack_word)
}

fn first_child(node: &mut PfNode) -> &mut PfNode {
    &mut node.kids.as_mut().unwrap()[0]
}

/// Parent type 0 stores a type-1 child. Parent type 1 stores a type-0 child.
/// The chip must be strictly greater than the unsigned max of `+0x2e` and `+0x30`.
fn attach_bet(parent: &mut PfNode, chip: i32) -> u32 {
    if parent.ty > 1 {
        return 5;
    }
    let m = u32::from(parent.pot[0].max(parent.pot[1]));
    if (m as i32) >= chip {
        return 5;
    }
    let low = chip as u16;
    let high = ((chip as u32) >> 16) as u16;
    let mut child = blank();
    child.pot[2] = parent.pot[2];
    child.pot[5] = parent.pot[5];
    if parent.ty == 0 {
        child.ty = 1;
        child.pot[0] = low;
        child.pot[1] = parent.pot[1];
        child.pot[3] = high;
    } else {
        child.ty = 0;
        child.pot[0] = parent.pot[0];
        child.pot[1] = low;
        child.pot[4] = high;
    }
    parent.kids.get_or_insert_with(Vec::new).push(child);
    parent.nchild = parent.nchild.wrapping_add(1);
    0
}

/// One child under a type-4 root. Type 1 only when `+0x30 < +0x2e`.
fn spawn_type4_child(parent: &mut PfNode) {
    parent.nchild = 1;
    let mut child = blank();
    child.ty = u8::from(parent.pot[1] < parent.pot[0]);
    child.pot[..6].copy_from_slice(&parent.pot[..6]);
    parent.kids = Some(vec![child]);
}

/// Closing nodes for a type 0 or 1 node whose child pointer was null.
/// Runs before the index-equals-count return, including on the last chip.
fn scaffold(parent: &mut PfNode, chips: &[i32], index: usize, stack_word: u16) {
    let w2e = parent.pot[0];
    let w30 = parent.pot[1];
    let m = w2e.max(w30);
    let limit = if stack_word != 0 {
        i32::from(stack_word)
    } else {
        chips[chips.len() - 1]
    };
    let flag = index > 0 || limit == i32::from(m);
    // `r15` and `r13` select the ushorts the sibling compare reads.
    // `jae` skips when `pot[r13] >= pot[r15]`, so both unequal arms add one.
    let (child_ty, r15, r13) = if w2e < w30 {
        (if flag { 3 } else { 1 }, 1usize, 0usize)
    } else if w30 < w2e {
        (if flag { 3 } else { 0 }, 0usize, 1usize)
    } else {
        let child_ty = if flag {
            3
        } else if parent.ty == 0 {
            1
        } else {
            0
        };
        let r15 = usize::from(parent.ty == 0);
        (child_ty, r15, parent.ty as usize)
    };

    let mut child0 = blank();
    child0.ty = child_ty;
    child0.pot[0] = m;
    child0.pot[1] = m;
    child0.pot[2] = parent.pot[2];
    child0.pot[5] = parent.pot[5];
    parent.kids = Some(vec![child0]);
    parent.nchild = 1;

    if index == 0 {
        let p32 = parent.pot[2];
        let p38 = parent.pot[5];
        let mut grand = blank();
        grand.ty = 3;
        grand.pot[0] = m;
        grand.pot[1] = m;
        grand.pot[2] = p32;
        grand.pot[5] = p38;
        let child0 = &mut parent.kids.as_mut().unwrap()[0];
        child0.nchild = 1;
        child0.kids = Some(vec![grand]);
    }

    if parent.pot[r13] < parent.pot[r15] {
        let mut sib = blank();
        sib.ty = 3;
        sib.pot[..6].copy_from_slice(&parent.pot[..6]);
        parent.kids.as_mut().unwrap().push(sib);
        parent.nchild = parent.nchild.wrapping_add(1);
    }
}

/// `0x140056420`. Return 1 unlinked a child. Return 0 stored nothing.
/// A parent whose child count is 1 neither drops that child nor descends through it.
pub fn remove(root: &mut PfNode, chips: &[i32]) -> u32 {
    if chips.is_empty() {
        return 0;
    }
    remove_at(root, chips, 0)
}

fn remove_at(node: &mut PfNode, chips: &[i32], index: usize) -> u32 {
    let last = index + 1 == chips.len();
    let ty = node.ty;
    if ty == 4 {
        let Some(kids) = node.kids.as_mut() else {
            return 0;
        };
        if kids.is_empty() {
            return 0;
        }
        return remove_at(&mut kids[0], chips, index);
    }
    if last {
        if ty <= 1 {
            return unlink_last(node, chips[index]);
        }
        if ty == 2 {
            return 1;
        }
        return 0;
    }
    if ty == 3 {
        return 0;
    }
    if ty == 2 {
        return 1;
    }
    if ty > 4 {
        return 0;
    }
    let chip = chips[index];
    let actor = ty as usize;
    if node.nchild == 0 {
        return 0;
    }
    let n = node.nchild as usize;
    let Some(kids) = node.kids.as_mut() else {
        return 0;
    };
    let Some(hit) = kids[..n]
        .iter()
        .position(|c| i32::from(c.pot[actor]) == chip)
    else {
        return 0;
    };
    if node.nchild == 1 {
        return 0;
    }
    remove_at(&mut kids[hit], chips, index + 1)
}

fn unlink_last(node: &mut PfNode, chip: i32) -> u32 {
    if node.nchild <= 1 {
        return 0;
    }
    let actor = node.ty as usize;
    let n = node.nchild as usize;
    let Some(kids) = node.kids.as_mut() else {
        return 0;
    };
    let Some(hit) = kids[..n]
        .iter()
        .position(|c| i32::from(c.pot[actor]) == chip)
    else {
        return 0;
    };
    kids.remove(hit);
    node.nchild -= 1;
    1
}

/// Nonzero from `0x1400be5d0`: no weight is ordered-greater than 0, and none is NaN.
pub fn range_is_empty(w: &[f32]) -> bool {
    !w.iter().any(|x| x.is_nan() || *x > 0.0)
}

/// Both ranges uniform inside each Pio class. Each range is compared with its
/// own slot, not with the other range. `vcomiss` fails only on an ordered inequality.
pub fn ranges_match_class(oop: &[f32], ip: &[f32]) -> bool {
    class_uniform(oop) && class_uniform(ip)
}

// Pio's ordered compare: a NaN counts as equal, which `x == s` would not do.
#[allow(clippy::double_comparisons)]
fn class_uniform(w: &[f32]) -> bool {
    let mut slot = [0f32; 169];
    for i in 0..NUM_COMBOS {
        slot[pio_class(i)] = w[i];
    }
    (0..NUM_COMBOS).all(|i| {
        let x = w[i];
        let s = slot[pio_class(i)];
        !(x < s || x > s)
    })
}

/// A 1 selects `w * w + 2 * b` as the suited class. Indexed by `b` inside each `w`.
const SUITED_IS_BASE: [&[u8]; 12] = [
    &[1],
    &[1, 0],
    &[1, 0, 0],
    &[0, 1, 1, 1],
    &[0, 1, 1, 1, 1],
    &[1, 1, 1, 1, 0, 0],
    &[0, 1, 1, 1, 0, 1, 0],
    &[0, 1, 1, 1, 0, 0, 0, 0],
    &[0, 1, 1, 1, 0, 1, 0, 1, 0],
    &[0, 1, 1, 1, 0, 1, 0, 1, 0, 0],
    &[1, 1, 0, 0, 0, 0, 1, 0, 0, 1, 0],
    &[1, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
];

/// Class of combo `i` in show order. Pair ace-index `i` is `i * (i + 2)`.
pub fn pio_class(combo: usize) -> usize {
    let (hi, lo) = combo_cards(combo);
    let a = 12 - rank(hi) as usize;
    let b = 12 - rank(lo) as usize;
    let (better, worse) = if a < b { (a, b) } else { (b, a) };
    if better == worse {
        return better * (better + 2);
    }
    let base = worse * worse + 2 * better;
    let suited = suit(hi) == suit(lo);
    let take_base = SUITED_IS_BASE[worse - 1][better] == 1;
    if suited == take_base {
        base
    } else {
        base + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_postflop::cards::{combo_index, parse_card};

    fn hand(s: &str) -> usize {
        combo_index(parse_card(&s[..2]).unwrap(), parse_card(&s[2..]).unwrap())
    }

    #[test]
    fn class_ids_match_the_169_counts() {
        assert_eq!(pio_class(0), 168);
        assert_eq!(pio_class(NUM_COMBOS - 1), 0);
        assert_eq!(pio_class(hand("AsKs")), 1);
        assert_eq!(pio_class(hand("AsKh")), 2);
        assert_eq!(pio_class(hand("KsKh")), 3);
        let mut counts = [0u32; 169];
        for i in 0..NUM_COMBOS {
            counts[pio_class(i)] += 1;
        }
        assert!(counts.iter().all(|&c| c == 6 || c == 4 || c == 12));
        assert_eq!(counts.iter().filter(|&&c| c == 6).count(), 13);
        assert_eq!(counts.iter().filter(|&&c| c == 4).count(), 78);
        assert_eq!(counts.iter().filter(|&&c| c == 12).count(), 78);
    }

    #[test]
    fn class_compare_uses_the_last_combo_in_the_class() {
        let mut w = vec![0f32; NUM_COMBOS];
        assert!(class_uniform(&w));
        assert!(range_is_empty(&w));
        w[hand("AsAh")] = 1.0;
        w[hand("AsAd")] = 0.5;
        assert!(!class_uniform(&w));
        let mut nan = vec![1f32; NUM_COMBOS];
        nan[0] = f32::NAN;
        assert!(class_uniform(&nan));
        assert!(!range_is_empty(&nan));
        assert!(range_is_empty(&[-0.0, -1.0]));
        let mut pos = vec![0f32; NUM_COMBOS];
        let mut neg = vec![0f32; NUM_COMBOS];
        pos[10] = 0.0;
        neg[10] = -0.0;
        assert!(class_uniform(&pos));
        assert!(ranges_match_class(&pos, &neg));
    }

    fn root(oop: u16, ip: u16) -> PfNode {
        let mut pot = [0u16; POTS];
        pot[0] = oop;
        pot[1] = ip;
        alloc_type4(pot)
    }

    #[test]
    fn unequal_pots_add_the_sibling_and_match_the_call() {
        let mut t = root(50, 100);
        assert_eq!(insert(&mut t, &[100], 200), 0);
        assert_eq!(t.ty, 4);
        assert_eq!(t.width, 0x52e);
        assert_eq!(t.byte27, 2);
        assert_eq!(t.nchild, 1);
        let child = &t.kids.as_ref().unwrap()[0];
        assert_eq!(child.ty, 0);
        assert_eq!(child.width, 0);
        assert_eq!(child.byte27, 2);
        assert_eq!(child.pot[0], 50);
        assert_eq!(child.pot[1], 100);
        assert_eq!(child.nchild, 2);
        let call = &child.kids.as_ref().unwrap()[0];
        assert_eq!(call.ty, 1);
        assert_eq!(call.pot[0], 100);
        assert_eq!(call.pot[1], 100);
        assert_eq!(call.nchild, 1);
        assert_eq!(call.kids.as_ref().unwrap()[0].ty, 3);
        let sib = &child.kids.as_ref().unwrap()[1];
        assert_eq!(sib.ty, 3);
        assert_eq!(sib.pot[0], 50);
        assert_eq!(sib.pot[1], 100);
        assert!(sib.kids.is_none());
        assert_eq!(insert(&mut t, &[50], 200), 0);
        assert_eq!(insert(&mut t, &[40], 200), 5);
        assert_eq!(t.kids.as_ref().unwrap()[0].nchild, 2);
        assert_eq!(insert(&mut t, &[50, 10], 200), 4);
        assert_eq!(insert(&mut t, &[200], 200), 0);
        let child = &t.kids.as_ref().unwrap()[0];
        assert_eq!(child.nchild, 3);
        let bet = &child.kids.as_ref().unwrap()[2];
        assert_eq!(bet.ty, 1);
        assert_eq!(bet.pot[0], 200);
        assert_eq!(bet.pot[1], 100);
        assert_eq!(remove(&mut t, &[200]), 1);
        assert_eq!(t.kids.as_ref().unwrap()[0].nchild, 2);
        assert_eq!(remove(&mut t, &[200]), 0);
        assert_eq!(t.kids.as_ref().unwrap()[0].nchild, 2);
    }

    #[test]
    fn equal_pots_keep_one_child_and_cap_at_sixteen() {
        let mut t = root(100, 100);
        assert_eq!(insert(&mut t, &[100], 500), 0);
        let child = &t.kids.as_ref().unwrap()[0];
        assert_eq!(child.ty, 0);
        assert_eq!(child.nchild, 1);
        assert!(child.kids.as_ref().unwrap().get(1).is_none());
        assert_eq!(remove(&mut t, &[100]), 0);
        assert_eq!(t.kids.as_ref().unwrap()[0].nchild, 1);
        assert_eq!(insert(&mut t, &[50], 500), 5);
        assert_eq!(t.kids.as_ref().unwrap()[0].nchild, 1);
        for chip in (200..2000).step_by(10) {
            let before = t.kids.as_ref().unwrap()[0].nchild;
            let code = insert(&mut t, &[chip], 5000);
            let after = t.kids.as_ref().unwrap()[0].nchild;
            if code == 2 {
                assert_eq!(before, 16);
                assert_eq!(after, 16);
                break;
            }
            assert_eq!(code, 0, "{chip}");
            assert_eq!(after, before + 1);
        }
        assert_eq!(t.kids.as_ref().unwrap()[0].nchild, 16);
        assert_eq!(insert(&mut t, &[9000], 20000), 2);
        assert_eq!(remove(&mut t, &[200]), 1);
        assert_eq!(t.kids.as_ref().unwrap()[0].nchild, 15);
    }

    #[test]
    fn shorter_ip_pot_stores_the_raise_on_the_type_1_slot() {
        let mut t = root(100, 50);
        assert_eq!(insert(&mut t, &[200], 400), 0);
        let child = &t.kids.as_ref().unwrap()[0];
        assert_eq!(child.ty, 1);
        assert_eq!(child.nchild, 3);
        let bet = &child.kids.as_ref().unwrap()[2];
        assert_eq!(bet.ty, 0);
        assert_eq!(bet.pot[1], 200);
        assert_eq!(bet.pot[0], 100);
    }

    #[test]
    fn clone_keeps_the_root_width_and_sets_a_terminal_to_169() {
        let mut t = root(50, 100);
        assert_eq!(insert(&mut t, &[100], 200), 0);
        t.kids.as_mut().unwrap()[0].pot[6] = 9;
        let term = &mut t.kids.as_mut().unwrap()[0].kids.as_mut().unwrap()[1];
        term.flags = 0x20;
        term.side = Some([7u8; 0x18]);
        let mut cloned = alloc_type4(t.pot);
        clone_schematic(&mut cloned, &t);
        assert_eq!(cloned.width, 0x52e);
        assert_eq!(cloned.nchild, 1);
        let child = &cloned.kids.as_ref().unwrap()[0];
        assert_eq!(child.ty, 0);
        assert_eq!(child.width, 0);
        assert_eq!(child.byte27, 2);
        assert_eq!(child.pot[0], 50);
        assert_eq!(child.pot[6], 0);
        assert_eq!(child.nchild, 2);
        let sib = &child.kids.as_ref().unwrap()[1];
        assert_eq!(sib.ty, 3);
        assert_eq!(sib.width, 0xa9);
        assert_eq!(sib.nchild, 0);
        assert!(sib.kids.is_none());
        assert_eq!(sib.flags, 0x20);
        assert_eq!(sib.side.unwrap()[0], 7);
        let call = &child.kids.as_ref().unwrap()[0];
        assert_eq!(call.ty, 1);
        assert_eq!(call.kids.as_ref().unwrap()[0].width, 0xa9);
    }

    #[test]
    fn clone_chance_uses_the_destination_pots_and_skips_street_zero() {
        let src = blank();
        let mut dest = blank();
        dest.ty = 2;
        clone_schematic(&mut dest, &src);
        assert_eq!(dest.nchild, 0);
        assert!(dest.kids.is_none());

        let mut child = blank();
        child.street = 4;
        child.pot[0] = 99;
        let mut src = blank();
        src.ty = 2;
        src.street = 51;
        src.nchild = 1;
        src.kids = Some(vec![child]);
        let mut dest = blank();
        dest.ty = 2;
        dest.pot[0] = 7;
        dest.pot[6] = 3;
        clone_schematic(&mut dest, &src);
        assert_eq!(dest.street, 51);
        assert_eq!(dest.nchild, 1);
        assert_eq!(dest.pot[6], 3);
        let shell = &dest.kids.as_ref().unwrap()[0];
        assert_eq!(shell.ty, 0);
        assert_eq!(shell.street, 4);
        assert_eq!(shell.pot[0], 7);
        assert_eq!(shell.pot[6], 0);
        assert_eq!(shell.width, 0);
        assert_eq!(shell.nchild, 0);
        assert!(shell.kids.as_ref().unwrap().is_empty());
    }
}
