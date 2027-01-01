//! `postflop_other_sizes`: other bet sizes at one decision of a solved spot, without solving the hand again.
//!
//! The part of the hand from the decision on (`theta_postflop::solver::cut_out`) is solved twice to the same accuracy, with the sizes of the tree and with the
//! asked ones beside them, and the two are compared. Nothing is put into the hand.
//!
//! **What it does not know:** the ranges that come here are those of the hand without the new sizes. In a hand that has them, both players would come with
//! other ranges; how far off that is was measured (docs/design/solve_on_from_here_2027-01-01.md), and every answer says it.
//!
//! **How well it is solved** stands in every answer, in words too (`solved`): each menu's gain and whether its iterations ran out, and how exact the hand itself is,
//! here and on the whole. Where that is not enough to tell sizes apart there is no verdict.

use super::action::DecisionAt;
use super::from_here::{accuracy_asked, exactness, iterations_asked, of_one_solve, place, refuse_if_too_big, stopped, Exactness, Whole, DEFAULT_ACCURACY_PCT, DEFAULT_ITERATIONS, LOOK_EVERY, SOLVED_PCT};
use super::*;
use crate::postflop::{PerPlayer, PLAYERS};
use theta_postflop::settle::range_frequencies;
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_postflop::solver::cut_out::{CutOut, Entrance};
use theta_preflop::rare::Mark;
use theta_runtime::quality::{pct, Gain, Measured, NotGood, Of, Quality, What};

/// More sizes at once make a tree nobody reads.
const MOST_SIZES: usize = 8;

/// Measured with `solve_on_bench sizes` and by a second count of the review (docs/design/solve_on_from_here_2027-01-01.md).
const RANGES: &str = "Before this decision both players still play as if the new sizes did not exist, so a size can look better or worse here than in a hand solved with it. Against whole hands solved with the size, a player's EV was off by up to about 3% of the pot and how often the size is used by up to 23 points; with ranges of only a few hands by up to about 11% and 39 points. A smaller difference than that says little: solve the hand with the size to be sure.";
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
    let mut properties = place();
    properties["sizes"] = json!({"type": "array", "items": {"type": "number", "exclusiveMinimum": 0}, "minItems": 1, "maxItems": MOST_SIZES,
        "description": "The sizes to try beside those of the tree, % of the pot; facing a bet they are raises, % of the pot after the call, as in bets."});
    properties["accuracy"] = json!({"type": "number", "default": DEFAULT_ACCURACY_PCT, "description": "Solve both until neither player's mistake from here on is above this % of the pot here."});
    properties["max_iterations"] = json!({"type": "integer", "minimum": 1, "default": DEFAULT_ITERATIONS, "description": "Most iterations of each."});
    json!({"type": "object", "additionalProperties": false, "required": ["handle", "line", "sizes"], "properties": properties})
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
    ev: PerPlayer,
    actions: Vec<Played>,
    /// The larger of what the two could still win, % of the pot here.
    largest_gain_pct: f64,
    iterations: u32,
    /// The iterations ended before it was as exact as asked.
    ran_out: bool,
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
    verdict: Verdict,
    /// How exact the hand is at this decision and on the whole, as postflop_accuracy_at has them.
    here: Exactness,
    whole: Whole,
    /// How well all of it is solved, in sentences.
    solved: Vec<String>,
    notes: Vec<&'static str>,
}

/// What can be said of the new sizes.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Better,
    Worse,
    /// Less apart than what the two solves are exact to.
    AboutTheSame,
    /// A solve, the hand or the play that leads here is not exact enough to tell sizes apart: `worth` means nothing.
    NotSolvedEnough,
}

impl Verdict {
    fn of(worth_pct: f64, menus: [&Menu; 2], here: &Exactness, whole: &Whole) -> Verdict {
        let open = menus.map(|m| m.largest_gain_pct);
        if open.iter().any(|&x| x > SOLVED_PCT) || whole.exploitability_pct > SOLVED_PCT || here.mark == Some(Mark::NotSolvedYet) {
            Verdict::NotSolvedEnough
        } else if worth_pct.abs() <= open[0] + open[1] {
            Verdict::AboutTheSame
        } else if worth_pct > 0.0 {
            Verdict::Better
        } else {
            Verdict::Worse
        }
    }
}

