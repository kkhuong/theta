//! Ranges from GTO Wizard.
//!
//! Three sources, all turned into theta's ranges:
//!
//! - **Text** GTO Wizard copies ("AA,AKs:0.5,AsKd:0.25"): weights per class or per combo.
//!   theta-preflop's parser reads it ([`range_from_text`]).
//! - **Per-combo arrays** from GTO Wizard's solution data (`strategy`, `range` of a spot): 1326
//!   numbers in GTO Wizard's combo order. That order is theta's own
//!   ([`theta_preflop::hands::combo_index`]: cards `rank * 4 + suit`, combo `hi * (hi - 1) / 2 + lo`,
//!   checked in the tests), so the array is used as it is ([`range_from_combos`]).
//! - **Saved trees** in the `kk/1` format (what the poker-coach GTOW crawler writes: `meta` with
//!   `order` = the 169 class names, and `nodes` keyed by spot name, each with the action `line`,
//!   the `actor`, its `actions` and `f` = per action, the % of each class that takes it).
//!   [`Tree::range`] gives a player's range at any spot: the product, over the player's earlier
//!   decisions on the line, of how often each class took the action played.

use serde_json::Value;
use theta_preflop::cards::parse_card;
use theta_preflop::hands::combo_index;
use theta_preflop::hands::{class_index, class_name, NUM_CLASSES, NUM_COMBOS};
use theta_preflop::range::{format_range, parse_range, Range};
use theta_runtime::error::{Context, Error};

mod error;
pub use error::ChartError;

/// Per-combo weights (0..1) from GTO Wizard's range text: comma-separated items, each a combo
/// ("AsKd") or anything theta's class parser reads ("AA", "AKs", "KQo+", "22-55"), with an
/// optional ":weight". A later item overrides an earlier one for the combos it names. HRC's notation is read too. What cannot be read is an error that names it.
pub fn range_from_text(text: &str) -> Result<Vec<f64>, Error> {
    Ok(read_range(text)?.0)
}

/// The same, with what a person should know of it: hands whose weight a later item changes (a single combo after its hand is meant so, and not said).
pub fn read_range(text: &str) -> Result<(Vec<f64>, Option<String>), Error> {
    let text = &in_letters(text);
    from_items(text).or_else(|why| from_whole(text).map(|w| (w, None)).ok_or(why))
}

/// Suit signs as letters: "A♠K♠" is "AsKs".
fn in_letters(text: &str) -> String {
    text.chars().filter(|c| *c != '\u{fe0f}').map(|c| match c { '♠' | '♤' => 's', '♥' | '♡' => 'h', '♦' | '♢' => 'd', '♣' | '♧' => 'c', c => c }).collect()
}

/// The parts of HRC's notation that reach over several items ("[50]JJ, TT[/50]", "AA: 0.5") or are no list ("20%"): None unless all of it is read. Its parser
/// spreads a single combo over its class, so a text with one in it is none of its.
fn from_whole(text: &str) -> Option<Vec<f64>> {
    let combo = |item: &str| {
        let card = |at: std::ops::Range<usize>| item.get(at).and_then(parse_card);
        card(0..2).is_some() && card(2..4).is_some()
    };
    if text.split([',', ';', ' ', '\n', ']']).any(combo) || theta_preflop::range_warn::unread(text).is_some() {
        return None;
    }
    let weights = combos_of(&parse_range(text)?);
    weights.iter().any(|w| *w > 0.0).then_some(weights)
}

fn unread(item: &str) -> Error {
    theta_runtime::fault::said::range_part(item).error(format!("not a hand or range: {item:?}"))
}

