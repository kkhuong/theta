//! Whether hands can be dealt to every player at once: one hand from each range, no card twice, none on the board.
//! Decided by the cards themselves (a search), never by a sum of weights, whose rounding can leave a little where
//! nothing can come and whose approximations (bunching's marginal model) do not see two players needing one card.

use std::collections::HashSet;

/// Players a search takes: four in the pot and `bunching::Bunching::MAX_FOLDED` who folded, with room.
const MAX_PLAYERS: usize = 16;

/// Steps before a search gives up: far above what ranges written as hand classes need (tens). Its answer is then "yes":
/// a spot is only refused when it is proven to have no deal.
const MAX_STEPS: u32 = 100_000;

const RANK: u64 = 15;

/// Whether one hand (a two-card mask) can be taken from every list, all apart and off `dead`.
pub fn possible(players: &[&[u64]], dead: u64) -> bool {
    debug_assert!(players.len() <= MAX_PLAYERS);
    let lists: Vec<(usize, Vec<u64>)> = players
        .iter()
        .map(|l| l.iter().copied().filter(|h| h & dead == 0).collect())
        .enumerate()
        .collect();
    search(&lists, dead, &mut Tried::default())
}

/// What a search has gone through.
#[derive(Default)]
struct Tried {
    steps: u32,
    /// The players still without a hand (bits) and the cards taken: known to have no deal.
    failed: HashSet<(u16, u64)>,
}

/// The player with the fewest hands left takes one, the others keep what it leaves them, and so on.
fn search(lists: &[(usize, Vec<u64>)], dead: u64, tried: &mut Tried) -> bool {
    if lists.is_empty() {
        return true;
    }
    if lists.iter().any(|(_, l)| l.is_empty()) || short_of_cards(lists, dead) {
        return false;
    }
    let first = (0..lists.len())
        .min_by_key(|&i| lists[i].1.len())
        .unwrap_or(0);
    lists[first].1.iter().any(|&h| {
        tried.steps += 1;
        if tried.steps > MAX_STEPS {
            return true;
        }
        let rest: Vec<(usize, Vec<u64>)> = lists
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != first)
            .map(|(_, (p, l))| (*p, l.iter().copied().filter(|x| x & h == 0).collect()))
            .collect();
        // The same cards taken by the same players in another order leave the same question.
        let key = (rest.iter().fold(0, |m, (p, _)| m | 1u16 << p), dead | h);
        if tried.failed.contains(&key) {
            return false;
        }
        let ok = search(&rest, dead | h, tried);
        if !ok {
            tried.failed.insert(key);
        }
        ok
    })
}

/// Whether the players need more cards than are left, in all (nine players who only play tens and better) or of a rank
/// (three players who all hold an ace, two aces left): seen at once, where the search would try every kicker.
fn short_of_cards(lists: &[(usize, Vec<u64>)], dead: u64) -> bool {
    let left = lists.iter().flat_map(|(_, l)| l).fold(0u64, |m, h| m | h);
    if (left.count_ones() as usize) < 2 * lists.len() {
        return true;
    }
    (0..13).any(|r| {
        let of = RANK << (4 * r);
        let need: u32 = lists
            .iter()
            .map(|(_, l)| l.iter().map(|h| (h & of).count_ones()).min().unwrap_or(0))
            .sum();
        need > (of & !dead).count_ones()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::combo_range::ComboRange as Range;

    fn hands(text: &str) -> Vec<u64> {
        let r = Range::parse(text).unwrap();
        (0..1326)
            .filter(|&i| r.0[i] > 0.0)
            .map(crate::cards::combo_cards)
            .map(|(a, b)| 1u64 << a | 1 << b)
            .collect()
    }

    fn can(board: &str, ranges: &[&str]) -> bool {
        let dead = parse_board(board)
            .unwrap()
            .iter()
            .fold(0u64, |m, &c| m | 1 << c);
        let h: Vec<Vec<u64>> = ranges.iter().map(|r| hands(r)).collect();
        possible(&h.iter().map(Vec::as_slice).collect::<Vec<_>>(), dead)
    }

    const ANY: &str = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32";

    #[test]
    fn by_the_cards() {
        for (board, ranges, want) in [
            ("Kh7d2c5s9h", vec!["KK", "KK"], false),
            ("Qh7d2c5s9h", vec!["KK", "KK"], true),
            ("Qh7d2c5s9h", vec!["KK", "KK", "AK"], false),
            ("Kh7d2c5s9h", vec!["88", "88", "88"], false),
            ("Kh7d2c5s9h", vec!["AK", "KQ", "88"], true),
            // Two of the three kings left are the folded player's.
            ("Kh7d2c5s9h", vec!["AK", "KQ", "88", "KK"], false),
            // Everybody holds an ace, all kickers: decided by counting, not by trying 10 million deals.
            ("Ah7d2c5s9h", vec!["A2+", "A2+", "A2+", "A2+"], false),
            ("Ah7d2c5s9h", vec!["A2+", "A2+", "A2+", ANY], true),
            ("Kh7d2c5s9h", vec![ANY; 11], true),
            ("KsKhKd7c2c", vec!["AK,K2+", ANY, "K2+"], false),
            // Six players on ten cards, eight on fifteen: no rank is short, there are too few cards in all.
            ("AhKd2c5s9h", vec!["QQ+,AQ+,KQ"; 6], false),
            ("AhKd2c5s9h", vec!["QQ+,AQ+,KQ"; 5], true),
            ("AhKd2c5s9h", vec!["JJ+,AJ+,KJ+,QJ"; 8], false),
            // Seventeen cards for eight pairs, but only seven pairs in them: the same cards come up in many orders.
            ("AhKdQc", vec!["TT+"; 8], false),
            ("AhKdQc", vec!["TT+"; 7], true),
        ] {
            assert_eq!(can(board, &ranges), want, "{board} {ranges:?}");
        }
        assert!(possible(&[], 0));
        assert!(!possible(&[&[]], 0));
    }

    /// Against trying every deal, on short random lists over few cards.
    #[test]
    fn against_every_deal() {
        fn every(lists: &[Vec<u64>], used: u64) -> bool {
            lists
                .split_first()
                .is_none_or(|(l, rest)| l.iter().any(|&h| h & used == 0 && every(rest, used | h)))
        }
        let mut x = 7u64;
        let mut next = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let mut seen = [0; 2];
        for _ in 0..20_000 {
            let cards = 6 + next(5);
            let players = 2 + next(4) as usize;
            let lists: Vec<Vec<u64>> = (0..players)
                .map(|_| {
                    (0..1 + next(4))
                        .map(|_| {
                            let a = next(cards);
                            1u64 << a | 1 << ((a + 1 + next(cards - 1)) % cards)
                        })
                        .collect()
                })
                .collect();
            let dead = 1u64 << next(cards);
            let want = every(&lists, dead);
            assert_eq!(
                possible(&lists.iter().map(Vec::as_slice).collect::<Vec<_>>(), dead),
                want,
                "{lists:?} {dead:b}"
            );
            seen[want as usize] += 1;
        }
        assert!(seen[0] > 2000 && seen[1] > 2000, "{seen:?}");
    }
}
