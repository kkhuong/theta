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
use super::from_here::{
    accuracy_asked, exactness, iterations_asked, named, place, refuse_if_too_big, stopped,
    Exactness, Whole, DEFAULT_ACCURACY_PCT, DEFAULT_ITERATIONS, LOOK_EVERY, SOLVED_PCT,
};
use super::*;
use crate::postflop::{PerPlayer, PLAYERS};
use crate::rarespots::lines::Mark;
use theta_postflop::settle::range_frequencies;
use theta_postflop::solver::cut_out::{CutOut, Entrance};
use theta_runtime::err;
use theta_runtime::error::Error;

/// More sizes at once make a tree nobody reads.
const MOST_SIZES: usize = 8;

/// Measured with `solve_on_bench sizes` and by a second count of the review (docs/design/solve_on_from_here_2027-01-01.md).
/// How far off the EV of the player who acts was there, % of the pot, with ordinary ranges: sizes less apart than this are not told apart but at the first decision.
const RANGES_OFF_PCT: f64 = 3.0;
fn ranges_note() -> String {
    format!("Before this decision both players still play as if the new sizes did not exist, so a size can look better or worse here than in a hand solved with it. Against whole hands solved with the size, a player's EV was off by up to about {RANGES_OFF_PCT}% of the pot and how often the size is used by up to 23 points; with ranges of only a few hands by up to about 11% and 39 points. A smaller difference than that says little: solve the hand with the size to be sure.")
}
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
    /// Under payouts, what the pot is worth to the player who acts, as postflop_node has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pot_swing: Option<f64>,
    in_tree: Menu,
    with_sizes: Menu,
    /// What the new sizes are worth to the player who acts: his EV with them less his EV without; % of what the pot here is worth to him.
    worth: f64,
    worth_pct: f64,
    verdict: Verdict,
    /// What would make a verdict possible, where there is none for want of a better solve.
    to_do: Option<String>,
    /// The sizes that were not tried as asked, and what was tried for them, in sentences.
    read_as: Vec<String>,
    /// How exact the hand is at this decision and on the whole, as postflop_accuracy_at has them.
    here: Exactness,
    whole: Whole,
    /// How well all of it is solved, in sentences.
    solved: Vec<String>,
    notes: Vec<String>,
}

/// What can be said of the new sizes.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Better,
    Worse,
    /// At the first decision, where the ranges are the real ones: less apart than what the two solves are exact to.
    AboutTheSame,
    /// After it: less apart than [`RANGES_OFF_PCT`], what ranges that do not know the sizes can be off.
    TooCloseToTell,
    /// A solve, the hand or the play that leads here is not exact enough to tell sizes apart: `worth` means nothing.
    NotSolvedEnough,
}

impl Verdict {
    /// And what to do where the solves are not exact enough. `worth`, and what the pot is worth to the player who acts and to the two on average, in the EVs'
    /// unit; `first`: the first decision of the spot.
    fn of(
        worth: f64,
        [to_him, to_both]: [f64; 2],
        menus: [&Menu; 2],
        here: &Exactness,
        whole: &Whole,
        first: bool,
    ) -> (Verdict, Option<String>) {
        let open = menus.map(|m| m.largest_gain_pct);
        let to_do = if whole.is_loose() {
            Some(format!("Solve the whole hand to {SOLVED_PCT}% of the pot or better, then try the sizes again."))
        } else if here.mark == Some(Mark::NotSolvedYet) {
            Some("Almost nobody gets here. Solve on from here, or the whole hand further, then try the sizes again.".into())
        } else if open.iter().any(|&x| x > SOLVED_PCT) {
            Some("The two solves need more iterations than they had.".into())
        } else {
            None
        };
        // (How exact a solve is counts in % of what the pot is worth to both.)
        let (apart, solved_to, ranges_off) = (
            worth.abs(),
            (open[0] + open[1]) / 100.0 * to_both,
            RANGES_OFF_PCT / 100.0 * to_him,
        );
        let verdict = if to_do.is_some() {
            Verdict::NotSolvedEnough
        } else if first && apart <= solved_to {
            Verdict::AboutTheSame
        } else if !first && apart <= ranges_off.max(solved_to) {
            Verdict::TooCloseToTell
        } else if worth > 0.0 {
            Verdict::Better
        } else {
            Verdict::Worse
        };
        (verdict, to_do)
    }
}

