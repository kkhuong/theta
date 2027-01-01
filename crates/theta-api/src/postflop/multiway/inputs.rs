//! What a spot of three or more players is built from, everything filled in: [`Inputs`] (two players: `theta_study::spots::resolved`, whose hands, table,
//! rake and folded players these are). `super::parse` fills it in from a call, a file holds it, and [`Inputs::build`] builds from it alone and asks no
//! default: a file is the game that was solved, whatever the program fills in by then.
//!
//! Lists by player are in the order the players act, for any number of them: how many this Theta solves is [`SOLVES`]'s to say.

use super::amounts::grain_and_parts;
use theta_preflop::grain::Grain;
use super::put_in::PutIn;
use super::{Parsed, PreflopValue};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use theta_postflop::bunching::Bunching;
use theta_postflop::multiway::inputs::{Tree, NO_CAP};
use theta_postflop::multiway::payoff::{Before, PayoffModel, RakeRule};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::{Algorithm, Game};
use theta_postflop::multiway::tree::{EndKey, TreeConfig};
use theta_postflop::range::Range;
use theta_preflop::betting::HandSetup;
use theta_preflop::nash::{EquityModel, Valuation};
use theta_study::spots::blinds::Blinds;
use theta_study::spots::resolved::{self, named, Folds, Hand, Hands, PotWorth, Rake, Table};

/// The players this Theta solves a pot of (the engine's own limit; a file may have more).
pub const SOLVES: std::ops::RangeInclusive<usize> = 2..=4;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inputs {
    /// `resolved::VERSION`: of this list, whatever it lies in.
    version: u32,
    /// The cards (`theta_runtime::poker`): "holdem". And how bets are made: "no_limit". A file of another game is refused by its name.
    poker_game: String,
    betting: String,
    /// "fixed", or "hrc" (HRC's own bugs reproduced).
    rules: String,
    /// Chips, as a two-player list's: what a chip is worth.
    small_blind: f64,
    big_blind: f64,
    /// As a two-player list's: else the program filled them in.
    blinds_given: bool,
    #[serde(deserialize_with = "named")]
    ante: Option<f64>,
    #[serde(deserialize_with = "named")]
    ante_type: Option<String>,
    tree: Tree,
    /// What was put into the pot before the board, which says who can win which part of it (`payoff::Before`). There where a player has no chips behind, and
    /// only there: else everybody can win all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    invested: Option<PutIn>,
    /// By player.
    hands: Vec<Hands>,
    #[serde(deserialize_with = "named")]
    rake: Option<Rake>,
    /// Null: chip EV.
    #[serde(deserialize_with = "named")]
    payoffs: Option<Table>,
    #[serde(deserialize_with = "named")]
    pub bunching: Option<Folds>,
}

/// A call as `super::parse` read it: what [`Inputs::of`] writes down.
pub(super) struct Read {
    pub cfg: TreeConfig,
    pub invested: PutIn,
    pub ranges: Vec<Vec<f32>>,
    pub setup: HandSetup,
    pub model: EquityModel,
    pub seats: Vec<usize>,
    pub behind: Vec<i64>,
    pub blinds: Blinds,
    pub rake: Option<RakeRule>,
    pub folds: Option<Folds>,
}

impl Inputs {
    pub(super) fn of(r: Read) -> Result<Inputs, String> {
        let count = r.cfg.chip as f64;
        let chips = |u: i64| u as f64 / count;
        Ok(Inputs {
            version: resolved::VERSION,
            poker_game: theta_runtime::poker::GAME.into(),
            betting: theta_runtime::poker::BETTING.into(),
            rules: if r.setup.compat.is_hrc() { "hrc" } else { "fixed" }.into(),
            small_blind: r.blinds.small,
            big_blind: r.blinds.big,
            blinds_given: r.blinds.named,
            ante: r.blinds.ante,
            ante_type: r.blinds.kind_of_a_list(),
            tree: Tree::of(&r.cfg),
            invested: r.cfg.stacks.contains(&0).then_some(r.invested),
            hands: r.ranges.iter().map(|w| resolved::hands_of(&Range(w.clone()))).collect(),
            // (Every pot is raked, one won by a fold too: docs/reference/multiway.md.)
            rake: r.rake.map(|k| Rake { fraction: k.fraction, cap: (k.cap < NO_CAP).then(|| chips(k.cap)), on_folds: true }),
            payoffs: match &r.model {
                EquityModel::ChipEv { .. } => None,
                m => Some(resolved::table_from(&r.setup, m, &r.behind, &r.seats)?),
            },
            bunching: r.folds,
        })
    }

