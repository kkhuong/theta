//! Play as model (the fitting; theta-api's `postflop_play_as_model` runs it on an open spot): a player model's postflop tendencies locked onto every decision of one player
//! of a solved 2-way spot (theta's kernel), after GTOpen's "Play as model"
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0; docs/using_gtopen.md; ideas only).
//!
//! Each decision of the player is put in its kind (`crate::models::STATS`):
//!
//! - nobody has bet on the street: `cbet` if he made the last raise of the street before (on the
//!   spot's first street: `aggressor`, the preflop raiser), `lead` if the player who did has not
//!   acted yet on this street, `stab` otherwise;
//! - facing one bet: `fold_to_bet`, `raise_vs_bet`; facing a raise: `fold_to_raise`, `reraise`.
//!
//! The model's numbers for the street (else its `any`) are fitted onto the solved strategy. By default ([`Fit::Folds`], since
//! 2026-12-28; the owner: "yes like fold bad hands first", "but obviously blockers and unblockers consideration also
//! important") the folds go to the hands that lose least by folding, combo by combo ([`fit_folds`]), and bets and raises are
//! scaled. By name: bets by EV loss too ([`Fit::Ev`]), or everything scaled ([`Fit::Scale`], W23's fit and the only one until
//! then), where top set folded as gladly as any other hand that called: every hand's betting share is scaled by one factor until the
//! player's range bets the model's share (up: each hand's not-betting share by one factor), all
//! of it on the size nearest the model's usual size (% of the pot); then the fold share of what
//! does not raise likewise. A decision the model has no number for stays free (it adapts).
//! The hands of the solved strategy keep their order, and the locks are suit-symmetric. On the river a hand that nothing the
//! other player holds beats never folds, whatever the model's number (`theta_postflop::unbeaten`): the others make up for it, and
//! where they cannot, `never_folds` in the answer says what was asked and what was reached.

use super::profile::{name_of, named as called, Number, Profile, Stat};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use theta_postflop::solver::decisions::{ActionValues, PastAction, SolvedDecision};
use theta_postflop::{Action, Game};

/// "oop" -> 0, "ip" -> 1.
pub fn player_index(s: &str) -> Result<usize, String> {
    match s.to_ascii_lowercase().as_str() {
        "oop" | "0" => Ok(0),
        "ip" | "1" => Ok(1),
        _ => Err(format!("player \"{s}\": oop or ip")),
    }
}

/// Which of the three kinds of action the fits tell apart: 0 a bet or raise, 1 a check or call, 2 a fold.
pub fn group_of(action: &Action) -> u8 {
    match action {
        Action::Bet(_) => 0,
        Action::Check | Action::Call => 1,
        Action::Fold => 2,
    }
}

/// The share of the pot a bet or raise puts in (`postflop_node`'s pct_pot).
fn pct_of(d: &SolvedDecision, action: usize) -> f64 {
    let inv = d.invested;
    let max = inv[0].max(inv[1]);
    let to_call = max - inv[d.player];
    let to = d.invested_after[action];
    let base = d.pot + inv[0] + inv[1] + to_call;
    if base > 0.0 { (to - max) / base * 100.0 } else { 0.0 }
}

fn street_name(board_len: usize) -> &'static str {
    match board_len {
        3 => "flop",
        4 => "turn",
        _ => "river",
    }
}

/// The kind of a decision (`STATS`) from the line before it.
fn kind_of(player: usize, board_len: usize, line: &[PastAction], first_street: usize, aggressor: Option<usize>) -> &'static str {
    // The last raiser of the street before this one.
    let before = if board_len == first_street {
        aggressor
    } else {
        line.iter().rev().find(|x| x.board_len == board_len - 1 && matches!(x.action, Action::Bet(_))).map(|x| x.player)
    };
    let here: Vec<&PastAction> = line.iter().filter(|x| x.board_len == board_len).collect();
    let bets = here.iter().filter(|x| matches!(x.action, Action::Bet(_))).count();
    match bets {
        0 => match before {
            Some(q) if q == player => "cbet",
            Some(q) if !here.iter().any(|x| x.player == q) => "lead",
            _ => "stab",
        },
        1 => "vs_bet",
        _ => "vs_raise",
    }
}

/// `x`'s share moved toward `target` by one factor (W23's scale fit): from `now` (the range's share).
fn scale(x: f64, now: f64, target: f64) -> f64 {
    if target <= now {
        if now > 0.0 { x * target / now } else { 0.0 }
    } else {
        1.0 - (1.0 - x) * (1.0 - target) / (1.0 - now).max(1e-12)
    }
}

/// What the fit did at a decision where the model says how often the player bets (or raises) but not how big, and the solve had
/// it more rarely: every hand's bets are scaled up on the sizes the solve happened to give them.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeGuess {
    /// How often the range bets or raises here in the solve.
    pub solved: f64,
    /// The share of the player's range that gets here, playing as the model.
    pub reach: f64,
    /// Each betting action (index in the decision's actions): how often the range takes it in the solve, and in the fit.
    pub sizes: Vec<(usize, f64, f64)>,
}

/// Sizes the range takes less often than this in the solve are solver noise: two solves of one spot by different algorithms
/// give them fitted shares more than 2x apart in 35 to 69 % of the turn decisions, 25 % at 3 to 5 %, 8 % at 5 to 7.5 %
/// (results/report_model_fit_2026-12-24, "Sizes from noise"; with bets scaled, as by default still; under [`Fit::Ev`] it misses more, results/model_fit_ev_2026-12-28).
pub const THIN_SHARE: f64 = 0.03;

/// They matter where the fit puts this much of the spot's pot (%) in with them, at a decision of its first street or on all the
/// later streets together (each decision by the player's own reach and its share of the runouts). All 9 spots of 47 whose EV
/// hung on such sizes by more than 2.4 % of the pot are over one of the two (the same results).
pub const THIN_STAKE_PCT: f64 = 5.0;
pub const THIN_LATER_STAKE_PCT: f64 = 50.0;

impl SizeGuess {
    /// The actions whose share the fit scaled up from noise, and how much of the pot (%) it puts in with them (`pct(i)`: action
    /// i's chips, % of the spot's pot).
    pub fn from_noise(&self, pct: impl Fn(usize) -> f64) -> (Vec<usize>, f64) {
        let thin: Vec<&(usize, f64, f64)> = self.sizes.iter().filter(|x| x.1 < THIN_SHARE && x.2 > x.1).collect();
        (thin.iter().map(|x| x.0).collect(), thin.iter().map(|x| self.reach * x.2 * pct(x.0)).sum())
    }
}

