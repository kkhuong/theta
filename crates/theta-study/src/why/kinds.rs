//! What kind of bet or call a hand makes, and a decision's split summed by kind of hand: what [`super::split`] says hand by hand, told in
//! the kinds a player thinks in ([`why_kind`]: a made hand, else its best draw). After GTOpen's Browse (github.com/MatthewPDingle/GTOpen,
//! Apache-2.0; ideas only, reimplemented here). The words for the kinds are in [`super::words`].

use super::split::{WhySplit, NP, SAME_HAND};
#[cfg(doc)]
use super::split::PARTS;
use theta_preflop::categories::{self, Category};

/// Kinds of hand the WHY lines are told in: a made hand (pair or better), else its best draw,
/// else ace high / king high / nothing.
pub const WHY_KINDS: usize = 22;

/// The kind of a hand ([`WHY_KINDS`]).
pub fn why_kind(c: &Category) -> usize {
    match c.made {
        0..=14 => c.made as usize,
        _ if c.draws & categories::COMBO_DRAW != 0 => 15,
        _ if c.draws & (categories::FLUSH_DRAW | categories::NUT_FLUSH_DRAW) != 0 => 16,
        _ if c.draws & categories::OESD != 0 => 17,
        _ if c.draws & categories::GUTSHOT != 0 => 18,
        15 => 19,
        16 => 20,
        _ => 21,
    }
}

/// The kinds of the hands of a board: [`why_kind`], and the last kind for a hand without a
/// category (it shares a card with the board).
pub fn why_kinds(categories: &[Option<Category>]) -> Vec<usize> {
    categories.iter().map(|c| c.as_ref().map_or(WHY_KINDS - 1, why_kind)).collect()
}

pub fn is_draw_kind(k: usize) -> bool {
    (15..=18).contains(&k)
}

/// Whether a hand has a flush draw, an open-ended or a gutshot straight draw.
pub fn has_draw(c: &Option<Category>) -> bool {
    c.is_some_and(|c| c.draws & (categories::FLUSH_DRAW | categories::NUT_FLUSH_DRAW | categories::OESD | categories::GUTSHOT) != 0)
}

/// What kind of bet a hand makes (`bet_kind`); its words are theta-study's (`theta_study::why`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BetKind {
    /// No part gains.
    None,
    Value,
    EquityDenial,
    SemiBluff,
    Bluff,
    /// River: better hands call or raise, and the hand loses less to them than after the quieter action.
    Block,
    /// Before the river: better hands call or raise, and the hand has a flush or straight draw against them.
    Draw,
    /// Before the river: the same without a draw (it pairs up, or bets them off a later street).
    AgainstBetter,
    /// The same hand calls or raises: the pot is split (every hand that plays the board, on a straight or a flush there).
    Split,
}

/// What kind of bet a hand's split (`parts` in the order of [`PARTS`]) makes it: the largest
/// gain names it. Where that is the gain against better hands that stay in (`draw`), the street and
/// the hand say what it can be: with no card to come only a cheaper price; before that a draw only for
/// a hand that has one (results/why_hands_check_2026-12-23: ace high was called a draw on the river, and
/// the nine turn "block bets" worked out there put more chips in against those hands than the check).
pub fn bet_kind(parts: &[f64; NP], kind: usize, has_draw: bool, river: bool) -> BetKind {
    let gains = [(parts[0], 0), (parts[1], 1), (parts[2], 2), (parts[3], 3), (parts[8], 8)];
    let (top, k) = gains.iter().copied().fold((0.0, 9), |m, x| if x.0 > m.0 { x } else { m });
    if top <= 0.0 {
        return BetKind::None;
    }
    match k {
        0 => BetKind::Value,
        1 => BetKind::EquityDenial,
        2 if has_draw || is_draw_kind(kind) => BetKind::SemiBluff,
        2 => BetKind::Bluff,
        8 => BetKind::Split,
        _ if river => BetKind::Block,
        _ if has_draw || is_draw_kind(kind) => BetKind::Draw,
        _ => BetKind::AgainstBetter,
    }
}

