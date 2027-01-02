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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn won_less_the_average_of_lost() {
        let won_by = vec![
            (0, vec![10.0, 3.0, 5.0]),
            (2, vec![6.0, 3.0, 9.0]),
            (1, vec![8.0, 3.0 + 1e-13, 4.0]),
        ];
        assert_eq!(pot_swing(0, &won_by), Some(3.0));
        // (Worth a few last digits: nothing.)
        assert_eq!(pot_swing(1, &won_by), None);
        assert_eq!(pot_swing(0, &won_by[..1]), None);
        assert_eq!(pot_swing(3, &won_by[..0]), None);
    }
}
