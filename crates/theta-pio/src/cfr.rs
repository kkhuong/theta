//! `.cfr` save and load for the records the writer and the loader both spell out.
//!
//! The file is a `0x1000`-byte header and a preorder of 64-byte node records starting
//! at offset `0x1000`. Magic `0x48134ade`, major byte `3`, minor byte `0x0a`. Offset 8
//! is the file position after the body. Offset `0x18` is the build id. The 4 bytes at
//! offset `0x10` are djb2 (seed `0x1505`) of the narrow registration string. That
//! string is empty here, so the field is `0x1505`. Bytes `0x14` through `0x17` stay 0.
//!
//! A record is the node's bytes from `+0x20`, plus three presence qwords. Type `4` is
//! the root and is followed by `0x2970` bytes and a `0x3c` payload. The `0x2970` is
//! the two `set_range` planes, OOP then IP, 1326 little-endian floats each, including
//! zeros and combos the board blocks. The `0x3c` is the fresh bump at `node+8`. The
//! build stores 0 at offset 4, and the walk's later increment of that counter was not
//! reduced, so those bytes stay zero. A compressed full save (limit above 4, `r12d != 0`)
//! stores flag `0x200000000` when the live flags are 0. `no_rivers` and
//! `no_turns` store `0x200000010`. Chance (`2`) on the street limit stores
//! child count 1, forces the pay qword to 1, and stores flags `(bit 33) | 6`.
//! Chance below the limit keeps the real child count and stores flag bit 33.
//! Both are followed by the `0x60` from `0x140162680` and the raw block of its
//! `0x14b8` quanta. A fresh chance payload is the zero bump, so the running
//! minimum and maximum are 0 and every quantum is 0. The `u16` at `+0x58` is
//! `0x14b8 + 10`. Bytes `+0` and `+8` are the file positions after that block
//! and after the children. The bytes copied from `payload+0x52e4` and
//! `payload+0x5304` stay 0. `0x1402787d0` calls `0x140277db0` and returns.
//! That callee was not entered. This body does not multiply by `1/64800`.
//! `no_compress` (`r12d == 0`) does not set bit 33. A chance on or below the
//! limit is one `0x5338` of zeros: `+0x5328` is the offset after the blob and
//! `+0x5330` is the offset after the children. The decision fwrite of `node+0`
//! was not identified, so that node still writes the packed block.
//! A chance whose street byte is above the limit stores no `0x60` and,
//! when `no_compress` is set, no `0x5338`: the record's child count is 1
//! and only child 0 follows. `no_compress` does not set bit 33 there.
//! A decision with two or more actions is followed by the raw block of
//! `0x140163160`. The fwrite u32 is `sourceLength + 10`. The next 7 bytes are
//! magic `28 B5 2F FD`, descriptor `0x60`, and the u16 `sourceLength - 0x100`.
//! The next 3 bytes are the raw-block header `1 | (sourceLength << 3)`. The
//! rest is `sourceLength` bytes, `2 * (actions - 1) * width` of them, holding
//! `s` packed rows and calloc zeros after that. Width is `1326` minus the
//! dead-combo count. That count is 0 unless the board has five cards, so a
//! flop or turn row is 1326 hands and a combo that uses a board card is absent.
//! A river row is the 1081 combos that miss the board, in combo-index order.
//! The record flags stay the flag-0 layout. The `r12d == 0` byte count depends
//! on bits 15, 30, and 31. The hiros reader rebuilds front-row floats from the proved bits. That
//! is not the file loader. Each stored word holds the frequency floored to
//! 16/64800, so a load gives back the saved strategy within 2.5e-4 (0.25 comes back
//! as 16192/64800). Chip shorts at `+0x2e` and `+0x30` are the line builder's
//! invested-chip fields.

use crate::pio_mem::hand_width;
use theta_postflop::cards::{all_combos, combo_index, mask_of, Card, NUM_COMBOS};
use theta_postflop::solver::{average, Game};

use crate::game::{PioGame, FLAG_DEAD, FLAG_MARKED};
use theta_postflop::tree::Node;

const MAGIC: u32 = 0x4813_4ade;
const MAJOR: u8 = 3;
const MINOR: u8 = 0x0a;
const HEADER: usize = 0x1000;
const RECORD: usize = 0x40;
const ROOT_STRAT: usize = 0x2970;
const ROOT_PAY: usize = 0x3c;
const CHANCE_WRAP: usize = 0x60;
/// Raw chance payload. One rewritten `0x5338` from `node+8`.
const CHANCE_RAW: usize = 0x5338;
const CHANCE_CURSOR_AFTER: usize = 0x5328;
const CHANCE_CURSOR_END: usize = 0x5330;
/// Quantizer source. Two rows of 1326 little-endian u16 words.
const CHANCE_SOURCE: usize = 0x14b8;
const TERM_PAY: usize = 0x18;
const BUILD_ID: &[u8; 8] = b"0166ea58";
/// djb2 of an empty registration string. A registered Pio file hashes the email instead.
const REG_CHECKSUM: u32 = 0x1505;
const MAX_DEPTH: u32 = 0x100;

const LEGACY: [([u8; 8], i32, i32); 9] = [
    (*b"8920818a", 1, 40),
    (*b"6e5a067d", 1, 60),
    (*b"10936044", 1, 80),
    (*b"fe7954d5", 1, 81),
    (*b"8a80c7af", 1, 90),
    (*b"3b29fe29", 1, 91),
    (*b"bc0d1eab", 1, 110),
    (*b"617d07a0", 1, 250),
    (*b"1a91edb1", 2, 0),
];

/// `0` full, `1` fast, `2` auto. Fast refuses a save older than 2.1.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoadMode {
    Full = 0,
    Fast = 1,
    Auto = 2,
}

#[derive(Clone, Debug)]
pub struct SavedNode {
    kind: u8,
    board: Vec<Card>,
    invested: [u16; 2],
    /// Front-row floats rebuilt from the packed words: `(actions - 1) * width`.
    /// Empty when the record has no strategy blob.
    strategy: Vec<f32>,
    /// The root (type 4) only: the two `set_range` planes the tree was built with, OOP then IP,
    /// 1326 floats each. Empty on every other record.
    ranges: Vec<f32>,
    children: Vec<SavedNode>,
}

/// Read back by the tests only.
#[cfg(test)]
impl SavedNode {
    pub fn strategy(&self) -> &[f32] {
        &self.strategy
    }

    pub fn first_child(&self) -> Option<&SavedNode> {
        self.children.first()
    }
}

pub fn encode(
    game: &PioGame,
    ranges: [&[f32]; 2],
    limit: u8,
    compress: bool,
) -> Result<Vec<u8>, &'static str> {
    let mut body = Vec::new();
    write_root(&mut body, game, ranges, limit, compress)?;
    let end = (HEADER + body.len()) as u64;
    let mut file = vec![0u8; HEADER];
    file[0..4].copy_from_slice(&MAGIC.to_le_bytes());
    file[4] = MAJOR;
    file[5] = MINOR;
    file[8..16].copy_from_slice(&end.to_le_bytes());
    file[0x10..0x14].copy_from_slice(&REG_CHECKSUM.to_le_bytes());
    file[0x18..0x20].copy_from_slice(BUILD_ID);
    file.extend_from_slice(&body);
    Ok(file)
}

fn write_root(
    out: &mut Vec<u8>,
    game: &PioGame,
    ranges: [&[f32]; 2],
    limit: u8,
    compress: bool,
) -> Result<(), &'static str> {
    write_record(
        out,
        4,
        &game.cfg.board,
        1,
        0x52e,
        [0, 0],
        true,
        true,
        root_record_flags(limit, compress),
    );
    // `0x14013cb70` copies both planes into `*(node)`. `0x14006d808`
    // fwrite's those `0x2970` bytes. `node+8` is a fresh `0x3c`. The
    // build stores 0 at `+4` (`0x1400f4b8c`). The walk's increment of
    // that counter was not reduced, so the `0x3c` stays zero.
    write_range_plane(out, ranges[0])?;
    write_range_plane(out, ranges[1])?;
    out.extend(std::iter::repeat_n(0, ROOT_PAY));
    write_node(
        out,
        game,
        &mut Vec::new(),
        &game.root,
        &game.cfg.board,
        &game.t.hands,
        0,
        limit,
        compress,
    )
}