/// How well the two menus and the hand are solved.
fn how_solved(in_tree: &Menu, with_sizes: &Menu, accuracy: f64, here: &Exactness, whole: &Whole) -> Vec<String> {
    let menu = |name: &str, m: &Menu| {
        let end = if m.ran_out { format!(": its {} iterations ran out before the {accuracy}% asked for", m.iterations) } else { String::new() };
        format!("With {name} a player could still win {:.2}% of the pot here by playing otherwise{end}.", m.largest_gain_pct)
    };
    vec![
        menu("the sizes of the tree", in_tree),
        menu("the new sizes", with_sizes),
        format!("The solved hand, whose ranges come here: {:.2}% of the pot on average; at this decision {}.", whole.exploitability_pct, here.text()),
    ]
}

/// How good the whole of it is: the least good of the hand at this decision and the two solves.
fn of_the_try(here: Quality, menus: [(&str, &Menu); 2], accuracy: f64, pot_value: f64) -> Quality {
    let of = |m: &Menu| Quality::of(Measured {
        gain: Some(Gain { target_pct: Some(accuracy), ..Gain::counted(Of::Decision, m.largest_gain_pct) }),
        pot_value: Some(pot_value),
        not_good: m.ran_out.then(|| NotGood::new(What::Stopped, format!("its {} iterations ran out before the {} asked for", m.iterations, pct(accuracy)))).into_iter().collect(),
        ..Measured::default()
    });
    Quality::worst_of(menus.map(|(name, m)| (name.to_string(), of(m))).into_iter().chain([("the solved hand".to_string(), here)]))
}

pub fn run(args: &Value) -> Result<Output, Error> {
    let a: Args = crate::parse(args)?;
    let (accuracy, cap) = (accuracy_asked(a.accuracy)?, iterations_asked(a.max_iterations)?);
    if a.sizes.is_empty() || a.sizes.len() > MOST_SIZES || a.sizes.iter().any(|s| !(s.is_finite() && *s > 0.0)) {
        return Err(err!("sizes: 1 to {MOST_SIZES} sizes above 0, in % of the pot"));
    }
    let spot = get(&a.handle)?;
    let mut spot = spot.lock().unwrap();
    of_one_solve(&spot)?;
    spot.engine.may_edit_locks()?;
    let (path, line) = super::resolve(&mut spot, &a.line)?;
    let at = spot.decision_at(&path)?;
    let (here, whole) = (exactness(&spot, &path)?, Whole::of(&spot));
    here.refuse_if_nobody_comes()?;
    refuse_if_too_big(&spot, &path, &a.sizes, 1)?;
    let (pot, pot_value) = (at.pot_now(), spot.worth_of(at.pot_now()));
    let solve = Solve { path: &path, at: &at, target: accuracy / 100.0 * pot_value, cap, pot_value };
    let (in_tree, held) = solve.with(&spot, &[], &[])?;
    let known: Vec<&str> = in_tree.actions.iter().map(|p| p.action.action.token.as_str()).collect();
    let (with_sizes, _) = solve.with(&spot, &a.sizes, &known)?;
    spot.engine.release_pool();
    let of = |m: &Menu| m.ev.of(at.player);
    let worth = of(&with_sizes) - of(&in_tree);
    let worth_pct = worth / pot_value * 100.0;
    let quality = of_the_try(super::quality::at(&mut spot, &path), [("with the sizes of the tree", &in_tree), ("with the new sizes", &with_sizes)], accuracy, pot_value);
    let done = OtherSizes {
        verdict: Verdict::of(worth_pct, [&in_tree, &with_sizes], &here, &whole),
        solved: how_solved(&in_tree, &with_sizes, accuracy, &here, &whole),
        here,
        whole,
        // (At the first decision the ranges are the real ones.)
        notes: [(!line.is_empty(), RANGES), (held, HELD)].into_iter().filter_map(|(says, note)| says.then_some(note)).collect(),
        handle: a.handle, path, line, player: PLAYERS[at.player], pot, pot_value, in_tree, with_sizes, worth, worth_pct,
    };
    let (mut json, mut text) = (json!(done), done.text());
    quality.put(&mut json, &mut text);
    Ok(Output { json, text })
}

