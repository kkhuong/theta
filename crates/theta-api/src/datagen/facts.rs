//! The rules every solve's outputs keep, checked from the record's own numbers and never from what it claims: a wrong label
//! must be found here, before it is written and before it is trained on.

use super::arrays;
use super::form::{Spot, View};
use super::record::Refusal;
use super::solve::{Decision, Outputs};
use theta_preflop::hands::{combos, ComboTables};

/// Decodes an f32 array of `n` values.
fn arr(s: &str, n: usize, what: &str) -> Result<Vec<f32>, Refusal> {
    let v = arrays::to_f32s(s).map_err(|e| Refusal::Schema(format!("{what}: {e}")))?;
    if v.len() == n { Ok(v) } else { Err(Refusal::Schema(format!("{what}: {} values, {n} expected", v.len()))) }
}

/// One player's values: what a record stores per combo.
struct Values {
    ev: Vec<f32>,
    checkdown: Vec<f32>,
    br: Vec<f32>,
    snap: Vec<f32>,
    chip_ev: Option<Vec<f32>>,
}

/// A spot as these rules read it.
struct Read {
    v: View,
    /// By player: what losing the pot leaves and winning it adds, in the unit of the prizes (chips: 0 and the pot).
    worth: Vec<(f64, f64)>,
    /// % of the pot.
    target: f64,
}

impl Read {
    fn of(s: &Spot, o: &Outputs) -> Result<Read, Refusal> {
        let v = s.view().map_err(Refusal::Schema)?;
        let worth = match s.run.as_ref().and_then(|r| r.pot_worth.as_ref()) {
            Some(w) => w.lose_win().into_iter().map(|[lose, win]| (lose, win - lose)).collect(),
            None => vec![(0.0, v.pot); v.weights.len()],
        };
        // (Imported data say themselves whether they reached their target.)
        let target = s.run.as_ref().map_or(if o.converged { f64::INFINITY } else { 0.0 }, |r| r.target.accuracy_pct);
        Ok(Read { v, worth, target })
    }

    fn chips(&self) -> bool {
        self.v.payoff == "chip"
    }
}

pub fn check_outputs(s: &Spot, o: &Outputs, import: bool) -> Result<(), Refusal> {
    let i = &Read::of(s, o)?;
    if o.players.len() != i.v.weights.len() {
        return Err(Refusal::Schema(format!("outputs for {} players, the list has {}", o.players.len(), i.v.weights.len())));
    }
    if !o.exploitability_pct.is_finite() || o.exploitability_pct < 0.0 {
        return Err(Refusal::NanLabel(format!("exploitability {} % of the pot", o.exploitability_pct)));
    }
    if o.converged && o.exploitability_pct > i.target * (1.0 + 1e-9) {
        return Err(Refusal::AboveTarget(format!("converged at {} % of the pot, target {} %", o.exploitability_pct, i.target)));
    }
    if import || o.level == "class" {
        return class_level(i, o, import);
    }
    let board = arrays::board_cards(&i.v.board).map_err(Refusal::Schema)?;
    let order = arrays::unblocked_combos(&board);
    let n = order.len();
    if o.level != "combo" || o.n != n || o.combo_order != "theta-cards-v1" {
        return Err(Refusal::Schema(format!("outputs: level combo, {n} combos in theta-cards-v1 order expected")));
    }
    if o.converged != (o.exploitability_pct <= i.target * (1.0 + 1e-9)) {
        return Err(Refusal::Invariant(format!("not converged at {} % of the pot, target {} %", o.exploitability_pct, i.target)));
    }
    if o.curve.last().map(|c| c.0) != Some(o.iterations) || o.curve.last().is_none_or(|c| (c.1 - o.exploitability_pct).abs() > 1e-9 * (1.0 + c.1.abs())) {
        return Err(Refusal::Invariant("the last check of the curve is not the solve's end".into()));
    }
    let weights: Vec<Vec<f64>> = i.v.weights.iter().map(|w| order.iter().map(|&c| w[c] as f64).collect()).collect();
    let mut values = Vec::new();
    for (p, po) in o.players.iter().enumerate() {
        let need = |x: &Option<String>, what: &str| x.clone().ok_or_else(|| Refusal::Schema(format!("player {p}: {what} missing")));
        if i.chips() == po.chip_ev.is_some() {
            return Err(Refusal::Schema("chip_ev: under prizes only, and always there".into()));
        }
        let v = Values {
            ev: arr(&po.ev, n, "ev")?,
            checkdown: arr(&po.checkdown, n, "checkdown")?,
            br: arr(&need(&po.br, "br")?, n, "br")?,
            snap: arr(&need(&po.snap, "snap")?, n, "snap")?,
            chip_ev: po.chip_ev.as_ref().map(|c| arr(c, n, "chip_ev")).transpose()?,
        };
        bounds(i, p, &v, &weights[p], &order)?;
        if !(po.ev_total.is_finite() && po.checkdown_total.is_finite() && po.gain.is_finite()) {
            return Err(Refusal::NanLabel(format!("player {p}: a total is not finite")));
        }
        values.push(v);
    }
    totals(i, o, &values, &weights, &order)?;
    decisions(i, o, &values, &weights, n)?;
    twins(i, o, &board, &order)
}

