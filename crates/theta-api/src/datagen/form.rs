//! The spot of a record, form 3: `inputs` is the list a `.theta` file holds (docs/reference/theta-format.md,
//! `settings.inputs`), made and read by the same code as a file's; the game is built from it and from nothing else. What only
//! data need stands beside it and changes no number: [`Beside`] says where the spot comes from and who sat where, [`Run`] how
//! it is solved and what the pot is worth.
//!
//! [`View`] reads the list for what has no use for a built game: the validator's sums, the words a reader must know, the nets'
//! features. It knows the fields it reads by name and refuses a list without them.

use super::call;
use super::draw_v3::SpotV3;
use super::drawn::{floored, DrawInfo, Drawn, Folded, Source, CLASS169, MAX_PLAYERS};
use super::mixes::{Mix, Tags};
use crate::postflop::multiway::inputs as many;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_runtime::gains::Rule;
use theta_study::spots::resolved;

/// The spot and how it is solved: all a solve reads, and what is known of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub inputs: List,
    pub beside: Beside,
    pub run: Run,
}

/// A file's list: of two players, or of three and more. They are told apart by how many players' hands they have.
#[derive(Clone, Debug, PartialEq)]
pub enum List {
    Two(Box<resolved::Inputs>),
    Many(Box<many::Inputs>),
}

