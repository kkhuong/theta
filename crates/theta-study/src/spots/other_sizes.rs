//! `postflop_other_sizes`: other bet sizes at one decision of a solved spot, without solving the hand again.
//!
//! The part of the hand from the decision on (`theta_postflop::solver::cut_out`) is solved twice to the same accuracy, with the sizes of the tree and with the
//! asked ones beside them, and the two are compared. Nothing is put into the hand.
//!
//! **What it does not know:** the ranges that come here are those of the hand without the new sizes. In a hand that has them, both players would come with
//! somewhat other ranges; how far off that is was measured (docs/design/solve_on_from_here_2027-01-01.md), and every answer says it.

use super::from_here::{a_decision, fits, line_schema, of_one_solve, stopped, At, Each, DEFAULT_ACCURACY_PCT, DEFAULT_ITERATIONS, LOOK_EVERY};
use super::*;
use theta_postflop::solver::cut_out::{CutOut, Entrance};

/// More sizes at once make a tree nobody reads.
const MOST_SIZES: usize = 8;

const RANGES: &str = "The ranges that come to this decision are those of the hand solved without the new sizes. In a hand that has them both players come with other ranges: a new size can then be used only half as often, while the EVs change little.";
const HELD: &str = "Decisions from here on are nodelocked or played by a player model. After a new size nobody is held to that: both play their best there.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    handle: String,
    line: String,
    sizes: Vec<f64>,
    #[serde(default)]
    accuracy: Option<f64>,
    #[serde(default)]
    max_iterations: Option<u32>,
}

pub fn schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["handle", "line", "sizes"], "properties": {
        "handle": {"type": "string", "description": "A spot solved by postflop_solve (or loaded)."},
        "line": line_schema(),
        "sizes": {"type": "array", "items": {"type": "number", "exclusiveMinimum": 0}, "minItems": 1, "maxItems": MOST_SIZES,
            "description": "The sizes to try beside those of the tree, % of the pot; facing a bet they are raises, % of the pot after the call, as in bets."},
        "accuracy": {"type": "number", "default": DEFAULT_ACCURACY_PCT, "description": "Solve both until neither player's mistake from here on is above this % of the pot here."},
        "max_iterations": {"type": "integer", "default": DEFAULT_ITERATIONS, "description": "Most iterations of each."},
    }})
}

/// An action with one of the two menus.
#[derive(Serialize)]
struct Played {
    #[serde(flatten)]
    action: action::Taken,
    /// The tree of the hand does not offer it.
    new: bool,
}

/// The decision solved with one menu.
#[derive(Serialize)]
struct Menu {
    /// What each player has from here on, in the EVs' unit.
    ev: Each,
    actions: Vec<Played>,
    /// The larger of what the two could still win, % of the pot here.
    largest_gain_pct: f64,
    iterations: u32,
}

#[derive(Serialize)]
struct OtherSizes {
    handle: String,
    path: String,
    line: Vec<String>,
    player: &'static str,
    pot: f64,
    pot_value: f64,
    in_tree: Menu,
    with_sizes: Menu,
    /// What the new sizes are worth to the player who acts: his EV with them less his EV without; % of the pot here.
    worth: f64,
    worth_pct: f64,
    /// Less than what the two solves are exact to: no difference can be told.
    within_accuracy: bool,
    notes: Vec<&'static str>,
}

pub fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    let accuracy = a.accuracy.unwrap_or(DEFAULT_ACCURACY_PCT);
    if !(accuracy.is_finite() && accuracy > 0.0) {
        return Err("accuracy: a % of the pot above 0".into());
    }
    if a.sizes.is_empty() || a.sizes.len() > MOST_SIZES || a.sizes.iter().any(|s| !(s.is_finite() && *s > 0.0)) {
        return Err(format!("sizes: 1 to {MOST_SIZES} sizes above 0, in % of the pot"));
    }
    let spot = get(&a.handle)?;
    let mut spot = spot.lock().unwrap();
    of_one_solve(&spot)?;
    spot.engine.may_edit_locks()?;
    let (path, line) = super::resolve(&mut spot, &a.line)?;
    let at = a_decision(&mut spot, &path)?;
    fits(&spot, &path, &a.sizes, 1)?;
    let (pot, pot_value) = (at.pot_now(), at.pot_now() * spot.scale / spot.pot);
    let solve = Solve { path: &path, at: &at, target: accuracy / 100.0 * pot_value, cap: a.max_iterations.unwrap_or(DEFAULT_ITERATIONS), pot_value };
    let (in_tree, held) = solve.with(&spot, &[], &[])?;
    let known: Vec<&str> = in_tree.actions.iter().map(|p| p.action.action.token.as_str()).collect();
    let (with_sizes, _) = solve.with(&spot, &a.sizes, &known)?;
    spot.engine.release_pool();
    let of = |m: &Menu| m.ev.of(at.player);
    let worth = of(&with_sizes) - of(&in_tree);
    let worth_pct = worth / pot_value * 100.0;
    let done = OtherSizes {
        within_accuracy: worth_pct.abs() <= in_tree.largest_gain_pct + with_sizes.largest_gain_pct,
        notes: if held { vec![RANGES, HELD] } else { vec![RANGES] },
        handle: a.handle, path, line, player: ["OOP", "IP"][at.player], pot, pot_value, in_tree, with_sizes, worth, worth_pct,
    };
    let text = done.text();
    Ok(Output { json: json!(done), text })
}

