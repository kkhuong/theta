//! Bet caps of live cash games (not in HRC; off unless asked for).
//!
//! Card rooms in Washington state, for example, cap every single wager
//! ("no bet or raise over $300") and allow a bet and at most three raises
//! on a street (WAC 230-15-135: "no more than four wagers in any betting
//! round"). These caps sit on the hand ([`crate::betting::HandSetup::caps`])
//! and apply to whatever rules build the tree (HRC's configurations or a
//! tree script), after the rules have chosen their sizes:
//!
//! - every size above the cap becomes the cap, and sizes that end up equal
//!   are kept once; an all-in is offered only where the player's stack is
//!   within the cap (otherwise it becomes the capped raise);
//! - once the street has had its opening bet and `max_raises` raises,
//!   players may only call or fold. Preflop the blinds (and a straddle)
//!   are the opening bet, so the open is the first raise. Every raise
//!   counts, an all-in for less than a full raise too.
//!
//! "Max bet" is the raise *increment*: a bet, or a raise by at most this
//! much over the largest bet of the street (with a $300 cap: bet 300,
//! raise to 600, re-raise to 900). `max_bet_total` caps the total a player
//! puts in on one street instead (a raise *to* at most this much); both may
//! be given, and the tighter one applies.
//!
//! Live games also bet in whole units: `bet_increment` makes every bet and
//! raise total a multiple of it (the nearest one, but at least the smallest
//! legal raise rounded up and at most the cap rounded down), and `min_bet`
//! is the smallest bet and the smallest raise increment where it is more
//! than the engine's own minimum (a full raise, and the largest blind,
//! straddle included). An all-in for the exact stack stays as it is.

use crate::betting::Position;

/// The caps of one kind of street. Amounts in hundredths of a chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreetCaps {
    /// Largest bet, and largest raise over the street's largest bet.
    pub max_bet: Option<i64>,
    /// Largest total a player may have bet on the street (preflop with the blind posted).
    pub max_bet_total: Option<i64>,
    /// Raises allowed after the opening bet; preflop the blinds are the opening bet.
    pub max_raises: Option<u32>,
    /// Bet and raise totals are multiples of this.
    pub bet_increment: Option<i64>,
    /// Smallest bet, and smallest raise over the street's largest bet.
    pub min_bet: Option<i64>,
}

impl StreetCaps {
    pub fn is_off(&self) -> bool {
        *self == StreetCaps::default()
    }
}

/// Caps before and after the flop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BetCaps {
    pub preflop: StreetCaps,
    pub postflop: StreetCaps,
}

impl BetCaps {
    pub fn is_off(&self) -> bool {
        self.preflop.is_off() && self.postflop.is_off()
    }

    pub fn street(&self, street: u8) -> &StreetCaps {
        if street == 0 {
            &self.preflop
        } else {
            &self.postflop
        }
    }

    /// The largest total the player to act may raise to under the caps, or
    /// `None` if they may not raise at all. Without caps this is the all-in.
    pub fn largest_raise(&self, pos: &Position) -> Option<i64> {
        if !pos.can_raise() {
            return None;
        }
        let caps = self.street(pos.state.street);
        // `raises` counts the opening bet (preflop: the blinds) and the raises after it.
        if caps.max_raises.is_some_and(|max| pos.state.raises > max) {
            return None;
        }
        let mut top = pos.max_raise;
        if let Some(by) = caps.max_bet {
            top = top.min(pos.state.max_bet().saturating_add(by));
        }
        if let Some(total) = caps.max_bet_total {
            top = top.min(total);
        }
        // The cap leaves no legal raise (an all-in for less is still one where it is the whole stack).
        if top < pos.min_raise && top != pos.max_raise {
            return None;
        }
        Some(top)
    }