impl Serialize for List {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            List::Two(i) => i.serialize(s),
            List::Many(i) => i.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for List {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<List, D::Error> {
        List::parse(&Value::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

impl List {
    pub fn parse(v: &Value) -> Result<List, String> {
        match v["hands"].as_array().map(Vec::len) {
            Some(2) => resolved::Inputs::parse(v).map(|i| List::Two(Box::new(i))),
            Some(_) => many::Inputs::parse(v).map(|i| List::Many(Box::new(i))),
            None => Err("inputs.hands: a list by player".into()),
        }
    }

    pub fn json(&self) -> Value {
        json!(self)
    }

    pub fn rules(&self) -> &str {
        match self {
            List::Two(i) => i.rules(),
            List::Many(i) => i.rules(),
        }
    }

    /// The list with one part of it changed.
    fn with(&self, change: impl FnOnce(&mut Value)) -> Result<List, String> {
        let mut v = self.json();
        change(&mut v);
        List::parse(&v)
    }

    /// The same spot with nobody able to bet.
    pub fn checked_down(&self) -> Result<List, String> {
        self.with(|v| {
            for menu in v["tree"]["bets"].as_array_mut().into_iter().flatten().flat_map(|p| p.as_array_mut().into_iter().flatten()) {
                for (name, x) in menu.as_object_mut().into_iter().flatten() {
                    *x = match name.as_str() {
                        "allin" => json!(false),
                        "donk" => Value::Null,
                        _ => json!([]),
                    };
                }
            }
        })
    }

    /// The same spot paid in chips.
    pub fn in_chips(&self) -> Result<List, String> {
        self.with(|v| v["payoffs"] = Value::Null)
    }

    /// What everybody has with the pot won, by who wins it (None: chips).
    pub fn pot_worth(&self) -> Result<Option<PotWorth>, String> {
        let said = match self {
            List::Two(i) => match i.paid()? {
                Some(p) => p.pot_worth(i.tree()?.0.pot)?,
                None => Value::Null,
            },
            List::Many(i) => i.pot_worth()?,
        };
        serde_json::from_value(said).map_err(|e| format!("pot_worth: {e}"))
    }
}

/// What the game does not read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beside {
    /// The players in the pot in the order they act: the seat's name and the player's own chips behind, chips of the list. (Two
    /// players in chips play for the smaller stack; the list then has that one for both.)
    pub players: Vec<Person>,
    /// The players who folded before the spot and what they fold, whether or not the solve counts their cards (`inputs.bunching`).
    pub folded: Vec<Folded>,
    /// Players dealt in; None: any (drawn without a preflop).
    pub seats: Option<u32>,
    /// Dead money of the hand that no list has a name for (its chips are in the pot).
    pub dead_small_blind: bool,
    pub straddle: Option<f64>,
    pub other_dead: f64,
    /// A hand outside a player's range is in the list with this weight, so that it is priced too (0: such hands are left out).
    pub floor: f64,
    /// A name for the bets ("realize-f33-t75-r-jam-cap2").
    pub menu: String,
    /// Drawn boards: the canonical flop and the suits its c, d, h, s were dealt as.
    pub canonical_board: Option<String>,
    pub suit_perm: Option<String>,
    pub source: Source,
    pub draw: DrawInfo,
    /// int-v3: the tournament around the spot, as drawn.
    pub context: Option<SpotV3>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub seat: String,
    pub behind: f64,
}

/// How the spot is solved, asked for in values; what the solve really ran with is `outputs.solved_with`. The names are a file's
/// where a file has the same thing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// "dcfr" or "dcfr+", and the power of t its averages are weighted by.
    pub algorithm: String,
    pub averaging: u32,
    /// "16-bit" or "f32", and how 16-bit rows round ("none" for f32).
    pub storage: String,
    pub rounding: String,
    pub check_every: u32,
    pub target: Target,
    /// A file's `pot_worth`; None: chips, where losing the pot is 0 and winning it the pot.
    pub pot_worth: Option<PotWorth>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Target {
    /// % of the pot.
    pub accuracy_pct: f64,
    /// "largest gain": of each player's gain over what the pot is worth to that player. Two players for chips until 2026-12-28: "mean gain".
    pub accuracy_of: String,
    pub max_iterations: u32,
}

/// The stop rule of the label solves.
///
/// Always every player's mistake, whatever a solve of the app is set to: a label is as wrong as the worse of its players.
/// (A mix's recipe names no rule: this one is the generator's.)
pub const ACCURACY_OF: Rule = Rule::Worst;

/// The rule a list was solved by; None: no solve of `players` for `payoff` stops so.
pub fn rule_of(run: &Run, players: usize, payoff: &str) -> Option<Rule> {
    Rule::parse(&run.target.accuracy_of).ok().filter(|r| *r == ACCURACY_OF || players == 2 && payoff == "chip")
}

/// In the unit of the list's prizes, by the player who wins the pot and then by player: what everybody has, with no more chips
/// put in and with everybody all-in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PotWorth {
    pub won_by: Vec<Vec<f64>>,
    pub all_in_won_by: Vec<Vec<f64>>,
}

impl PotWorth {
    /// By player: what the player has with the pot lost (to the next player of the list) and with it won.
    pub fn lose_win(&self) -> Vec<[f64; 2]> {
        let n = self.won_by.len();
        (0..n).map(|p| [self.won_by[(p + 1) % n][p], self.won_by[p][p]]).collect()
    }

    fn square(&self) -> bool {
        let n = self.won_by.len();
        self.all_in_won_by.len() == n && self.won_by.iter().chain(&self.all_in_won_by).all(|r| r.len() == n && r.iter().all(|x| x.is_finite()))
    }
}

/// Whether two machines' worth of the pot is the same: within a millionth of what winning it adds. A file says a difference; a
/// record is refused for it.
pub fn same_worth(a: &Option<PotWorth>, b: &Option<PotWorth>) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return a.is_none() && b.is_none() };
    if !a.square() || !b.square() || a.won_by.len() != b.won_by.len() {
        return false;
    }
    let swing: Vec<f64> = b.lose_win().iter().map(|[lose, win]| (win - lose).abs()).collect();
    let close = |x: &[Vec<f64>], y: &[Vec<f64>]| x.iter().flatten().zip(y.iter().flatten()).enumerate().all(|(k, (x, y))| (x - y).abs() <= 1e-6 * swing[k % swing.len()]);
    close(&a.won_by, &b.won_by) && close(&a.all_in_won_by, &b.all_in_won_by)
}

/// A name for a recipe's bets, every size in it.
fn menu_of(s: &theta_preflop::realize::Settings) -> String {
    let b = &s.bets;
    let pcts = |v: &[f64]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("-");
    let more = |name: &str, v: &[f64]| if v.is_empty() { String::new() } else { format!("-{name}{}", pcts(v)) };
    format!("realize-f{}-t{}-r{}{}{}{}-cap{}", pcts(&b.flop), pcts(&b.turn), pcts(&b.river), more("raise", &b.raise), more("donk", &b.donk), if b.allin { "-jam" } else { "" }, b.cap)
}

impl Spot {
    /// Spot `n` of a mix, complete.
    pub fn new(mix: &Mix, n: u64) -> Result<Spot, String> {
        Spot::of(mix, mix.draw.drawn(n)?)
    }

