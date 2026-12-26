//! Pio's suit isomorphism of a postflop board (moved from theta-cards' `iso::board` in refactor phase 6: it is
//! Pio's convention, used only by theta-pio; theta's own suit isomorphism, HRC's canonical forms, stays in
//! theta-cards' `iso`).
//!
//! The profile is the sixteen ints `iso_profile` prints. `0x140122ea0` turns
//! that profile into four suit-class ids and returns no table when they are
//! `0, 1, 2, 3`. Otherwise `0x140120440` unions combos across every pair of
//! edge suits that share an id. The pair uses the transposition selected by
//! `0x140120e90`, the same map as card row `selector` of the 52-wide table at
//! `0x140346140` and combo row `selector` of `0x140346700`. Combo `i` stores
//! the lowest index in its class. The paired float is the reciprocal of the
//! class size. The image takes one Newton step on `vrcpps`; the value here is
//! the f32 division.
//!
//! A river is a five-card board. Street 5 of `0x140120ef0` composes two of
//! those card rows, `row[key0][row[key1][card]]`. The two keys are the dwords
//! the caller passes; this module does not choose them.
//!
//! `pio_cfr`, `original_pio`, `v4_small`, and `v4_large` call `suit_iso` on
//! an acting node whose board has 3 or 4 cards. The first two do it after
//! the incentive add. The v4 walks do it before that add. `None` leaves the
//! row. The scale is the f32 reciprocal of the full class, including a combo
//! that is absent from the hand list.

use theta_cards::cards::{combo_cards, combo_index, suit, Card, NUM_CARDS, NUM_COMBOS};

/// Lowest combo in each suit class, and the reciprocal of that class's size.
#[derive(Clone, Debug)]
pub struct SuitIso {
    pub canon: [u16; NUM_COMBOS],
    pub scale: [f32; NUM_COMBOS],
}

/// Sixteen profile ints, four groups of four, in `iso_profile` order.
pub fn iso_profile(board: &[Card]) -> [i32; 16] {
    let edge: Vec<u8> = board.iter().copied().map(edge_card).collect();
    profile_ints(&edge)
}

/// Combo map for `board`, or `None` when no two suits share a class.
/// A five-card board is the river.
pub fn suit_iso(board: &[Card]) -> Option<SuitIso> {
    let key = class_ids(iso_profile(board));
    if key == [0, 1, 2, 3] {
        return None;
    }
    Some(build(key))
}

/// The selectors of `image_card` (one swap of two suits each) that leave `board` as it is: the pairs of suits
/// `suit_iso` puts in one class.
pub fn board_swaps(board: &[Card]) -> Vec<i32> {
    let key = class_ids(iso_profile(board));
    (1..=6)
        .filter(|&s| edge_pair(s).is_some_and(|(a, b)| key[a as usize] == key[b as usize]))
        .map(|s| s as i32)
        .collect()
}

/// One row of the 52-wide card table. Selector `0` is the identity. Selectors
/// `1..=6` swap one pair of edge suits (`shdc`, ace at id 0).
pub fn card_swap_row(selector: usize) -> [u8; 52] {
    let mut row = [0u8; 52];
    for (i, card) in row.iter_mut().enumerate() {
        *card = i as u8;
    }
    let Some((s0, s1)) = edge_pair(selector) else {
        return row;
    };
    for i in 0..52u8 {
        let s = i & 3;
        if s == s0 {
            row[i as usize] = (i & !3) | s1;
        } else if s == s1 {
            row[i as usize] = (i & !3) | s0;
        }
    }
    row
}

/// Street 5 of `0x140120ef0`: `row[key0][row[key1][card]]` on edge card ids.
pub fn river_card(key0: usize, key1: usize, card: u8) -> u8 {
    let inner = card_swap_row(key1)[card as usize];
    card_swap_row(key0)[inner as usize]
}

/// Combo `index` after suit-row `selector` of `0x140346700`.
/// `dest[image] = src[index]` is one scatter of `0x140121540`.
pub fn combo_image(selector: usize, index: usize) -> usize {
    let (hi, lo) = combo_cards(index);
    let row = card_swap_row(selector);
    let a = card_from_edge(row[edge_card(hi) as usize]);
    let b = card_from_edge(row[edge_card(lo) as usize]);
    combo_index(a, b)
}

/// One hiros card through card-row `selector` of `0x140346140`. Selector 0
/// and any selector outside `1..=6` leave the card unchanged. `0x140121b70`
/// applies selector 0 to board byte 3, and selector 1 then selector 0 to
/// board byte 4.
pub fn image_card(selector: i32, card: Card) -> Card {
    if !(1..=6).contains(&selector) {
        return card;
    }
    let row = card_swap_row(selector as usize);
    card_from_edge(row[edge_card(card) as usize])
}