/// What the rules made of the asked `sizes`, where it is another bet: lifted to the smallest, cut to the largest, or all-in. `tried`: the decision with them;
/// `apart`: how far rounding to chips can move a size, % of the pot.
fn read_as(sizes: &[f64], tried: &Menu, apart: f64) -> Vec<String> {
    let bets: Vec<(f64, &action::Action)> = tried
        .actions
        .iter()
        .filter_map(|p| Some((p.action.action.pct_pot?, &p.action.action)))
        .collect();
    let (Some(smallest), Some(largest)) = (
        bets.iter().min_by(|a, b| a.0.total_cmp(&b.0)),
        bets.iter().max_by(|a, b| a.0.total_cmp(&b.0)),
    ) else {
        return vec![];
    };
    let other: Vec<f64> = sizes
        .iter()
        .copied()
        .filter(|size| bets.iter().all(|(pct, _)| (pct - size).abs() > apart))
        .collect();
    let (below, above): (Vec<f64>, Vec<f64>) = other.iter().partition(|&&size| size < smallest.0);
    let said = |sizes: &[f64], (pct, bet): &(f64, &action::Action), limit: &str| {
        let list = sizes
            .iter()
            .map(|&x| format!("{}%", fmt_num(x)))
            .collect::<Vec<_>>()
            .join(" and ");
        let (are, name) = (
            if sizes.len() > 1 { "are" } else { "is" },
            if bet.action == action::Kind::Raise {
                "raise"
            } else {
                "bet"
            },
        );
        match bet.is_allin() {
            true => format!("{list} of the pot {are} all-in here."),
            false => format!(
                "{list} of the pot {are} {limit} {name} allowed here: {}% of the pot was tried.",
                fmt_pct(*pct)
            ),
        }
    };
    let below = (!below.is_empty()).then(|| said(&below, smallest, "less than the smallest"));
    let above = (!above.is_empty()).then(|| said(&above, largest, "more than the largest"));
    below.into_iter().chain(above).collect()
}

/// How well the two menus and the hand are solved.
fn how_solved(
    in_tree: &Menu,
    with_sizes: &Menu,
    accuracy: f64,
    here: &Exactness,
    whole: &Whole,
) -> Vec<String> {
    let menu = |name: &str, m: &Menu| {
        let end = if m.ran_out {
            format!(
                ": its {} iterations ran out before the {accuracy}% asked for",
                m.iterations
            )
        } else {
            String::new()
        };
        format!("With {name} a player could still win {:.2}% of the pot here by playing otherwise{end}.", m.largest_gain_pct)
    };
    vec![
        menu("the sizes of the tree", in_tree),
        menu("the new sizes", with_sizes),
        format!("The solved hand, whose ranges come here: {:.2}% of the pot on average; at this decision {}.", whole.exploitability_pct, here.text()),
    ]
}