/// A decision of the spot, to be solved with one menu or the other.
struct Solve<'a> {
    path: &'a str,
    at: &'a At,
    /// In the EVs' unit.
    target: f64,
    cap: u32,
    pot_value: f64,
}

impl Solve<'_> {
    /// Solved with `sizes` beside the tree's; `known`: the tokens the tree offers (none given: all of these are the tree's). And whether anything is attached
    /// from here on.
    fn with(&self, spot: &Spot, sizes: &[f64], known: &[&str]) -> Result<(Menu, bool), String> {
        let stop = stopped();
        let (part, held) = spot.engine.with_game_on(spot.threads, |g| -> Result<_, String> {
            g.open_from(self.path)?;
            let mut part = g.cut_out(self.path, sizes, Entrance::AsTheyCome)?;
            if let (false, Some(payoffs)) = (sizes.is_empty(), &spot.payoffs) {
                payoffs.put_on(&mut part.game)?;
            } else if !sizes.is_empty() && spot.general {
                return Err("the spot's payouts are not known here, so the ends after a new size cannot be paid: solve it here first".into());
            }
            part.solve(self.target, self.cap, LOOK_EVERY, &*stop);
            let held = theta_postflop::locks::has_locks(&part.game);
            Ok((part, held))
        })??;
        if stop() {
            return Err(theta_runtime::interrupt::STOPPED.into());
        }
        Ok((self.read(spot, &part, known)?, held))
    }

    fn read(&self, spot: &Spot, part: &CutOut, known: &[&str]) -> Result<Menu, String> {
        let (game, p) = (&part.game, self.at.player);
        let tokens = game.children_at("r:0")?;
        if !known.is_empty() && tokens.len() == known.len() {
            return Err("sizes: none of them is another bet here: the tree has them already, or the rules allow no other".into());
        }
        let (_, strategy) = game.strategy_at("r:0")?;
        let range = &game.t.weights[p];
        let combos: f64 = range.iter().map(|&w| w as f64).sum();
        let (_, dealt) = game.node_hand_evs("r:0", p)?;
        let actions = tokens.iter().zip(strategy.chunks_exact(range.len())).map(|(token, row)| {
            let taken: f64 = range.iter().zip(row).map(|(&w, &s)| w as f64 * s as f64).sum();
            let (evs, _) = game.node_hand_evs(&format!("r:0:{token}"), p)?;
            let weights: Vec<f64> = dealt.iter().zip(row).map(|(d, &s)| d * s as f64).collect();
            let all: Vec<usize> = (0..evs.len()).collect();
            Ok(Played {
                action: action::Taken { action: spot.action(self.path, token, p, self.at.pot, self.at.invested), frequency: Some(taken / combos), ev: Some(mean(&evs, &weights, &all)) },
                new: !known.is_empty() && !known.contains(&token.as_str()),
            })
        });
        let gains = part.gains();
        Ok(Menu { ev: game.ev_fast().into(), actions: actions.collect::<Result<_, String>>()?, largest_gain_pct: gains[0].max(gains[1]).max(0.0) / self.pot_value * 100.0, iterations: part.iterations() })
    }
}

impl OtherSizes {
    fn text(&self) -> String {
        let menu = |m: &Menu| {
            let rows = m.actions.iter().map(|p| {
                let ev = p.action.ev.flatten().map_or("-".into(), |x| format!("{x:.3}"));
                format!("  {:<20} {:>6.1}%   EV {ev}{}\n", p.action.action.label, p.action.frequency.unwrap_or(0.0) * 100.0, if p.new { "   new" } else { "" })
            });
            format!("EV OOP {:.3}, IP {:.3}\n{}", m.ev.of(0), m.ev.of(1), rows.collect::<String>())
        };
        let verdict = if self.within_accuracy { "no more than the two solves are exact to: no difference can be told" } else { "of the pot here" };
        format!(
            "{} at {}, pot {}\nwith the sizes of the tree: {}with the new sizes: {}worth {:+.3} to {} ({:+.2}%), {verdict}\n{}",
            self.player, self.path, fmt_num(self.pot), menu(&self.in_tree), menu(&self.with_sizes), self.worth, self.player, self.worth_pct, self.notes.join("\n")
        )
    }
}

#[cfg(test)]
#[path = "other_sizes_tests.rs"]
mod tests;