    /// The complete spot of a drawn spot under a mix: the list of its call.
    pub fn of(mix: &Mix, d: Drawn) -> Result<Spot, String> {
        let (s, e) = (&mix.solve, &mix.engine);
        d.check()?;
        if theta_runtime::compat::name() != "fixed" {
            return Err(format!("this process solves by {} rules (THETA_COMPAT): the data's spots are of the fixed ones", theta_runtime::compat::name()));
        }
        if d.payoff.kind != mix.tags.payoff {
            return Err(format!("the spot pays {}, the mix is tagged {}", d.payoff.kind, mix.tags.payoff));
        }
        let (_, args) = call::call(&d, s, e)?;
        let inputs = if d.players.len() == 2 { List::Two(Box::new(resolved::Inputs::of_call(&args)?)) } else { List::Many(Box::new(many::Inputs::of_call(&args)?)) };
        // The one setting no call can say.
        let on_folds = inputs.json()["rake"]["on_folds"].as_bool();
        if on_folds != d.rake.as_ref().map(|r| r.on_folds) {
            return Err(format!("the spot's rake on pots won by a fold: {:?}, the program's list says {on_folds:?}", d.rake.map(|r| r.on_folds)));
        }
        let run = Run {
            algorithm: e.algorithm.clone(),
            averaging: e.averaging,
            storage: e.storage.clone(),
            rounding: e.rounding.clone(),
            check_every: e.check_every,
            target: Target {
                accuracy_pct: s.target_pct,
                accuracy_of: ACCURACY_OF.name().into(),
                // One run to the larger cap: a second try from nothing would walk the same way to the first cap.
                max_iterations: s.max_iterations.max(mix.retry_max_iterations),
            },
            pot_worth: inputs.pot_worth()?,
        };
        View::of(&inputs.json())?.filed_under(&mix.tags)?;
        let b = &d.table.blinds;
        let beside = Beside {
            players: d.players.iter().map(|p| Person { seat: p.0.clone(), behind: p.1 }).collect(),
            folded: d.folded,
            seats: d.table.seats,
            dead_small_blind: b.dead_sb,
            straddle: b.straddle,
            other_dead: b.other_dead_bb,
            floor: s.floor,
            menu: menu_of(s),
            canonical_board: d.canonical_board,
            suit_perm: d.suit_perm,
            source: Source { kind: mix.tags.source.clone(), visibility: mix.tags.visibility.clone() },
            draw: d.draw,
            context: d.context,
        };
        Ok(Spot { inputs, beside, run })
    }

    pub fn view(&self) -> Result<View, String> {
        View::of(&self.inputs.json())
    }

    /// Whether these are the inputs `drawn` again: everything equal, except that what the pot is worth, which is worked out from
    /// the stacks and the prizes, may differ in its last digits. Above 10 players left it comes from DE-ICM's exponentials, whose
    /// last bit is the machine's own maths library's: a record made on a Mac is checked on Linux.
    pub fn same_spot(&self, drawn: &Spot) -> bool {
        let (a, b) = (&self.run, &drawn.run);
        same_worth(&a.pot_worth, &b.pot_worth) && Run { pot_worth: None, ..a.clone() } == Run { pot_worth: None, ..b.clone() } && self.inputs == drawn.inputs && self.beside == drawn.beside
    }