/// The [`SizeGuess`] of a decision fitted to `rows` from the solved `avg` without a size; None with one size or none to choose
/// from, or where the model (`told`) bets no more than the solve does. `range`: the player's hands at the root, by weight.
pub fn size_guess(avg: &[f32], rows: &[f32], reach: &[f32], range: f64, groups: &[u8], told: f64) -> Option<SizeGuess> {
    let bets: Vec<usize> = (0..groups.len()).filter(|&i| groups[i] == 0).collect();
    let n = reach.len();
    let total: f64 = reach.iter().map(|&x| x.max(0.0) as f64).sum();
    if bets.len() < 2 || total <= 0.0 {
        return None;
    }
    let share = |rows: &[f32], i: usize| (0..n).map(|h| reach[h].max(0.0) as f64 * rows[i * n + h].max(0.0) as f64).sum::<f64>() / total;
    let sizes: Vec<(usize, f64, f64)> = bets.iter().map(|&i| (i, share(avg, i), share(rows, i))).collect();
    let solved: f64 = sizes.iter().map(|x| x.1).sum();
    (told > solved).then_some(SizeGuess { solved, reach: total / range, sizes })
}

/// The decision of `player` on the street of `board_len` cards after `line` ((token, cards on the board) each) in words, for a
/// warning: "IP after check", "OOP after check, check on the turn".
fn decision_name(player: usize, line: &[(&str, usize)], board_len: usize) -> String {
    let who = if player == 0 { "OOP" } else { "IP" };
    if line.is_empty() {
        return format!("{who}'s first decision");
    }
    let (mut words, mut street, mut bet) = (Vec::new(), line[0].1, false);
    for &(token, cards) in line {
        let new = cards != street;
        if new {
            (street, bet) = (cards, false);
        }
        let word = match token.strip_prefix('b') {
            Some(to) => format!("{} {to}", if std::mem::replace(&mut bet, true) { "raise to" } else { "bet" }),
            None if bet => "call".into(),
            None => "check".into(),
        };
        words.push(if new { format!("{} {word}", street_name(cards)) } else { word });
    }
    let on = if board_len != street { format!(" on the {}", street_name(board_len)) } else { String::new() };
    format!("{who} after {}{on}", words.join(", "))
}

/// The actions of a path (`r:0:c:b75:c:2c:...`) as [`decision_name`]'s line, and the board's cards at its end.
fn line_of(path: &str, first_street: usize) -> (Vec<(&str, usize)>, usize) {
    let mut cards = first_street;
    let mut line = Vec::new();
    for t in path.split(':').skip(2) {
        // A dealt card is a rank and a suit ("2c"); actions are "c", "f" or "b" and an amount.
        if t.len() == 2 && t.ends_with(['c', 'd', 'h', 's']) {
            cards += 1;
        } else {
            line.push((t, cards));
        }
    }
    (line, cards)
}

/// Rare sizes on a later street, over every runout of one line: what [`Tally::Locked`] keeps of each decision.
#[derive(Clone, Copy, Default)]
struct Later {
    /// The pot (%) the fit puts in with them.
    stake: f32,
    /// How much of the player's play gets there, and how often the range takes those sizes there in the solve and in the fit.
    weight: f32,
    solved: f32,
    fitted: f32,
}

/// The locked rows of one decision: `groups[i]` 0 bet/raise, 1 check/call, 2 fold; `avg` the solved strategy (actions x
/// hands), `t_agg` and `t_fold` the model's shares, `size` the action all bets go on (None: as the solve spread them);
/// `kept`: the hands that never fold (empty: none).
#[allow(clippy::too_many_arguments)]
pub fn fit(avg: &[f32], reach: &[f32], nh: usize, groups: &[u8], t_agg: Option<f64>, t_fold: Option<f64>, size: Option<usize>, kept: &[bool]) -> Vec<f32> {
    let kept = |h: usize| kept.get(h).copied().unwrap_or(false);
    let k = groups.len();
    let w: Vec<f64> = {
        let w: Vec<f64> = reach.iter().map(|&x| x.max(0.0) as f64).collect();
        if w.iter().sum::<f64>() > 0.0 { w } else { vec![1.0; nh] }
    };
    let total: f64 = w.iter().sum();
    let s = |i: usize, h: usize| avg[i * nh + h].max(0.0) as f64;
    let agg = |h: usize| (0..k).filter(|&i| groups[i] == 0).map(|i| s(i, h)).sum::<f64>();
    let now_agg = (0..nh).map(|h| w[h] * agg(h)).sum::<f64>() / total;
    let new_agg: Vec<f64> = (0..nh).map(|h| match t_agg { Some(t) if (0..k).any(|i| groups[i] == 0) => scale(agg(h), now_agg, t).clamp(0.0, 1.0), _ => agg(h) }).collect();
    let mut out = vec![0f32; k * nh];
    let has_fold = (0..k).any(|i| groups[i] == 2);
    // The fold share of what does not bet or raise.
    let phi = |h: usize| {
        let f: f64 = (0..k).filter(|&i| groups[i] == 2).map(|i| s(i, h)).sum();
        let c: f64 = (0..k).filter(|&i| groups[i] == 1).map(|i| s(i, h)).sum();
        if !has_fold { 0.0 } else if f + c > 0.0 { f / (f + c) } else { 0.5 }
    };
    let rest: Vec<f64> = (0..nh).map(|h| 1.0 - new_agg[h]).collect();
    let mut fold_share: Vec<f64> = (0..nh).map(|h| if kept(h) { 0.0 } else { phi(h) }).collect();
    if let (Some(f), true) = (t_fold, has_fold) {
        let room: f64 = (0..nh).filter(|&h| !kept(h)).map(|h| w[h] * rest[h]).sum::<f64>();
        let now: f64 = (0..nh).map(|h| w[h] * rest[h] * fold_share[h]).sum::<f64>();
        let want = (f * total).min(room);
        if want <= now {
            let c = if now > 0.0 { want / now } else { 0.0 };
            fold_share.iter_mut().for_each(|x| *x *= c);
        } else {
            let not: f64 = (0..nh).filter(|&h| !kept(h)).map(|h| w[h] * rest[h] * (1.0 - fold_share[h])).sum::<f64>();
            let c = if not > 0.0 { (room - want) / not } else { 0.0 };
            fold_share.iter_mut().enumerate().filter(|(h, _)| !kept(*h)).for_each(|(_, x)| *x = 1.0 - (1.0 - *x) * c);
        }
    }
    for h in 0..nh {
        // Bets and raises: on the model's size, else as the solve spread them.
        let a = agg(h);
        let aggs: Vec<usize> = (0..k).filter(|&i| groups[i] == 0).collect();
        for &i in &aggs {
            let part = match size {
                Some(p) => if i == p { 1.0 } else { 0.0 },
                None if a > 0.0 => s(i, h) / a,
                None => if i == aggs[0] { 1.0 } else { 0.0 },
            };
            out[i * nh + h] = (new_agg[h] * part) as f32;
        }
        let calls: Vec<usize> = (0..k).filter(|&i| groups[i] == 1).collect();
        let folds: Vec<usize> = (0..k).filter(|&i| groups[i] == 2).collect();
        let fold_mass = rest[h] * fold_share[h].clamp(0.0, 1.0);
        let call_mass = rest[h] - fold_mass;
        if let Some(&f) = folds.first() {
            out[f * nh + h] = fold_mass as f32;
        }
        if let Some(&c) = calls.first() {
            out[c * nh + h] += call_mass as f32;
        } else if let Some(&f) = folds.first() {
            out[f * nh + h] += call_mass as f32;
        }
    }
    out
}