/// "AKs", "AKs:0.5" or "AKs@50%" (`whole`: with its group around it, for the refusal).
fn hand_and_weight<'a>(item: &'a str, whole: &str) -> Result<(&'a str, f64), Error> {
    let bad = |what: &str| theta_runtime::fault::said::range_part(item).error(format!("{what} in {item:?}"));
    let (hand, weight) = if let Some((hand, percent)) = item.split_once('@') {
        (hand, percent.trim_end_matches('%').parse::<f64>().map_err(|_| unread(whole))? / 100.0)
    } else if let Some((hand, weight)) = item.rsplit_once(':') {
        (hand.trim(), weight.trim().parse::<f64>().map_err(|_| bad("bad weight"))?)
    } else {
        (item, 1.0)
    };
    if (0.0..=1.0).contains(&weight) { Ok((hand, weight)) } else { Err(bad("weight out of 0..1")) }
}

fn from_items(text: &str) -> Result<(Vec<f64>, Option<String>), Error> {
    let mut out = vec![0.0; NUM_COMBOS];
    let mut given = vec![false; NUM_COMBOS];
    let mut note = None;
    let mut any = false;
    // HRC's groups, "[50]JJ, TT[/50]": what is in one has its share of the combos.
    let mut group: Option<(&str, f64)> = None;
    for item in text
        .split([',', ';', '\n', '\r', '\t', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let whole = item;
        let mut item = item;
        if let Some((share, rest)) = item.strip_prefix('[').and_then(|r| r.split_once(']')).filter(|(s, _)| !s.starts_with('/')) {
            let part = share.parse::<f64>().ok().filter(|p| (0.0..=100.0).contains(p) && group.is_none()).ok_or_else(|| unread(whole))?;
            (group, item) = (Some((share, part / 100.0)), rest);
        }
        let closes = match (item.split_once("[/"), group) {
            (Some((rest, end)), Some((share, _))) if end.strip_suffix(']') == Some(share) => {
                item = rest;
                true
            }
            (Some(_), _) => return Err(unread(whole)),
            _ => false,
        };
        let share = group.map_or(1.0, |g| g.1);
        if closes {
            group = None;
        }
        if item.is_empty() {
            continue;
        }
        let (hand, weight) = hand_and_weight(item, whole)?;
        if hand.len() == 4 {
            if let (Some(a), Some(b)) = (parse_card(&hand[..2]), parse_card(&hand[2..])) {
                if a != b {
                    let i = combo_index(a, b);
                    (out[i], given[i], any) = (weight * share, true, true);
                    continue;
                }
            }
        }
        // ("AKS": a capital for the suiting is as clear as a small one.)
        let small = hand.len() == 3 && hand.ends_with(['S', 'O']) && !hand.starts_with(|c: char| c.is_ascii_lowercase());
        let hand = &if small { format!("{}{}", &hand[..2], hand[2..].to_lowercase()) } else { hand.to_string() };
        if let Some(part) = theta_preflop::range_warn::unread(hand) {
            return Err(theta_runtime::fault::said::range_part(&part).error(format!("not a hand or range: {hand:?}")));
        }
        let classes = parse_range(hand)
            .ok_or_else(|| theta_runtime::fault::said::range_part(hand).error(format!("not a hand or range: {hand:?}")))?;
        for (i, w) in combos_of(&classes).into_iter().enumerate() {
            if w > 0.0 {
                if given[i] && out[i] != weight * w * share {
                    note.get_or_insert_with(|| named_twice(whole));
                }
                (out[i], given[i], any) = (weight * w * share, true, true);
            }
        }
    }
    if let Some((share, _)) = group {
        return Err(unread(&format!("[{share}]")));
    }
    if !any {
        return Err(theta_runtime::err!("not a range: {text:?}"));
    }
    Ok((out, note))
}

/// A word for who pasted a range in which a later item changes the weight of hands before it.
fn named_twice(item: &str) -> String {
    format!("The range names some hands twice: {item} counts, being the last.")
}

/// Per-combo weights from a GTO Wizard per-combo array (its order is theta's).
pub fn range_from_combos(values: &[f64]) -> Result<Vec<f64>, ChartError> {
    if values.len() != NUM_COMBOS {
        return Err(ChartError::ComboCount(values.len()));
    }
    if let Some(&weight) = values.iter().find(|w| !w.is_finite() || **w < 0.0) {
        return Err(ChartError::Weight(weight));
    }
    Ok(values.to_vec())
}

/// One action of a saved spot.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    /// GTO Wizard's code: `F`, `C`, `X`, `R<to>`, `RAI`...
    pub code: String,
    pub name: String,
    /// Raise to, in big blinds (0 for fold / call / check).
    pub size: f64,
    pub allin: bool,
    /// How often the actor takes it, % of all its hands.
    pub freq: f64,
    /// % of each class (theta class index) that takes it.
    pub by_class: Range,
}