/// Float scatter of `0x140120f70`. Both selectors 0 copy the lanes. Street
/// byte 4 uses only the first selector. Any other street scatters through
/// the second row onto a scratch, then through the first row onto the result.
/// `dest[combo_image(selector, i)] = src[i]`.
pub fn scatter_range(src: &[f32], sel0: i32, sel1: i32, street: usize) -> Vec<f32> {
    fn apply(sel: i32, src: &[f32]) -> Vec<f32> {
        if !(1..=6).contains(&sel) {
            return src.to_vec();
        }
        let mut dest = vec![0.0; src.len()];
        let n = src.len().min(NUM_COMBOS);
        for i in 0..n {
            dest[combo_image(sel as usize, i)] = src[i];
        }
        dest
    }
    if sel0 == 0 && sel1 == 0 {
        return src.to_vec();
    }
    if street == 4 {
        apply(sel0, src)
    } else {
        apply(sel0, &apply(sel1, src))
    }
}

/// `0x140121540`. Both selectors 0 copy the bytes. Street byte 4 uses only
/// the first selector. Any other street scatters through the second row onto
/// a scratch, then through the first row onto the result.
pub fn scatter_lock_bytes(
    src: &[u8; NUM_COMBOS],
    sel0: i32,
    sel1: i32,
    street: usize,
) -> [u8; NUM_COMBOS] {
    if sel0 == 0 && sel1 == 0 {
        return *src;
    }
    if street == 4 {
        return apply_lock_row(sel0, src);
    }
    let mid = apply_lock_row(sel1, src);
    apply_lock_row(sel0, &mid)
}

fn apply_lock_row(sel: i32, src: &[u8; NUM_COMBOS]) -> [u8; NUM_COMBOS] {
    if !(1..=6).contains(&sel) {
        return *src;
    }
    let row = card_swap_row(sel as usize);
    let mut dest = [0u8; NUM_COMBOS];
    for (i, &value) in src.iter().enumerate() {
        let (hi, lo) = combo_cards(i);
        let a = card_from_edge(row[edge_card(hi) as usize]);
        let b = card_from_edge(row[edge_card(lo) as usize]);
        dest[combo_index(a, b)] = value;
    }
    dest
}

/// One chance card inside `0x14002f7d0`.
///
/// `street` is that chance node's board length. `sel0` is the selector
/// already stored for the turn. Street 4 and a positive `sel0` first replace
/// the edge id through card row `sel0` (`0x140120ef0`). `0x140120eb0` then
/// rewrites the suit when that suit's profile dword is `-1`. The returned
/// card is what the child match sees. The selector is stored only on that
/// `-1` arm, and only for street 3 or 4.
pub fn dealt_card(board: &[Card], card: Card, street: usize, sel0: i32) -> (Card, Option<i32>) {
    let mut edge = edge_card(card);
    if street == 4 && sel0 > 0 {
        edge = card_swap_row(sel0 as usize)[edge as usize];
    }
    let suit = edge & 3;
    let profile = iso_profile(board);
    let d0 = profile[suit as usize * 4];
    let d1 = profile[suit as usize * 4 + 1];
    let rewritten = if d0 == -1 {
        edge - suit + d1 as u8
    } else {
        edge
    };
    let sel = if d0 == -1 && (street == 3 || street == 4) {
        Some(suit_selector(i32::from(suit), i32::from(rewritten & 3)))
    } else {
        None
    };
    (card_from_edge(rewritten), sel)
}

/// `0x140120e90`. For the six suit pairs this is `1..=6`. Both suits 0
/// returns 0. `min == 0` returns `max`; any other pair returns `a + b + 1`.
pub fn suit_selector(a: i32, b: i32) -> i32 {
    let lo = a.min(b);
    let hi = a.max(b);
    if lo == 0 {
        hi
    } else {
        a.wrapping_add(b).wrapping_add(1)
    }
}

fn edge_pair(selector: usize) -> Option<(u8, u8)> {
    Some(match selector {
        1 => (0, 1),
        2 => (0, 2),
        3 => (0, 3),
        4 => (1, 2),
        5 => (1, 3),
        6 => (2, 3),
        _ => return None,
    })
}

fn edge_card(c: Card) -> u8 {
    let rank = c >> 2;
    let su = c & 3;
    (12 - rank) * 4 + (3 - su)
}

fn card_from_edge(edge: u8) -> Card {
    let rank_edge = edge >> 2;
    let suit_edge = edge & 3;
    (12 - rank_edge) * 4 + (3 - suit_edge)
}