    /// The amounts of the pot as `call` has them, not as they are counted (100/3, not 33.333333), as a two-player list's: [`Inputs::build`] counts them the same.
    pub(super) fn as_typed(&mut self, call: &super::typed::Call) {
        let t = &mut self.tree;
        t.pot = call.pot;
        t.stacks = call.players.iter().map(|p| p.stack).collect();
        t.chip_unit = call.round_to.unwrap_or(t.chip_unit);
        if let Some(c) = &call.caps {
            (t.caps.max_bet, t.caps.max_bet_total, t.caps.bet_increment, t.caps.min_bet) = (c.max_bet, c.max_bet_total, c.bet_increment, c.smallest_bet());
        }
        if let (Some(r), Some(typed)) = (&mut self.rake, call.capped_at()) {
            r.cap = r.cap.map(|_| typed);
        }
    }

    /// Of a file, which says its ante.
    pub fn parse(v: &Value) -> Result<Inputs, String> {
        let list: Inputs = resolved::read(v)?;
        theta_study::spots::blinds::of_a_file(list.ante)?;
        resolved::board_and_rules(&list.tree.board, &list.rules)?;
        resolved::some_hands(&list.hands, list.bunching.as_ref()).map_err(|(k, e)| format!("settings.inputs.{k}: {e}"))?;
        Ok(list)
    }

    /// The list of a `postflop_solve_multiway` call, by the code its solve runs, nothing solved: for programs that solve many spots and say each as a call.
    pub fn of_call(args: &Value) -> Result<Inputs, String> {
        let (mut call, _) = crate::postflop::read_call(args)?;
        let seats = call.seats.clone();
        let (_, folds) = crate::postflop::who_folded(&mut call)?;
        let parsed = super::parse_with(&call, &super::Beside { folds, seats, ..Default::default() })?;
        parsed.check_deals(parsed.inputs.folded()?.as_deref())?;
        Ok(parsed.inputs)
    }

    /// The players who folded, counted; None: they do not count.
    fn folded(&self) -> Result<Option<Arc<Bunching>>, String> {
        let Some(f) = &self.bunching else { return Ok(None) };
        Ok(Some(crate::postflop_bunching::build(&f.argument()?, &self.tree.board, true)?.0))
    }

    /// The game of the list, ready for its first iteration: what `postflop_solve_multiway` solves, for programs that solve many. `compress`: as `Game::new_with`.
    pub fn game(&self, algorithm: Algorithm, max_memory: usize, compress: Option<bool>) -> Result<Game, String> {
        let mut parsed = self.clone().build(true, true)?;
        let folded = self.folded()?;
        parsed.check_deals(folded.as_deref())?;
        let ask = parsed.asks(Kind::Fast, algorithm, compress, false, folded.is_some());
        super::suits::written_out(&mut parsed, &ask, compress, max_memory)?;
        let mut game = parsed.new_game(Kind::Fast, max_memory, compress)?;
        game.algorithm = algorithm;
        super::count_folded(&mut game, folded.as_deref())?;
        Ok(game)
    }

    /// The fingerprint a file of `game`, this list's, has.
    pub fn fingerprint(&self, game: &Game) -> String {
        theta_postflop::multiway::save::fingerprint_of(game, &json!(self))
    }

    /// What everybody has with the pot won, by who wins it, as a file says it (`settings.pot_worth`); null: chip EV.
    pub fn pot_worth(&self) -> Result<Option<PotWorth>, String> {
        pot_worth(&self.clone().build(true, true)?)
    }