/// One saved spot.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub name: String,
    /// Codes of the actions before it, joined by `-` ("" = first decision).
    pub line: String,
    pub actor: String,
    pub actions: Vec<Action>,
}

/// A saved GTO Wizard tree (`kk/1`).
#[derive(Debug, Clone)]
pub struct Tree {
    pub meta: Value,
    pub spots: Vec<Spot>,
}

impl Tree {
    pub fn parse(text: &str) -> Result<Tree, ChartError> {
        let tree: Value = serde_json::from_str(text).map_err(ChartError::NotJson)?;
        let meta = tree
            .get("meta")
            .cloned()
            .ok_or(ChartError::NoMeta)?;
        let order: Vec<usize> = meta["order"]
            .as_array()
            .ok_or(ChartError::NoOrder)?
            .iter()
            .map(|name| {
                name.as_str()
                    .and_then(class_index)
                    .ok_or_else(|| ChartError::NoClass(name.to_string()))
            })
            .collect::<Result<_, _>>()?;
        if order.len() != NUM_CLASSES {
            return Err(ChartError::OrderLength(order.len()));
        }
        let nodes = tree
            .get("nodes")
            .and_then(Value::as_object)
            .ok_or(ChartError::NoNodes)?;
        let mut spots = Vec::with_capacity(nodes.len());
        for (name, node) in nodes {
            let spot = || name.clone();
            let listed = node["actions"]
                .as_array()
                .ok_or_else(|| ChartError::NoActions { spot: spot() })?;
            let rows = node["f"]
                .as_array()
                .ok_or_else(|| ChartError::NoFrequencies { spot: spot() })?;
            if rows.len() != listed.len() {
                return Err(ChartError::OtherRows {
                    spot: spot(),
                    actions: listed.len(),
                    rows: rows.len(),
                });
            }
            let mut actions = Vec::with_capacity(listed.len());
            for (action, row) in listed.iter().zip(rows) {
                let row = row
                    .as_array()
                    .ok_or_else(|| ChartError::NoRow { spot: spot() })?;
                if row.len() != NUM_CLASSES {
                    return Err(ChartError::RowLength {
                        spot: spot(),
                        numbers: row.len(),
                    });
                }
                let mut by_class = [0f32; NUM_CLASSES];
                for (&class, percent) in order.iter().zip(row) {
                    by_class[class] = percent.as_f64().ok_or_else(|| ChartError::NoNumber {
                        spot: spot(),
                        given: percent.to_string(),
                    })? as f32;
                }
                actions.push(Action {
                    code: action["code"].as_str().unwrap_or("").to_string(),
                    name: action["name"].as_str().unwrap_or("").to_string(),
                    size: action["size"].as_f64().unwrap_or(0.0),
                    allin: action["allin"].as_bool().unwrap_or(false),
                    freq: action["freq"].as_f64().unwrap_or(0.0),
                    by_class,
                });
            }
            spots.push(Spot {
                name: name.clone(),
                line: node["line"].as_str().unwrap_or("").to_string(),
                actor: node["actor"].as_str().unwrap_or("").to_string(),
                actions,
            });
        }
        Ok(Tree { meta, spots })
    }

    pub fn load(path: &str) -> Result<Tree, Error> {
        Ok(Tree::parse(&std::fs::read_to_string(path).context(path)?)?)
    }

    /// The spot at `line` (codes joined by `-`; "" is the first decision), or by its name.
    pub fn spot(&self, line_or_name: &str) -> Option<&Spot> {
        let key = line_or_name.trim();
        self.spots
            .iter()
            .find(|s| s.line == key)
            .or_else(|| self.spots.iter().find(|s| s.name == key))
    }