/// Suit profile. The flop is ordered by `-(byte >> 2)` before the compare.
/// A count above 3 inserts a 1 into both rank lists between the flop and the turn.
fn profile_ints(cards: &[u8]) -> [i32; 16] {
    let mut o = [0i32; 16];
    let mut slot = 0;
    if suits_match(cards, 0, 1) {
        o[0] = 1;
        o[4] = -1;
        slot = 1;
    }
    if suits_match(cards, 0, 2) {
        o[slot] = 2;
        o[8] = -1;
        slot += 1;
    }
    if suits_match(cards, 0, 3) {
        o[slot] = 3;
        o[12] = -1;
    }
    if o[4] == 0 {
        let paired = suits_match(cards, 1, 2);
        if paired {
            o[4] = 2;
            o[8] = -1;
            o[9] = 1;
        }
        if suits_match(cards, 1, 3) {
            o[4 + usize::from(paired)] = 3;
            o[12] = -1;
            o[13] = 1;
        }
    }
    if o[8] == 0 && suits_match(cards, 2, 3) {
        o[8] = 3;
        o[12] = -1;
        o[13] = 2;
    }
    o
}

fn suits_match(cards: &[u8], suit_a: u8, suit_b: u8) -> bool {
    if cards.is_empty() {
        return true;
    }
    let mut ordered = cards.to_vec();
    let flop = ordered.len().min(3);
    ordered[..flop].sort_by(|x, y| {
        let kx = -i32::from(*x >> 2);
        let ky = -i32::from(*y >> 2);
        ky.cmp(&kx)
    });
    let mut left = [0i32; 5];
    let mut right = [0i32; 5];
    let mut nl = 0;
    let mut nr = 0;
    for (i, &byte) in ordered.iter().enumerate() {
        if cards.len() > 3 && i == 3 {
            if nl < 5 {
                left[nl] = 1;
                nl += 1;
            }
            if nr < 5 {
                right[nr] = 1;
                nr += 1;
            }
        }
        let rank = 14 - i32::from(byte >> 2);
        if byte & 3 == suit_a && nl < 5 {
            left[nl] = rank;
            nl += 1;
        } else if byte & 3 == suit_b && nr < 5 {
            right[nr] = rank;
            nr += 1;
        }
    }
    left == right
}

fn class_ids(profile: [i32; 16]) -> [i32; 4] {
    let mut s = [0, 1, 2, 3];
    for i in 0..4 {
        if profile[i * 4] == -1 {
            s[i] = profile[i * 4 + 1];
        }
    }
    s
}

fn swap_suit(c: Card, s0: u8, s1: u8) -> Card {
    let s = suit(c);
    if s == s0 {
        (c & !3) | s1
    } else if s == s1 {
        (c & !3) | s0
    } else {
        c
    }
}

fn build(key: [i32; 4]) -> SuitIso {
    let mut parent = [0u16; NUM_COMBOS];
    for (i, p) in parent.iter_mut().enumerate() {
        *p = i as u16;
    }
    let mut combos = [(0u8, 0u8); NUM_COMBOS];
    let mut n = 0;
    for hi in 1..NUM_CARDS as u8 {
        for lo in 0..hi {
            combos[n] = (hi, lo);
            n += 1;
        }
    }
    for a in 0..4 {
        for b in (a + 1)..4 {
            if key[a] != key[b] {
                continue;
            }
            // The selector is the card-table row. Hiros suit is `3 - edge suit`.
            let (e0, e1) = edge_pair(suit_selector(a as i32, b as i32) as usize).unwrap();
            let s0 = 3 - e0;
            let s1 = 3 - e1;
            for (i, &(h, l)) in combos.iter().enumerate() {
                let j = combo_index(swap_suit(h, s0, s1), swap_suit(l, s0, s1));
                unite(&mut parent, i, j);
            }
        }
    }
    let mut count = [0u32; NUM_COMBOS];
    let mut canon = [0u16; NUM_COMBOS];
    for (i, c) in canon.iter_mut().enumerate() {
        let r = find(&mut parent, i);
        *c = r as u16;
        count[r] += 1;
    }
    let mut scale = [0f32; NUM_COMBOS];
    for i in 0..NUM_COMBOS {
        scale[i] = 1.0 / count[canon[i] as usize] as f32;
    }
    SuitIso { canon, scale }
}

fn find(parent: &mut [u16; NUM_COMBOS], i: usize) -> usize {
    let mut x = i;
    while parent[x] as usize != x {
        x = parent[x] as usize;
    }
    let mut y = i;
    while parent[y] as usize != x {
        let next = parent[y] as usize;
        parent[y] = x as u16;
        y = next;
    }
    x
}

