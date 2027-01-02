//! The bucket of every combo on a street of a board, as the code that deals and shows hands after the flop asks for it.

use super::AbstractionSet;
use crate::cards::CardSet;
use crate::hands::combos;
use theta_runtime::error::Error;

/// The bucket of every combo on `street` of `boards` (cumulative, [`crate::cards::Board::streets`]) for a player: that of the card abstraction `set`,
/// without one the hand class. -1: no bucket.
pub fn buckets_on(
    set: Option<&AbstractionSet>,
    boards: &[CardSet],
    street: usize,
    player: usize,
) -> Result<Vec<i32>, String> {
    let Some(set) = set else {
        return Ok(combos().class.iter().map(|&c| i32::from(c)).collect());
    };
    let boards = boards
        .get(..=street)
        .ok_or_else(|| format!("the board has no cards for street {street}"))?;
    set.combo_buckets(street, boards, player)?
        .ok_or_else(|| format!("the abstraction has no buckets on street {street}"))
}

/// A hand's card abstraction, opened the first time a bucket is asked for: it can be large, and a decision before the flop needs none.
pub struct OpenedWhenAsked<Open> {
    open: Open,
    set: Option<Option<AbstractionSet>>,
}

impl<Open: Fn() -> Result<Option<AbstractionSet>, Error>> OpenedWhenAsked<Open> {
    /// `open`: reads the abstraction; `None` where the buckets are the hand classes.
    pub fn new(open: Open) -> Self {
        OpenedWhenAsked { open, set: None }
    }

    /// [`buckets_on`] with this abstraction.
    pub fn buckets_on(
        &mut self,
        boards: &[CardSet],
        street: usize,
        player: usize,
    ) -> Result<Vec<i32>, String> {
        if self.set.is_none() {
            self.set = Some((self.open)()?);
        }
        buckets_on(
            self.set.as_ref().and_then(Option::as_ref),
            boards,
            street,
            player,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn the_abstraction_is_opened_once_and_only_when_asked() {
        let opened = Cell::new(0);
        let mut buckets = OpenedWhenAsked::new(|| {
            opened.set(opened.get() + 1);
            Ok(None)
        });
        assert_eq!(opened.get(), 0);
        for street in [1, 3] {
            // Without an abstraction: the classes, whatever the board.
            let classes = buckets.buckets_on(&[], street, 0).unwrap();
            assert!(classes
                .iter()
                .zip(&combos().class)
                .all(|(&b, &c)| b == i32::from(c)));
        }
        assert_eq!(opened.get(), 1);
    }

    #[test]
    fn what_has_no_bucket_is_said() {
        let set = AbstractionSet::new(None, None, None);
        let said =
            |boards: &[CardSet], street| buckets_on(Some(&set), boards, street, 0).unwrap_err();
        assert_eq!(said(&[0], 1), "the board has no cards for street 1");
        assert_eq!(said(&[0, 7], 1), "no abstraction for street 1");
    }
}