    /// By player: 1326 weights.
    pub fn ranges(&self) -> Result<Vec<Vec<f32>>, String> {
        self.hands.iter().map(|h| Ok(resolved::range_of(h)?.0)).collect()
    }

    pub fn blinds(&self) -> Result<Blinds, String> {
        Blinds::of_a_list(self.small_blind, self.big_blind, self.blinds_given, self.ante, &self.ante_type)
    }

    pub fn players(&self) -> usize {
        self.tree.stacks.len()
    }

    /// Whether this Theta solves as many players, said before anything else of a pot.
    pub(super) fn solved_here(&self) -> Result<(), String> {
        let n = self.players();
        if SOLVES.contains(&n) {
            return Ok(());
        }
        Err(theta_runtime::fault::said::file_version(Some(true)).text(format!("this Theta does not solve {n} players: pots of {} to {} can be solved and opened. The file is whole; a newer Theta may open it", SOLVES.start(), SOLVES.end())))
    }

    /// As they stand in the list.
    pub fn board_and_pot(&self) -> (&str, f64) {
        (&self.tree.board, self.tree.pot)
    }

    pub fn rules(&self) -> &str {
        &self.rules
    }

    /// How finely the chips are counted (without the parts a bet's step cuts a unit into).
    pub fn grain(&self) -> Option<Grain> {
        grain_and_parts(self.tree.parts_of_a_chip).map(|(grain, _)| grain)
    }

    /// As a two-player list's.
    pub fn rules_of_payoffs(&self) -> Option<&str> {
        self.payoffs.as_ref().map(|_| self.rules.as_str())
    }