/// One `set_range` plane: 1326 little-endian floats in combo-index order.
fn write_range_plane(out: &mut Vec<u8>, weights: &[f32]) -> Result<(), &'static str> {
    if weights.len() != NUM_COMBOS {
        return Err("saving couldn't be completed");
    }
    for &w in weights {
        out.extend_from_slice(&w.to_le_bytes());
    }
    Ok(())
}

/// Type-4 record flags. `dump_tree` enters with `r9d == 1`, which keeps
/// `flags & 0x3fffffffff` (`0x14006cebf`). Hiros has no type-4 flag bits,
/// so that keep leaves 0. A limit above 4 stores
/// `(flags & 0xFFFFFE7E3EFF5FFF) | bit 33` (`0x14006d4d4`, `0x14006d4e8`).
/// A limit of 4 or 3 ORs bit 4 (`0x14006d1d6`), stores
/// `(flags & 0xFFFFFFFE3EFF5FFF) | bit 33` on the node (`0x14006d1f1`),
/// and the record ANDs the copied qword with `0xFFFFFE7FFFFFFFFF`
/// (`0x14006d276`). The copy is `vmovdqu (%r14)` at `0x14006d213` into
/// `rsp+0xc0` (`0x14006d22c`). The presence stores overwrite the first 24
/// bytes of that head and leave the flag qword at `rsp+0xd8`.
fn root_record_flags(limit: u8, compress: bool) -> u64 {
    const BIT4: u64 = 0x10;
    const BIT33: u64 = 0x2_0000_0000;
    const MASK_NODE: u64 = 0xffff_fffe_3eff_5fff;
    const MASK_FULL: u64 = 0xffff_fe7e_3eff_5fff;
    const MASK_LOW: u64 = 0xffff_fe7f_ffff_ffff;
    let live = 0u64;
    // `r12d == 0` and `0x14005d540` returning 0 skip the bit-33 OR.
    // Limit 4 or 3 still ORs bit 4 before that record (`0x14006d1d6`).
    if !compress {
        return if limit > 4 { live } else { BIT4 };
    }
    if limit > 4 {
        (live & MASK_FULL) | BIT33
    } else {
        let node = ((live | BIT4) & MASK_NODE) | BIT33;
        node & MASK_LOW
    }
}

/// `idx` is the child-index path of `node` (the key of its Pio flags, `PioGame::flags`).
#[allow(clippy::too_many_arguments)]
fn write_node(
    out: &mut Vec<u8>,
    pg: &PioGame,
    idx: &mut Vec<u32>,
    node: &Node,
    board: &[Card],
    hands: &[Vec<(Card, Card)>; 2],
    depth: u32,
    limit: u8,
    compress: bool,
) -> Result<(), &'static str> {
    if depth >= MAX_DEPTH {
        return Err("saving couldn't be completed");
    }
    match node {
        Node::Action(a) => {
            let n = a.children.len();
            if !(1..=16).contains(&n) {
                return Err("saving couldn't be completed");
            }
            let invested = both(a.invested)?;
            let cols = strategy_columns(&a.board);
            let width = u16::try_from(cols.len()).unwrap_or(u16::MAX);
            // Street above the limit (`jg` at `0x14006cc7e`) stores a
            // decision with both presence qwords clear and still walks
            // every child (`0x14006d060`). The strategy floats are absent.
            let above = (a.board.len() as u8) > limit;
            let has_strat = n > 1 && !above;
            write_record(
                out,
                a.player as u8,
                &a.board,
                n as u16,
                width,
                invested,
                has_strat,
                false,
                0,
            );
            // `r12d == 0` fwrite's `node+0` for the `0x140133e40` length.
            // Those floats were not identified, so both modes write the
            // packed block.
            if has_strat {
                write_strategy(out, a, hands, &cols);
            }
            for (i, child) in a.children.iter().enumerate() {
                idx.push(i as u32);
                write_node(
                    out,
                    pg,
                    idx,
                    child,
                    &a.board,
                    hands,
                    depth + 1,
                    limit,
                    compress,
                )?;
                idx.pop();
            }
            Ok(())
        }
        Node::Chance(c) => {
            let live = pg.flags(idx);
            let n = c.children().len();
            if n > 52usize.saturating_sub(c.board.len()) {
                return Err("saving couldn't be completed");
            }
            // Street above the limit. `r12d != 0` is `0x14006d9e8`: child
            // count 1, both presence qwords clear, bit 33. `r12d == 0`
            // falls into `0x14006cf08`: the same shape, flags only ANDed
            // by `0xFFFFFE7FFFFFFFFF`, no bit 33. Neither writes a blob.
            // `0x14006d7e8` writes child 0 with the original limit.
            let above = (c.board.len() as u8) > limit;
            if above {
                write_record(
                    out,
                    2,
                    &c.board,
                    1,
                    0x52e,
                    [0, 0],
                    false,
                    false,
                    if compress {
                        chance_above_flags(live)
                    } else {
                        chance_raw_flags(live)
                    },
                );
                if let Some(child) = c.children().first() {
                    idx.push(0);
                    write_node(
                        out,
                        pg,
                        idx,
                        child,
                        &c.board,
                        hands,
                        depth + 1,
                        limit,
                        compress,
                    )?;
                    idx.pop();
                }
                return Ok(());
            }
            // Equal street (`je` at `0x14006cef3`). `r12d != 0` sets bit 33
            // and joins `0x14006d622`: child count 1, pay qword 1, flags
            // `(node flags & 0xFFFFFE7FFFFFFFFF) | 6`. It fwrite's the
            // `0x60` and calls child 0 with the limit replaced by this
            // node's street. A lower street keeps the real count, stores
            // bit 33 only, and walks every child. The cursors at `+0` and
            // `+8` are absolute file offsets (the saver seeks to `0x1000`
            // first). `r12d == 0` on the limit uses that same record
            // without bit 33 and fwrite's one `0x5338`. Below the limit,
            // bit 2 clear, it keeps the real count and does not OR 6.
            let on_limit = (c.board.len() as u8) == limit;
            let stored_children = if on_limit { n.min(1) } else { n };
            let child_limit = if on_limit { c.board.len() as u8 } else { limit };
            if !compress {
                write_record(
                    out,
                    2,
                    &c.board,
                    stored_children as u16,
                    0x52e,
                    [0, 0],
                    false,
                    true,
                    if on_limit {
                        chance_raw_flags(live) | 6
                    } else {
                        chance_raw_flags(live)
                    },
                );
                let slot = out.len();
                out.extend(std::iter::repeat_n(0, CHANCE_RAW));
                let after_blob = (HEADER + slot + CHANCE_RAW) as u64;
                out[slot + CHANCE_CURSOR_AFTER..slot + CHANCE_CURSOR_AFTER + 8]
                    .copy_from_slice(&after_blob.to_le_bytes());
                for (i, child) in c.children().iter().take(stored_children).enumerate() {
                    idx.push(i as u32);
                    write_node(
                        out,
                        pg,
                        idx,
                        child,
                        &c.board,
                        hands,
                        depth + 1,
                        child_limit,
                        compress,
                    )?;
                    idx.pop();
                }
                let after_children = (HEADER + out.len()) as u64;
                out[slot + CHANCE_CURSOR_END..slot + CHANCE_CURSOR_END + 8]
                    .copy_from_slice(&after_children.to_le_bytes());
                return Ok(());
            }
            write_record(
                out,
                2,
                &c.board,
                stored_children as u16,
                0x52e,
                [0, 0],
                false,
                true,
                if on_limit {
                    chance_equal_flags(live)
                } else {
                    chance_below_flags(live)
                },
            );
            let slot = out.len();
            let mut wrap = [0u8; CHANCE_WRAP];
            let count = (CHANCE_SOURCE + 10) as u16;
            wrap[0x58..0x5a].copy_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&wrap);
            append_raw_frame_header(out, CHANCE_SOURCE);
            out.extend(std::iter::repeat_n(0, CHANCE_SOURCE));
            let after_payload = (HEADER + out.len()) as u64;
            for (i, child) in c.children().iter().take(stored_children).enumerate() {
                idx.push(i as u32);
                write_node(
                    out,
                    pg,
                    idx,
                    child,
                    &c.board,
                    hands,
                    depth + 1,
                    child_limit,
                    compress,
                )?;
                idx.pop();
            }
            let after_children = (HEADER + out.len()) as u64;
            out[slot..slot + 8].copy_from_slice(&after_payload.to_le_bytes());
            out[slot + 8..slot + 16].copy_from_slice(&after_children.to_le_bytes());
            Ok(())
        }
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => {
            let invested = both(*invested)?;
            let width = u16::try_from(hand_width(board).max(0) as u32).unwrap_or(u16::MAX);
            write_record(out, 3, board, 0, width, invested, false, false, 0);
            Ok(())
        }
    }
}