/// What kind of call a hand makes, from its split of a call against the fold (`call_kind`; GTOpen
/// 1.52.0's kinds of call, re-implemented); its words are theta-study's (`theta_study::why`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallKind {
    /// No part gains.
    None,
    /// Ahead of enough of the betting range, and loses a real share to the better hands in it.
    Catcher,
    /// Ahead of nearly everything that bets.
    ValueCall,
    /// A draw, behind now, that gets there often enough.
    Drawing,
    /// Neither a pair nor a draw, behind now, that wins later.
    Float,
    /// A made hand that gains most from hands it is the all-in underdog against (it may be ahead of them on the board as it
    /// lies: a pair against an open-ender with two overcards), so the words claim no catching up.
    Improve,
    /// Gains more by splitting the pot with the same hand than from the hands it beats, and those alone would be no reason or
    /// it loses little to better ones.
    Split,
}

/// A second reason counts when it is at least this share of the gains (GTOpen's `SECOND`).
pub const SECOND: f64 = 0.3;

/// What kind of call a hand's split of a call against the fold (`parts` in the order of
/// [`PARTS`]; the call's four parts are value = ahead, draw = catches up, pays = loses,
/// bloat = loses later) makes it: before the river a call that gains more by catching up than by
/// being ahead, or by splitting the pot, is a drawing call (a draw), an underdog call (a made hand) or a
/// float; else a call that splits the pot when it gains more that way than from worse hands, a value call otherwise. A
/// bluff-catcher is either of these that loses at least `SECOND` of its gains to better hands, where worse hands bring at
/// least that share too (or more than the split does).
pub fn call_kind(parts: &[f64; NP], kind: usize, has_draw: bool, river: bool) -> CallKind {
    // The gains: the four, and what a call against the same hand gains (`split`).
    let pos: f64 = parts[..4].iter().chain(&parts[8..]).map(|x| x.max(0.0)).sum();
    if pos <= 0.0 {
        return CallKind::None;
    }
    if !river && parts[3] > parts[0] && parts[3] >= parts[8] {
        return if has_draw || is_draw_kind(kind) {
            CallKind::Drawing
        } else if kind <= 14 {
            CallKind::Improve
        } else {
            CallKind::Float
        };
    }
    // Beating worse hands is no reason of its own beside the split (44 on TsTd9c9h, both pairs on the board): it catches no
    // bluff, whatever it pays.
    let splits = parts[8] > parts[0];
    if -parts[5] >= SECOND * pos && !(splits && parts[0] < SECOND * pos) {
        CallKind::Catcher
    } else if splits {
        CallKind::Split
    } else {
        CallKind::ValueCall
    }
}

/// A WHY split summed by kind of hand ([`WHY_KINDS`] entries each).
#[derive(Clone, Debug)]
pub struct WhyByKind {
    /// Reach, reach x betting frequency.
    pub reach: Vec<f64>,
    pub betting: Vec<f64>,
    /// The same by how often each hand is dealt there (reach x the opponent's combos it leaves): the weights of the parts, which are EVs.
    pub dealt: Vec<f64>,
    pub dealt_betting: Vec<f64>,
    /// Dealt x part (all hands of the kind) and dealt x frequency x part (the hands that bet).
    pub all: Vec<[f64; NP]>,
    pub bet: Vec<[f64; NP]>,
    /// Per kind and part, the opponent kinds it comes from (betting hands); the last, index
    /// [`WHY_KINDS`], is the opponent's hands level with the hand ([`SAME_HAND`]).
    pub who: Vec<Vec<Vec<f64>>>,
    /// The largest difference between a hand's parts and its gain (they should add up).
    pub max_err: f64,
    /// The view's hands that count (reached, with a gain), in its order.
    pub hands: Vec<usize>,
}