/// Every value finite where the player has the combo and absent where not, no best response below its EV, and nothing outside
/// what the stacks and prizes allow.
fn bounds(i: &Read, p: usize, v: &Values, w: &[f64], order: &[usize]) -> Result<(), Refusal> {
    let pot = i.v.pot;
    let name = |k: usize| format!("player {p} combo {}", arrays::combo_name(order[k]));
    let (chips, icm) = (i.chips(), i.v.payoff == "icm");
    let me = i.v.behind[p];
    let others = || i.v.behind.iter().enumerate().filter(|(q, _)| *q != p).map(|(_, b)| *b);
    // The most a hand can win from the others beyond the pot: what each can match of its own stack.
    let most: f64 = others().map(|b| b.min(me)).sum();
    let behind = others().fold(0.0, f64::max).min(me);
    let top = i.v.payouts.iter().copied().fold(0.0, f64::max);
    // Under prizes a lost pot is worth more or less by who wins it: with three and more players the values count from the next player winning it.
    let slack = if chips || i.v.weights.len() == 2 { 0.0 } else { 0.3 * pot };
    for k in 0..w.len() {
        let all = [v.ev[k], v.checkdown[k], v.br[k], v.snap[k], v.chip_ev.as_ref().map_or(v.ev[k], |c| c[k])].map(|x| x as f64);
        if w[k] <= 0.0 {
            if all.iter().any(|x| !x.is_nan()) {
                return Err(Refusal::Invariant(format!("{}: a value for a combo outside the range", name(k))));
            }
            continue;
        }
        if !all.iter().all(|x| x.is_finite()) {
            return Err(Refusal::NanLabel(format!("{}: a value is not finite", name(k))));
        }
        let [ev, down, br, ..] = all;
        let tol = 1e-4 * pot + 1e-6 * ev.abs();
        if br < ev - tol {
            return Err(Refusal::Invariant(format!("{}: best response {br} below the EV {ev}", name(k))));
        }
        if chips && !(-behind - tol..=pot + most + tol).contains(&ev) {
            return Err(Refusal::Invariant(format!("{}: EV {ev} outside [-{behind}, {}]", name(k), pot + most)));
        }
        if icm {
            // Nobody ends with less than nothing or more than the first prize.
            let (lose, swing) = i.worth[p];
            let prize = ev * swing / pot + lose;
            if !(-1e-6 * top..=top * (1.0 + 1e-6)).contains(&prize) {
                return Err(Refusal::Invariant(format!("{}: an EV of {prize}, the first prize is {top}", name(k))));
            }
        }
        // A check-down only wins, splits or loses the pot, in chips and in chips of a pot-sized swing alike.
        if !(-slack - tol..=pot + slack + tol).contains(&down) {
            return Err(Refusal::Invariant(format!("{}: check-down EV {down} outside [0, pot]", name(k))));
        }
    }
    Ok(())
}