    /// Whether what stands beside the list fits it, and the names every field may take.
    pub fn check(&self) -> Result<(), String> {
        let (v, b) = (self.view()?, &self.beside);
        let n = v.weights.len();
        let one_of = |what: &str, x: &str, of: &[&str]| if of.contains(&x) { Ok(()) } else { Err(format!("{what} {x:?} ({})", of.join(", "))) };
        one_of("source.kind", &b.source.kind, &super::mixes::SOURCES)?;
        one_of("source.visibility", &b.source.visibility, &["public", "private"])?;
        if v.street() == "?" || !(v.pot > 0.0) {
            return Err(format!("board {:?} (3 to 5 cards), a pot of {}", v.board, v.pot));
        }
        // Two players in chips play for the smaller stack.
        let own: Vec<f64> = b.players.iter().map(|p| p.behind).collect();
        let plays = own.iter().copied().fold(f64::INFINITY, f64::min);
        let want = if n == 2 && v.payoff == "chip" { vec![plays; own.len()] } else { own };
        if want.len() != n || want.iter().zip(&v.behind).any(|(a, b)| (a - b).abs() > 1e-9 * b.max(1.0)) || b.players.iter().any(|p| p.seat.is_empty()) {
            return Err(format!("beside.players have {want:?} behind, the list {:?}", v.behind));
        }
        if b.seats.is_some_and(|s| !(n + b.folded.len()..=MAX_PLAYERS).contains(&(s as usize))) {
            return Err(format!("beside.seats {:?} with {n} in the pot and {} folded", b.seats, b.folded.len()));
        }
        if v.payoff != "chip" && b.seats.is_some_and(|s| s as usize > v.behind.len() + v.others.len()) {
            return Err(format!("beside.seats {:?} with {} players left: everyone dealt in is still in the tournament", b.seats, v.behind.len() + v.others.len()));
        }
        if v.bunching != "none" {
            let named = b.folded.iter().map(|f| Ok(list_of(&floored(CLASS169, &super::arrays::to_u16s(&f.range)?, 0.0)?))).collect::<Result<Vec<_>, String>>()?;
            if named != v.folded {
                return Err("beside.folded are not the players whose cards the list counts".into());
            }
        }
        let r = &self.run;
        one_of("run.algorithm", &r.algorithm, &["dcfr", "dcfr+"])?;
        one_of("run.storage", &r.storage, &["16-bit", "f32"])?;
        if r.check_every == 0 || !(r.target.accuracy_pct >= 0.0) || r.target.max_iterations == 0 {
            return Err("run: checks at least every iteration, an accuracy and a cap".into());
        }
        match &r.pot_worth {
            None if v.payoff == "chip" => {}
            Some(w) if v.payoff != "chip" && w.square() && w.won_by.len() == n => {}
            w => return Err(format!("run.pot_worth of a {} spot of {n} players: {w:?}", v.payoff)),
        }
        if let Some(c) = &b.context {
            c.check(c.table_centi.len())?;
            if v.payoff != "chip" {
                // Every player left has a stack: the table's first (the context's table_centi), then the other tables'.
                let s: Vec<f64> = v.behind.iter().chain(&v.others).copied().collect();
                if s.len() as u64 != c.players_left {
                    return Err(format!("the list has {} stacks, beside.context {} players left", s.len(), c.players_left));
                }
                if s.iter().zip(&c.table_centi).any(|(a, b)| (a * 100.0).round() as u64 != *b) {
                    return Err("the list's stacks must start with beside.context.table_centi (hundredths)".into());
                }
            }
            if (c.icm_model == "chip-ev") != (v.payoff == "chip") {
                return Err("beside.context.icm_model chip-ev goes with a chip payoff only".into());
            }
            if (c.ante_milli_bb as f64 / 1000.0 - v.ante.0).abs() > 1e-12 {
                return Err(format!("beside.context has an ante of {} thousandths, the list {}", c.ante_milli_bb, v.ante.0));
            }
        }
        Ok(())
    }

    /// Whether this build can solve it, else why not. A record this build cannot solve can still be read.
    pub fn solvable(&self) -> Result<(), String> {
        self.check()?;
        let (v, r) = (self.view()?, &self.run);
        let n = v.weights.len();
        if !many::SOLVES.contains(&n) {
            return Err(format!("{n} players to the {}: this build solves 2 to 4", v.street()));
        }
        if n > 2 && r.storage != "f32" {
            return Err("three or more players need f32 storage (16-bit stops improving near 0.4-0.7 % of the pot)".into());
        }
        if rule_of(r, n, &v.payoff).is_none() {
            return Err(format!("a stop at the {:?} of {n} players: not solved by this build", r.target.accuracy_of));
        }
        if self.inputs.rules() != theta_runtime::compat::name() {
            return Err(format!("the spot asks for {} rules, this process solves by {} (THETA_COMPAT)", self.inputs.rules(), theta_runtime::compat::name()));
        }
        Ok(())
    }
}

/// Hands with a weight, by combo.
fn list_of(w: &[f32]) -> Vec<(usize, f32)> {
    w.iter().copied().enumerate().filter(|x| x.1 > 0.0).collect()
}