fn unite(parent: &mut [u16; NUM_COMBOS], i: usize, j: usize) {
    let ri = find(parent, i);
    let rj = find(parent, j);
    if ri == rj {
        return;
    }
    if ri < rj {
        parent[rj] = ri as u16;
    } else {
        parent[ri] = rj as u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_cards::cards::{combo_str, parse_board};

    #[test]
    fn selectors_are_the_six_suit_pairs() {
        assert_eq!(suit_selector(0, 1), 1);
        assert_eq!(suit_selector(0, 2), 2);
        assert_eq!(suit_selector(0, 3), 3);
        assert_eq!(suit_selector(1, 2), 4);
        assert_eq!(suit_selector(1, 3), 5);
        assert_eq!(suit_selector(2, 3), 6);
        let row = card_swap_row(1);
        assert_eq!(row[0], 1);
        assert_eq!(row[1], 0);
        assert_eq!(card_swap_row(0)[7], 7);
        assert_eq!(
            river_card(1, 4, 0),
            card_swap_row(1)[card_swap_row(4)[0] as usize]
        );
        for sel in 1..=6 {
            for i in 0..NUM_COMBOS {
                assert_eq!(combo_image(sel, combo_image(sel, i)), i);
            }
        }
        assert_eq!(combo_image(0, 7), 7);
    }

    #[test]
    fn two_tone_club_collapses_to_spades() {
        let board = parse_board("AhKh2d").unwrap();
        let deuce_c = parse_board("2c").unwrap()[0];
        let (card, sel) = dealt_card(&board, deuce_c, 3, 0);
        assert_eq!(theta_cards::cards::card_str(card), "2s");
        assert_eq!(sel, Some(3));
        let deuce_s = parse_board("2s").unwrap()[0];
        let (same, none) = dealt_card(&board, deuce_s, 3, 0);
        assert_eq!(theta_cards::cards::card_str(same), "2s");
        assert_eq!(none, None);
        let ac_ad = combo_index(48, 49);
        let as_ad = combo_index(51, 49);
        assert_eq!(combo_image(3, ac_ad), as_ad);
        assert_eq!(combo_image(3, as_ad), ac_ad);
        let turn = parse_board("AhKh2d2s").unwrap();
        let three_c = parse_board("3c").unwrap()[0];
        let (river, river_sel) = dealt_card(&turn, three_c, 4, 3);
        assert_eq!(theta_cards::cards::card_str(river), "3s");
        assert_eq!(river_sel, None);
    }

    #[test]
    fn rainbow_river_has_no_table() {
        let board = parse_board("KcQd7h4s2c").unwrap();
        assert!(suit_iso(&board).is_none());
    }

    #[test]
    fn monotone_river_merges_the_three_off_suits() {
        let board = parse_board("AhKhQhJhTh").unwrap();
        let iso = suit_iso(&board).unwrap();
        let deuces = combo_index(1, 0);
        assert_eq!(combo_str((1, 0)), "2d2c");
        assert_eq!(iso.canon[deuces], deuces as u16);
        assert_eq!(iso.canon[combo_index(3, 0)], deuces as u16);
        assert_eq!(iso.canon[combo_index(3, 1)], deuces as u16);
        assert_eq!(iso.scale[deuces], 1.0 / 3.0);
        let hearts = combo_index(2, 0);
        assert_eq!(iso.canon[hearts], hearts as u16);
        assert_eq!(iso.canon[combo_index(2, 1)], hearts as u16);
        assert_eq!(iso.canon[combo_index(3, 2)], hearts as u16);
        assert_eq!(iso.scale[hearts], 1.0 / 3.0);
        assert_eq!(iso.canon[combo_index(50, 46)], combo_index(50, 46) as u16);
        assert_eq!(iso.scale[combo_index(50, 46)], 1.0);
    }

    #[test]
    fn paired_aces_merge_hearts_and_diamonds() {
        let board = parse_board("AhAd2c3s4c").unwrap();
        let iso = suit_iso(&board).unwrap();
        let ac_ad = combo_index(49, 48);
        let ac_ah = combo_index(50, 48);
        assert_eq!(iso.canon[ac_ad], ac_ad as u16);
        assert_eq!(iso.canon[ac_ah], ac_ad as u16);
        assert_eq!(iso.scale[ac_ah], 0.5);
        let as_ad = combo_index(51, 49);
        let as_ah = combo_index(51, 50);
        assert_eq!(iso.canon[as_ah], as_ad as u16);
        assert_ne!(iso.canon[as_ah], iso.canon[ac_ah]);
    }
}
