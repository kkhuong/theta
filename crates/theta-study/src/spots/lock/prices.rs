//! What the fit "exploit" puts on a decision for the time it runs.

use super::*;

/// The prices a fit puts on the actions of a decision while it looks for its number. They are not the user's: whatever ends the fit (its end, an error, Stop)
/// takes them off and leaves the bonus the user has on the decision (`postflop_incentives`) as it was. While it runs they are added to that bonus,
/// which is part of the game being solved.
pub(in crate::spots) struct FitPrices<'a> {
    pub(in crate::spots) spot: &'a mut Spot,
    path: &'a str,
    bonus: Option<Vec<f32>>,
    on: bool,
}

impl<'a> FitPrices<'a> {
    pub(in crate::spots) fn on(spot: &'a mut Spot, path: &'a str) -> Result<FitPrices<'a>, Error> {
        let bonus = spot.engine.incentives_at(path)?;
        Ok(FitPrices {
            spot,
            path,
            bonus,
            on: true,
        })
    }

    /// A price per action, in place of the round's before.
    pub(in crate::spots) fn set(&mut self, prices: &[f32]) -> Result<(), Error> {
        let bonus = |action: usize| self.bonus.as_ref().map_or(0.0, |bonus| bonus[action]);
        let sums = prices
            .iter()
            .enumerate()
            .map(|(action, price)| price + bonus(action))
            .collect();
        Ok(self.spot.engine.set_incentives(self.path, Some(sums))?)
    }

    /// Takes them off; the error, where dropping them would keep it to itself.
    pub(in crate::spots) fn take_off(mut self) -> Result<(), Error> {
        self.on = false;
        Ok(self
            .spot
            .engine
            .set_incentives(self.path, self.bonus.take())?)
    }
}

impl Drop for FitPrices<'_> {
    fn drop(&mut self) {
        if self.on {
            let _ = self
                .spot
                .engine
                .set_incentives(self.path, self.bonus.take());
        }
    }
}
