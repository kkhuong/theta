//! EV, EQ and EQR of hands and ranges at a postflop node, as GTO Wizard defines them.
//!
//! - **EQ**: a hand's raw equity against the opponent's range at the node (weighted by the
//!   opponent's reach, card removal included): its share of the pot if the rest of the board is
//!   dealt with no more betting (theta-pio's `calc_eq_node` rows, `theta_pio::eq_node_rows`, every runout enumerated).
//! - **EV**: theta's per-hand EV (`Game::node_ev_weight_at`): the chips the hand ends with from the pot, minus
//!   every chip it puts in from the root of the spot on. At a node where the player has already put
//!   `invested` in since the root, that is the hand's share of the current pot minus `invested`, so
//!   the **pot-share EV** (GTO Wizard's EV: the money already in the pot is nobody's) is
//!   `ev + invested`. At the root, and for a player who has put nothing in since, the two agree.
//! - **EQR**: equity realisation, the pot-share EV over the hand's fair share of the pot P:
//!
//!   EQR = (ev + invested) / (EQ x P).
//!
//!   P is GTO Wizard's pot (the owner's decision 2026-12-17, measured exactly on GTOW's library
//!   solutions, `fixtures/gtow/README.md`): the pot at the start of the street plus the player's own
//!   chips on this street, plus those chips once more for the player facing a bet ([`eqr_pot`]).
//!   Where nobody faces a bet (every street's first decision, after a check) P is the whole pot.
//!   Facing a bet, P leaves out the bet the player has not called yet; the bettor's P leaves out the
//!   opponent's chips on the street. In general P = the street's starting pot + the player's chips
//!   on the street + his chips on the street when he last decided (now, for the player to act): a
//!   bettor who re-raised counts his chips from before the re-raise once more (BB bets 1.7, BTN
//!   raises to 10.6, BB re-raises to 36.5: BB's P = 8.5 + 36.5 + 1.7 = 46.7), which GTO Wizard's
//!   range totals show on all 148 turn and river nodes of the fixtures. Not defined (`None`) where
//!   EQ is 0, or the hand cannot reach the node.
//!
//!   Worked examples. A pot of 10 with no bet outstanding: a hand with 40% EQ (a fair share of 4)
//!   whose pot-share EV is 3.2 realises 3.2 / 4 = 80%. Ks7d2c river, pot 8.5, BTN bets 4.3 (pot
//!   12.8): the BB facing the bet has P = 8.5 (nothing of his own in on the river), the BTN P =
//!   8.5 + 4.3 = 12.8; the BB's range (EV 2.15, EQ 35.4%) realises 2.15 / (0.354 x 8.5) = 71%
//!   (it was 47% over the whole pot). BB bets 1.7 into 8.5 and BTN raises to 10.6 (pot 20.8): the
//!   BB, facing the raise, has P = 8.5 + 2 x 1.7 = 11.9; the BTN P = 8.5 + 10.6 = 19.1.
//!
//! Range (or hand class) values are averages over the hands weighted by reach x matchups (the
//! opponent's reach that does not share a card with the hand), the weight of the hand in the
//! game's pairs of hands at the node. The range's EQR is the range's pot-share EV over (its EQ x
//! P): the hands' EQRs averaged with weights reach x matchups x EQ, plus what hands with no
//! equity win (bluffs that take the pot), so it is not the plain average of the hands' EQRs.
//!
//! Under a tournament model (ICM, bounties) EV is in payout units and EQR comes from the chip EV of
//! the same strategies (`eqr_ev`); without a chip EV it is not defined.

/// GTO Wizard's EQR pot P of one player at a decision: `street_pot` (every chip in the middle when
/// the street began) + `chips` (the player's chips put in on this street so far) + `chips_when_last
/// _decided` (his chips on this street at his latest decision on it: at this node if he is to act,
/// 0 if he has not acted on the street). For the player facing a bet that is his chips once more;
/// for the bettor, his chips before his bet or raise; where nobody faces a bet it gives the whole pot.
pub fn eqr_pot(street_pot: f64, chips: f64, chips_when_last_decided: f64) -> f64 {
    street_pot + chips + chips_when_last_decided
}

/// The EQR of one hand: `(ev + invested) / (eq * pot)` with `pot` = P ([`eqr_pot`]), or `None` where EQ is 0 (or not a number)
/// or EV is not a number.
pub fn eqr(ev: f64, invested: f64, eq: f64, pot: f64) -> Option<f64> {
    if !(ev.is_finite() && eq.is_finite() && pot.is_finite()) || eq <= 0.0 || pot <= 0.0 {
        return None;
    }
    let r = (ev + invested) / (eq * pot);
    r.is_finite().then_some(r)
}

/// Each hand's EQR (`None` where not defined, see [`eqr`]); `ev` and `eq` are rows of the same
/// length, `reach` too (a hand with no reach has none).
pub fn hand_eqr(ev: &[f64], eq: &[f64], reach: &[f64], invested: f64, pot: f64) -> Vec<Option<f64>> {
    ev.iter()
        .zip(eq)
        .zip(reach)
        .map(|((&v, &q), &r)| if r > 0.0 { eqr(v, invested, q, pot) } else { None })
        .collect()
}

/// EV, EQ and EQR of a set of hands (a range or a hand class).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Values {
    /// The hands' weight in all (reach x matchups).
    pub weight: f64,
    pub ev: Option<f64>,
    pub eq: Option<f64>,
    pub eqr: Option<f64>,
    /// The EV EQR was taken from (the chip EV under a tournament model), averaged as `ev`.
    pub eqr_ev: Option<f64>,
}