/// How the model's numbers are put on the solved strategy.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Folds by smallest EV loss, bets and raises by one factor ([`fit_folds`]).
    Folds,
    /// Bets and raises by smallest EV loss too ([`fit_ev`]). Not the default: an action the solve never takes has no settled EV (where it
    /// never bets, tens lost 6.8 by a bet in one solve and 1.0 in another; results/model_fit_ev_2026-12-28).
    Ev,
    /// Every hand by one factor ([`fit`]).
    Scale,
}

impl Fit {
    pub fn parse(v: &Value) -> Result<Fit, String> {
        match v {
            Value::Null => Ok(Fit::Folds),
            Value::String(s) if s == "folds" => Ok(Fit::Folds),
            Value::String(s) if s == "ev" => Ok(Fit::Ev),
            Value::String(s) if s == "scale" => Ok(Fit::Scale),
            other => Err(format!("fit {other}: \"folds\" (folds by smallest EV loss, bets scaled), \"ev\" (bets by EV loss too) or \"scale\" (every hand by one factor)")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Fit::Folds => "folds",
            Fit::Ev => "ev",
            Fit::Scale => "scale",
        }
    }
}

/// Up to this much of the time a hand has not taken an action: an average over the iterations is never exactly 0, and the proportions
/// among such rests say nothing.
const HARDLY: f64 = 1e-3;

/// Moves `amount` (in range weight) of the hands' `mass` in the order they lose least by it: how much of each hand moves. `loss`: EV lost by
/// moving; `already`: how often the solve plays the hand where it moves to; `band`: the solve's own accuracy in the same units. Hands
/// that gain by moving come first; then those whose two EVs the solve cannot tell apart (`|loss| <= band`), the ones it moves
/// more often itself first (their order by EV would be its noise); then the others, the smallest loss first. A hand that meets nobody
/// comes last. Suit twins move together; the group at the border in part, so that the amount is met.
fn move_least_loss(w: &[f64], mass: &[f64], loss: &[f64], already: &[f64], twin: &[u32], band: f64, amount: f64) -> Vec<f64> {
    let nh = w.len();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut of = vec![usize::MAX; nh];
    for h in (0..nh).filter(|&h| w[h] > 0.0 && mass[h] > 0.0) {
        let t = twin[h] as usize;
        if of[t] == usize::MAX {
            of[t] = groups.len();
            groups.push(Vec::new());
        }
        groups[of[t]].push(h);
    }
    let mean = |g: &[usize], x: &[f64]| g.iter().map(|&h| x[h]).sum::<f64>() / g.len() as f64;
    let mut order: Vec<(u8, f64, f64, usize)> = groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let l = mean(g, loss);
            match () {
                _ if l.is_nan() => (3, 0.0, 0.0, i),
                _ if l < -band => (0, l, 0.0, i),
                _ if l <= band => (1, -mean(g, already), l, i),
                _ => (2, l, 0.0, i),
            }
        })
        .collect();
    order.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then(x.2.total_cmp(&y.2)).then(x.3.cmp(&y.3)));
    let mut left = amount;
    let mut moved = vec![0.0; nh];
    for (.., i) in order {
        if left <= 0.0 {
            break;
        }
        let have: f64 = groups[i].iter().map(|&h| w[h] * mass[h]).sum();
        let share = (left / have).min(1.0);
        groups[i].iter().for_each(|&h| moved[h] = mass[h] * share);
        left -= have * share;
    }
    moved
}

/// How often each hand plays one way (`now`, of at most `room`) for the range to play it `target` of the time (range weight), by smallest EV
/// loss. A hand whose EVs are further apart than the solve's accuracy starts wholly on its better side: what little the solve plays on the
/// other is not converged, and would have it fold beside a worse hand that calls. From there the range moves to the target.
#[allow(clippy::too_many_arguments)]
fn place(w: &[f64], now: &[f64], room: &[f64], loss: &[f64], played: &[f64], twin: &[u32], band: f64, target: f64) -> Vec<f64> {
    let mut x: Vec<f64> = (0..w.len()).map(|h| if loss[h] > band { 0.0 } else if loss[h] < -band { room[h] } else { now[h].min(room[h]) }).collect();
    let have: f64 = w.iter().zip(&x).map(|(w, x)| w * x).sum();
    if target > have {
        let mass: Vec<f64> = room.iter().zip(&x).map(|(r, x)| r - x).collect();
        let moved = move_least_loss(w, &mass, loss, played, twin, band, target - have);
        x.iter_mut().zip(&moved).for_each(|(x, m)| *x += m);
    } else {
        let back: Vec<f64> = loss.iter().map(|l| -l).collect();
        let other: Vec<f64> = played.iter().map(|p| 1.0 - p).collect();
        let moved = move_least_loss(w, &x, &back, &other, twin, band, have - target);
        x.iter_mut().zip(&moved).for_each(|(x, m)| *x -= m);
    }
    x
}

/// What [`fit_ev`] knows of a decision beside the model's numbers.
pub struct Decision<'a> {
    /// The solved strategy (actions x hands), the player's reach, and `groups[i]`: 0 bet or raise, 1 check or call, 2 fold.
    pub avg: &'a [f32],
    pub reach: &'a [f32],
    pub groups: &'a [u8],
    pub worth: &'a ActionValues,
    /// EVs this close are the same to the solve (`worth`'s units).
    pub band: f64,
    /// The hands that never fold (empty: none).
    pub kept: &'a [bool],
}

