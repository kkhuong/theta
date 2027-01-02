//! Arrays in records: little-endian f32 / u16 in base64 (no text round trips), and the frozen combo order.
//!
//! Combo order ("theta-cards-v1"): cards are numbered rank * 4 + suit (2c = 0, 2d, 2h, 2s, 3c, ..., As = 51); combo
//! (hi, lo) with hi > lo has index hi * (hi - 1) / 2 + lo (0..1326). A spot's arrays list only the combos the board
//! does not block, in that index order (1,176 on a flop). datagen/combo_order.txt lists the 1,326 names.

use theta_runtime::err;
use theta_runtime::error::Error;

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn b64_decode(s: &str) -> Result<Vec<u8>, Error> {
    let val = |c: u8| -> Result<u32, Error> { B64.iter().position(|&x| x == c).map(|i| i as u32).ok_or_else(|| err!("base64: byte {c}")) };
    let b = s.as_bytes();
    if !b.len().is_multiple_of(4) {
        return Err(err!("base64: length not a multiple of 4"));
    }
    let mut out = Vec::with_capacity(b.len() / 4 * 3);
    for q in b.chunks(4) {
        let pad = q.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || q[..4 - pad].contains(&b'=') {
            return Err(err!("base64: bad padding"));
        }
        let mut n = 0u32;
        for &c in &q[..4 - pad] {
            n = n << 6 | val(c)?;
        }
        n <<= 6 * pad as u32;
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

pub fn f32s(v: &[f32]) -> String {
    b64_encode(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
}

pub fn f32s_of(v: &[f64]) -> String {
    f32s(&v.iter().map(|&x| x as f32).collect::<Vec<f32>>())
}

pub fn to_f32s(s: &str) -> Result<Vec<f32>, Error> {
    let b = b64_decode(s)?;
    if !b.len().is_multiple_of(4) {
        return Err(err!("f32 array: length not a multiple of 4"));
    }
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

pub fn u16s(v: &[u16]) -> String {
    b64_encode(&v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>())
}

pub fn to_u16s(s: &str) -> Result<Vec<u16>, Error> {
    let b = b64_decode(s)?;
    if b.len() % 2 != 0 {
        return Err(err!("u16 array: odd length"));
    }
    Ok(b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect())
}

/// A card's number (rank * 4 + suit) from its name ("As").
pub fn card_number(name: &str) -> Option<u8> {
    (0..52u8).find(|&c| theta_postflop::cards::card_name(c) == name)
}

/// The cards of a board text ("AsKd7c").
pub fn board_cards(board: &str) -> Result<Vec<u8>, Error> {
    if !board.len().is_multiple_of(2) || !board.is_ascii() {
        return Err(err!("board {board:?}"));
    }
    let cards: Vec<u8> = (0..board.len()).step_by(2).map(|i| card_number(&board[i..i + 2]).ok_or_else(|| err!("board {board:?}"))).collect::<Result<_, _>>()?;
    let mut seen = 0u64;
    for &c in &cards {
        if seen >> c & 1 == 1 {
            return Err(err!("board {board:?}: a card twice"));
        }
        seen |= 1 << c;
    }
    Ok(cards)
}

/// The combo indexes the board does not block, ascending: the order of every per-combo array of a spot.
pub fn unblocked_combos(board: &[u8]) -> Vec<usize> {
    let t = theta_preflop::hands::combos();
    (0..1326).filter(|&i| !board.contains(&t.high[i]) && !board.contains(&t.low[i])).collect()
}

/// The name of combo `i` ("AsKd": the higher card first).
pub fn combo_name(i: usize) -> String {
    let t = theta_preflop::hands::combos();
    format!("{}{}", theta_postflop::cards::card_name(t.high[i]), theta_postflop::cards::card_name(t.low[i]))
}

/// The published combo order file (datagen/combo_order.txt).
pub fn combo_order_text() -> String {
    let mut s = String::from("# theta-cards-v1 combo order: index name (cards rank * 4 + suit, 2c = 0 ... As = 51; index hi * (hi - 1) / 2 + lo)\n");
    for i in 0..1326 {
        s += &format!("{i} {}\n", combo_name(i));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_and_matches_known_values() {
        assert_eq!(b64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(b64_encode(b"foo"), "Zm9v");
        assert_eq!(b64_encode(b"fo"), "Zm8=");
        assert_eq!(b64_encode(b"f"), "Zg==");
        assert_eq!(b64_encode(b""), "");
        for n in 0..20u8 {
            let v: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37)).collect();
            assert_eq!(b64_decode(&b64_encode(&v)).unwrap(), v);
        }
        assert!(b64_decode("Zm9=v").is_err() && b64_decode("Z=9v").is_err() && b64_decode("Zm*v").is_err());
        let x = [1.5f32, -0.0, f32::MAX, 1e-30];
        assert_eq!(to_f32s(&f32s(&x)).unwrap(), x);
        assert_eq!(to_u16s(&u16s(&[0, 1, 65535])).unwrap(), vec![0, 1, 65535]);
    }

    #[test]
    fn a_flop_leaves_1176_combos_in_index_order() {
        let b = board_cards("AsKd7c").unwrap();
        let u = unblocked_combos(&b);
        assert_eq!(u.len(), 1176);
        assert!(u.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(combo_name(0), "2d2c");
        assert_eq!(combo_name(1325), "AsAh");
        assert!(board_cards("AsAs7c").is_err() && board_cards("Xx").is_err());
    }
}