    /// The game. `depth_ruled`: for the words of the tournament alone (whether the call named FGS's depth).
    pub(super) fn build(self, isomorphism: bool, depth_ruled: bool) -> Result<Parsed, String> {
        // (What is wrong with a part is said with its place in the list: a file's reader has nothing else to look by.)
        fn of<E: Into<theta_runtime::error::Error>>(k: &'static str) -> impl Fn(E) -> String {
            move |e| e.into().context(k).into()
        }
        let t = &self.tree;
        let n = t.stacks.len();
        self.solved_here()?;
        if [t.bets.len(), t.sits_out.len(), self.hands.len()] != [n; 3] {
            return Err(format!("{n} stacks, {} menus of bets, {} players' hands, {} of who sits out (tree: stacks, bets, sits_out; hands): one of each per player", t.bets.len(), self.hands.len(), t.sits_out.len()));
        }
        let count = t.parts_of_a_chip;
        let (grain, parts) = grain_and_parts(count).filter(|(_, parts)| *parts == 1 || self.payoffs.is_none()).ok_or("parts_of_a_chip: 100, 10000 or 1000000")?;
        let amount = |x: f64| if x.is_finite() && x >= 0.0 { Ok(if parts == 1 { grain.units(x) } else { (x * count as f64).round() as i64 }) } else { Err(theta_runtime::err!("an amount of {x} chips")) };
        let limits = [t.caps.max_bet, t.caps.max_bet_total, t.caps.bet_increment, t.caps.min_bet];
        resolved::countable(t.stacks.iter().copied().chain([t.pot, t.chip_unit]).chain(limits.into_iter().flatten()).chain(self.invested.iter().flat_map(|x| x.by_player.iter().chain(&x.folded)).copied()), grain).map_err(of("tree.pot, stacks, chip_unit or caps, or invested"))?;
        // (Who folded counts by each hand's weight alone with three and more.)
        if let Some(f) = self.bunching.as_ref().filter(|f| f.method() != "marginal") {
            return Err(theta_runtime::fault::said::file_version(Some(true)).text(format!("bunching: this Theta solves three and more players by the marginal method, not by {}", f.method())));
        }
        let rules = resolved::rules_of(&self.rules)?;
        let cfg = t.config(&amount, isomorphism).map_err(of("tree (pot, stacks, bet, raise, chip_unit)"))?;
        let ranges = self.ranges().map_err(of("hands"))?;
        let rake = match &self.rake {
            Some(r) if !(0.0..=1.0).contains(&r.fraction) || r.cap.is_some_and(|c| !(c >= 0.0)) => {
                return Err(theta_runtime::fault::said::rake().text("rake needs a fraction between 0 and 1 and a cap of at least 0"));
            }
            Some(r) if !r.on_folds => return Err("rake: pots won by a fold are raked in this Theta (on_folds)".into()),
            Some(r) => Some(RakeRule { fraction: r.fraction, cap: r.cap.map(amount).transpose()?.unwrap_or(NO_CAP) }),
            None => None,
        };
        let blinds = self.blinds().map_err(of("small_blind, big_blind, ante, ante_type"))?;
        let hand = match &self.payoffs {
            Some(t) => resolved::hand_of(t, blinds, rules).map_err(of("payoffs (stacks, behind, seats, parts_of_a_chip)"))?,
            // Chips: the table is the pot's players, and its values need no blinds.
            None => Hand {
                setup: HandSetup::new(cfg.stacks.iter().map(|s| s + 1).collect(), grain.units(1.0), 0, 0).with_compat(rules).with_grain(grain),
                model: EquityModel::ChipEv { rake: None },
                behind: cfg.stacks.clone(),
                seats: (0..n).collect(),
            },
        };
        if hand.seats.len() != n || hand.setup.grain != grain || (0..n).any(|p| hand.behind[hand.seats[p]] != cfg.stacks[p]) {
            return Err("payoffs: the table (stacks, seats) has other players or stacks than the pot".into());
        }
        let Hand { setup, model, behind, seats } = hand;
        let chip_ev = matches!(model, EquityModel::ChipEv { .. });
        let valuation = Valuation::new(model, &setup)?;
        let payoffs = theta_preflop::named::payoff(&setup, &valuation.model);
        let put_in: i64 = seats.iter().map(|&s| setup.stacks[s] - behind[s]).sum();
        // (What each put in is typed, or a pot divided by a page: 6.67 three times in a pot of 20.)
        if !chip_ev && put_in > cfg.pot + (cfg.pot / 100).max(n as i64) {
            return Err(format!("the table's players put in {} and the pot is {}", put_in as f64 / count as f64, cfg.pot as f64 / count as f64));
        }
        if let Some(&s) = seats.iter().find(|&&s| setup.stacks[s] < behind[s]) {
            return Err(format!("the table of the payoffs starts seat {s} with less than it has behind"));
        }
        let dead = (cfg.pot - if chip_ev { 0 } else { put_in }).max(0) as f64 / count as f64;
        let mut tournament = theta_preflop::named::tournament(&setup, &valuation.model, dead, depth_ruled, &Value::Null);
        theta_preflop::named::blinds(&mut tournament, &valuation.model, [blinds.small, blinds.big], blinds.named, blinds.ante);
        let pot = cfg.pot;
        let shares: Vec<i64> = seats.iter().map(|&s| setup.stacks[s] - behind[s]).collect();
        let before = match &self.invested {
            Some(x) => {
                let list = |l: &[f64]| l.iter().map(|&x| amount(x)).collect::<Result<Vec<i64>, _>>();
                let (put, folded) = (list(&x.by_player).map_err(of("invested"))?, list(&x.folded).map_err(of("invested"))?);
                // (Its ante is in what the big blind put in, and not there.)
                if !chip_ev && put.len() == n && put.iter().zip(&shares).any(|(a, b)| a - b > 1) {
                    return Err("invested: more than the payoffs' table says a player put in (stacks less behind)".into());
                }
                Before::of(&put, &folded, &cfg.stacks, pot).map_err(of("invested"))?
            }
            None if cfg.stacks.contains(&0) => {
                // (A share is rounded with the stack it is a part of.)
                let alike = shares.iter().max().zip(shares.iter().min()).is_some_and(|(a, b)| a - b <= 1);
                if chip_ev || !alike {
                    return Err(theta_runtime::fault::said::file_version(Some(false)).text("invested: a player is all-in before the board (a stack of 0), and the file does not say what each player put in. The Theta that saved it let this player win the side pot of the others too, so its answer may be wrong: solve the spot again, with invested for every player"));
                }
                Before::default()
            }
            None => Before::default(),
        };
        // Every model's payoffs are net of a baseline taken off in f64; the engine adds it back to the EVs it reports.
        let payoff = PayoffModel::new(Arc::new(PreflopValue { setup, valuation, parts }), seats, behind, pot, before, rake, count)?;
        Ok(Parsed { cfg, ranges, names: (0..n).map(|i| format!("P{i}")).collect(), payoff, chip_ev, warnings: vec![], payoffs, tournament, inputs: self })
    }
}