/// Averages over the hands `idx` with weights `weight` (reach x matchups): `ev` and `eq` each over
/// the hands where it is a number, EQR from the hands where both `eqr_ev` (the EV EQR is taken
/// from: `ev` itself under chip EV) and `eq` are numbers.
pub fn values(ev: &[f64], eqr_ev: &[f64], eq: &[f64], weight: &[f64], idx: impl IntoIterator<Item = usize>, invested: f64, pot: f64) -> Values {
    let (mut w, mut sev, mut wev, mut seq, mut weq) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut s_r_ev, mut s_r_eq, mut w_r) = (0.0, 0.0, 0.0);
    for i in idx {
        let x = weight[i];
        if !(x > 0.0) {
            continue;
        }
        w += x;
        if ev[i].is_finite() {
            sev += x * ev[i];
            wev += x;
        }
        if eq[i].is_finite() {
            seq += x * eq[i];
            weq += x;
        }
        if eqr_ev[i].is_finite() && eq[i].is_finite() {
            s_r_ev += x * eqr_ev[i];
            s_r_eq += x * eq[i];
            w_r += x;
        }
    }
    let mean = |s: f64, w: f64| (w > 0.0).then(|| s / w);
    let (r_ev, r_eq) = (mean(s_r_ev, w_r), mean(s_r_eq, w_r));
    Values {
        weight: w,
        ev: mean(sev, wev),
        eq: mean(seq, weq),
        eqr: match (r_ev, r_eq) {
            (Some(v), Some(q)) => eqr(v, invested, q, pot),
            _ => None,
        },
        eqr_ev: r_ev,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worked_example() {
        // 40% EQ in a pot of 10 is a fair share of 4; a pot-share EV of 3.2 realises 80%.
        assert!((eqr(3.2, 0.0, 0.4, 10.0).unwrap() - 0.8).abs() < 1e-12);
        // The same hand after it bet 5 into 10 (pot 15 if called... here the node's pot is 15):
        // theta's EV counts the 5 as spent; the pot share adds it back.
        assert!((eqr(4.0 - 5.0, 5.0, 0.4, 10.0).unwrap() - 1.0).abs() < 1e-12);
        assert_eq!(eqr(1.0, 0.0, 0.0, 10.0), None);
        assert_eq!(eqr(f64::NAN, 0.0, 0.5, 10.0), None);
    }

    #[test]
    fn gtow_pot_facing_a_bet() {
        // Ks7d2c river, pot 8.5: BTN bets 4.3 after BB checked, BB to act (facing it: his chips now).
        assert!((eqr_pot(8.5, 0.0, 0.0) - 8.5).abs() < 1e-12);
        // BTN decided with 0 in (after the check), then bet 4.3.
        assert!((eqr_pot(8.5, 4.3, 0.0) - 12.8).abs() < 1e-12);
        // BB bets 1.7, BTN raises to 10.6: BB to act faces the raise with 1.7 in.
        assert!((eqr_pot(8.5, 1.7, 1.7) - 11.9).abs() < 1e-12);
        assert!((eqr_pot(8.5, 10.6, 0.0) - 19.1).abs() < 1e-12);
        // BB re-raises to 36.5 (he decided with 1.7 in), BTN to act with 10.6 in.
        assert!((eqr_pot(8.5, 36.5, 1.7) - 46.7).abs() < 1e-12);
        assert!((eqr_pot(8.5, 10.6, 10.6) - 29.7).abs() < 1e-12);
        // Nobody faces a bet: the whole pot.
        assert_eq!(eqr_pot(8.5, 0.0, 0.0), 8.5);
        // BB's range facing 4.3: EV 2.15 (pot share), EQ 35.4%: GTO Wizard's 71% (the whole pot
        // of 12.8 gave 47%).
        let r = eqr(2.15, 0.0, 0.354, eqr_pot(8.5, 0.0, 0.0)).unwrap();
        assert!((r - 0.7145).abs() < 1e-3, "{r}");
        let whole = eqr(2.15, 0.0, 0.354, 12.8).unwrap();
        assert!((whole - 0.4745).abs() < 1e-3, "{whole}");
    }

    #[test]
    fn range_eqr_is_a_ratio_of_means() {
        let ev = [6.0, 1.0, 0.5, f64::NAN];
        let eq = [0.8, 0.3, 0.0, 0.5];
        let w = [1.0, 2.0, 1.0, 1.0];
        let v = values(&ev, &ev, &eq, &w, 0..4, 0.0, 10.0);
        let hands = hand_eqr(&ev, &eq, &w, 0.0, 10.0);
        assert_eq!(hands[2], None);
        assert_eq!(hands[3], None);
        // The EQ-weighted mean of the hands' EQRs, plus the zero-equity hand's pot share.
        let (mut s, mut d) = (0.0, 0.0);
        for i in 0..3 {
            if let Some(r) = hands[i] {
                s += w[i] * eq[i] * r * 10.0;
            }
            d += w[i] * eq[i] * 10.0;
        }
        s += w[2] * ev[2];
        assert!((v.eqr.unwrap() - s / d).abs() < 1e-12);
        assert!((v.eqr.unwrap() - 8.5 / 14.0).abs() < 1e-12);
        assert!((v.ev.unwrap() - 8.5 / 4.0).abs() < 1e-12);
        assert!((v.eq.unwrap() - 1.9 / 5.0).abs() < 1e-12);
    }
}