/// Sums `view` (hand `h` is hand `index[h]` of `kinds` and of `dealt`, how often each hand is dealt there) by kind of hand.
pub fn why_by_kind(view: &WhySplit, index: &[usize], kinds: &[usize], dealt: &[f64]) -> WhyByKind {
    let mut s = WhyByKind {
        reach: vec![0.0; WHY_KINDS],
        betting: vec![0.0; WHY_KINDS],
        dealt: vec![0.0; WHY_KINDS],
        dealt_betting: vec![0.0; WHY_KINDS],
        all: vec![[0.0; NP]; WHY_KINDS],
        bet: vec![[0.0; NP]; WHY_KINDS],
        who: vec![vec![vec![0.0; WHY_KINDS + 1]; NP]; WHY_KINDS],
        max_err: 0.0,
        hands: Vec::new(),
    };
    for (h, &i) in index.iter().enumerate() {
        let r = view.reach[h];
        if r <= 0.0 || r.is_nan() || !view.gain[h].is_finite() {
            continue;
        }
        let k = kinds[i];
        let parts = view.parts[h];
        s.max_err = s.max_err.max((parts.iter().sum::<f64>() - view.gain[h]).abs());
        let f = view.freq[h];
        s.reach[k] += r;
        s.betting[k] += r * f;
        let d = dealt[i];
        s.dealt[k] += d;
        s.dealt_betting[k] += d * f;
        for (n, &part) in parts.iter().enumerate().take(NP) {
            s.all[k][n] += d * part;
            s.bet[k][n] += d * f * part;
            for &(o, x) in &view.who[h][n] {
                let o = if o == SAME_HAND { WHY_KINDS } else { o as usize };
                s.who[k][n][o] += d * f * x;
            }
        }
        s.hands.push(h);
    }
    s
}