/// One strategy row. Five cards: combos that miss the board, in combo-index
/// order (1081). A shorter board: combo indexes `0..1326`.
fn strategy_columns(board: &[Card]) -> Vec<usize> {
    if board.len() == 5 {
        live_combos(board)
    } else {
        (0..NUM_COMBOS).collect()
    }
}

/// Combos that do not use a board card, in combo-index order. A 5-card board
/// leaves 1081 of these.
fn live_combos(board: &[Card]) -> Vec<usize> {
    let blocked = mask_of(board);
    all_combos()
        .into_iter()
        .enumerate()
        .filter(|(_, (a, b))| blocked & (1u64 << a | 1u64 << b) == 0)
        .map(|(i, _)| i)
        .collect()
}

/// Why `game` cannot be written: Pio's format holds average strategies, which the compact storage's 8-bit rows do not give. Asked
/// before a solve that is to be saved so, and before a solved tree is touched.
pub const NO_COMPACT: &str = "a .cfr file cannot hold a tree in the compact storage (storage compact or compact_avg): save it as .theta, or solve with storage f32 or 16bit";

/// The format counts a player's chips in 16 bits.
const TOO_MANY_CHIPS: &str = "a .cfr file holds at most 65,535 chips of a player, and as many in the pot: save it as .theta, or give the spot in big blinds";

/// [`NO_COMPACT`] for a game in that storage, [`TOO_MANY_CHIPS`] for one with more.
pub fn refusal(game: &theta_postflop::Game) -> Option<&'static str> {
    if game.cfg.eff_stack > 65535.0 || game.cfg.pot > 65535.0 {
        return Some(TOO_MANY_CHIPS);
    }
    game.is_compact().then_some(NO_COMPACT)
}

/// Decision payload. The float matrix is the one `0x14013b4f0` hands to
/// `0x140163160`: front rows are the average, and the last action is
/// `max(0, 1 - sum)` for a hand in the list and 1 for a combo written as
/// zeros. The file stores `s` u16 rows inside a buffer of `(n - 1) * width`
/// words. `s` is 1, 2, 3, or 4 for `n` of 2, 3..=4, 5..=8, and above 8.
/// Row `r` carries action `r` when the argmax is greater than `r`, otherwise
/// action `r + 1`. The argmax is the lowest index, and it moves only on a
/// strict greater. The low 15 bits are `floor(min(f, 0.5) * 64800 / 16) * 16`.
/// Bit 15 is argmax bit `(s - 1 - r)` for the first `s` rows; rows `s..n - 1`
/// carry the remaining actions the same way, without argmax bits. The step-add does not change the 0.25/0.75 word.
/// Around the words: u32 `sourceLength + 10`, frame `28 B5 2F FD 60` plus
/// u16 `sourceLength - 0x100`, raw header `1 | (sourceLength << 3)`.
fn write_strategy(
    out: &mut Vec<u8>,
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
    live: &[usize],
) {
    let n_act = a.actions.len();
    let owned = &hands[a.player];
    // (Decoded in the 16-bit storage, whose `strat_sum` is empty: writing it panicked until 2026-12-25.)
    let avg = average(&a.sums(), n_act, owned.len());
    let mut at = [None; NUM_COMBOS];
    for (h, &(c1, c2)) in owned.iter().enumerate() {
        at[combo_index(c1, c2)] = Some(h);
    }
    let width = live.len();
    let stored = n_act.saturating_sub(1);
    let s = packed_rows(n_act);
    let mut words = vec![0u16; stored * width];
    for (hand, &combo) in live.iter().enumerate() {
        let mut probs = vec![0.0f32; n_act];
        if let Some(h) = at[combo] {
            let mut sum = 0.0f32;
            for action in 0..stored {
                let v = avg[action * owned.len() + h];
                probs[action] = v;
                sum += v;
            }
            let rem = 1.0 - sum;
            probs[stored] = if rem > 0.0 { rem } else { 0.0 };
        } else if n_act > 0 {
            probs[stored] = 1.0;
        }
        let arg = strict_argmax(&probs);
        // Every action but the argmax, in order, one per row; the first `s` rows also carry
        // the argmax's bits. (Writing a constant 0x7ff0 for any positive frequency, as this did
        // before 2026-12-14, made a loaded file play every non-argmax action at about 0.505.)
        for row in 0..stored {
            let action = if arg > row { row } else { row + 1 };
            let bit = if row < s {
                ((arg >> ((s - 1) - row)) & 1) as u16
            } else {
                0
            };
            words[row * width + hand] = floor_quantum(probs[action]) | (bit << 15);
        }
    }
    write_raw_block(out, &words);
}

/// Rows the pack actually fills. The allocation is still `n - 1` rows.
fn packed_rows(n: usize) -> usize {
    match n {
        0 | 1 => 0,
        2 => 1,
        3 | 4 => 2,
        5..=8 => 3,
        _ => 4,
    }
}

/// Lowest index. A later action replaces it only when strictly greater.
fn strict_argmax(probs: &[f32]) -> usize {
    let mut best = 0;
    for (i, &p) in probs.iter().enumerate().skip(1) {
        if p > probs[best] {
            best = i;
        }
    }
    best
}

/// A frequency as stored: `floor(min(p, 0.5) * 64800 / 16) * 16` (at most 0x7e90; an action that is
/// not the argmax never has more than half).
fn floor_quantum(p: f32) -> u16 {
    if !p.is_finite() || p <= 0.0 {
        return 0;
    }
    (((p as f64).min(0.5) * 64800.0 / 16.0).floor() * 16.0) as u16
}

fn write_raw_block(out: &mut Vec<u8>, words: &[u16]) {
    let source = words.len() * 2;
    let follow = source + 10;
    out.extend_from_slice(&(follow as u32).to_le_bytes());
    append_raw_frame_header(out, source);
    for w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
}

/// 7-byte frame and 3-byte raw header in front of `source` payload bytes.
/// The chance fwrite is this frame plus the payload. A decision fwrite puts
/// a `u32` length in front of the same bytes.
fn append_raw_frame_header(out: &mut Vec<u8>, source: usize) {
    out.extend_from_slice(&[0x28, 0xB5, 0x2F, 0xFD, 0x60]);
    out.extend_from_slice(&((source as u16).wrapping_sub(0x100)).to_le_bytes());
    let header = 1u32 | ((source as u32) << 3);
    out.extend_from_slice(&header.to_le_bytes()[..3]);
}

fn strategy_span(kind: u8, nchildren: usize, width: usize) -> Result<usize, u8> {
    match kind {
        4 => Ok(ROOT_STRAT),
        0 | 1 => {
            let rows = nchildren.saturating_sub(1);
            let source = rows.saturating_mul(width).saturating_mul(2);
            Ok(source.saturating_add(14))
        }
        _ => Err(0x12),
    }
}

/// A chance node's live flag bits from its Pio flags (`PioGame::flags`).
fn chance_live(flags: u8) -> u64 {
    let mut live = 0u64;
    if flags & FLAG_DEAD != 0 {
        live |= 0x10000;
    }
    if flags & FLAG_MARKED != 0 {
        live |= 0x20000;
    }
    live
}

/// `r12d == 0`. The record ANDs `node+0x18` with `0xFFFFFE7FFFFFFFFF`
/// (`0x14006d6bb` on the limit, `0x14006cd0d` below it, the above-limit
/// fall-through at `0x14006cf08`). Bit 33 is not set. The equal-street
/// record then ORs 6. A hiros chance has no `node+0` pointer, so the
/// `setne` at `0x14006d695` stores a zero first presence.
fn chance_raw_flags(live: u8) -> u64 {
    const MASK: u64 = 0xffff_fe7f_ffff_ffff;
    chance_live(live) & MASK
}