/// The totals and the exploitability a record states, worked out again from its per-combo values and ranges (two players with
/// the folded cards random: with more, or with folded ranges, only the sum of the pot).
fn totals(i: &Read, o: &Outputs, v: &[Values], w: &[Vec<f64>], order: &[usize]) -> Result<(), Refusal> {
    let pot = i.v.pot;
    let off = |what: String| Err(Refusal::Invariant(what));
    let largest = o.players.iter().map(|p| p.gain).fold(0.0, f64::max);
    let two_chips = i.v.weights.len() == 2 && i.chips();
    // Weights with the folded players' cards are not a product of the two ranges: chips then need not add up to the pot.
    let plain = i.v.bunching == "none";
    if i.v.weights.len() == 2 && plain {
        let t = combos();
        // Each combo's opponents: those of the other range that share no card (inclusion-exclusion over the two cards).
        let meets = |other: &[f64]| -> Vec<f64> {
            let mut card = [0.0f64; 52];
            let mut all = 0.0;
            for (k, &c) in order.iter().enumerate() {
                card[t.high[c] as usize] += other[k];
                card[t.low[c] as usize] += other[k];
                all += other[k];
            }
            order.iter().enumerate().map(|(k, &c)| all - card[t.high[c] as usize] - card[t.low[c] as usize] + other[k]).collect()
        };
        let mut gains = Vec::new();
        for (p, po) in o.players.iter().enumerate() {
            let m = meets(&w[1 - p]);
            let mean = |x: &dyn Fn(usize) -> f64| {
                let (num, den) = (0..order.len()).filter(|&k| w[p][k] > 0.0).fold((0.0, 0.0), |(a, b), k| (a + w[p][k] * m[k] * x(k), b + w[p][k] * m[k]));
                num / den
            };
            let (ev, down, gain) = (mean(&|k| v[p].ev[k] as f64), mean(&|k| v[p].checkdown[k] as f64), mean(&|k| v[p].br[k] as f64 - v[p].ev[k] as f64));
            let tol = 2e-4 * pot + 1e-6 * v[p].ev.iter().filter(|x| x.is_finite()).fold(0.0f64, |a, x| a.max(x.abs() as f64));
            for (what, have, want) in [("ev_total", po.ev_total, ev), ("checkdown_total", po.checkdown_total, down), ("gain", po.gain, gain)] {
                if (have - want).abs() > tol {
                    return off(format!("player {p}: {what} says {have}, the combos give {want}"));
                }
            }
            gains.push((gain, tol));
        }
        let (e, tol) = if two_chips { ((gains[0].0 + gains[1].0) / 2.0, gains[0].1) } else { (gains[0].0.max(gains[1].0), gains[0].1.max(gains[1].1)) };
        if (e / pot * 100.0 - o.exploitability_pct).abs() > 200.0 * tol / pot {
            return off(format!("exploitability {} % of the pot stated, the combos give {} %", o.exploitability_pct, e / pot * 100.0));
        }
        if o.converged && e > i.target / 100.0 * pot + 2.0 * tol {
            return Err(Refusal::AboveTarget(format!("converged at {} % of the pot by its own combos, target {} %", e / pot * 100.0, i.target)));
        }
    } else if !two_chips && (largest / pot * 100.0 - o.exploitability_pct).abs() > 0.01 + 1e-6 * o.exploitability_pct {
        return off(format!("exploitability {} % of the pot stated, the largest gain is {} %", o.exploitability_pct, largest / pot * 100.0));
    }
    if i.chips() && plain {
        // Chips only move between the players: the EVs add up to the pot, less what the rake takes.
        let rake = i.v.most_rake;
        for (what, sum) in [("EVs", o.players.iter().map(|p| p.ev_total).sum::<f64>()), ("check-down EVs", o.players.iter().map(|p| p.checkdown_total).sum())] {
            if !(pot - rake - 1e-3 * pot..=pot * (1.0 + 1e-3)).contains(&sum) {
                return off(format!("the {what} of the ranges add up to {sum}, the pot is {pot} (rake at most {rake})"));
            }
        }
    }
    Ok(())
}