/// What everybody has when a player takes the pot at a showdown with no more chips put in, and with everybody all-in, rake taken: by the player who wins (the
/// others tie for what he cannot win), then by player. Null: chip EV.
pub(super) fn pot_worth(p: &Parsed) -> Result<Option<PotWorth>, String> {
    if p.chip_ev {
        return Ok(None);
    }
    let n = p.cfg.stacks.len();
    let won_by = |invested: Vec<i64>| {
        let key = EndKey { invested, folded: vec![false; n] };
        (0..n)
        .map(|w| {
            let strength: Vec<Option<u32>> = (0..n).map(|q| Some(u32::from(q == w))).collect();
            let values = p.payoff.value.value(&p.payoff.end_state(&key, &strength).0)?;
            Ok(p.payoff.seat.iter().map(|&s| values[s]).collect::<Vec<f64>>())
        })
        .collect::<Result<Vec<_>, String>>()
    };
    Ok(Some(PotWorth { won_by: won_by(vec![0; n])?, all_in_won_by: won_by(p.cfg.stacks.clone())? }))
}

/// What the pot is worth to a player at most: having it or not, in what the payoffs pay.
pub(super) fn swing(p: &Parsed) -> Result<f64, String> {
    let pot = p.cfg.pot as f64 / p.cfg.chip as f64;
    let (Some(now), n) = (pot_worth(p)?, p.cfg.stacks.len()) else { return Ok(pot) };
    let of = |w: usize, q: usize| now.won_by[w][q];
    // (Who loses to a player all-in before the board may still win the side pot: the least the player is left with.)
    let lost = |q: usize| if p.payoff.before == Before::default() { of((q + 1) % n, q) } else { (0..n).map(|w| of(w, q)).fold(f64::INFINITY, f64::min) };
    Ok((0..n).map(|q| of(q, q) - lost(q)).fold(0.0, f64::max).max(f64::MIN_POSITIVE))
}

/// As the two-player file's: what a file says the pot is worth against what this program pays.
pub(super) fn paid_otherwise(said: Option<&PotWorth>, p: &Parsed) -> Result<Option<String>, String> {
    let Some(now) = pot_worth(p)? else { return Ok(None) };
    let (n, said) = (p.cfg.stacks.len(), said.ok_or("the file does not say what the pot is worth (settings.pot_worth)")?);
    for (q, all_in) in (0..n).flat_map(|q| [false, true].map(|e| (q, e))) {
        let swing = (now.at(all_in, q, q)? - now.at(all_in, (q + 1) % n, q)?).abs();
        for w in 0..n {
            let (here, there) = (now.at(all_in, w, q)?, said.at(all_in, w, q)?);
            if (here - there).abs() > 1e-6 * swing.max(1e-3 * here.abs()) {
                return Ok(Some(format!(
                    "this Theta pays the ends otherwise than the one that solved the file: with the pot won{} by player {} player {} has {there:.4} there and {here:.4} here. All EVs and gains shown are measured by this Theta's; the strategies are the ones that fitted the old values: solve on, or solve the spot again",
                    if all_in { " all-in" } else { "" }, w + 1, q + 1
                )));
            }
        }
    }
    Ok(None)
}


#[cfg(test)]
mod tests {
    use super::*;