/// Below the limit. `btsq $0x21` at `0x14006d5fa`, then the record AND at
/// `0x14006cd0d` with `0xFFFFFE7FFFFFFFFF`.
fn chance_below_flags(live: u8) -> u64 {
    const MASK: u64 = 0xffff_fe7f_ffff_ffff;
    (chance_live(live) | 0x2_0000_0000) & MASK
}

/// On the limit. The same bit 33, then `(flags & 0xFFFFFE7FFFFFFFFF) | 6`
/// at `0x14006d6bb` and `0x14006d6be`.
fn chance_equal_flags(live: u8) -> u64 {
    chance_below_flags(live) | 6
}

/// Flags of a chance node above the street limit. `0x14006ceb0` keeps
/// `node+0x18 & 0x3fffffffff`. `0x14006d9e8` ORs bit 33. The record stores
/// that qword after both masks at `0x14006cf8e` and `0x14006cfcd`.
fn chance_above_flags(live: u8) -> u64 {
    let live = chance_live(live);
    const KEEP: u64 = 0x3f_ffff_ffff;
    const MASK_A: u64 = 0xffff_fffe_3eff_5fff;
    const MASK_B: u64 = 0xffff_fe7f_ffff_ffff;
    ((live & KEEP) | 0x2_0000_0000) & MASK_A & MASK_B
}

// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
fn write_record(
    out: &mut Vec<u8>,
    kind: u8,
    board: &[Card],
    nchildren: u16,
    width: u16,
    invested: [u16; 2],
    has_strat: bool,
    has_pay: bool,
    flags: u64,
) {
    let mut rec = [0u8; RECORD];
    rec[0..8].copy_from_slice(&u64::from(has_strat).to_le_bytes());
    rec[8..16].copy_from_slice(&u64::from(has_pay).to_le_bytes());
    rec[16..24].copy_from_slice(&u64::from(nchildren > 0).to_le_bytes());
    rec[0x18..0x20].copy_from_slice(&flags.to_le_bytes());
    let n = board.len().min(5);
    rec[0x20..0x20 + n].copy_from_slice(&board[..n]);
    rec[0x25] = board.len() as u8;
    rec[0x26] = kind;
    rec[0x28..0x2a].copy_from_slice(&nchildren.to_le_bytes());
    rec[0x2a..0x2c].copy_from_slice(&width.to_le_bytes());
    rec[0x2e..0x30].copy_from_slice(&invested[0].to_le_bytes());
    rec[0x30..0x32].copy_from_slice(&invested[1].to_le_bytes());
    out.extend_from_slice(&rec);
}

fn both(invested: [f64; 2]) -> Result<[u16; 2], &'static str> {
    Ok([chip(invested[0])?, chip(invested[1])?])
}

fn chip(v: f64) -> Result<u16, &'static str> {
    if !v.is_finite() || v < 0.0 || v > u16::MAX as f64 {
        return Err("saving couldn't be completed");
    }
    Ok(v.round() as u16)
}

/// Loader status codes. `0xe` is not a Pio save, `0xf` is too old for fast,
/// `0xd` is a newer save, `0x11` is cut off, `0x12` is a body this reader does not take.
pub fn decode(bytes: &[u8], mode: LoadMode) -> Result<SavedNode, u8> {
    if bytes.len() < 8 {
        return Err(0x0e);
    }
    let mut magic = [0u8; 8];
    magic.copy_from_slice(&bytes[..8]);
    let Some(ver) = version(&magic) else {
        return Err(0x0e);
    };
    if mode == LoadMode::Fast && (ver.0 < 2 || (ver.0 == 2 && ver.1 < 1)) {
        return Err(0x0f);
    }
    if ver.0 > i32::from(MAJOR) || (ver.0 == i32::from(MAJOR) && ver.1 > i32::from(MINOR)) {
        return Err(0x0d);
    }
    if ver != (i32::from(MAJOR), i32::from(MINOR)) {
        return Err(0x12);
    }
    if bytes.len() < HEADER {
        return Err(0x11);
    }
    let mut rest = &bytes[HEADER..];
    let root = read_node(&mut rest, 0)?;
    if root.kind != 4 || root.children.len() != 1 {
        return Err(0x12);
    }
    Ok(root)
}

fn version(magic: &[u8; 8]) -> Option<(i32, i32)> {
    let head = u32::from_le_bytes([magic[0], magic[1], magic[2], magic[3]]);
    if head == MAGIC {
        return Some((i32::from(magic[4]), i32::from(magic[5])));
    }
    let mut found = None;
    for (known, major, minor) in LEGACY {
        if magic == &known {
            found = Some((major, minor));
        }
    }
    found
}

/// `0x60` plus the `u16` at `+0x58`. That count is the fwrite size at
/// `0x14006ce47`.
fn chance_payload_len(bytes: &[u8]) -> Result<usize, u8> {
    if bytes.len() < CHANCE_WRAP {
        return Err(0x11);
    }
    let count = u16::from_le_bytes([bytes[0x58], bytes[0x59]]) as usize;
    Ok(CHANCE_WRAP + count)
}

fn read_node(input: &mut &[u8], depth: u32) -> Result<SavedNode, u8> {
    if depth >= MAX_DEPTH {
        return Err(0x11);
    }
    if input.len() < RECORD {
        return Err(0x11);
    }
    let rec: [u8; RECORD] = input[..RECORD].try_into().unwrap();
    *input = &input[RECORD..];
    let kind = rec[0x26];
    let street = rec[0x25] as usize;
    let nchildren = u16::from_le_bytes([rec[0x28], rec[0x29]]) as usize;
    let has_strat = u64::from_le_bytes(rec[0..8].try_into().unwrap());
    let has_pay = u64::from_le_bytes(rec[8..16].try_into().unwrap());
    let width = u16::from_le_bytes([rec[0x2a], rec[0x2b]]) as usize;
    if street > 5 || nchildren > 52 || width > 0x52e {
        return Err(0x12);
    }
    let mut strategy = Vec::new();
    let mut ranges = Vec::new();
    if has_strat != 0 {
        let n = strategy_span(kind, nchildren, width)?;
        let bytes = take(input, n)?;
        if kind < 2 {
            strategy = decode_decision_rows(bytes, nchildren, width)?;
        } else if kind == 4 {
            ranges = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
        }
    }
    if has_pay != 0 {
        let flags = u64::from_le_bytes(rec[0x18..0x20].try_into().unwrap());
        let n = match kind {
            4 => ROOT_PAY,
            // Bit 33 selects the `0x60` payload. Clear is the one `0x5338`.
            // That blob's `+0x58` is 0, so the `0x60` length would desync.
            2 => {
                if flags & 0x2_0000_0000 == 0 {
                    CHANCE_RAW
                } else {
                    chance_payload_len(input)?
                }
            }
            3 => TERM_PAY,
            _ => return Err(0x12),
        };
        skip(input, n)?;
    }
    let mut children = Vec::with_capacity(nchildren);
    for _ in 0..nchildren {
        children.push(read_node(input, depth + 1)?);
    }
    let board = rec[0x20..0x20 + street.min(5)].to_vec();
    let invested = [
        u16::from_le_bytes([rec[0x2e], rec[0x2f]]),
        u16::from_le_bytes([rec[0x30], rec[0x31]]),
    ];
    Ok(SavedNode {
        kind,
        board,
        invested,
        strategy,
        ranges,
        children,
    })
}