/// A shared list, read for what the data tools need of it.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub board: String,
    pub pot: f64,
    /// By player: chips behind (under prizes the player's own at the table, else what can still be put in).
    pub behind: Vec<f64>,
    /// By player: 1,326 weights, theta-cards-v1 order.
    pub weights: Vec<Vec<f32>>,
    /// The ante and who pays it, by the list's words.
    pub ante: (f64, String),
    /// One of `drawn::PAYOFFS`.
    pub payoff: String,
    /// The most rake a hand can pay, given all chips behind; 0: none.
    pub most_rake: f64,
    /// "none", or how the folded players' cards are counted.
    pub bunching: String,
    /// The folded players whose cards count: (combo, weight).
    pub folded: Vec<Vec<(usize, f32)>>,
    /// ICM: every other stack left and the prizes, first place first.
    pub others: Vec<f64>,
    pub payouts: Vec<f64>,
    /// Settings of the game no net and no tool here has seen, by name.
    pub unusual: Vec<String>,
}

fn at<'a>(v: &'a Value, path: &str) -> Result<&'a Value, String> {
    v.pointer(path).ok_or_else(|| format!("inputs{}: missing", path.replace('/', ".")))
}

fn number(v: &Value, path: &str) -> Result<f64, String> {
    at(v, path)?.as_f64().filter(|x| x.is_finite()).ok_or_else(|| format!("inputs{}: a number", path.replace('/', ".")))
}

fn numbers(v: &Value, path: &str) -> Result<Vec<f64>, String> {
    let list = at(v, path)?.as_array().and_then(|a| a.iter().map(|x| x.as_f64().filter(|x| x.is_finite())).collect::<Option<Vec<f64>>>());
    list.ok_or_else(|| format!("inputs{}: a list of numbers", path.replace('/', ".")))
}

/// 1,326 weights of `[[weight, "AhKh AdKd"], ...]`.
fn weights(hands: &Value) -> Result<Vec<f32>, String> {
    let mut out = vec![0f32; 1326];
    for pair in hands.as_array().ok_or("inputs.hands: a list by player")? {
        let (Some(w), Some(names)) = (pair[0].as_f64().filter(|w| *w > 0.0 && *w <= 1.0), pair[1].as_str()) else { return Err(format!("inputs.hands: {pair}")) };
        for name in names.split(' ') {
            let cards = super::arrays::board_cards(name)?;
            let [a, b] = cards[..] else { return Err(format!("inputs.hands: no hand {name:?}")) };
            let i = theta_postflop::cards::combo_index(a, b);
            if a == b || out[i] != 0.0 {
                return Err(format!("inputs.hands: {name} twice"));
            }
            out[i] = w as f32;
        }
    }
    Ok(out)
}