/// Every decision before the next card is there once, played by the right player with frequencies that add up to one, and the
/// first one's actions average to its player's EVs.
fn decisions(i: &Read, o: &Outputs, v: &[Values], w: &[Vec<f64>], n: usize) -> Result<(), Refusal> {
    let find = |line: &str| o.decisions.iter().find(|d| d.line == line);
    let mut decoded = Vec::new();
    for (at, d) in o.decisions.iter().enumerate() {
        let name = if d.line.is_empty() { "the first decision".to_string() } else { format!("the decision after {}", d.line) };
        if d.player >= i.v.weights.len() || d.actions.is_empty() || o.decisions[..at].iter().any(|x| x.line == d.line) {
            return Err(Refusal::Schema(format!("{name}: player {}, {} actions, listed once", d.player, d.actions.len())));
        }
        if let Some((parent, last)) = if d.line.is_empty() { None } else { Some(d.line.rsplit_once(':').unwrap_or(("", &d.line))) } {
            if !find(parent).is_some_and(|p| p.actions.iter().any(|a| a == last)) {
                return Err(Refusal::Invariant(format!("{name}: nothing leads there")));
            }
        }
        let s = arrays::to_u16s(&d.strategy).map_err(Refusal::Schema)?;
        let ev = arr(&d.action_ev, d.actions.len() * n, "action EVs")?;
        if s.len() != d.actions.len() * n {
            return Err(Refusal::Schema(format!("{name}: {} frequencies for {} actions x {n}", s.len(), d.actions.len())));
        }
        for k in 0..n {
            let sum: u64 = (0..d.actions.len()).map(|a| s[a * n + k] as u64).sum();
            let want = if w[d.player][k] > 0.0 { 65_535 } else { 0 };
            if sum.abs_diff(want) > d.actions.len() as u64 {
                return Err(Refusal::Invariant(format!("{name}: combo {k}'s frequencies sum to {sum} / 65,535")));
            }
        }
        decoded.push((d, s, ev));
    }
    let Some((root, s, ev)) = decoded.iter().find(|d| d.0.line.is_empty()) else { return Err(Refusal::Schema("no first decision".into())) };
    for k in (0..n).filter(|&k| w[root.player][k] > 0.0) {
        let mean: f64 = (0..root.actions.len()).filter(|a| s[a * n + k] > 0).map(|a| s[a * n + k] as f64 / 65_535.0 * ev[a * n + k] as f64).sum();
        let have = v[root.player].ev[k] as f64;
        if (mean - have).abs() > 2e-3 * i.v.pot + 1e-4 * have.abs() || mean.is_nan() {
            return Err(Refusal::Invariant(format!("the first decision: combo {k}'s actions average to {mean}, its EV is {have}")));
        }
    }
    if i.v.weights.len() == 2 {
        missing(&o.decisions, "", None)?;
    }
    Ok(())
}

/// Two players: which decisions the tree must have, from the actions alone. `last`: the action that led here.
fn missing(all: &[Decision], line: &str, last: Option<&str>) -> Result<(), Refusal> {
    let Some(d) = all.iter().find(|d| d.line == line) else { return Err(Refusal::Schema(format!("the decision after {line} is missing"))) };
    for a in &d.actions {
        // A fold ends the hand; a call or a check behind ends the street; a first check and every bet leave the other a decision.
        let on = match a.as_str() {
            "f" => false,
            "c" => last.is_none(),
            _ => true,
        };
        if on {
            missing(all, &if line.is_empty() { a.clone() } else { format!("{line}:{a}") }, Some(a))?;
        }
    }
    Ok(())
}

/// The suit swaps that leave the board and every range as they are.
fn swaps(t: &ComboTables, board: &[u8], ranges: &[Vec<f32>]) -> Vec<Vec<usize>> {
    let index = |a: u8, b: u8| {
        let (h, l) = (a.max(b) as usize, a.min(b) as usize);
        h * (h - 1) / 2 + l
    };
    super::draw::suit_perms()
        .into_iter()
        .filter(|p| *p != [0, 1, 2, 3])
        .filter_map(|p| {
            let to = |c: u8| (c / 4) * 4 + p[(c % 4) as usize];
            if !board.iter().all(|&c| board.contains(&to(c))) {
                return None;
            }
            let map: Vec<usize> = (0..1326).map(|c| index(to(t.high[c]), to(t.low[c]))).collect();
            ranges.iter().all(|w| (0..1326).all(|c| w[c] == w[map[c]])).then_some(map)
        })
        .collect()
}