    /// `actor`'s range (weight 0..1 per class) when the hand reaches `line`: every earlier
    /// decision of that actor on the line scales each class by how often it took the action
    /// played there. A decision missing from the file is an error (the range would be wrong).
    pub fn range(&self, line: &str, actor: &str) -> Result<Range, ChartError> {
        let codes = codes_of(line);
        let mut out = [1f32; NUM_CLASSES];
        for k in 0..codes.len() {
            let spot = self.spot_before(&codes, k, line)?;
            if spot.actor != actor {
                continue;
            }
            let act = spot
                .actions
                .iter()
                .find(|a| a.code == codes[k])
                .ok_or_else(|| ChartError::NoAction {
                    actor: spot.actor.clone(),
                    code: codes[k].to_string(),
                    before: spot.line.clone(),
                })?;
            for (c, w) in out.iter_mut().enumerate() {
                *w *= act.by_class[c] / 100.0;
            }
        }
        Ok(out)
    }

    /// The players who folded on `line` (codes joined by `-`), each with its folding range: the
    /// weight per class of reaching its fold and folding there (`range` up to and including the
    /// `F`), in the order they folded. For the bunching effect of a postflop spot reached by the
    /// line (e.g. `F-F-F-F-F-R2-F-C`: BTN opens, SB folds, BB calls).
    pub fn folded_on_line(&self, line: &str) -> Result<Vec<(String, Range)>, ChartError> {
        let codes = codes_of(line);
        let mut out = vec![];
        for k in 0..codes.len() {
            if codes[k] != "F" {
                continue;
            }
            let spot = self.spot_before(&codes, k, line)?;
            out.push((
                spot.actor.clone(),
                self.range(&codes[..=k].join("-"), &spot.actor)?,
            ));
        }
        Ok(out)
    }

    /// The decision at which action `at` of `line` (`codes`) is taken.
    fn spot_before(&self, codes: &[&str], at: usize, line: &str) -> Result<&Spot, ChartError> {
        let before = codes[..at].join("-");
        let spot = self.spots.iter().find(|s| s.line == before);
        spot.ok_or_else(|| ChartError::NoSpot {
            before,
            line: line.to_string(),
        })
    }

    /// The same as [`Tree::range`], as range text ("KK+, AKs:0.500, ...").
    pub fn range_text(&self, line: &str, actor: &str) -> Result<String, ChartError> {
        Ok(format_range(&self.range(line, actor)?))
    }
}

/// The codes of a line, joined by `-` ("": the first decision).
fn codes_of(line: &str) -> Vec<&str> {
    match line.trim() {
        "" => vec![],
        line => line.split('-').collect(),
    }
}

/// Class weights as per-combo weights.
pub fn combos_of(range: &Range) -> Vec<f64> {
    let mut out = vec![0.0; NUM_COMBOS];
    for a in 0..52u8 {
        for b in 0..a {
            out[combo_index(a, b)] = range[theta_preflop::hands::class_of_cards(a, b)] as f64;
        }
    }
    out
}