pub fn run(args: &Value) -> Result<Output, Error> {
    let a: Args = crate::parse(args)?;
    let (accuracy, cap) = (
        accuracy_asked(a.accuracy)?,
        iterations_asked(a.max_iterations)?,
    );
    if a.sizes.is_empty()
        || a.sizes.len() > MOST_SIZES
        || a.sizes.iter().any(|s| !(s.is_finite() && *s > 0.0))
    {
        return Err(err!(
            "sizes: 1 to {MOST_SIZES} sizes above 0, in % of the pot"
        ));
    }
    let spot = get(&a.handle)?;
    let mut spot = spot.lock().unwrap();
    let (path, line, at) = named(&mut spot, &a.line)?;
    spot.engine.may_edit_locks()?;
    let (here, whole) = (exactness(&spot, &path)?, Whole::of(&spot));
    here.refuse_if_nobody_comes()?;
    refuse_if_too_big(&spot, &path, &a.sizes, 1)?;
    let (pot, pot_value) = (at.pot_now(), spot.worth_of(at.pot_now()));
    let solve = Solve {
        path: &path,
        at: &at,
        target: accuracy / 100.0 * pot_value,
        cap,
        pot_value,
    };
    let (in_tree, held) = solve.with(&spot, &[], &[])?;
    let known: Vec<&str> = in_tree
        .actions
        .iter()
        .map(|p| p.action.action.token.as_str())
        .collect();
    let (with_sizes, _) = solve.with(&spot, &a.sizes, &known)?;
    spot.engine.release_pool();
    let of = |m: &Menu| m.ev.of(at.player);
    let worth = of(&with_sizes) - of(&in_tree);
    let pot_swing = spot.pot_swing(at.player, at.invested, pot)?;
    let to_him = pot_swing.filter(|x| *x > 0.0).unwrap_or(pot_value);
    let worth_pct = worth / to_him * 100.0;
    let first = path == "r:0";
    let (verdict, to_do) = Verdict::of(
        worth,
        [to_him, pot_value],
        [&in_tree, &with_sizes],
        &here,
        &whole,
        first,
    );
    let half_a_chip = spot.engine.with_game(|g| g.cfg.chip_unit)? / 2.0;
    let after_call = pot + at.to_call();
    let done = OtherSizes {
        verdict,
        to_do,
        read_as: read_as(
            &a.sizes,
            &with_sizes,
            half_a_chip / after_call * 100.0 + 1e-6,
        ),
        solved: how_solved(&in_tree, &with_sizes, accuracy, &here, &whole),
        here,
        whole,
        // (At the first decision the ranges are the real ones.)
        notes: (!first)
            .then(ranges_note)
            .into_iter()
            .chain(held.then(|| HELD.into()))
            .collect(),
        handle: a.handle,
        path,
        line,
        player: PLAYERS[at.player],
        pot,
        pot_value,
        pot_swing,
        in_tree,
        with_sizes,
        worth,
        worth_pct,
    };
    let text = done.text();
    Ok(Output {
        json: json!(done),
        text,
    })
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
            return Err("None of these sizes is a new bet here: the tree has them already, or the rules allow no other. Try one that is not among the actions of this decision.".into());
        }
        let (_, strategy) = game.strategy_at("r:0")?;
        let range = &game.t.weights[p];
        let (_, dealt) = game.node_hand_evs("r:0", p)?;
        let taken = range_frequencies(&strategy, range);
        let actions = tokens
            .iter()
            .zip(strategy.chunks_exact(range.len()))
            .zip(taken)
            .map(|((token, row), frequency)| {
                let (evs, _) = game.node_hand_evs(&format!("r:0:{token}"), p)?;
                let weights: Vec<f64> = dealt.iter().zip(row).map(|(d, &s)| d * s as f64).collect();
                let all: Vec<usize> = (0..evs.len()).collect();
                Ok(Played {
                    action: action::Taken {
                        action: spot.action(self.path, token, p, self.at.pot, self.at.invested),
                        frequency: Some(frequency),
                        ev: Some(mean(&evs, &weights, &all)),
                    },
                    new: !known.is_empty() && !known.contains(&token.as_str()),
                })
            });
        let gain = theta_runtime::gains::worst_gain(&part.gains())?;
        Ok(Menu {
            ev: game.ev_fast().into(),
            actions: actions.collect::<Result<_, Error>>()?,
            largest_gain_pct: gain / self.pot_value * 100.0,
            iterations: part.iterations(),
            ran_out: gain > self.target,
        })
    }
}

impl OtherSizes {
    fn text(&self) -> String {
        let menu = |m: &Menu| {
            let rows = m.actions.iter().map(|p| {
                let ev = p
                    .action
                    .ev
                    .flatten()
                    .map_or("-".into(), |x| format!("{x:.3}"));
                format!(
                    "  {:<20} {:>6.1}%   EV {ev}{}\n",
                    p.action.action.label,
                    p.action.frequency.unwrap_or(0.0) * 100.0,
                    if p.new { "   new" } else { "" }
                )
            });
            format!(
                "EV OOP {:.3}, IP {:.3}\n{}",
                m.ev.of(0),
                m.ev.of(1),
                rows.collect::<String>()
            )
        };
        let worth = format!(
            "{:+.3} to {} ({:+.2}% of the pot here)",
            self.worth, self.player, self.worth_pct
        );
        let verdict = match self.verdict {
            Verdict::Better | Verdict::Worse => format!("the new sizes are worth {worth}"),
            Verdict::AboutTheSame => format!("the new sizes are worth {worth}: no more than the two solves are exact to, so about the same"),
            Verdict::TooCloseToTell => format!("the new sizes are worth {worth}: too little to tell, as the ranges that come here do not know them"),
            Verdict::NotSolvedEnough => format!("no verdict between the sizes: for that the two solves and the hand have to be exact to {SOLVED_PCT}% of the pot, and hands have to come here. {}", self.to_do.as_deref().unwrap_or_default()),
        };
        format!(
            "{} at {}, pot {}\nwith the sizes of the tree: {}with the new sizes: {}{verdict}\n{}",
            self.player,
            self.path,
            fmt_num(self.pot),
            menu(&self.in_tree),
            menu(&self.with_sizes),
            [&self.read_as[..], &self.solved, &self.notes]
                .concat()
                .join("\n")
        )
    }
}

#[cfg(test)]
#[path = "other_sizes_tests.rs"]
mod tests;