/// The locked rows of a decision with a number for folds. First the folds (`t_fold` of the range): the hands that lose least by folding
/// fold first, a hand's loss being the best it can go on with (the call or a raise, on `size` where told) over the fold; where the
/// model folds less than the solve the best of the folding hands come back first. Then the raises (`t_agg`), scaled by one factor within
/// what goes on ([`scale`]), on `size`, else as the solve spreads each hand's.
pub fn fit_folds(d: &Decision<'_>, t_agg: Option<f64>, t_fold: f64, size: Option<usize>) -> Vec<f32> {
    let (k, nh) = (d.groups.len(), d.reach.len());
    let w: Vec<f64> = {
        let w: Vec<f64> = d.reach.iter().map(|&x| x.max(0.0) as f64).collect();
        if w.iter().sum::<f64>() > 0.0 { w } else { vec![1.0; nh] }
    };
    let total: f64 = w.iter().sum();
    let s = |i: usize, h: usize| d.avg[i * nh + h].max(0.0) as f64;
    let ev = |i: usize, h: usize| d.worth.ev[i * nh + h];
    let of = |g: u8| (0..k).filter(|&i| d.groups[i] == g).collect::<Vec<usize>>();
    let (bets, calls, folds) = (of(0), of(1), of(2));
    let (Some(&fold), Some(&call)) = (folds.first(), calls.first()) else {
        return fit(d.avg, d.reach, nh, d.groups, t_agg, Some(t_fold), size, d.kept);
    };
    let kept = |h: usize| d.kept.get(h).copied().unwrap_or(false);
    let raised: Vec<f64> = (0..nh).map(|h| bets.iter().map(|&i| s(i, h)).sum()).collect();
    let on = |h: usize| raised[h] + s(call, h);
    // Not what its own mix is worth: a raise that is not converged there would make a hand that calls at a gain fold.
    let best = |h: usize| bets.iter().filter(|&&i| size.is_none_or(|p| p == i)).map(|&i| ev(i, h)).fold(ev(call, h), f64::max);
    let loss: Vec<f64> = (0..nh).map(|h| best(h) - ev(fold, h)).collect();
    let played: Vec<f64> = (0..nh).map(|h| s(fold, h)).collect();
    let room: Vec<f64> = (0..nh).map(|h| !kept(h) as u8 as f64).collect();
    let folded = place(&w, &played, &room, &loss, &played, &d.worth.twin, d.band, t_fold * total);
    // The raises, as a share of what each hand goes on with.
    let share: Vec<f64> = (0..nh).map(|h| if on(h) > HARDLY { raised[h] / on(h) } else { 0.0 }).collect();
    let left: f64 = (0..nh).map(|h| w[h] * (1.0 - folded[h])).sum();
    let now: f64 = (0..nh).map(|h| w[h] * (1.0 - folded[h]) * share[h]).sum::<f64>() / left.max(1e-12);
    let mut out = vec![0f32; k * nh];
    for h in 0..nh {
        let goes_on = (1.0 - folded[h]).clamp(0.0, 1.0);
        let raises = match t_agg {
            Some(t) if !bets.is_empty() => goes_on * scale(share[h], now, (t * total / left.max(1e-12)).min(1.0)).clamp(0.0, 1.0),
            _ => goes_on * share[h],
        };
        for (j, &i) in bets.iter().enumerate() {
            let part = match size {
                Some(p) => (i == p) as u8 as f64,
                None if raised[h] > 0.0 => s(i, h) / raised[h],
                None => (j == 0) as u8 as f64,
            };
            out[i * nh + h] = (raises * part) as f32;
        }
        out[fold * nh + h] = folded[h] as f32;
        out[call * nh + h] = (goes_on - raises) as f32;
    }
    out
}

/// The locked rows of a decision by smallest EV loss, bets too. First how often the range bets or raises (`t_agg`): bets given up by the hands that
/// lose least by it, or taken up by them, each hand's bets on `size`, else as the solve spreads that hand's (a hand that hardly bets: as it
/// spreads the range's). Then, of what does not bet, the folds (`t_fold`) in the same way: calls that lose least by a fold fold first, and
/// where the model folds less than the solve the best of the folding hands come back first. Hands whose two EVs the solve cannot tell apart
/// keep its mix where the target does not need them.
pub fn fit_ev(d: &Decision<'_>, t_agg: Option<f64>, t_fold: Option<f64>, size: Option<usize>) -> Vec<f32> {
    let (k, nh) = (d.groups.len(), d.reach.len());
    let w: Vec<f64> = {
        let w: Vec<f64> = d.reach.iter().map(|&x| x.max(0.0) as f64).collect();
        if w.iter().sum::<f64>() > 0.0 { w } else { vec![1.0; nh] }
    };
    let total: f64 = w.iter().sum();
    let s = |i: usize, h: usize| d.avg[i * nh + h].max(0.0) as f64;
    let ev = |i: usize, h: usize| d.worth.ev[i * nh + h];
    let of = |g: u8| (0..k).filter(|&i| d.groups[i] == g).collect::<Vec<usize>>();
    let (bets, calls, folds) = (of(0), of(1), of(2));
    let sum = |is: &[usize], h: usize| is.iter().map(|&i| s(i, h)).sum::<f64>();
    let kept = |h: usize| d.kept.get(h).copied().unwrap_or(false);
    // Where a hand's bets go.
    let range: Vec<f64> = bets.iter().map(|&i| (0..nh).map(|h| w[h] * s(i, h)).sum::<f64>()).collect();
    let range_bets: f64 = range.iter().sum();
    let spread = |j: usize, h: usize| match size {
        Some(p) => (bets[j] == p) as u8 as f64,
        None => {
            let own = sum(&bets, h);
            if own > HARDLY { s(bets[j], h) / own } else if range_bets > 0.0 { range[j] / range_bets } else { (j == 0) as u8 as f64 }
        }
    };
    let ev_bet = |h: usize| (0..bets.len()).filter(|&j| spread(j, h) > 0.0).map(|j| spread(j, h) * ev(bets[j], h)).sum::<f64>();
    let ev_call = |h: usize| calls.first().map_or(f64::NEG_INFINITY, |&i| ev(i, h));
    let ev_fold = |h: usize| if kept(h) { f64::NEG_INFINITY } else { folds.first().map_or(f64::NEG_INFINITY, |&i| ev(i, h)) };
    let ev_rest = |h: usize| if ev_call(h).is_nan() { f64::NAN } else { ev_call(h).max(ev_fold(h)) };
    let each = |f: &dyn Fn(usize) -> f64| (0..nh).map(f).collect::<Vec<f64>>();
    // Bets and raises.
    let mut agg = each(&|h| sum(&bets, h).min(1.0));
    if let (Some(t), false) = (t_agg, bets.is_empty()) {
        let loss = each(&|h| ev_rest(h) - ev_bet(h));
        agg = place(&w, &agg, &vec![1.0; nh], &loss, &agg, &d.worth.twin, d.band, t * total);
    }
    // Folds, of what does not bet.
    let rest = each(&|h| 1.0 - agg[h]);
    let mut fold = each(&|h| {
        let (f, c) = (sum(&folds, h), sum(&calls, h));
        rest[h] * if folds.is_empty() || kept(h) { 0.0 } else if f + c > HARDLY { f / (f + c) } else { (ev_fold(h) > ev_call(h)) as u8 as f64 }
    });
    if let (Some(t), false) = (t_fold, folds.is_empty()) {
        let room = each(&|h| if kept(h) { 0.0 } else { rest[h] });
        let loss = each(&|h| ev_call(h) - ev(folds[0], h));
        fold = place(&w, &fold, &room, &loss, &each(&|h| sum(&folds, h)), &d.worth.twin, d.band, t * total);
    }
    let mut out = vec![0f32; k * nh];
    for h in 0..nh {
        for (j, &i) in bets.iter().enumerate() {
            out[i * nh + h] = (agg[h] * spread(j, h)) as f32;
        }
        let f = fold[h].clamp(0.0, rest[h]);
        if let Some(&i) = folds.first() {
            out[i * nh + h] = f as f32;
        }
        if let Some(&i) = calls.first().or(folds.first()) {
            out[i * nh + h] += (rest[h] - f) as f32;
        }
    }
    out
}