/// Front rows from the packed words. Bit 15 of row `r` is argmax bit
/// `(s - 1 - r)`. `(word & 0x7fff) / 64800` is the mass of action `r` when
/// the argmax is greater than `r`, otherwise of action `r + 1`. The argmax,
/// when it is a front row, receives `max(0, 1 - sum)`. This is the hiros
/// round-trip of those bits, not a parent-read of the file loader.
fn decode_decision_rows(bytes: &[u8], nchildren: usize, width: usize) -> Result<Vec<f32>, u8> {
    let rows = nchildren.saturating_sub(1);
    let source = rows.saturating_mul(width).saturating_mul(2);
    if bytes.len() != source.saturating_add(14) || bytes.len() < 14 {
        return Err(0x12);
    }
    let declared = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
    if declared != source + 10 {
        return Err(0x12);
    }
    let body = &bytes[4..];
    if body[..4] != [0x28, 0xB5, 0x2F, 0xFD] || body[4] != 0x60 {
        return Err(0x12);
    }
    let content = u16::from_le_bytes([body[5], body[6]]);
    if content != (source as u16).wrapping_sub(0x100) {
        return Err(0x12);
    }
    let header = u32::from_le_bytes([body[7], body[8], body[9], 0]);
    if header != 1 | ((source as u32) << 3) {
        return Err(0x12);
    }
    let word_bytes = &body[10..10 + source];
    let s = packed_rows(nchildren).min(rows);
    let mut strategy = vec![0.0f32; rows * width];
    for hand in 0..width {
        let mut argmax = 0usize;
        let mut packed = Vec::with_capacity(s);
        for row in 0..s {
            let off = (row * width + hand) * 2;
            let word = u16::from_le_bytes([word_bytes[off], word_bytes[off + 1]]);
            let shift = (s - 1) - row;
            argmax |= usize::from((word >> 15) & 1) << shift;
            packed.push(word);
        }
        for row in s..rows {
            let off = (row * width + hand) * 2;
            packed.push(u16::from_le_bytes([word_bytes[off], word_bytes[off + 1]]));
        }
        let mut sum = 0.0f32;
        for (row, &word) in packed.iter().enumerate() {
            let p = f32::from(word & 0x7fff) / 64800.0;
            let action = if argmax > row { row } else { row + 1 };
            if action < rows {
                strategy[action * width + hand] = p;
            }
            sum += p;
        }
        if argmax < rows {
            let rem = 1.0 - sum;
            strategy[argmax * width + hand] = if rem > 0.0 { rem } else { 0.0 };
        }
    }
    Ok(strategy)
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], u8> {
    if input.len() < n {
        return Err(0x11);
    }
    let (head, tail) = input.split_at(n);
    *input = tail;
    Ok(head)
}

fn skip(input: &mut &[u8], n: usize) -> Result<(), u8> {
    if input.len() < n {
        return Err(0x11);
    }
    *input = &input[n..];
    Ok(())
}

pub fn same_tree(saved: &SavedNode, root: &Node) -> bool {
    let Some(child) = saved.children.first() else {
        return false;
    };
    same(child, root, &saved.board)
}

fn same(saved: &SavedNode, node: &Node, board: &[Card]) -> bool {
    match node {
        Node::Action(a) => {
            saved.kind == a.player as u8
                && saved.board == a.board
                && saved.invested == chips_of(a.invested)
                && saved.children.len() == a.children.len()
                && saved
                    .children
                    .iter()
                    .zip(&a.children)
                    .all(|(s, n)| same(s, n, &a.board))
        }
        Node::Chance(c) => {
            saved.kind == 2
                && saved.board == c.board
                && saved.children.len() == c.children().len()
                && saved
                    .children
                    .iter()
                    .zip(c.children().iter())
                    .all(|(s, n)| same(s, n, &c.board))
        }
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => {
            saved.kind == 3
                && saved.children.is_empty()
                && saved.board == board
                && saved.invested == chips_of(*invested)
        }
    }
}

/// How the error of a file whose tree is not the session's begins, in both of its forms ([`other_tree`], and theta-study's for what whole chips cannot show).
pub const OTHER_TREE: &str = "The file was solved on another tree than its settings give today";

/// What to say of a file [`same_tree`] refuses because the bets differ: the first line that does. None: another board, a partial save, a damaged file.
pub fn other_tree(saved: &SavedNode, root: &Node) -> Option<String> {
    let (theirs, ours) = differ(saved.children.first()?, root, "r:0")?;
    Some(format!("{OTHER_TREE}: the first line that differs is {theirs} in the file and {ours} today (a .cfr counts whole chips)"))
}

fn differ(saved: &SavedNode, node: &Node, line: &str) -> Option<(String, String)> {
    match node {
        Node::Action(a) => {
            let (p, o) = (a.player, 1 - a.player);
            if saved.kind != p as u8 || saved.board != a.board || saved.invested != chips_of(a.invested) {
                return None;
            }
            // As the paths name them: a bet by all the bettor has put in.
            let theirs = |n: &SavedNode| match n.invested[p] {
                x if x > saved.invested[0].max(saved.invested[1]) => format!("{line}:b{x}"),
                x if x == saved.invested[p] && x < saved.invested[o] => format!("{line}:f"),
                _ => format!("{line}:c"),
            };
            for i in 0..saved.children.len().max(a.children.len()) {
                let (s, n) = (saved.children.get(i), a.children.get(i));
                let ours = a.actions.get(i).zip(n).map(|(_, n)| format!("{line}:{}", theta_postflop::tree::child_id(a.invested, n)));
                let same = match (s, n) {
                    (Some(s), Some(n)) if s.kind < 2 || s.kind == 3 => match n {
                        Node::Action(b) => s.kind < 2 && s.invested == chips_of(b.invested),
                        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => s.kind == 3 && s.invested == chips_of(*invested),
                        Node::Chance(_) => false,
                    },
                    (Some(_), Some(n)) => matches!(n, Node::Chance(_)),
                    _ => false,
                };
                if !same {
                    let none = || format!("no more than {i} actions at {line}");
                    return Some((s.map_or_else(none, theirs), ours.unwrap_or_else(none)));
                }
                if let Some(d) = differ(s?, n?, ours.as_deref()?) {
                    return Some(d);
                }
            }
            None
        }
        Node::Chance(c) if saved.kind == 2 && saved.board == c.board && saved.children.len() == c.children().len() => saved.children.iter().zip(c.children().iter()).find_map(|(s, n)| {
            let card = s.board.last().map_or(String::new(), |&x| theta_postflop::cards::card_str(x));
            differ(s, n, &format!("{line}:{card}"))
        }),
        _ => None,
    }
}

fn chips_of(invested: [f64; 2]) -> [u16; 2] {
    [invested[0].round() as u16, invested[1].round() as u16]
}

pub fn load_error(code: u8) -> &'static str {
    match code {
        0x0d => "The save file comes from the future version.",
        0x0e => "The file is not a Pio save.",
        0x0f => "The save comes from an older version and doesn't support fast loads.",
        0x11 => "The save is damaged (cut off, or its data doesn't decompress).",
        _ => "The save doesn't read correctly (damaged, or a format variant this version doesn't know).",
    }
}

/// The ranges the saved tree was built with (OOP, IP; 1326 weights each), as the root stores them.
/// `None` when the root has no range planes or a weight is negative or not finite (`set_range` refuses those).
pub fn file_ranges(saved: &SavedNode) -> Option<[Vec<f32>; 2]> {
    if saved.ranges.len() != 2 * NUM_COMBOS
        || saved.ranges.iter().any(|w| !w.is_finite() || *w < 0.0)
    {
        return None;
    }
    let (oop, ip) = saved.ranges.split_at(NUM_COMBOS);
    Some([oop.to_vec(), ip.to_vec()])
}

pub fn file_board(saved: &SavedNode) -> &[Card] {
    &saved.board
}

/// Write a decision's saved rows back into `strat_sum`. The file holds the
/// packed words. The reader has already turned them into the first `n - 1`
/// rows. The last action is `max(0, 1 - sum)`. One-action nodes have no blob.
/// Root and chance blobs stay unread.
pub fn install_strategy(saved: &SavedNode, game: &mut Game) {
    let Some(child) = saved.children.first() else {
        return;
    };
    let hands = game.t.hands.clone();
    install_node(child, &mut game.root, &hands);
}

fn install_node(saved: &SavedNode, node: &mut Node, hands: &[Vec<(Card, Card)>; 2]) {
    match node {
        Node::Action(a) => {
            let a = &mut **a;
            if a.actions.len() >= 2 && !saved.strategy.is_empty() {
                apply_rows(a, &saved.strategy, &hands[a.player]);
            }
            for (s, c) in saved.children.iter().zip(a.children.iter_mut()) {
                install_node(s, c, hands);
            }
        }
        Node::Chance(c) => {
            for (s, ch) in saved.children.iter().zip(c.children_mut().iter_mut()) {
                install_node(s, ch, hands);
            }
        }
        _ => {}
    }
}