/// A decision's strategy (`rows`: per action, per hand) with the actions `rare` played: each hand
/// keeps `1 - share x rare` of its strategy and takes each rare action `share = 1 / (rare + 1)`
/// more (GTOpen's `play_sometimes`).
pub fn play_sometimes(rows: &mut [Vec<f64>], rare: &[usize]) {
    let share = 1.0 / (rare.len() + 1) as f64;
    let keep = 1.0 - share * rare.len() as f64;
    for (k, row) in rows.iter_mut().enumerate() {
        for x in row.iter_mut() {
            *x = keep * *x + if rare.contains(&k) { share } else { 0.0 };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bet_kinds() {
        // value, denial, bluff, draw, lost, pays, bloat, raised, split
        let top = |k: usize| {
            let mut p = [0.1, 0.1, 0.1, 0.1, 0.0, -1.0, 0.0, 0.0, 0.0];
            p[k] = 2.0;
            p
        };
        assert_eq!(bet_kind(&top(0), 9, false, false), BetKind::Value);
        assert_eq!(bet_kind(&top(1), 9, false, false), BetKind::EquityDenial);
        assert_eq!(bet_kind(&top(2), 21, true, false), BetKind::SemiBluff);
        assert_eq!(bet_kind(&top(2), 21, false, false), BetKind::Bluff);
        // The same hand calls: 44 on a board straight gained 0.68 by splits and nothing by folds, and was called "folds
        // out worse" (results/why_hands_check_2026-12-23, review).
        for river in [false, true] {
            assert_eq!(bet_kind(&top(8), 13, false, river), BetKind::Split);
        }
        assert_eq!(bet_kind(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.5, 0.7], 13, false, true), BetKind::Split);
        // Better hands stay in and the bet still gains. River: the price, whatever the hand (ace high is no draw there).
        for kind in [9, 14, 19, 21] {
            assert_eq!(bet_kind(&top(3), kind, false, true), BetKind::Block, "kind {kind}");
        }
        // Before the river: a draw only with a draw, a pair with one included; else no word that claims one, or a block.
        assert_eq!(bet_kind(&top(3), 16, true, false), BetKind::Draw);
        assert_eq!(bet_kind(&top(3), 13, true, false), BetKind::Draw);
        for kind in [13, 19, 21] {
            assert_eq!(bet_kind(&top(3), kind, false, false), BetKind::AgainstBetter, "kind {kind}");
        }
    }

    #[test]
    fn call_kinds() {
        // value, denial, bluff, draw, lost, pays, bloat, raised, split
        let p = |v: f64, d: f64, pays: f64| [v, 0.0, 0.0, d, 0.0, pays, 0.0, 0.0, 0.0];
        assert_eq!(call_kind(&p(0.0, 0.0, -1.0), 3, false, true), CallKind::None);
        assert_eq!(call_kind(&p(2.0, 0.0, -0.2), 3, false, true), CallKind::ValueCall);
        assert_eq!(call_kind(&p(2.0, 0.0, -0.6), 3, false, true), CallKind::Catcher);
        // Catching up beats being ahead before the river: by what the hand is.
        assert_eq!(call_kind(&p(0.2, 1.0, -0.6), 21, true, false), CallKind::Drawing);
        assert_eq!(call_kind(&p(0.2, 1.0, -0.6), 16, false, false), CallKind::Drawing);
        assert_eq!(call_kind(&p(0.2, 1.0, -0.6), 9, false, false), CallKind::Improve);
        assert_eq!(call_kind(&p(0.2, 1.0, -0.6), 19, false, false), CallKind::Float);
        // On the river nothing catches up: the same split is a bluff-catcher.
        assert_eq!(call_kind(&p(0.2, 1.0, -0.6), 9, false, true), CallKind::Catcher);
        // Mostly the same hand on the other side: a nine on 8-7-6-5 gained 6.55 by splits, 3.02 from worse hands and paid 1.76.
        assert_eq!(call_kind(&[3.02, 0.0, 0.0, 0.0, 0.0, -1.76, 0.0, 0.0, 6.55], 4, false, true), CallKind::Split);
        assert_eq!(call_kind(&[3.02, 0.0, 0.0, 0.0, 0.0, -0.5, 0.0, 0.0, 1.0], 4, false, true), CallKind::ValueCall);
        // Before the river too: 44 on TsTd9c9h facing half the pot gained 0.82 by splits, 0.49 from hands it trails, and paid 3.20. It
        // was an "underdog call" (results/why_hands_check_2026-12-23, second reading).
        let fours = |draw: f64| [0.0, 0.0, 0.0, draw, 0.0, -3.20, 0.0, 0.0, 0.82];
        for river in [false, true] {
            assert_eq!(call_kind(&fours(0.49), 9, false, river), CallKind::Split);
        }
        assert_eq!(call_kind(&fours(0.49), 9, true, false), CallKind::Split);
        assert_eq!(call_kind(&fours(0.9), 9, false, false), CallKind::Improve);
        // A trace of worse hands changes nothing; where they bring 30 % of the gains, a call that pays a lot catches bluffs.
        let beats = |value: f64| [value, 0.0, 0.0, 0.0, 0.0, -3.20, 0.0, 0.0, 0.82];
        for river in [false, true] {
            assert_eq!(call_kind(&beats(0.01), 9, false, river), CallKind::Split);
            assert_eq!(call_kind(&beats(0.5), 9, false, river), CallKind::Catcher);
        }
        assert_eq!(call_kind(&[0.01, 0.0, 0.0, 0.49, 0.0, -0.40, 0.0, 0.0, 0.50], 21, true, false), CallKind::Split);
    }

    #[test]
    fn play_sometimes_mixes_the_rare_actions_in() {
        let mut rows = vec![vec![1.0, 0.0], vec![0.0, 1.0], vec![0.0, 0.0]];
        play_sometimes(&mut rows, &[2]);
        assert_eq!(rows, vec![vec![0.5, 0.0], vec![0.0, 0.5], vec![0.5, 0.5]]);
    }
}