/// Why a number of folds was not reached (every tool's answer that aims at one).
pub const NEVER_FOLDS: &str = "on the river a hand that nothing in the other player's range beats never folds";

/// What a model's lock is (`postflop_locks`' `model`).
#[derive(Serialize)]
pub struct Fitted {
    pub player: &'static str,
    pub player_index: usize,
    pub model: String,
    pub kind: String,
    /// Decisions locked, and those left free for want of a number.
    pub decisions: usize,
    pub free: usize,
    pub aggressor: Option<&'static str>,
    pub by_kind: BTreeMap<&'static str, usize>,
    /// The model's numbers that were used, by "street.name": value, evidence and hands they came from.
    pub evidence: Map<String, Value>,
    pub fit: &'static str,
    pub frequencies: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sizes_from_noise: Option<Noise>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub never_folds: Option<NeverFolds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over_100: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// Where the model names no size and the solve hardly took the ones scaled up, in %.
#[derive(Serialize)]
pub struct Noise {
    /// Of the spot's first street.
    decisions: Vec<NoisyDecision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    later_streets: Option<LaterNoise>,
}

#[derive(Serialize)]
struct NoisyDecision {
    decision: String,
    action: &'static str,
    solved_pct: f64,
    told_pct: f64,
    reach: f64,
    sizes: Vec<NoisySize>,
    /// The number that would settle it.
    set: Stat,
}

#[derive(Serialize)]
struct NoisySize {
    pct_pot: f64,
    solved_pct: f64,
    model_pct: f64,
    from_noise: bool,
}

/// The line that puts the most in with such sizes stands for the rest.
#[derive(Serialize)]
struct LaterNoise {
    pct_pot_in: f64,
    most_at: String,
    solved_pct: f64,
    model_pct: f64,
    set: Stat,
}

/// Decisions where the folds asked for were out of reach: how many, and the worst.
#[derive(Serialize)]
pub struct NeverFolds {
    pub decisions: usize,
    pub at: String,
    pub asked: f64,
    pub reached: f64,
    why: &'static str,
}

/// Locks `profile`'s postflop tendencies onto every decision of player `p` (0 OOP, 1 IP) of `game` (theta's
/// kernel), each node fitted from the solved strategy, except the paths `keep` names (the user's own locks).
/// `aggressor`: who made the last raise before the spot's first street (`first_street`: the board's cards
/// at the root); `streets`: only these. Returns the model's description (`postflop_locks`' `model`).
pub fn lock_model(
    game: &mut Game,
    p: usize,
    profile: &Profile,
    aggressor: Option<usize>,
    streets: Option<&[String]>,
    first_street: usize,
    keep: &(dyn Fn(&str) -> bool + Sync),
    how: Fit,
) -> Result<Fitted, String> {
    let post = &profile.postflop;
    let stat = |street: &str, name: Stat| -> Option<&Number> { [street, "any"].into_iter().find_map(|s| post.of(s)?.of(&name)) };
    let root_pot = game.cfg.pot;
    let hands = [game.t.hands[p].clone(), game.t.hands[1 - p].clone()];
    let range: f64 = game.t.weights[p].iter().map(|&x| x.max(0.0) as f64).sum();
    // EVs closer than what the solve leaves the worse-off player to gain per hand are one to it.
    let band = if how != Fit::Scale { game.gains(theta_runtime::gains::Rule::Worst, true).gain.iter().fold(0.0f64, |m, &g| m.max(g)) } else { 0.0 };
    // The fit of one decision, on many threads at once (theta-postflop walks the deals in parallel): it keeps no
    // counters, its tally goes in the note and is counted below in walk order.
    let f = |n: &SolvedDecision| -> (Option<Vec<f32>>, Tally) {
        let (avg, reach, board_len) = (n.strategy, n.reach, n.board.len());
        let street = street_name(board_len);
        if streets.is_some_and(|s| !s.iter().any(|x| x == street)) {
            return (None, Tally::Skipped);
        }
        let kind = kind_of(n.player, board_len, n.line, first_street, aggressor);
        let (agg_key, fold_key, size_key) = keys_of(kind);
        let t_agg = stat(street, agg_key);
        let t_fold = fold_key.and_then(|k| stat(street, k));
        if t_agg.is_none() && t_fold.is_none() {
            return (None, Tally::Free);
        }
        let nh = reach.len();
        let groups: Vec<u8> = n.actions.iter().map(group_of).collect();
        let size = stat(street, size_key).or_else(|| stat(street, Stat::BetSizePct)).map(|x| x.value).and_then(|want| {
            (0..groups.len()).filter(|&i| groups[i] == 0).min_by(|&a, &b| {
                // All-in only when it is the nearest size: a size beyond the stack is all-in's own.
                let pa = pct_of(n, a);
                let pb = pct_of(n, b);
                (pa - want).abs().total_cmp(&(pb - want).abs())
            })
        });
        let kept = if board_len == 5 && groups.contains(&2) {
            theta_postflop::unbeaten::unbeaten(n.board, &hands[0], hands[1].iter().zip(n.other_reach).map(|(&h, &w)| (h, w as f64)))
        } else {
            Vec::new()
        };
        let (agg, fold) = (t_agg.map(|x| x.value), t_fold.map(|x| x.value));
        let decision = |worth| Decision { avg, reach, groups: &groups, worth, band, kept: &kept };
        let rows = match (how, fold) {
            (Fit::Ev, _) => fit_ev(&decision(&(n.action_values)()), agg, fold, size),
            (Fit::Folds, Some(f)) if groups.contains(&2) => fit_folds(&decision(&(n.action_values)()), agg, f, size),
            _ => fit(avg, reach, nh, &groups, agg, fold, size, &kept),
        };
        // How far short of the model's folds they leave it.
        let short = match &t_fold {
            Some(t) if (0..nh).any(|h| kept.get(h) == Some(&true) && reach[h] > 0.0) => {
                let fold = groups.iter().position(|&g| g == 2).expect("a fold");
                let total: f64 = reach.iter().map(|&x| x as f64).sum();
                (t.value - (0..nh).map(|h| reach[h] as f64 * rows[fold * nh + h] as f64).sum::<f64>() / total) as f32
            }
            _ => 0.0,
        };
        // No size told, and sizes the solve hardly took scaled up: said, not guessed over.
        let (mut named, mut later) = (None, Later::default());
        if let (None, Some(t)) = (size, &t_agg) {
            if let Some(g) = size_guess(avg, &rows, reach, range, &groups, t.value) {
                // In % of the spot's pot; the later streets' by the share of the runouts too.
                let max = n.invested[0].max(n.invested[1]);
                let chips = |i: usize| (n.invested_after[i] - max) / root_pot * 100.0;
                let (noise, stake) = g.from_noise(chips);
                let of = |x: f64| (x * 1e4).round() / 1e2;
                if board_len == first_street && stake >= THIN_STAKE_PCT {
                    let sizes = g.sizes.iter()
                        .map(|&(i, a, b)| NoisySize { pct_pot: pct_of(n, i).round(), solved_pct: of(a), model_pct: of(b), from_noise: noise.contains(&i) })
                        .collect();
                    let (line, _) = line_of(n.path, first_street);
                    named = Some(Box::new(NoisyDecision {
                        decision: decision_name(n.player, &line, board_len), action: if kind.starts_with("vs_") { "raises" } else { "bets" },
                        solved_pct: of(g.solved), told_pct: of(t.value), reach: (g.reach * 1e3).round() / 1e3, sizes, set: size_key,
                    }));
                } else if board_len > first_street && !noise.is_empty() {
                    let sum = |f: fn(&(usize, f64, f64)) -> f64| g.sizes.iter().filter(|x| noise.contains(&x.0)).map(f).sum::<f64>();
                    later = Later { stake: (stake * n.runouts) as f32, weight: (g.reach * n.runouts) as f32, solved: sum(|x| x.1) as f32, fitted: sum(|x| x.2) as f32 };
                }
            }
        }
        (Some(rows), Tally::Locked { kind, street, named, later, short })
    };
    let notes = game.lock_decisions(p, keep, &f)?;
    // Sorted: the JSON lists the kinds in one order on every run (a HashMap's order changed from process to process).
    let mut by_kind: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut free = 0usize;
    // The model's numbers used (value, evidence, hands they came from), in the order the walk met them.
    let mut evidence: Map<String, Value> = Map::new();
    let mut met: Vec<(&str, &str)> = Vec::new();
    // Sizes from solver noise: each decision of the first street, each line of the later ones.
    let mut named = Vec::<NoisyDecision>::new();
    let mut later: BTreeMap<(String, Stat), [f64; 4]> = BTreeMap::new();
    let mut paths = notes.locked.iter();
    // Decisions where the folds asked for were out of reach: how many, and the worst (by how much, where, asked).
    let mut short = (0usize, 0f32, String::new(), 0f64);
    for note in notes.notes {
        match note {
            Tally::Skipped => {}
            Tally::Free => free += 1,
            Tally::Locked { kind, street, named: at, later: x, short: s } => {
                named.extend(at.map(|at| *at));
                let path = paths.next().expect("one path a locked decision");
                if s > 0.005 {
                    short.0 += 1;
                    if s > short.1 {
                        short.1 = s;
                        short.2 = path.clone();
                        short.3 = keys_of(kind).1.and_then(|k| stat(street, k)).map_or(0.0, |x| x.value);
                    }
                }
                if x.stake > 0.0 {
                    // One entry a line, over its runouts.
                    let (line, cards) = line_of(path, first_street);
                    let set = keys_of(kind).2;
                    let e = later.entry((decision_name(p, &line, cards), set)).or_insert([0.0f64; 4]);
                    for (e, x) in e.iter_mut().zip([x.stake, x.weight, x.solved * x.weight, x.fitted * x.weight]) {
                        *e += x as f64;
                    }
                }
                if !met.contains(&(street, kind)) {
                    met.push((street, kind));
                    let (agg_key, fold_key, _) = keys_of(kind);
                    for k in [Some(agg_key), fold_key].into_iter().flatten() {
                        if let Some(x) = stat(street, k) {
                            evidence.entry(format!("{street}.{}", name_of(k))).or_insert(json!({"value": x.value, "evidence": x.evidence, "n": x.n}));
                        }
                    }
                }
                let label = match kind {
                    "vs_bet" => "facing a bet",
                    "vs_raise" => "facing a raise",
                    k => k,
                };
                *by_kind.entry(label).or_default() += 1;
            }
        }
    }
    let who = |p: usize| if p == 0 { "OOP" } else { "IP" };
    let mut info = Fitted {
        player: who(p), player_index: p, model: profile.name.clone(), kind: profile.kind.clone(), decisions: notes.locked.len(), free, aggressor: aggressor.map(who), by_kind, evidence,
        fit: how.name(), frequencies: "the model's, not the solve's", size_warning: None, sizes_from_noise: None, never_folds: None, over_100: None, warning: None,
    };
    let stake: f64 = later.values().map(|x| x[0]).sum();
    if !named.is_empty() || stake >= THIN_LATER_STAKE_PCT {
                let most = later.into_iter().max_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        let later_streets = most.filter(|_| stake >= THIN_LATER_STAKE_PCT).map(|((most_at, set), [_, weight, solved, fitted])| {
            let of = |x: f64| (x / weight * 1e4).round() / 1e2;
            LaterNoise { pct_pot_in: stake.round(), most_at, solved_pct: of(solved), model_pct: of(fitted), set }
        });
        let noise = Noise { decisions: named, later_streets };
        info.size_warning = Some(size_warning(&noise));
        info.sizes_from_noise = Some(noise);
    }
    if short.0 > 0 {
        let of = |x: f64| (x * 1e4).round() / 1e4;
        info.never_folds = Some(NeverFolds { decisions: short.0, at: short.2, asked: of(short.3), reached: of(short.3 - short.1 as f64), why: NEVER_FOLDS });
    }
    // (A street's own number beside one of "any": each profile adds up by itself.)
    let over: Vec<String> = met.iter().filter_map(|&(street, kind)| {
        let (agg_key, fold_key, _) = keys_of(kind);
        let (agg, fold) = (stat(street, agg_key)?.value, stat(street, fold_key?)?.value);
        (agg + fold > 1.0 + 1e-3).then(|| format!("{street}: {} {:.0} % and {} {:.0} % are more than 100 %, the raises get what the folds leave", fold_key.map(name_of).unwrap_or_default(), fold * 100.0, name_of(agg_key), agg * 100.0))
    }).collect();
    if !over.is_empty() {
        info.over_100 = Some(over.join("; "));
    }
    Ok(info)
}

/// The warning of `sizes_from_noise` (`lock_model`): where the fit scaled sizes up from solver noise, how little the solve took
/// them there, and what to give the model.
fn size_warning(noise: &Noise) -> String {
    let mut set: Vec<String> = Vec::new();
    let mut said: Vec<String> = Vec::new();
    for d in &noise.decisions {
        let sizes: Vec<String> = d.sizes.iter().filter(|s| s.from_noise)
            .map(|s| format!("{}% of the pot {}% of the time in the solve, {}% as the model", s.pct_pot, s.solved_pct, s.model_pct)).collect();
        said.push(format!("{} {} {}% of the time in the solve and {}% as the model, which has no size: {}, scaled up from solver noise", d.decision, d.action, d.solved_pct, d.told_pct, sizes.join("; ")));
        set.push(name_of(d.set));
    }
    if let Some(later) = &noise.later_streets {
        said.push(format!("On later streets sizes taken under {}% of the time in the solve are scaled up from solver noise and put {}% of the pot in, most of it {} ({}% of the time in the solve, {}% as the model)",
                          THIN_SHARE * 100.0, later.pct_pot_in, later.most_at, later.solved_pct, later.model_pct));
        set.push(name_of(later.set));
    }
    set.sort_unstable();
    set.dedup();
    format!("{}. The EVs depend on it: give the model a {}", said.join(". "), set.join(" and a "))
}

/// What the fit did at one decision (`lock_model`'s note): outside the streets asked for, no number for it (left
/// free), or locked. One is kept for every decision until the walk ends: small (no text; the memory plan counts it,
/// theta-postflop `estimate::decision_lock_bytes`).
enum Tally {
    Skipped,
    Free,
    /// Sizes from solver noise ([`SizeGuess::from_noise`]): `named` on the spot's first street, `later` after it.
    Locked { kind: &'static str, street: &'static str, named: Option<Box<NoisyDecision>>, later: Later,
             /// By how much of the range the hands that never fold keep it under the model's folds.
             short: f32 },
}

/// The profile's keys for a kind of decision: how often the player bets or raises, folds, and how big.
fn keys_of(kind: &'static str) -> (Stat, Option<Stat>, Stat) {
    match kind {
        "vs_bet" => (Stat::RaiseVsBet, Some(Stat::FoldToBet), Stat::RaiseSizePct),
        "vs_raise" => (Stat::Reraise, Some(Stat::FoldToRaise), Stat::RaiseSizePct),
        first => (called(first).expect("a first bet is a c-bet, a lead or a stab"), None, Stat::BetSizePct),
    }
}

/// Removes the model's locks of player `p` (the paths `keep` names stay); how many decisions were unlocked.
pub fn unlock_model(game: &mut Game, p: usize, keep: &dyn Fn(&str) -> bool) -> usize {
    game.unlock_decisions(p, keep)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree with its suit twins left out and the same tree written out in full get the same nodelocks: twins fold together, and the
    /// border falls on the same hands.
    #[test]
    fn a_reduced_tree_and_the_full_one_are_fitted_alike() {
        use theta_postflop::cards::parse_board;
        use theta_postflop::range::Range;
        use theta_postflop::solver::BuildOptions;
        for (board, how) in [("Kh7d2c5h", Fit::Folds), ("9s8s4d4s", Fit::Folds), ("Kh7d2c5h", Fit::Ev), ("9s8s4d4s", Fit::Ev)] {
            let build = || {
                let mut cfg = theta_postflop::tree::TreeConfig { board: parse_board(board).unwrap(), pot: 20.0, eff_stack: 40.0, cap: 2, ..Default::default() };
                for sizes in cfg.sizes.iter_mut().flatten() {
                    sizes.bet = vec![50.0];
                    sizes.raise = vec![100.0];
                }
                let range = |r: &str| Range::parse(r).unwrap();
                let (oop, ip) = (range("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s"), range("AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s"));
                let mut g = Game::with_options(cfg, [&oop, &ip], BuildOptions { compressed: false, isomorphic: true }).unwrap();
                (0..80).for_each(|_| g.iterate());
                g
            };
            let (mut reduced, mut full) = (build(), build());
            full.expand_isomorphic();
            let v = |x: f64| json!({"value": x, "evidence": "estimated"});
            let profile = super::super::normalize(&json!({"postflop": {"any": {"fold_to_bet": v(0.75), "raise_vs_bet": v(0.05), "stab": v(0.35), "cbet": v(0.35), "lead": v(0.1)}}}), "m").unwrap();
            for g in [&mut reduced, &mut full] {
                lock_model(g, 1, &profile, None, None, board.len() / 2, &|_| false, how).unwrap();
            }
            let mut seen = 0;
            for path in ["r:0:c", "r:0:b10", "r:0:c:b10:c:2s:c", "r:0:c:b10:c:2d:b20", "r:0:c:c:Ac:b10", "r:0:c:c:As:b10"] {
                let (Ok((p, a)), Ok((_, b))) = (reduced.strategy_at(path), full.strategy_at(path)) else { continue };
                assert_eq!(p, 1);
                seen += 1;
                let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
                assert!(worst < 2e-3, "{board} {path}: {worst}");
            }
            assert!(seen >= 4, "{board}: {seen} decisions compared");
        }
    }

    #[test]
    fn kinds_of_decisions() {
        let l = |v: &[(usize, Action, usize)]| v.iter().map(|&(player, action, board_len)| PastAction { player, action, board_len }).collect::<Vec<_>>();
        let (check, bet) = (Action::Check, Action::Bet);
        // Flop, IP raised preflop: OOP's first decision is a lead spot, IP's after a check a c-bet.
        assert_eq!(kind_of(0, 3, &l(&[]), 3, Some(1)), "lead");
        assert_eq!(kind_of(1, 3, &l(&[(0, check, 3)]), 3, Some(1)), "cbet");
        assert_eq!(kind_of(0, 3, &l(&[(0, check, 3), (1, bet(10.0), 3)]), 3, Some(1)), "vs_bet");
        assert_eq!(kind_of(1, 3, &l(&[(0, check, 3), (1, bet(10.0), 3), (0, bet(30.0), 3)]), 3, Some(1)), "vs_raise");
        // Turn after IP bet and OOP called: IP again the aggressor; OOP leads.
        let flop = [(0, check, 3), (1, bet(10.0), 3), (0, Action::Call, 3)];
        assert_eq!(kind_of(0, 4, &l(&flop), 3, Some(1)), "lead");
        // Turn after the flop checked through: no aggressor, both stab.
        let checked = [(0, check, 3), (1, check, 3)];
        assert_eq!(kind_of(0, 4, &l(&checked), 3, Some(1)), "stab");
        assert_eq!(kind_of(1, 4, &l(&[(0, check, 3), (1, check, 3), (0, check, 4)]), 3, Some(1)), "stab");
    }

    #[test]
    fn decisions_in_words() {
        let at = |path: &str, first: usize, player: usize| {
            let (line, cards) = line_of(path, first);
            decision_name(player, &line, cards)
        };
        assert_eq!(at("r:0", 3, 0), "OOP's first decision");
        assert_eq!(at("r:0:c", 3, 1), "IP after check");
        assert_eq!(at("r:0:c:b75", 3, 0), "OOP after check, bet 75");
        assert_eq!(at("r:0:c:c:2c", 3, 0), "OOP after check, check on the turn");
        assert_eq!(at("r:0:b33:b99:c:Th:c", 3, 1), "IP after bet 33, raise to 99, call, turn check");
        assert_eq!(at("r:0:c:c:2c:c:b10:c:As", 3, 0), "OOP after check, check, turn check, bet 10, call on the river");
    }

    /// The share the fit started from and the sizes it gave: only where there is a choice of sizes and the model bets more.
    #[test]
    fn size_guesses() {
        // Two hands, check / bet 33 / bet 75: the first bets 1 % on the big size, the second never.
        let avg = vec![0.99, 1.0, /* b33 */ 0.0, 0.0, /* b75 */ 0.01, 0.0];
        let (reach, groups) = ([1.0, 1.0], [1, 0, 0]);
        let rows = fit(&avg, &reach, 2, &groups, Some(0.5), None, None, &[]);
        let g = size_guess(&avg, &rows, &reach, 4.0, &groups, 0.5).unwrap();
        assert!((g.solved - 0.005).abs() < 1e-6 && g.reach == 0.5, "{g:?}");
        // The hand that never bets goes on the first size, the other stays on its own.
        assert!(g.sizes[0].0 == 1 && (g.sizes[0].2 - 0.2487).abs() < 1e-3 && (g.sizes[1].2 - 0.2513).abs() < 1e-3, "{g:?}");
        let (noise, stake) = g.from_noise(|i| [0.0, 33.0, 75.0][i]);
        assert!(noise == [1, 2] && (stake - 0.5 * (0.2487 * 33.0 + 0.2513 * 75.0)).abs() < 0.1, "{noise:?} {stake}");
        // A size taken often enough is not noise, whatever the other one is.
        let often = SizeGuess { solved: 0.13, reach: 1.0, sizes: vec![(1, 0.1299, 0.55), (2, 0.0001, 0.05)] };
        let (noise, stake) = often.from_noise(|i| [0.0, 75.0, 1091.0][i]);
        assert!(noise == [2] && (stake - 54.55).abs() < 1e-9);
        assert_eq!(size_guess(&avg, &rows, &reach, 4.0, &groups, 0.001), None, "the solve bets more");
        assert_eq!(size_guess(&avg[..4], &rows[..4], &reach, 4.0, &groups[..2], 0.5), None, "one size");
        assert_eq!(size_guess(&avg, &rows, &[0.0; 2], 4.0, &groups, 0.5), None, "never there");
    }

    #[test]
    fn fit_hits_the_numbers() {
        // Three hands, check / bet 33 / bet 75.
        let nh = 3;
        let avg = vec![0.5, 0.9, 0.2, /* b33 */ 0.3, 0.1, 0.0, /* b75 */ 0.2, 0.0, 0.8];
        let reach = vec![1.0, 2.0, 1.0];
        let out = fit(&avg, &reach, nh, &[1, 0, 0], Some(0.7), None, Some(2), &[]);
        let bet: f64 = (0..nh).map(|h| reach[h] as f64 * (out[nh + h] + out[2 * nh + h]) as f64).sum::<f64>() / 4.0;
        assert!((bet - 0.7).abs() < 1e-5, "{bet}");
        assert!((0..nh).all(|h| out[nh + h] == 0.0), "all on the nearest size");
        // Facing a bet: fold / call / raise.
        let avg = vec![0.6, 0.1, 0.3, 0.3, 0.8, 0.3, 0.1, 0.1, 0.4];
        let out = fit(&avg, &reach, nh, &[2, 1, 0], Some(0.05), Some(0.6), None, &[]);
        let share = |i: usize| (0..nh).map(|h| reach[h] as f64 * out[i * nh + h] as f64).sum::<f64>() / 4.0;
        assert!((share(2) - 0.05).abs() < 1e-5 && (share(0) - 0.6).abs() < 1e-5, "{} {}", share(0), share(2));
        for h in 0..nh {
            assert!(((0..3).map(|i| out[i * nh + h]).sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }
}
