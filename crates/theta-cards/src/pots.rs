//! How a pot is shared by hands that tie: the one place for it, for the engines, the written histories and Play.

/// What each of `ties` winners of `pot` units gets, the worst position first (the first to act after the flop, the button last): as even as whole units go,
/// and of what is left over one unit each, from the worst position on, until nothing is left (the owner, 2026-12-30). HRC gives all of it to one player:
/// its mode does not come here.
pub fn chop(pot: i64, ties: usize) -> impl Iterator<Item = i64> {
    let ties = ties as i64;
    (0..ties).map(move |place| pot / ties + i64::from(place < pot % ties))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_even_as_units_go_and_the_worst_position_first() {
        let shares = |pot, ties| chop(pot, ties).collect::<Vec<_>>();
        assert_eq!(shares(100, 3), [34, 33, 33]);
        assert_eq!(shares(101, 3), [34, 34, 33]);
        assert_eq!(shares(5, 6), [1, 1, 1, 1, 1, 0]);
        assert_eq!((shares(7, 1), shares(0, 2), shares(9, 2)), (vec![7], vec![0, 0], vec![5, 4]));
        for (pot, ties) in (0..200).flat_map(|p| (1..=9).map(move |t| (p, t))) {
            let s = shares(pot, ties);
            assert!(s.iter().sum::<i64>() == pot && s[0] - s[ties - 1] <= 1 && s.is_sorted_by(|a, b| a >= b), "{pot} by {ties}: {s:?}");
        }
    }
}