fn apply_rows(a: &mut theta_postflop::tree::ActionNode, strategy: &[f32], hands: &[(Card, Card)]) {
    let n_act = a.actions.len();
    let n = hands.len();
    if n_act < 2 || n == 0 {
        return;
    }
    let cols = strategy_columns(&a.board);
    let width = cols.len();
    if strategy.len() != (n_act - 1) * width {
        return;
    }
    let mut pos = [None; NUM_COMBOS];
    for (k, &combo) in cols.iter().enumerate() {
        pos[combo] = Some(k);
    }
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let Some(k) = pos[combo_index(c1, c2)] else {
            continue;
        };
        let mut sum = 0.0f32;
        for action in 0..n_act - 1 {
            let v = strategy[action * width + k];
            a.strat_sum[action * n + h] = v;
            sum += v;
        }
        let rem = 1.0 - sum;
        a.strat_sum[(n_act - 1) * n + h] = if rem > 0.0 { rem } else { 0.0 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::PioGame;
    use theta_postflop::cards::parse_board;
    use theta_postflop::range::Range;
    use theta_postflop::solver::Game;
    use theta_postflop::tree::{Node, TreeConfig};

    /// The format has 16 bits for a player's chips: more is refused before anything is written.
    #[test]
    fn more_chips_than_the_format_holds_are_refused() {
        let r = theta_postflop::range::Range::parse("AA").unwrap();
        let why = |pot: f64, eff_stack: f64| {
            let cfg = theta_postflop::tree::TreeConfig { board: theta_postflop::cards::parse_board("Kh 9h 5d 2d 3s").unwrap(), pot, eff_stack, ..Default::default() };
            refusal(&theta_postflop::Game::new(cfg, [&r, &r]).unwrap())
        };
        assert_eq!(why(100.0, 65_535.0), None);
        assert!([why(100.0, 65_536.0), why(70_000.0, 100.0)].iter().all(|w| w.is_some_and(|w| w.contains("65,535 chips"))));
    }

    #[test]
    fn save_writes_a_file_and_load_restores_the_average() {
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let cols = strategy_columns(&board);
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
        let mut game = PioGame::new(Game::new(cfg.clone(), [&oop, &ip]).unwrap());
        let want = {
            let Node::Action(root) = &mut game.root else {
                panic!("root");
            };
            let n = root.strat_sum.len() / root.actions.len();
            for h in 0..n {
                root.strat_sum[h] = 0.25;
                root.strat_sum[n + h] = 0.75;
            }
            root.strat_sum.clone()
        };
        let bytes = encode(&game, [&oop.0, &ip.0], 5, true).unwrap();
        let td = theta_runtime::tempdir::TempDir::new("cfr-round");
        let path = td.join("round.cfr");
        std::fs::write(&path, &bytes).unwrap();
        let read = std::fs::read(&path).unwrap();
        assert_eq!(&read[0..4], &0x4813_4adeu32.to_le_bytes());
        assert_eq!(read[4], 3);
        assert_eq!(read[5], 0x0a);
        assert_eq!(&read[0x18..0x20], b"0166ea58");
        assert_eq!(
            u32::from_le_bytes(read[0x10..0x14].try_into().unwrap()),
            0x1505
        );
        assert_eq!(
            u64::from_le_bytes(read[8..16].try_into().unwrap()),
            read.len() as u64
        );
        let saved = decode(&read, LoadMode::Full).unwrap();
        let mut loaded = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
        install_strategy(&saved, &mut loaded);
        let Node::Action(back) = &loaded.root else {
            panic!("root");
        };
        assert_eq!(back.strat_sum.len(), want.len());
        // 0.25 is stored floored to 16/64800 (word 0xBF40: argmax bit and 16192).
        let action0 = 16192.0f32 / 64800.0;
        let action1 = 1.0 - action0;
        let n = back.strat_sum.len() / back.actions.len();
        for h in 0..n {
            let got0 = back.strat_sum[h];
            let got1 = back.strat_sum[n + h];
            assert!((got0 - action0).abs() < 1e-6, "{got0} {action0}");
            assert!((got1 - action1).abs() < 1e-6, "{got1} {action1}");
        }
        let kd = theta_postflop::cards::parse_card("Kd").unwrap();
        let kh = theta_postflop::cards::parse_card("Kh").unwrap();
        let at = cols.iter().position(|&c| c == combo_index(kd, kh)).unwrap();
        let payload = HEADER + RECORD + ROOT_STRAT + ROOT_PAY + RECORD;
        let head = &read[payload..payload + 14];
        assert_eq!(&head[0..4], &2172u32.to_le_bytes());
        assert_eq!(&head[4..11], &[0x28, 0xB5, 0x2F, 0xFD, 0x60, 0x72, 0x07]);
        assert_eq!(&head[11..14], &[0x91, 0x43, 0x00]);
        let word_at = payload + 14 + at * 2;
        let word = u16::from_le_bytes(read[word_at..word_at + 2].try_into().unwrap());
        assert_eq!(word, 0xBF40);
        let absent = u16::from_le_bytes(read[payload + 14..payload + 16].try_into().unwrap());
        assert_eq!(absent, 0x8000);
    }

    /// `no_rivers` is limit 4. A river decision's presence qwords are clear,
    /// so the file has no strategy floats there. The children are still
    /// in the file. A flop decision below the limit keeps its row.
    #[test]
    fn no_rivers_omits_the_river_decision_rows() {
        let board = parse_board("Kc Qd 7h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![50.0];
        cfg.sizes[0][1].bet = vec![50.0];
        cfg.sizes[0][2].bet = vec![50.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KK").unwrap();
        let mut game = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
        {
            let Node::Action(root) = &mut game.root else {
                panic!("root");
            };
            root.strat_sum.fill(0.25);
        }
        let full = encode(&game, [&oop.0, &ip.0], 5, true).unwrap();
        let cut = encode(&game, [&oop.0, &ip.0], 4, true).unwrap();
        assert!(cut.len() < full.len());
        let saved = decode(&cut, LoadMode::Full).unwrap();
        let flop = saved.first_child().unwrap();
        assert_eq!(flop.board.len(), 3);
        assert!(!flop.strategy.is_empty());
        let mut rivers = 0;
        fn walk(n: &SavedNode, rivers: &mut i32) {
            if n.kind <= 1 && n.board.len() == 5 {
                assert!(n.strategy.is_empty());
                assert!(!n.children.is_empty());
                *rivers += 1;
            }
            if n.kind == 2 && n.board.len() == 3 {
                assert!(n.children.len() > 1);
            }
            if n.kind == 2 && n.board.len() == 4 {
                assert_eq!(n.children.len(), 1);
            }
            for c in &n.children {
                walk(c, rivers);
            }
        }
        walk(&saved, &mut rivers);
        assert!(rivers > 0, "no river decision");
    }

    /// `no_turns` is limit 3. A river chance (street 4) is above that limit:
    /// the record's child count is 1, the pay qword is clear, bit 33 is set
    /// in the flag qword, and only the first river runout follows.
    #[test]
    fn no_turns_keeps_one_river_runout() {
        let board = parse_board("Kc Qd 7h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 400.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![50.0];
        cfg.sizes[0][1].bet = vec![50.0];
        cfg.sizes[0][2].bet = vec![50.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KK").unwrap();
        let game = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
        let full = encode(&game, [&oop.0, &ip.0], 5, true).unwrap();
        let cut = encode(&game, [&oop.0, &ip.0], 3, true).unwrap();
        assert!(cut.len() < full.len());
        let saved = decode(&cut, LoadMode::Full).unwrap();
        let mut river_chances = 0;
        let mut turn_chances = 0;
        fn walk(n: &SavedNode, river_chances: &mut i32, turn_chances: &mut i32) {
            if n.kind == 2 && n.board.len() == 4 {
                assert_eq!(n.children.len(), 1);
                assert_eq!(n.children[0].board.len(), 5);
                assert!(n.children[0].board.starts_with(&n.board));
                *river_chances += 1;
            }
            if n.kind == 2 && n.board.len() == 3 {
                // Street byte equals the limit, so the record keeps child 0.
                assert_eq!(n.children.len(), 1);
                assert_eq!(n.children[0].board.len(), 4);
                *turn_chances += 1;
            }
            for c in &n.children {
                walk(c, river_chances, turn_chances);
            }
        }
        walk(&saved, &mut river_chances, &mut turn_chances);
        assert!(river_chances > 0, "no river chance");
        assert!(turn_chances > 0, "no turn chance");

        let mut rest = &cut[HEADER..];
        let mut at = HEADER;
        let mut saw_flag = false;
        let mut saw_turn = false;
        fn scan(
            input: &mut &[u8],
            at: &mut usize,
            saw_flag: &mut bool,
            saw_turn: &mut bool,
        ) -> Result<(), u8> {
            if input.len() < RECORD {
                return Err(0x11);
            }
            let rec: [u8; RECORD] = input[..RECORD].try_into().unwrap();
            *input = &input[RECORD..];
            *at += RECORD;
            let kind = rec[0x26];
            let street = rec[0x25] as usize;
            let nchildren = u16::from_le_bytes([rec[0x28], rec[0x29]]) as usize;
            let has_strat = u64::from_le_bytes(rec[0..8].try_into().unwrap());
            let has_pay = u64::from_le_bytes(rec[8..16].try_into().unwrap());
            let width = u16::from_le_bytes([rec[0x2a], rec[0x2b]]) as usize;
            if kind == 2 && street == 4 {
                assert_eq!(nchildren, 1);
                assert_eq!(has_strat, 0);
                assert_eq!(has_pay, 0);
                let flags = u64::from_le_bytes(rec[0x18..0x20].try_into().unwrap());
                assert_eq!(flags, 0x2_0000_0000);
                *saw_flag = true;
            }
            let mut after_children = None;
            if kind == 2 && street == 3 {
                assert_eq!(nchildren, 1);
                assert_eq!(has_strat, 0);
                assert_eq!(has_pay, 1);
                let flags = u64::from_le_bytes(rec[0x18..0x20].try_into().unwrap());
                assert_eq!(flags, 0x2_0000_0006);
                assert!(input.len() >= CHANCE_WRAP + 10);
                let count = u16::from_le_bytes([input[0x58], input[0x59]]);
                assert_eq!(count, (CHANCE_SOURCE + 10) as u16);
                let stored0 = u64::from_le_bytes(input[0..8].try_into().unwrap());
                assert_eq!(stored0, (*at + CHANCE_WRAP + count as usize) as u64);
                after_children = Some(u64::from_le_bytes(input[8..16].try_into().unwrap()));
                assert_eq!(
                    &input[CHANCE_WRAP..CHANCE_WRAP + 5],
                    &[0x28, 0xB5, 0x2F, 0xFD, 0x60]
                );
                assert_eq!(
                    &input[CHANCE_WRAP + 5..CHANCE_WRAP + 7],
                    &(CHANCE_SOURCE as u16).wrapping_sub(0x100).to_le_bytes()
                );
                assert_eq!(
                    &input[CHANCE_WRAP + 7..CHANCE_WRAP + 10],
                    &[0xc1, 0xa5, 0x00]
                );
                *saw_turn = true;
            }
            if has_strat != 0 {
                let n = strategy_span(kind, nchildren, width)?;
                if input.len() < n {
                    return Err(0x11);
                }
                *input = &input[n..];
                *at += n;
            }
            if has_pay != 0 {
                let n = match kind {
                    4 => ROOT_PAY,
                    2 => chance_payload_len(input)?,
                    3 => TERM_PAY,
                    _ => return Err(0x12),
                };
                if input.len() < n {
                    return Err(0x11);
                }
                *input = &input[n..];
                *at += n;
            }
            for _ in 0..nchildren {
                scan(input, at, saw_flag, saw_turn)?;
            }
            if let Some(end) = after_children {
                assert_eq!(end, *at as u64);
            }
            Ok(())
        }
        scan(&mut rest, &mut at, &mut saw_flag, &mut saw_turn).unwrap();
        assert!(saw_flag);
        assert!(saw_turn);
        assert!(rest.is_empty());
    }

    /// The root `0x2970` is the two `set_range` planes, including a combo
    /// the board blocks. The following `0x3c` stays zero. A full save stores
    /// bit 33. `no_rivers` on a flop also stores bit 4.
    #[test]
    fn root_dump_stores_the_range_rows() {
        let board = parse_board("Kc Qd 7h").unwrap();
        let cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let game = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
        let full = encode(&game, [&oop.0, &ip.0], 5, true).unwrap();
        let planes = HEADER + RECORD;
        assert_eq!(plane(&full, planes), oop.0.as_slice());
        assert_eq!(plane(&full, planes + 0x14b8), ip.0.as_slice());
        let kc = theta_postflop::cards::parse_card("Kc").unwrap();
        let kd = theta_postflop::cards::parse_card("Kd").unwrap();
        assert_eq!(oop.0[combo_index(kc, kd)], 1.0);
        assert!(full[planes + ROOT_STRAT..planes + ROOT_STRAT + ROOT_PAY]
            .iter()
            .all(|&b| b == 0));
        let flags = u64::from_le_bytes(full[HEADER + 0x18..HEADER + 0x20].try_into().unwrap());
        assert_eq!(flags, 0x2_0000_0000);
        assert_eq!(
            u64::from_le_bytes(full[HEADER..HEADER + 8].try_into().unwrap()),
            1
        );
        assert_eq!(
            u64::from_le_bytes(full[HEADER + 8..HEADER + 16].try_into().unwrap()),
            1
        );

        let cut = encode(&game, [&oop.0, &ip.0], 4, true).unwrap();
        let cut_flags = u64::from_le_bytes(cut[HEADER + 0x18..HEADER + 0x20].try_into().unwrap());
        assert_eq!(cut_flags, 0x2_0000_0010);
        assert_eq!(plane(&cut, planes), oop.0.as_slice());
        assert!(cut[planes + ROOT_STRAT..planes + ROOT_STRAT + ROOT_PAY]
            .iter()
            .all(|&b| b == 0));

        let turns = encode(&game, [&oop.0, &ip.0], 3, true).unwrap();
        let turn_flags =
            u64::from_le_bytes(turns[HEADER + 0x18..HEADER + 0x20].try_into().unwrap());
        assert_eq!(turn_flags, 0x2_0000_0010);
    }

    /// `no_compress` is `r12d == 0`. Limit above 4 stores root flags 0.
    /// Limit 4 or 3 stores bit 4 and does not set bit 33.
    #[test]
    fn no_compress_root_flags_omit_bit_33() {
        let board = parse_board("Kc Qd 7h").unwrap();
        let cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        let oop = Range::parse("KK").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let game = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
        let full = encode(&game, [&oop.0, &ip.0], 5, false).unwrap();
        let flags = u64::from_le_bytes(full[HEADER + 0x18..HEADER + 0x20].try_into().unwrap());
        assert_eq!(flags, 0);
        let cut = encode(&game, [&oop.0, &ip.0], 4, false).unwrap();
        let cut_flags = u64::from_le_bytes(cut[HEADER + 0x18..HEADER + 0x20].try_into().unwrap());
        assert_eq!(cut_flags, 0x10);
        let turns = encode(&game, [&oop.0, &ip.0], 3, false).unwrap();
        let turn_flags =
            u64::from_le_bytes(turns[HEADER + 0x18..HEADER + 0x20].try_into().unwrap());
        assert_eq!(turn_flags, 0x10);
        assert_eq!(plane(&full, HEADER + RECORD), oop.0.as_slice());
        assert!(
            full[HEADER + RECORD + ROOT_STRAT..HEADER + RECORD + ROOT_STRAT + ROOT_PAY]
                .iter()
                .all(|&b| b == 0)
        );
    }

    /// A chance on or below the limit with `r12d == 0` is one `0x5338`.
    /// `+0x5328` is the offset after the blob. `+0x5330` is the offset
    /// after the children. Equal street forces child count 1 and flags 6.
    /// A street above the limit writes child 0 and no blob.
    #[test]
    fn no_compress_chance_writes_one_raw_blob() {
        let board = parse_board("Kc Qd 7h").unwrap();
        let mut cfg = TreeConfig {
            board,
            pot: 100.0,
            eff_stack: 100.0,
            ..Default::default()
        };
        cfg.sizes[0][0].bet = vec![50.0];
        cfg.sizes[0][1].bet = vec![50.0];
        cfg.sizes[0][2].bet = vec![50.0];
        let oop = Range::parse("AA").unwrap();
        let ip = Range::parse("KK").unwrap();
        let game = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
        let full = encode(&game, [&oop.0, &ip.0], 5, false).unwrap();
        let saved = decode(&full, LoadMode::Full).unwrap();
        assert!(same_tree(&saved, &game.root));
        let mut rest = &full[HEADER..];
        let mut at = HEADER;
        let mut saw_turn = false;
        let mut saw_river = false;
        scan_raw(&mut rest, &mut at, 5, &mut saw_turn, &mut saw_river).unwrap();
        assert!(rest.is_empty());
        assert!(saw_turn, "no turn chance");
        assert!(saw_river, "no river chance");

        let rivers = encode(&game, [&oop.0, &ip.0], 4, false).unwrap();
        let mut rest = &rivers[HEADER..];
        let mut at = HEADER;
        let mut saw_turn = false;
        let mut saw_river = false;
        scan_raw(&mut rest, &mut at, 4, &mut saw_turn, &mut saw_river).unwrap();
        assert!(rest.is_empty());
        assert!(saw_turn);
        assert!(saw_river);

        let turns = encode(&game, [&oop.0, &ip.0], 3, false).unwrap();
        let mut rest = &turns[HEADER..];
        let mut at = HEADER;
        let mut saw_turn = false;
        let mut saw_river = false;
        scan_raw(&mut rest, &mut at, 3, &mut saw_turn, &mut saw_river).unwrap();
        assert!(rest.is_empty());
        assert!(saw_turn);
        assert!(saw_river);
    }

    fn scan_raw(
        input: &mut &[u8],
        at: &mut usize,
        limit: u8,
        saw_turn: &mut bool,
        saw_river: &mut bool,
    ) -> Result<(), u8> {
        if input.len() < RECORD {
            return Err(0x11);
        }
        let rec: [u8; RECORD] = input[..RECORD].try_into().unwrap();
        *input = &input[RECORD..];
        *at += RECORD;
        let kind = rec[0x26];
        let street = rec[0x25] as usize;
        let nchildren = u16::from_le_bytes([rec[0x28], rec[0x29]]) as usize;
        let has_strat = u64::from_le_bytes(rec[0..8].try_into().unwrap());
        let has_pay = u64::from_le_bytes(rec[8..16].try_into().unwrap());
        let width = u16::from_le_bytes([rec[0x2a], rec[0x2b]]) as usize;
        let flags = u64::from_le_bytes(rec[0x18..0x20].try_into().unwrap());
        if kind == 2 {
            assert_eq!(has_strat, 0);
            assert_eq!(flags & 0x2_0000_0000, 0);
            let on_limit = street == limit as usize;
            let above = street > limit as usize;
            if above {
                assert_eq!(nchildren, 1);
                assert_eq!(has_pay, 0);
                assert_eq!(flags, 0);
            } else if on_limit {
                assert_eq!(nchildren, 1);
                assert_eq!(has_pay, 1);
                assert_eq!(flags, 6);
            } else {
                assert!(nchildren > 1);
                assert_eq!(has_pay, 1);
                assert_eq!(flags, 0);
            }
            if street == 3 {
                *saw_turn = true;
            }
            if street == 4 {
                *saw_river = true;
            }
        }
        if has_strat != 0 {
            let n = strategy_span(kind, nchildren, width)?;
            if input.len() < n {
                return Err(0x11);
            }
            *input = &input[n..];
            *at += n;
        }
        let mut blob_end = None;
        if has_pay != 0 {
            let n = match kind {
                4 => ROOT_PAY,
                2 => {
                    assert!(input.len() >= CHANCE_RAW);
                    for (i, &b) in input[..CHANCE_RAW].iter().enumerate() {
                        if !(CHANCE_CURSOR_AFTER..CHANCE_RAW).contains(&i) {
                            assert_eq!(b, 0, "raw chance byte {i}");
                        }
                    }
                    let after = u64::from_le_bytes(
                        input[CHANCE_CURSOR_AFTER..CHANCE_CURSOR_AFTER + 8]
                            .try_into()
                            .unwrap(),
                    );
                    let end = u64::from_le_bytes(
                        input[CHANCE_CURSOR_END..CHANCE_CURSOR_END + 8]
                            .try_into()
                            .unwrap(),
                    );
                    assert_eq!(after, (*at + CHANCE_RAW) as u64);
                    blob_end = Some(end);
                    CHANCE_RAW
                }
                3 => TERM_PAY,
                _ => return Err(0x12),
            };
            if input.len() < n {
                return Err(0x11);
            }
            *input = &input[n..];
            *at += n;
        }
        for _ in 0..nchildren {
            scan_raw(input, at, limit, saw_turn, saw_river)?;
        }
        if let Some(end) = blob_end {
            assert_eq!(end, *at as u64);
        }
        Ok(())
    }

    fn plane(bytes: &[u8], at: usize) -> Vec<f32> {
        (0..NUM_COMBOS)
            .map(|i| {
                let off = at + i * 4;
                f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap())
            })
            .collect()
    }

    /// A solved turn written with `encode` and read back with `decode` + `install_strategy`
    /// plays the solved strategy (within the 16/64800 quantum) and has its game value.
    #[test]
    fn a_saved_solve_loads_as_solved() {
        for iso in [false, true] {
            let board = parse_board("Qh Jd 7h 2c").unwrap();
            let mut cfg = TreeConfig {
                board,
                pot: 100.0,
                eff_stack: 200.0,
                cap: 2,
                ..Default::default()
            };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![33.0, 75.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let oop = Range::parse("AA,KK,QQ,JJ,TT,AK,AQ,AJ,KQ,QJ,JT,T9s,98s,A5s").unwrap();
            let ip = Range::parse("QQ-22,AK,AQ,AJ,KQ,KJ,QJ,JT,T9s,87s").unwrap();
            let opts = theta_postflop::solver::BuildOptions {
                isomorphic: iso,
                ..Default::default()
            };
            let mut game =
                PioGame::new(Game::with_options(cfg.clone(), [&oop, &ip], opts).unwrap());
            for _ in 0..80 {
                game.iterate();
            }
            if game.is_isomorphic() {
                game.expand_isomorphic();
            }
            let bytes = encode(&game, [&oop.0, &ip.0], 5, true).unwrap();
            let saved = decode(&bytes, LoadMode::Full).unwrap();
            let mut loaded = PioGame::new(Game::new(cfg, [&oop, &ip]).unwrap());
            assert!(same_tree(&saved, &loaded.root));
            install_strategy(&saved, &mut loaded);
            fn compare(a: &Node, b: &Node, worst: &mut f32) {
                match (a, b) {
                    (Node::Action(x), Node::Action(y)) => {
                        let n = x.actions.len();
                        if n >= 2 {
                            let h = x.strat_sum.len() / n;
                            let (p, q) = (average(&x.strat_sum, n, h), average(&y.strat_sum, n, h));
                            for (u, v) in p.iter().zip(&q) {
                                *worst = worst.max((u - v).abs());
                            }
                        }
                        for (c, d) in x.children.iter().zip(&y.children) {
                            compare(c, d, worst);
                        }
                    }
                    (Node::Chance(x), Node::Chance(y)) => {
                        for (c, d) in x.children().iter().zip(y.children().iter()) {
                            compare(c, d, worst);
                        }
                    }
                    _ => {}
                }
            }
            let mut worst = 0.0f32;
            compare(&game.root, &loaded.root, &mut worst);
            // Each stored action is floored to 16/64800; the argmax takes what is left.
            assert!(
                worst < 8.0 * 16.0 / 64800.0,
                "iso {iso}: strategies differ by {worst}"
            );
            let (a, b) = (game.ev(), loaded.ev());
            assert!(
                (a[0] - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05,
                "iso {iso}: {a:?} vs {b:?}"
            );
        }
    }
}