impl View {
    pub fn of(list: &Value) -> Result<View, String> {
        let hands = at(list, "/hands")?.as_array().ok_or("inputs.hands: a list by player")?;
        let n = hands.len();
        let can_put_in = numbers(list, "/tree/stacks")?;
        if !(2..=MAX_PLAYERS).contains(&n) || can_put_in.len() != n {
            return Err(format!("inputs: hands of {n} players, stacks of {}", can_put_in.len()));
        }
        let pot = number(list, "/tree/pot")?;
        let (mut behind, mut payoff, mut others, mut payouts) = (can_put_in.clone(), "chip".to_string(), vec![], vec![]);
        let mut unusual = Vec::new();
        if !at(list, "/payoffs")?.is_null() {
            let table = numbers(list, "/payoffs/behind")?;
            let seats: Vec<usize> = numbers(list, "/payoffs/seats")?.iter().map(|&s| s as usize).collect();
            if seats.len() != n || seats.iter().any(|&s| s >= table.len()) {
                return Err(format!("inputs.payoffs.seats: {seats:?} at a table of {}", table.len()));
            }
            behind = seats.iter().map(|&s| table[s]).collect();
            others = (0..table.len()).filter(|i| !seats.contains(i)).map(|i| table[i]).collect();
            let name = at(list, "/payoffs/model/name")?.as_str().ok_or("inputs.payoffs.model.name: a word")?;
            let bounty = list.pointer("/payoffs/model/bounty").is_some_and(|b| !b.is_null());
            payoff = match name {
                "icm" | "mtt_icm" | "fgs" if bounty => "bounty",
                "icm" | "mtt_icm" => "icm",
                other => other,
            }
            .to_string();
            if name == "mtt_icm" {
                others.extend(numbers(list, "/payoffs/model/other_stacks")?);
            }
            if name != "milestone" {
                payouts = numbers(list, "/payoffs/model/payouts")?;
            }
        }
        let most_rake = match at(list, "/rake")? {
            Value::Null => 0.0,
            r => {
                if r["on_folds"] != true {
                    unusual.push("rake_spares_folds".into());
                }
                let all = (pot + can_put_in.iter().sum::<f64>()) * number(r, "/fraction")?;
                r["cap"].as_f64().map_or(all, |c| c.min(all))
            }
        };
        let bunching = match at(list, "/bunching")? {
            Value::Null => "none".to_string(),
            b => b["method"].as_str().ok_or("inputs.bunching.method: a word")?.to_string(),
        };
        if (at(list, "/poker_game")?.as_str(), at(list, "/betting")?.as_str()) != (Some("holdem"), Some("no_limit")) {
            unusual.push(format!("game_{}_{}", list["betting"].as_str().unwrap_or("?"), list["poker_game"].as_str().unwrap_or("?")));
        }
        if at(list, "/rules")? != "fixed" {
            unusual.push(format!("rules_{}", list["rules"].as_str().unwrap_or("?")));
        }
        let ante = at(list, "/ante")?.as_f64().zip(at(list, "/ante_type")?.as_str()).ok_or("inputs.ante, inputs.ante_type: a spot of the data says its ante and who pays it (0 for none)")?;
        if list["blinds_given"] != true {
            return Err("inputs.blinds_given: a spot of the data says its blinds".into());
        }
        let folded = match &list["bunching"] {
            Value::Null => vec![],
            b => b["folded"].as_array().ok_or("inputs.bunching.folded: a list")?.iter().map(|h| weights(h).map(|w| list_of(&w))).collect::<Result<_, _>>()?,
        };
        let t = at(list, "/tree")?;
        // (No list of three and more players has rules by the runout.)
        if t["runout_rules"].as_array().map_or(n == 2, |r| !r.is_empty()) {
            unusual.push("runout_rules".into());
        }
        if t["caps"].as_object().is_none_or(|c| c.values().any(|v| !v.is_null())) {
            unusual.push("bet_caps".into());
        }
        Ok(View { board: at(list, "/tree/board")?.as_str().ok_or("inputs.tree.board: cards")?.to_string(), pot, behind, weights: hands.iter().map(weights).collect::<Result<_, _>>()?, ante: (ante.0, ante.1.to_string()), payoff, most_rake, bunching, folded, others, payouts, unusual })
    }

    /// The effective stack: the smallest chips behind (what a 2-way solve plays for).
    pub fn eff_stack(&self) -> f64 {
        self.behind.iter().copied().fold(f64::INFINITY, f64::min)
    }