    /// Applies the caps to the raise sizes (totals raised to, already within
    /// the legal range) offered at `pos`: sorted, without repeats.
    pub fn apply(&self, pos: &Position, sizes: Vec<i64>) -> Vec<i64> {
        if self.street(pos.state.street).is_off() || sizes.is_empty() {
            return sizes;
        }
        let Some(top) = self.largest_raise(pos) else { return Vec::new() };
        let caps = self.street(pos.state.street);
        let all_in = pos.max_raise;
        let mut low = pos.min_raise;
        if let Some(by) = caps.min_bet {
            low = low.max(pos.state.max_bet().saturating_add(by));
        }
        let step = caps.bet_increment.unwrap_or(1).max(1);
        let (low, high) = ((low + step - 1).div_euclid(step) * step, top.div_euclid(step) * step);
        let mut sizes: Vec<i64> = sizes
            .into_iter()
            .filter_map(|s| {
                if s >= top && top == all_in {
                    // The whole stack, within the cap.
                    return Some(all_in);
                }
                let nearest = (s.min(top) + step / 2).div_euclid(step) * step;
                (low <= high).then(|| nearest.clamp(low, high))
            })
            .collect();
        sizes.sort_unstable();
        sizes.dedup();
        sizes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::betting::HandSetup;

    /// $1-$3 with $900 stacks (hundredths), $300 cap, three raises.
    fn setup() -> HandSetup {
        let mut setup = HandSetup::new(vec![90_000; 3], 300, 100, 0).with_compat(crate::betting::Compat::Hrc);
        let caps = StreetCaps { max_bet: Some(30_000), max_bet_total: None, max_raises: Some(3), ..StreetCaps::default() };
        setup.caps = BetCaps { preflop: caps, postflop: caps };
        setup
    }

    #[test]
    fn increments_and_raise_count() {
        let setup = setup();
        let caps = setup.caps;
        let start = Position::new(&setup);
        // Open: at most 3 + 300.
        assert_eq!(caps.largest_raise(&start), Some(30_300));
        assert_eq!(caps.apply(&start, vec![900, 90_000, 30_300]), [900, 30_300]);
        let open = start.raise_to(900);
        assert_eq!(caps.largest_raise(&open), Some(30_900));
        let three = open.raise_to(30_900);
        assert_eq!(caps.largest_raise(&three), Some(60_900));
        let four = three.raise_to(60_900);
        // Blinds, open, 3-bet, 4-bet: the cap is reached.
        assert_eq!(caps.largest_raise(&four), None);
        assert!(caps.apply(&four, vec![90_000]).is_empty());
    }

    #[test]
    fn all_in_within_the_cap_and_total_cap() {
        let mut setup = HandSetup::new(vec![20_000, 90_000], 300, 100, 0).with_compat(crate::betting::Compat::Hrc);
        setup.caps.preflop.max_bet = Some(30_000);
        let start = Position::new(&setup);
        // The small blind's whole stack is within the cap: all-in stays all-in.
        assert_eq!(setup.caps.apply(&start, vec![20_000]), [20_000]);
        let mut setup = HandSetup::new(vec![90_000, 90_000], 300, 100, 0).with_compat(crate::betting::Compat::Hrc);
        setup.caps.preflop.max_bet_total = Some(10_000);
        let start = Position::new(&setup);
        assert_eq!(setup.caps.apply(&start, vec![900, 90_000]), [900, 10_000]);
        let raised = start.raise_to(10_000);
        // Nobody may put in more than 100 on the street: no re-raise.
        assert!(setup.caps.apply(&raised, vec![30_000]).is_empty());
    }

    #[test]
    fn steps_and_minimum() {
        // $3-$5-$10: the $10 is the engine's single straddle; $5 steps, $10 minimum, $300 cap.
        let mut setup = HandSetup::new(vec![100_000; 4], 500, 300, 0).with_compat(crate::betting::Compat::Hrc);
        setup.straddle = crate::betting::Straddle::Single;
        let street = StreetCaps { max_bet: Some(30_000), bet_increment: Some(500), min_bet: Some(1_000), ..StreetCaps::default() };
        setup.caps = BetCaps { preflop: street, postflop: street };
        let start = Position::new(&setup);
        // To $27.50 is $30 (nearest, half up), $22 is $20, below the minimum raise is $20, above the cap $310.
        assert_eq!(setup.caps.apply(&start, vec![2_750, 2_200, 2_000, 100_000]), [2_000, 3_000, 31_000]);
        assert_eq!(setup.caps.apply(&start, vec![2_400]), [2_500]);
        // An odd cap is rounded down to a step.
        let mut odd = setup.clone();
        odd.caps.preflop.max_bet_total = Some(4_200);
        let start = Position::new(&odd);
        assert_eq!(odd.caps.apply(&start, vec![100_000]), [4_000]);
        // A short stack within the cap still goes all-in for its exact amount.
        let mut short = setup.clone();
        short.stacks[1] = 2_345;
        let pos = Position::new(&short);
        assert_eq!(short.caps.apply(&pos, vec![2_345]), [2_345]);
    }
}
