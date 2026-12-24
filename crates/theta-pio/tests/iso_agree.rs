//! The two suit-isomorphism implementations theta has (refactor phase 1): HRC's canonical forms (`suit_order`,
//! `boards_order`) and the postflop board's suit classes (`suit_iso`, from Pio's profile). They are the same
//! classes: the board's are HRC's order refined street by street, the flop first and then the turn (a turn board), or
//! the turn and river cards together (a river board: Pio's street 5 composes the two cards' swaps). Not the set-wise
//! `suit_order` of the whole board, which ignores the streets (it is the flop's). Checked on every flop and every
//! turn (in dealing order) and on 50,000 rivers.

use theta_cards::cards::{combo_index, mask_of, Card};
use theta_cards::iso::{boards_order, suit_order};
use theta_pio::iso::suit_iso;

/// Which suit pairs each test calls interchangeable on `board`.
fn both(board: &[Card]) -> ([[bool; 4]; 4], [[bool; 4]; 4]) {
    // A river: the flop, then the turn and river cards together (Pio's street 5 composes the two card swaps).
    let streets: Vec<u64> = if board.len() == 5 {
        vec![mask_of(&board[..3]), mask_of(board)]
    } else {
        (3..=board.len()).map(|n| mask_of(&board[..n])).collect()
    };
    let order = boards_order(&streets);
    if board.len() == 3 {
        assert_eq!(order, suit_order(mask_of(board)));
    }
    let iso = suit_iso(board);
    // Two ranks on no board card: the combos (r1 of a, r2 of a) and (r1 of b, r2 of b) are in one class
    // exactly when suits a and b are interchangeable.
    let free: Vec<u8> = (0..13u8)
        .rev()
        .filter(|&r| board.iter().all(|&c| c >> 2 != r))
        .collect();
    let (r1, r2) = (free[0], free[1]);
    let mut hrc = [[false; 4]; 4];
    let mut board_test = [[false; 4]; 4];
    for a in 0..4u8 {
        for b in 0..4u8 {
            hrc[a as usize][b as usize] = order[a as usize] == order[b as usize];
            let ca = combo_index(r1 * 4 + a, r2 * 4 + a);
            let cb = combo_index(r1 * 4 + b, r2 * 4 + b);
            board_test[a as usize][b as usize] =
                a == b || iso.as_ref().is_some_and(|m| m.canon[ca] == m.canon[cb]);
        }
    }
    (hrc, board_test)
}

fn check(board: &[Card], bad: &mut Vec<String>) {
    let (h, p) = both(board);
    if h != p && bad.len() < 10 {
        bad.push(format!(
            "{}: HRC {h:?}, board {p:?}",
            theta_cards::cards::board_str(board)
        ));
    }
}

#[test]
fn hrc_and_board_suit_classes_agree() {
    let mut bad = Vec::new();
    let mut n = 0;
    for a in 0..52u8 {
        for b in 0..a {
            for c in 0..b {
                check(&[a, b, c], &mut bad);
                n += 1;
                for d in 0..52u8 {
                    if d != a && d != b && d != c {
                        check(&[a, b, c, d], &mut bad);
                        n += 1;
                    }
                }
            }
        }
    }
    let mut x = 0x5_DEEC_E66D_u64;
    for _ in 0..50_000 {
        let mut board = Vec::new();
        while board.len() < 5 {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let c = ((x >> 33) % 52) as u8;
            if !board.contains(&c) {
                board.push(c);
            }
        }
        check(&board, &mut bad);
        n += 1;
    }
    assert!(
        bad.is_empty(),
        "{n} boards; disagreements:\n{}",
        bad.join("\n")
    );
}
