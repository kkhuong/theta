//! The spot of a record, form 3 on the shared list: `inputs` is the list a `.theta` file holds (docs/reference/theta-format.md,
//! `settings.inputs`), made and read by the same code as a file's; the game is built from it and from nothing else. What only
//! data need stands beside it and changes no number: [`Beside`] says where the spot comes from and who sat where, [`Run`] how
//! it was solved and what the pot is worth.
//!
//! [`View`] reads the list for what has no use for a built game: the validator's sums, the words a reader must know, the nets'
//! features. It knows the fields it reads by name and refuses a list without them.

use super::draw_v3::SpotV3;
use super::inputs::{Ante, Blinds, DrawInfo, Source, MAX_PLAYERS};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What the game does not read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Beside {
    /// The players in the pot in the order they act: the seat's name and the player's own chips behind, chips of the list. (Two
    /// players in chips play for the smaller stack; the list then has that one for both.)
    pub players: Vec<Person>,
    /// The seats that folded before the spot, whether or not the solve counts their cards.
    pub folded: Vec<String>,
    /// Players dealt in; None: any (drawn without a preflop).
    pub seats: Option<u32>,
    pub ante: Ante,
    pub blinds: Option<Blinds>,
    /// Drawn boards: the canonical flop and the suits its c, d, h, s were dealt as.
    pub canonical_board: Option<String>,
    pub suit_perm: Option<String>,
    pub source: Source,
    /// None: imported data.
    pub draw: Option<DrawInfo>,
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
    pub algorithm: String,
    /// The averages are weighted by t to this power.
    pub averaging: u32,
    pub storage: String,
    pub rounding: String,
    pub merge_rivers: bool,
    pub check_every: u32,
    pub target: Target,
    /// A file's `pot_worth`; None: chips, where losing the pot is 0 and winning it the pot.
    pub pot_worth: Option<PotWorth>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Target {
    /// % of the pot.
    pub accuracy_pct: f64,
    /// "mean gain" (as `postflop_solve` stops), or "largest gain": of each player's gain over what the pot is worth to that player.
    pub accuracy_of: String,
    pub max_iterations: u32,
}

/// By player, in the unit of the list's prizes: what the player has with the pot lost and with it won, no more chips put in
/// (`theta_study::spots::icm::Payoffs::pot_worth`). The fingerprint does not see the prizes; this does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PotWorth {
    pub losing: Vec<f64>,
    pub winning: Vec<f64>,
}

/// Whether two machines' worth of the pot is the same: within a millionth of what winning it adds. A file says a difference; a
/// record is refused for it.
pub fn same_worth(a: &PotWorth, b: &PotWorth) -> bool {
    let n = b.losing.len();
    [a.losing.len(), a.winning.len(), b.winning.len()] == [n; 3]
        && (0..n).all(|p| (a.losing[p] - b.losing[p]).abs().max((a.winning[p] - b.winning[p]).abs()) <= 1e-6 * (b.winning[p] - b.losing[p]).abs())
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
    /// One of `inputs::PAYOFFS`.
    pub payoff: String,
    /// The most rake a hand can pay, given all chips behind; 0: none.
    pub most_rake: f64,
    /// "none", or how the folded players' cards are counted.
    pub bunching: String,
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
        if at(list, "/rules")? != "fixed" {
            unusual.push(format!("rules_{}", list["rules"].as_str().unwrap_or("?")));
        }
        let t = at(list, "/tree")?;
        if t["runout_rules"].as_array().is_none_or(|r| !r.is_empty()) {
            unusual.push("runout_rules".into());
        }
        if t["caps"].as_object().is_none_or(|c| c.values().any(|v| !v.is_null())) {
            unusual.push("bet_caps".into());
        }
        Ok(View { board: at(list, "/tree/board")?.as_str().ok_or("inputs.tree.board: cards")?.to_string(), pot, behind, weights: hands.iter().map(weights).collect::<Result<_, _>>()?, payoff, most_rake, bunching, others, payouts, unusual })
    }

    pub fn street(&self) -> &'static str {
        match self.board.len() {
            6 => "flop",
            8 => "turn",
            10 => "river",
            _ => "?",
        }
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
        json!({"version": 1, "rules": "fixed",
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
        for path in ["/tree/pot", "/tree/stacks", "/tree/board", "/hands", "/rake", "/payoffs", "/bunching", "/rules"] {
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
    fn the_worth_of_the_pot_is_compared_within_a_millionth_of_it() {
        let w = |lose: f64, win: f64| PotWorth { losing: vec![lose], winning: vec![win] };
        assert!(same_worth(&w(0.2, 0.200001), &w(0.2, 0.200001 + 1e-13)));
        assert!(!same_worth(&w(0.2, 0.200001), &w(0.2, 0.200001 + 1e-11)));
        assert!(!same_worth(&w(0.2, 0.3), &PotWorth { losing: vec![], winning: vec![] }));
    }
}