/// Name of a class (for messages and exports).
pub fn class(class: usize) -> String {
    class_name(class)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GTO Wizard's combo order, as the GTOW helpers build it: cards 2c 2d 2h 2s 3c ... As,
    /// then for i in 1..52, j < i: cards[i] + cards[j].
    #[test]
    fn gtow_combo_order_is_thetas() {
        let ranks = "23456789TJQKA";
        let suits = "cdhs";
        let cards: Vec<String> = ranks
            .chars()
            .flat_map(|r| suits.chars().map(move |s| format!("{r}{s}")))
            .collect();
        let mut k = 0;
        for i in 1..52 {
            for j in 0..i {
                let (a, b) = (
                    parse_card(&cards[i]).unwrap(),
                    parse_card(&cards[j]).unwrap(),
                );
                assert_eq!(combo_index(a, b), k, "{}{}", cards[i], cards[j]);
                k += 1;
            }
        }
        assert_eq!(k, NUM_COMBOS);
    }

    #[test]
    fn text() {
        let r = range_from_text("AA:1,AKs:0.5,AsKd:0.25").unwrap();
        let w =
            |s: &str| r[combo_index(parse_card(&s[..2]).unwrap(), parse_card(&s[2..]).unwrap())];
        assert_eq!(w("AsAh"), 1.0);
        assert_eq!(w("AhKh"), 0.5);
        assert_eq!(w("AsKd"), 0.25);
        assert_eq!(w("AsKh"), 0.0);
        assert!(range_from_text("not a range").is_err());
    }

    /// Every notation people paste is read whole, and what is not read is named, never left out.
    /// A pair, a suited and an offsuit combo, either card first, in every way to write a weight: that combo alone has it.
    #[test]
    fn a_weight_on_one_combo_stays_on_it() {
        for (hand, a, b) in [("AcAs", "Ac", "As"), ("AsAc", "Ac", "As"), ("AsKs", "As", "Ks"), ("KsAs", "As", "Ks"), ("AsKd", "As", "Kd"), ("KdAs", "As", "Kd"), ("A♠K♦", "As", "Kd")] {
            let only = combo_index(parse_card(a).unwrap(), parse_card(b).unwrap());
            for (text, weight) in [
                (hand.to_string(), 1.0), (format!("{hand}:0.5"), 0.5), (format!("{hand}@50"), 0.5), (format!("{hand}@50%"), 0.5), (format!("[50]{hand}[/50]"), 0.5), (format!("[50]{hand}:0.5[/50]"), 0.25),
                (format!("[50]{hand}, QQ:0[/50]"), 0.5), (format!("22:0, [50] {hand} [/50]"), 0.5),
            ] {
                let w = range_from_text(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
                assert!((w[only] - weight).abs() < 1e-12 && (w.iter().sum::<f64>() - weight).abs() < 1e-12, "{text}: {} of {}", w[only], w.iter().sum::<f64>());
            }
        }
    }

    #[test]
    fn text_is_read_whole_or_refused_by_name() {
        let combos = |t: &str| range_from_text(t).map(|w| (w.iter().sum::<f64>() * 1e4).round() / 1e4);
        for (text, count) in [
            ("AsKs", 1.0), ("AsAh", 1.0), ("KsAs", 1.0), ("AA,AsKd:0.5", 6.5), ("AsKs, AhKh; AdKd\nAcKc", 4.0), ("AKs,AsKs:0", 3.0),
            ("22+, A2s+, KTo+", 78.0 + 48.0 + 36.0), ("[50]JJ, TT[/50]", 6.0), ("AA: 0.5, KK", 9.0), ("QQ@50", 3.0), ("AK-AT", 64.0), ("100%", 1326.0), ("AA KK", 12.0),
            ("[50]AsKs[/50]", 0.5), ("AsKs@50", 0.5), ("AsKs, [50]JJ, TT[/50]", 7.0), ("[25]AsKs, AA:0.5[/25]", 1.0), ("AKS", 4.0), ("AKO,A♠K♠", 13.0), ("AA:0.5,AA", 6.0),
        ] {
            assert_eq!(combos(text), Ok(count), "{text}");
        }
        for (text, part) in [
            ("AA,KK,AKx,22-", "AKx"), ("AKs+, 22-", "22-"), ("AA:1.5", "AA:1.5"), ("22+, A2z+", "A2z+"), ("AA, foo", "foo"), ("AsKs,AsKx", "AsKx"), ("AsAs", "AsAs"),
            ("[50]JJ, foo[/50]", "foo"), ("[50]JJ, TT", "[50]"), ("[50]AsKs[/40]", "[/40]"), ("AsKs@x", "AsKs@x"),
        ] {
            let why = range_from_text(text).unwrap_err().to_string();
            assert!(why.contains(part), "{text}: {why}");
        }
        assert!(read_range("AA:0.5,KK,AA").unwrap().1.unwrap().contains("AA counts"));
        assert_eq!(read_range("AA,KK,AA").unwrap().1, None);
    }

    fn tiny_tree() -> Tree {
        // Two players' worth of spots: UTG opens or folds; BB calls or folds vs the open.
        let order: Vec<String> = {
            let r = "AKQJT98765432".as_bytes();
            let mut v = vec![];
            for i in 0..13 {
                for j in 0..13 {
                    let (a, b) = (r[i] as char, r[j] as char);
                    v.push(if i == j {
                        format!("{a}{b}")
                    } else if i < j {
                        format!("{a}{b}s")
                    } else {
                        format!("{b}{a}o")
                    });
                }
            }
            v
        };
        let row = |f: &dyn Fn(&str) -> f64| order.iter().map(|n| f(n)).collect::<Vec<_>>();
        let open = row(&|n| {
            if n == "AA" {
                100.0
            } else if n == "72o" {
                0.0
            } else {
                50.0
            }
        });
        let fold: Vec<f64> = open.iter().map(|x| 100.0 - x).collect();
        let call = row(&|n| if n == "AA" { 20.0 } else { 100.0 });
        let bbfold: Vec<f64> = call.iter().map(|x| 100.0 - x).collect();
        let j = serde_json::json!({
            "meta": {"order": order, "format": "kk/1"},
            "nodes": {
                "UTG open": {"line": "", "actor": "UTG", "actions": [{"code": "F"}, {"code": "R2"}], "f": [fold, open]},
                "BB vs UTG": {"line": "R2", "actor": "BB", "actions": [{"code": "F"}, {"code": "C"}], "f": [bbfold, call]},
                "UTG after call": {"line": "R2-C", "actor": "UTG", "actions": [{"code": "X"}], "f": [vec![100.0; 169]]}
            }
        });
        Tree::parse(&j.to_string()).unwrap()
    }

    #[test]
    fn folded_players_on_a_line() {
        let t = tiny_tree();
        let f = t.folded_on_line("R2-F").unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].0, "BB");
        // BB folds AA 80 % of the time facing the open, 72o never (always calls).
        assert!((f[0].1[class_index("AA").unwrap()] - 0.8).abs() < 1e-6);
        assert_eq!(f[0].1[class_index("72o").unwrap()], 0.0);
        let g = t.folded_on_line("F").unwrap();
        assert_eq!(g[0].0, "UTG");
        assert_eq!(g[0].1[class_index("AA").unwrap()], 0.0);
        assert_eq!(g[0].1[class_index("72o").unwrap()], 1.0);
    }

    #[test]
    fn range_along_a_line() {
        let t = tiny_tree();
        let aa = class_index("AA").unwrap();
        let s72 = class_index("72o").unwrap();
        let kqs = class_index("KQs").unwrap();
        let utg = t.range("R2-C", "UTG").unwrap();
        assert_eq!((utg[aa], utg[s72], utg[kqs]), (1.0, 0.0, 0.5));
        let bb = t.range("R2-C", "BB").unwrap();
        assert!((bb[aa] - 0.2).abs() < 1e-6 && bb[kqs] == 1.0);
        // Nobody acted yet: full ranges.
        assert!(t.range("", "BB").unwrap().iter().all(|&w| w == 1.0));
        assert!(t.range("R3", "UTG").is_err());
        assert!(t.range_text("R2-C", "UTG").unwrap().contains("AA"));
        let combos = combos_of(&utg);
        assert_eq!(combos.iter().filter(|&&w| w == 1.0).count(), 6);
    }

    #[test]
    fn saved_poker_coach_tree_if_present() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../poker-coach/reports/charts/gtow/full_8max_20bb_2026-12-08.json"
        );
        let Ok(t) = Tree::load(path) else { return };
        let first = t.spot("").unwrap();
        // Frequencies of each class add to 100% across the actions.
        for c in 0..NUM_CLASSES {
            let s: f32 = first.actions.iter().map(|a| a.by_class[c]).sum();
            assert!((s - 100.0).abs() < 0.5, "{} sums to {s}", class_name(c));
        }
    }
}