    pub fn street(&self) -> &'static str {
        match self.board.len() {
            6 => "flop",
            8 => "turn",
            10 => "river",
            _ => "?",
        }
    }

    /// The tags a record is filed and trained by must be the list's own.
    pub fn filed_under(&self, t: &Tags) -> Result<(), String> {
        let (tags, list) = ((t.pot_players as usize, t.start.as_str(), t.payoff.as_str()), (self.weights.len(), self.street(), self.payoff.as_str()));
        if tags == list { Ok(()) } else { Err(format!("tagged {tags:?} (players, street, payoff), the list is {list:?}")) }
    }

    /// What a reader has to know (`record::known`).
    pub fn requires(&self) -> Vec<String> {
        let mut out = vec![format!("start:{}", self.street()), format!("players:{}", self.weights.len()), format!("payoff:{}", self.payoff)];
        if self.most_rake > 0.0 {
            out.push("rake".into());
        }
        if self.bunching != "none" {
            out.push(format!("bunching:{}", self.bunching));
        }
        out.extend(self.unusual.iter().cloned());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A list as resolved.rs writes it.
    fn list(players: usize) -> Value {
        let menu = json!({"bet": [50.0], "raise": [], "reraise": [], "donk": null, "allin": true});
        json!({"version": 1, "poker_game": "holdem", "betting": "no_limit", "rules": "fixed", "small_blind": 0.5, "big_blind": 1.0, "blinds_given": true, "ante": 1.0, "ante_type": "big_blind_ante_first",
            "tree": {"board": "Ks7d2c", "pot": 10.0, "stacks": vec![20.0; players], "bets": vec![vec![menu; 3]; players], "bets_and_raises_per_street": 1, "allin_threshold": 0.0, "allin_commit": [0.0, 0.0, 0.0],
                "chip_unit": 0.01, "caps": {"max_bet": null, "max_bet_total": null, "max_raises": null, "bet_increment": null, "min_bet": null}, "runout_rules": []},
            "hands": vec![json!([[1.0, "AsAh AsAd"], [0.25, "QcJc"]]); players], "rake": null, "payoffs": null, "bunching": null})
    }

    #[test]
    fn a_list_is_read_for_its_words_and_numbers() {
        let v = View::of(&list(2)).unwrap();
        assert_eq!(v.requires(), ["start:flop", "players:2", "payoff:chip"]);
        let c = |s: &str| v.weights[1][theta_postflop::cards::combo_index(super::super::arrays::board_cards(s).unwrap()[0], super::super::arrays::board_cards(s).unwrap()[1])];
        assert_eq!((c("AhAs"), c("JcQc"), c("KdKh")), (1.0, 0.25, 0.0));
        let mut l = list(3);
        l["payoffs"] = json!({"behind": [9.0, 20.0, 31.0, 44.0, 5.0], "seats": [4, 1, 2], "model": {"name": "mtt_icm", "payouts": [3.0, 1.0], "other_stacks": [7.0, 8.0], "bounty": null}});
        l["rake"] = json!({"fraction": 0.05, "cap": 1.0, "on_folds": true});
        l["bunching"] = json!({"method": "exact", "folded": [], "counted": {}});
        let v = View::of(&l).unwrap();
        assert_eq!((v.behind, v.others, v.payouts, v.most_rake), (vec![5.0, 20.0, 31.0], vec![9.0, 44.0, 7.0, 8.0], vec![3.0, 1.0], 1.0));
        l["tree"]["runout_rules"] = json!([{}]);
        assert_eq!(View::of(&l).unwrap().requires(), ["start:flop", "players:3", "payoff:icm", "rake", "bunching:exact", "runout_rules"]);
        l["payoffs"]["model"]["bounty"] = json!({"type": "knockout", "amount": 1.0});
        assert_eq!(View::of(&l).unwrap().payoff, "bounty");
    }

    #[test]
    fn a_list_without_a_field_it_needs_is_refused_by_name() {
        for path in ["/tree/pot", "/tree/stacks", "/tree/board", "/hands", "/rake", "/payoffs", "/bunching", "/rules", "/ante", "/ante_type", "/poker_game", "/betting"] {
            let mut l = list(2);
            let (at, k) = path.rsplit_once('/').unwrap();
            l.pointer_mut(at).unwrap().as_object_mut().unwrap().shift_remove(k);
            let e = View::of(&l).unwrap_err();
            assert!(e.contains(k), "{path}: {e}");
        }
        let mut l = list(2);
        l["hands"][0] = json!([[1.0, "AsAh AhAs"]]);
        assert!(View::of(&l).unwrap_err().contains("twice"));
    }

    #[test]
    fn a_list_without_its_ante_or_its_blinds_is_refused() {
        for (k, x) in [("ante", Value::Null), ("ante_type", Value::Null), ("blinds_given", json!(false))] {
            let mut l = list(2);
            l[k] = x;
            assert!(View::of(&l).unwrap_err().contains("a spot of the data says"), "{k}");
        }
    }

    #[test]
    fn the_worth_of_the_pot_is_compared_within_a_millionth_of_it() {
        let w = |lose: f64, win: f64| Some(PotWorth { won_by: vec![vec![win, lose], vec![lose, win]], all_in_won_by: vec![vec![win, lose]; 2] });
        assert!(same_worth(&w(0.2, 0.200001), &w(0.2, 0.200001 + 1e-13)));
        assert!(!same_worth(&w(0.2, 0.200001), &w(0.2, 0.200001 + 1e-11)));
        assert!(!same_worth(&w(0.2, 0.3), &None) && same_worth(&None, &None));
        assert_eq!(w(0.2, 0.3).unwrap().lose_win(), [[0.2, 0.3]; 2]);
    }
}