/// Combos that differ only by a suit swap the board and the ranges do not see must have the same values and strategies: the
/// solver works out one of them and reads the other through it, and a fault there makes both the answer and its stated
/// accuracy wrong together. A solve that leaves no suits out works both out, each with its own rounding: there their values
/// agree within their own distance to the best response, and hands near two actions may mix them differently.
fn twins(i: &Read, o: &Outputs, board: &[u8], order: &[usize]) -> Result<(), Refusal> {
    let t = combos();
    let swaps = swaps(t, board, &i.v.weights);
    let mut place = vec![usize::MAX; 1326];
    order.iter().enumerate().for_each(|(k, &c)| place[c] = k);
    let copied = o.solved_with.suits_reduced;
    for map in &swaps {
        let twin: Vec<usize> = order.iter().map(|&c| place[map[c]]).collect();
        for (p, po) in o.players.iter().enumerate() {
            let read = |a: &str| arrays::to_f32s(a).map_err(Refusal::Schema);
            let (ev, br) = (read(&po.ev)?, read(po.br.as_deref().unwrap_or(&po.ev))?);
            let short = |k: usize| if copied { 0.0 } else { (br[k] as f64 - ev[k] as f64).max(0.0) };
            let tol = |k: usize, x: f64| 1e-3 * i.v.pot + 1e-5 * x.abs() + short(k) + short(twin[k]);
            for (what, a) in [("ev", Some(&po.ev)), ("checkdown", Some(&po.checkdown)), ("br", po.br.as_ref())] {
                let v = arrays::to_f32s(a.ok_or_else(|| Refusal::Schema(format!("{what} missing")))?).map_err(Refusal::Schema)?;
                if let Some(k) = (0..v.len()).find(|&k| v[k].is_finite() && (v[k] as f64 - v[twin[k]] as f64).abs() > tol(k, v[k] as f64)) {
                    return Err(Refusal::Twins(format!("player {p}: {what} of {} is {}, of its suit twin {} {}", arrays::combo_name(order[k]), v[k], arrays::combo_name(order[twin[k]]), v[twin[k]])));
                }
            }
        }
        for d in o.decisions.iter().filter(|_| copied) {
            let s = arrays::to_u16s(&d.strategy).map_err(Refusal::Schema)?;
            let n = order.len();
            if let Some(k) = (0..s.len()).find(|&k| s[k].abs_diff(s[k / n * n + twin[k % n]]) > 655) {
                return Err(Refusal::Twins(format!("after {:?}, {} plays {} {:.1} % of the time and its suit twin {:.1} %", d.line, arrays::combo_name(order[k % n]), d.actions[k / n], s[k] as f64 / 655.35, s[k / n * n + twin[k % n]] as f64 / 655.35)));
            }
        }
    }
    Ok(())
}

/// Imported class-level values: 169 per player, finite where the class is in the range and the board leaves it a combo.
fn class_level(i: &Read, o: &Outputs, import: bool) -> Result<(), Refusal> {
    if !import || o.level != "class" || o.n != 169 || !o.decisions.is_empty() {
        return Err(Refusal::Schema("class-level outputs are for imported data only (169 per player, no decisions)".into()));
    }
    let t = combos();
    let board = arrays::board_cards(&i.v.board).map_err(Refusal::Schema)?;
    let open = |k: u16| !board.contains(&t.high[k as usize]) && !board.contains(&t.low[k as usize]);
    for (p, po) in o.players.iter().enumerate() {
        let w = &i.v.weights[p];
        for (name, a) in [("ev", &po.ev), ("checkdown", &po.checkdown)] {
            for (c, x) in arr(a, 169, name)?.iter().enumerate() {
                let live: Vec<u16> = t.class_combos[c].iter().copied().filter(|&k| open(k)).collect();
                let held = live.iter().any(|&k| w[k as usize] > 0.0);
                if held && !x.is_finite() {
                    return Err(Refusal::NanLabel(format!("player {p} {name} of class {c} (in the range) is not finite")));
                }
            }
        }
    }
    Ok(())
}
