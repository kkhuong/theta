//! What a pot is worth to a player: the one rule, before and after the flop, for two players and more.

/// The least a pot may be worth to a player, as a share of what is at stake, a trillionth: a ten-thousandth of a cent where a seat is worth $1,000,000.
/// Below it a pot is worth nothing (and equities, right to about 1e-14 of themselves, have no digits of it).
pub const MIN_POT_WORTH: f64 = 1e-12;

/// What the pot is worth to `player`: what he has with it won, less what he has on average with it won by one of the others. `won_by`: of each player who
/// can win it, his place and what everyone then has.
///
/// None: nobody else can win it, or it is worth nothing to him ([`MIN_POT_WORTH`]: every place pays the same, his seat is safe). So nobody can take a
/// share of it.
pub fn pot_swing(player: usize, won_by: &[(usize, Vec<f64>)]) -> Option<f64> {
    let own = |takes_it: bool| {
        let ends = won_by
            .iter()
            .filter(move |(winner, _)| (*winner == player) == takes_it);
        ends.map(|(_, equities)| equities[player])
    };
    let won = own(true).next()?;
    let lost: Vec<f64> = own(false).collect();
    let swing = won - lost.iter().sum::<f64>() / lost.len() as f64;
    (swing.is_finite() && swing > MIN_POT_WORTH * won.abs()).then_some(swing)
}

/// What a gain is a share of.
#[derive(Clone, Copy, Debug)]
pub struct PotScale {
    /// What the pot is worth, in the unit of the gains; None: nothing ([`pot_swing`]).
    pub pot: Option<f64>,
    /// The most that one of the players holds, in the same unit: what doubles are off by goes by it.
    pub held: f64,
}

impl PotScale {
    /// Of a pot that is counted in the unit of the gains: chips.
    pub fn chips(pot: f64) -> PotScale {
        PotScale {
            pot: Some(pot),
            held: pot,
        }
    }

    /// `gain` in % of the pot. Of a pot worth nothing there is no share: 0 where nothing is gained, else None.
    pub fn pct(&self, gain: f64) -> Option<f64> {
        /// A gain under this share of what is held is none.
        const NO_GAIN: f64 = 1e-9;
        match self.pot {
            Some(pot) => Some(gain / pot * 100.0),
            None => (gain.abs() <= NO_GAIN * self.held).then_some(0.0),
        }
    }

    /// `value`, what this pot or a later one of the hand is worth, as an answer says it: None where it is nothing.
    pub fn said(&self, value: f64) -> Option<f64> {
        self.pot.map(|_| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_of_nothing_is_none() {
        let nothing = PotScale {
            pot: None,
            held: 10.0,
        };
        assert_eq!(
            [nothing.pct(3.6e-15), nothing.pct(0.1), nothing.said(1e-11)],
            [Some(0.0), None, None]
        );
        assert_eq!(
            [
                PotScale::chips(4.0).pct(0.1),
                PotScale::chips(4.0).said(4.0)
            ],
            [Some(2.5), Some(4.0)]
        );
    }

    #[test]
    fn won_less_the_average_of_lost() {
        let won_by = vec![
            (0, vec![10.0, 3.0, 5.0]),
            (2, vec![6.0, 3.0, 9.0]),
            (1, vec![8.0, 3.0 + 1e-13, 4.0]),
        ];
        assert_eq!(pot_swing(0, &won_by), Some(3.0));
        // (PotScale a few last digits: nothing.)
        assert_eq!(pot_swing(1, &won_by), None);
        assert_eq!(pot_swing(0, &won_by[..1]), None);
        assert_eq!(pot_swing(3, &won_by[..0]), None);
    }
}