/// A decision of the spot, to be solved with one menu or the other.
struct Solve<'a> {
    path: &'a str,
    at: &'a DecisionAt,
    /// In the EVs' unit.
    target: f64,
    cap: u32,
    pot_value: f64,
}

impl Solve<'_> {
    /// Solved with `sizes` beside the tree's; `known`: the tokens the tree offers (none given: all of these are the tree's). And whether anything is attached
    /// from here on.
    fn with(&self, spot: &Spot, sizes: &[f64], known: &[&str]) -> Result<(Menu, bool), Error> {
        let stop = stopped();
        let (part, held) = spot.engine.with_game_on(spot.threads, |g| -> Result<_, Error> {
            let own = g.open_from(self.path)?;
            let mut part = g.cut_out(&own, sizes, Entrance::AsTheyCome)?;
            if let (false, Some(payoffs)) = (sizes.is_empty(), &spot.payoffs) {
                payoffs.put_on(&mut part.game)?;
            } else if !sizes.is_empty() && spot.general {
                return Err("the spot's payouts are not known here, so the ends after a new size cannot be paid: solve it here first".into());
            }
            part.solve(self.target, self.cap, LOOK_EVERY, &*stop)?;
            let held = theta_postflop::locks::has_locks(&part.game);
            Ok((part, held))
        })??;
        if stop() {
            return Err(theta_runtime::interrupt::STOPPED.into());
        }
        Ok((self.read(spot, &part, known)?, held))
    }

    fn read(&self, spot: &Spot, part: &CutOut, known: &[&str]) -> Result<Menu, Error> {
        let (game, p) = (&part.game, self.at.player);
        let tokens = game.children_at("r:0")?;
        if !known.is_empty() && tokens.len() == known.len() {
            return Err("sizes: none of them is another bet here: the tree has them already, or the rules allow no other".into());
        }
        let (_, strategy) = game.strategy_at("r:0")?;
        let range = &game.t.weights[p];
        let (_, dealt) = game.node_hand_evs("r:0", p)?;
        let taken = range_frequencies(&strategy, range);
        let actions = tokens.iter().zip(strategy.chunks_exact(range.len())).zip(taken).map(|((token, row), frequency)| {
            let (evs, _) = game.node_hand_evs(&format!("r:0:{token}"), p)?;
            let weights: Vec<f64> = dealt.iter().zip(row).map(|(d, &s)| d * s as f64).collect();
            let all: Vec<usize> = (0..evs.len()).collect();
            Ok(Played {
                action: action::Taken { action: spot.action(self.path, token, p, self.at.pot, self.at.invested), frequency: Some(frequency), ev: Some(mean(&evs, &weights, &all)) },
                new: !known.is_empty() && !known.contains(&token.as_str()),
            })
        });
        let gain = theta_runtime::gains::worst_gain(&part.gains())?;
        Ok(Menu { ev: game.ev_fast().into(), actions: actions.collect::<Result<_, Error>>()?, largest_gain_pct: gain / self.pot_value * 100.0, iterations: part.iterations(), ran_out: gain > self.target })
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
        let worth = format!("{:+.3} to {} ({:+.2}% of the pot here)", self.worth, self.player, self.worth_pct);
        let verdict = match self.verdict {
            Verdict::Better | Verdict::Worse => format!("the new sizes are worth {worth}"),
            Verdict::AboutTheSame => format!("the new sizes are worth {worth}: no more than the two solves are exact to, so about the same"),
            Verdict::NotSolvedEnough => format!("no verdict between the sizes: for that the two solves and the hand have to be exact to {SOLVED_PCT}% of the pot, and hands have to come here"),
        };
        format!(
            "{} at {}, pot {}\nwith the sizes of the tree: {}with the new sizes: {}{verdict}\n{}\n{}",
            self.player, self.path, fmt_num(self.pot), menu(&self.in_tree), menu(&self.with_sizes), self.solved.join("\n"), self.notes.join("\n")
        )
    }
}

#[cfg(test)]
#[path = "other_sizes_tests.rs"]
mod tests;