    /// What a program builds from the list of a call by itself is what the call solves: the same game (its save's fingerprint and what the pot is worth), and
    /// after the same iterations the same EVs. With folded players, under prizes, for the next hands, and with a rake.
    #[test]
    fn a_game_of_the_list_is_the_one_a_call_solves() {
        let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}});
        let fgs = json!({"equity": {"model": "fgs", "payouts": [50, 30, 20], "depth": 1}, "small_blind": 1, "big_blind": 2, "ante": 2, "ante_type": "bb_ante_first"});
        for (what, more) in [
            ("a rake", json!({"rake": {"fraction": 0.05, "cap": 3}})),
            ("players who folded", json!({"bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+"}], "method": "marginal"}})),
            ("prizes", icm),
            ("the next hands", fgs),
        ] {
            let dir = theta_runtime::tempdir::TempDir::new("theta-list");
            let path = dir.path().join("a.theta");
            let mut v = json!({"board": "Kh9h5d2d", "pot": 12, "ante": 0, "bets": {"bet": [50], "raise": [], "allin": true}, "cap": 1, "bunching": "none", "players": [
                {"name": "a", "stack": 20, "range": "QQ+,AKs", "seat": 2}, {"name": "b", "stack": 35, "range": "JJ,TT,AQs", "seat": 3}, {"name": "c", "stack": 60, "range": "99,88,KQs", "seat": 0}], "table_stacks": [60, 40, 20, 35],
                "iterations": 20, "target_exploitability": 0, "device": "cpu", "compress": false, "threads": 1, "save": path.to_str().unwrap()});
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let out = crate::postflop::multiway(&v).unwrap_or_else(|e| panic!("{what}: {e}")).json;
            let file = theta_postflop::multiway::save::Index::read_file(path.to_str().unwrap()).unwrap();
            let list = Inputs::of_call(&v).unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(json!(list), file.meta["settings"]["inputs"], "{what}");
            let list = Inputs::parse(&serde_json::from_str(&json!(list).to_string()).unwrap()).unwrap();
            assert_eq!(json!(list.pot_worth().unwrap()), file.meta["settings"]["pot_worth"], "{what}");
            let mut game = list.game(Algorithm::Dcfr, 2 << 30, Some(false)).unwrap();
            assert_eq!(list.fingerprint(&game), file.meta["fingerprint"], "{what}");
            (0..20).for_each(|_| game.iterate());
            let ours = game.ev();
            let theirs: Vec<f64> = out["players"].as_array().unwrap().iter().map(|p| p["ev"].as_f64().unwrap()).collect();
            assert!(ours.iter().zip(&theirs).all(|(a, b)| (a - b).abs() < 1e-4), "{what}: {ours:?} {theirs:?}");
        }
    }

    /// What the pot is worth to the player it is worth most to, and when a file's ends are paid otherwise: from a millionth of what the pot is worth on.
    #[test]
    fn a_file_that_is_paid_otherwise_is_found() {
        let parsed = |more: Value| crate::postflop::multiway::parse_with(&crate::postflop::multiway::filled_in::tests::typed(more), &Default::default()).unwrap();
        let chips = parsed(json!({}));
        assert_eq!((swing(&chips).unwrap(), paid_otherwise(None, &chips).unwrap()), (12.0, None));
        let p = parsed(json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}}));
        let now = pot_worth(&p).unwrap().unwrap();
        let of = |w: usize, q: usize| now.won_by[w][q];
        let wins: Vec<f64> = (0..3).map(|q| of(q, q) - of((q + 1) % 3, q)).collect();
        let most = wins.iter().copied().fold(0.0, f64::max);
        assert!(most > 1.0 && swing(&p).unwrap() == most, "{wins:?}");
        let off = |by: f64| {
            let mut said = now.clone();
            said.won_by[0][1] = of(0, 1) + by * wins[1];
            paid_otherwise(Some(&said), &p).unwrap()
        };
        assert_eq!(off(0.5e-6), None);
        assert!(off(3e-6).unwrap().contains("with the pot won by player 1 player 2 has"));
    }
}
