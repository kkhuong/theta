//! HRC's exports of one range of a solved hand: the HTML page (`pb`, with the
//! template `htmlexport.template`) and the CSV file (`iW`).
//!
//! A range here is what HRC's range view shows for one action of a decision
//! (`qE`): how often each of the 169 hand classes takes the action, and the
//! EV of taking it. For a hand solved by the enumerated engine the EV is
//! relative to the first action (fold), and the first action itself cannot be
//! exported (HRC fails on it, having no EVs to show).
//!
//! After the flop a decision has buckets of an abstraction, not hand
//! classes, and HRC's two exports are broken there: they write the first
//! 169 buckets under the names of the 169 hand classes, or fail when the
//! node has fewer. [`ComboRange`] is this port's own export for such a
//! decision, per combo on the board, with a summary per hand class.

use crate::jfmt::{fixed, float_to_string, DecimalFormat};
use crate::units::Unit;
use theta_history::jtext;
use theta_preflop::cards::{cards_to_string, CardSet};
use theta_preflop::hands::{class_name, combos, NUM_CLASSES, NUM_COMBOS};
use theta_preflop::jmath;
use theta_preflop::compat;
use theta_preflop::mc::{or_nothing, Decision, McSolver};
use theta_preflop::nash::{NodeKind, Solver};
use theta_preflop::range;

/// A tree of Monte Carlo decisions whose ranges HRC's range view shows: a
/// hand of the Monte Carlo engine (`McActionRange` on `McDecisionNode`), or
/// a hand opened in the viewer (`ViewerActionRange` on `SavedDecisionNode`,
/// which answers from the `McDecisionNode` read from the node's record).
pub trait RangeTree {
    /// The decision at `node` with its strategies and EVs; `None` for an
    /// end of the hand and for a decision of a viewer save without a record.
    fn stored(&self, node: usize) -> Option<&Decision>;
    /// The weight of each hand class in a player's range at a node (`TreeNode.m1709_f`).
    fn class_reach(&self, node: usize, player: usize) -> Result<Vec<f64>, String>;
    /// The weight of each combo in a player's range at a decision after the flop (`ReachRanges.m1739_a`).
    fn combo_reach(
        &self,
        node: usize,
        player: usize,
        boards: &[CardSet],
        buckets: &mut dyn FnMut(usize, usize) -> Result<Vec<i32>, String>,
    ) -> Result<Vec<f64>, String>;
}

impl RangeTree for McSolver {
    fn stored(&self, node: usize) -> Option<&Decision> {
        self.nodes.get(node).and_then(|n| n.decision())
    }
    fn class_reach(&self, node: usize, player: usize) -> Result<Vec<f64>, String> {
        Ok(self.reach_classes(node, player))
    }
    fn combo_reach(
        &self,
        node: usize,
        player: usize,
        boards: &[CardSet],
        buckets: &mut dyn FnMut(usize, usize) -> Result<Vec<i32>, String>,
    ) -> Result<Vec<f64>, String> {
        self.reach_combos(node, player, boards, buckets)
    }
}

/// Name of HRC's HTML template in the data directory.
pub const TEMPLATE_FILE: &str = "htmlexport.template";

/// A range with EVs (`qE`), in single precision as HRC's views hold it.
#[derive(Debug, Clone, PartialEq)]
pub struct RangeEv {
    /// Frequency of the action per hand class; NaN for a hand that is not solved there ([`Decision::shown`]).
    pub played: [f32; NUM_CLASSES],
    /// EV per hand class in the engine's unit; NaN where there is none.
    pub ev: [f32; NUM_CLASSES],
}

impl RangeEv {
    /// The range one action of a decision of an enumerated hand shows in HRC
    /// (`bG`, `pf`): the node's strategy for the action, and per class the EV
    /// of the action minus the EV of the node's first action.
    pub fn of_nash(solver: &Solver, node: usize, action: usize) -> Result<RangeEv, String> {
        Self::nash(solver, node, action, false)
    }

    /// The same range as HRC's CSV export has it (`pf.m221_a`): the
    /// frequency also counts how often the player gets to the decision with
    /// the hand, by their own earlier actions.
    pub fn of_nash_reached(solver: &Solver, node: usize, action: usize) -> Result<RangeEv, String> {
        Self::nash(solver, node, action, true)
    }

    fn nash(solver: &Solver, node: usize, action: usize, reached: bool) -> Result<RangeEv, String> {
        let n = solver.nodes.get(node).ok_or("no such node")?;
        let NodeKind::Decision(d) = &n.kind else {
            return Err("not a decision node".into());
        };
        if action >= d.children.len() {
            return Err("no such action".into());
        }
        if action == 0 {
            return Err(
                "the first action of a decision has no EVs to export (HRC fails on it too)".into(),
            );
        }
        let base = solver.hand_evs_at(d.children[0], d.actor)?;
        let evs = solver.hand_evs_at(d.children[action], d.actor)?;
        // The player's own choices on the way here, from the root down (`lR.a(lU, int)`).
        let mut reach = vec![1.0f64; NUM_CLASSES];
        if reached {
            let mut steps = Vec::new();
            let mut at = node;
            while let Some((parent, child)) = solver.nodes[at].parent {
                steps.push((parent, child));
                at = parent;
            }
            for &(parent, child) in steps.iter().rev() {
                if let NodeKind::Decision(p) = &solver.nodes[parent].kind {
                    if p.actor == d.actor {
                        for (h, r) in reach.iter_mut().enumerate() {
                            *r *= p.strategy[child][h];
                        }
                    }
                }
            }
        }
        let mut out = RangeEv {
            played: [0.0; NUM_CLASSES],
            ev: [0.0; NUM_CLASSES],
        };
        for h in 0..NUM_CLASSES {
            out.played[h] = (reach[h] * d.strategy[action][h]) as f32;
            out.ev[h] = (evs[h] - base[h]) as f32;
        }
        Ok(out)
    }
}

impl RangeEv {
    /// The range one action of a preflop decision of a Monte Carlo hand
    /// shows in HRC (`McActionRange.m221_a` through
    /// `NodeActionRange.m2221_a`, which the HTML export takes): the node's
    /// strategy for the action and, per hand class, the EV the node's store
    /// has for it (`Decision::action_values`: relative to the first action,
    /// NaN for a class never dealt here).
    ///
    /// The range of a hand opened in the viewer is the same
    /// (`ViewerActionRange.m221_a` has the lines of `McActionRange.m221_a`).
    pub fn of_mc(tree: &dyn RangeTree, node: usize, action: usize) -> Result<RangeEv, String> {
        Self::mc(tree, node, action, false)
    }

    /// The same range as the CSV export has it (`McActionRange.m221_a`):
    /// the frequency also counts how often the player gets to the decision
    /// with the hand, by their own earlier actions (`TreeNode.m1709_f`).
    pub fn of_mc_reached(
        tree: &dyn RangeTree,
        node: usize,
        action: usize,
    ) -> Result<RangeEv, String> {
        Self::mc(tree, node, action, true)
    }

    fn mc(
        tree: &dyn RangeTree,
        node: usize,
        action: usize,
        reached: bool,
    ) -> Result<RangeEv, String> {
        let d = tree.stored(node).ok_or("not a decision with strategies")?;
        if action >= d.children.len() {
            return Err("no such action".into());
        }
        if d.street != 0 || d.buckets() != NUM_CLASSES {
            // HRC's export writes the first 169 buckets of such a node under the names of the hand classes.
            return Err("only preflop decisions can be exported: after the flop a node has buckets, not hand classes".into());
        }
        let reach = if reached {
            tree.class_reach(node, d.actor)?
        } else {
            vec![1.0; NUM_CLASSES]
        };
        let mut out = RangeEv {
            played: [0.0; NUM_CLASSES],
            ev: [0.0; NUM_CLASSES],
        };
        for (h, played) in out.played.iter_mut().enumerate() {
            let values = d
                .action_values(h)
                .ok_or("this decision keeps no EVs (HRC's export fails on it too)")?;
            *played = (d.shown(h, compat::mode())[action] * reach[h]) as f32;
            out.ev[h] = values[action] as f32;
        }
        Ok(out)
    }
}

/// One combo of a range after the flop.
#[derive(Debug, Clone, PartialEq)]
pub struct ComboRow {
    /// Index of the combo (`theta_preflop::hands::combos`).
    pub combo: usize,
    /// The weight with which the player gets to the decision holding it.
    pub reach: f64,
    /// How often the combo takes the action there; NaN where it is not solved ([`Decision::shown`]).
    pub strategy: f64,
    /// The EV of the action against the decision's first action, in the
    /// engine's unit; `None` where there is none (the node keeps no EVs, or
    /// the combo's bucket was never dealt there).
    pub ev: Option<f64>,
}

/// The range of one action of a decision after the flop, per combo: this
/// port's own design, as HRC has no working export there (see the module).
///
/// The numbers are those HRC's own views and its JSON export have for the
/// node: the range that reaches the decision on the board (`ReachRanges`,
/// [`McSolver::reach_combos`]) and, for each combo, strategy and EV of its
/// bucket (`NodeRangeView`). The rows are the combos the board leaves that
/// have a bucket, also those the player never arrives with.
#[derive(Debug, Clone, PartialEq)]
pub struct ComboRange {
    pub rows: Vec<ComboRow>,
}

impl ComboRange {
    /// `boards` are the cumulative boards up to the decision's street at
    /// least, `buckets` gives the bucket of every combo for a street and a player.
    pub fn of_mc(
        tree: &dyn RangeTree,
        node: usize,
        action: usize,
        boards: &[CardSet],
        buckets: &mut dyn FnMut(usize, usize) -> Result<Vec<i32>, String>,
    ) -> Result<ComboRange, String> {
        let d = tree.stored(node).ok_or("not a decision with strategies")?;
        if action >= d.children.len() {
            return Err("no such action".into());
        }
        if d.street == 0 {
            return Err("a decision before the flop has hand classes, not combos".into());
        }
        let dead = *boards
            .get(d.street)
            .ok_or_else(|| format!("the board has no cards for street {}", d.street))?;
        let reach = tree.combo_reach(node, d.actor, boards, buckets)?;
        let bucket = buckets(d.street, d.actor)?;
        let table = combos();
        let mut rows = Vec::new();
        for combo in 0..NUM_COMBOS {
            if table.cards[combo] & dead != 0 || bucket[combo] < 0 {
                continue;
            }
            let b = bucket[combo] as usize;
            if b >= d.buckets() {
                return Err("the abstraction has more buckets than the node".into());
            }
            let ev = d
                .action_values(b)
                .map(|values| values[action])
                .filter(|ev| !ev.is_nan());
            rows.push(ComboRow {
                combo,
                reach: reach[combo],
                strategy: d.shown(b, compat::mode())[action],
                ev,
            });
        }
        Ok(ComboRange { rows })
    }

    /// Per hand class: the sum of `value` over the class's rows, and how many rows it has.
    fn sums(&self, value: impl Fn(&ComboRow) -> f64) -> ([f64; NUM_CLASSES], [usize; NUM_CLASSES]) {
        let class = &combos().class;
        let (mut sums, mut counts) = ([0.0; NUM_CLASSES], [0usize; NUM_CLASSES]);
        for row in &self.rows {
            sums[class[row.combo] as usize] += value(row);
            counts[class[row.combo] as usize] += 1;
        }
        (sums, counts)
    }

    /// The EV of each hand class: that of its combos, weighted by how often
    /// the player holds each here. NaN for a class without such a combo.
    fn class_evs(&self) -> [f32; NUM_CLASSES] {
        let (weighted, _) = self.sums(|r| r.ev.map_or(0.0, |ev| r.reach * ev));
        let (weight, _) = self.sums(|r| if r.ev.is_some() { r.reach } else { 0.0 });
        std::array::from_fn(|i| {
            if weight[i] > 0.0 {
                (weighted[i] / weight[i]) as f32
            } else {
                f32::NAN
            }
        })
    }

    /// Per hand class: how often its solved combos get here and take the action, over their `weight`. NaN for a class with combos of
    /// which none is solved, 0 for one without combos here.
    fn class_played(&self, weight: impl Fn(&ComboRow) -> f64) -> [f32; NUM_CLASSES] {
        let solved = |r: &ComboRow, value: f64| if r.strategy.is_nan() { 0.0 } else { value };
        let (played, rows) = self.sums(|r| solved(r, r.reach * r.strategy));
        let (weights, _) = self.sums(|r| solved(r, weight(r)));
        let (solved, _) = self.sums(|r| solved(r, 1.0));
        std::array::from_fn(|i| match weights[i] > 0.0 {
            true => (played[i] / weights[i]) as f32,
            false if rows[i] > 0 && solved[i] == 0.0 => f32::NAN,
            false => 0.0,
        })
    }

    /// The summary the 13x13 table shows: for each hand class, how often it
    /// takes the action when the player holds it here (its combos weighted
    /// by their reach; 0 for a class the player never has here), and its EV.
    pub fn by_class(&self) -> RangeEv {
        RangeEv {
            played: self.class_played(|r| r.reach),
            ev: self.class_evs(),
        }
    }

    /// The summary in the sense of HRC's CSV export, where the frequency
    /// also counts how often the player gets to the decision with the hand:
    /// the mean of reach times strategy over the class's combos on this board.
    pub fn by_class_reached(&self) -> RangeEv {
        RangeEv {
            played: self.class_played(|_| 1.0),
            ev: self.class_evs(),
        }
    }
}

/// `text` of a number, "n/a" where there is none: an EV nobody knows, the frequency of a hand that is not solved.
fn or_none(x: f64, text: impl Fn(f64) -> String) -> String {
    if x.is_nan() { "n/a".into() } else { text(x) }
}

/// The CSV file of a range after the flop: `Hand,Class,Reach,Strategy,Played,EV`
/// and a line per combo. `Played` is reach times strategy, as in HRC's CSV
/// export of a preflop range; the EV is in the display unit, `n/a` where
/// there is none. Three decimals, as HRC writes its CSV.
pub fn csv_combos(r: &ComboRange, unit: &Unit) -> String {
    let table = combos();
    let mut s = String::from("Hand,Class,Reach,Strategy,Played,EV\n");
    for row in &r.rows {
        s += &format!(
            "{},{},{},{},{},{}\n",
            cards_to_string(table.cards[row.combo]),
            class_name(table.class[row.combo] as usize),
            fixed(row.reach, 3, false),
            or_none(row.strategy, |x| fixed(x, 3, false)),
            or_none(row.reach * row.strategy, |x| fixed(x, 3, false)),
            row.ev
                .map_or("n/a".to_string(), |ev| fixed(ev * unit.factor, 3, false)),
        );
    }
    s
}

/// HRC's older range notation (`HandClasses.m1658_a`), still used by the HTML
/// export: the hands played more than half the time, as
/// `"34.5%, 22+ Ax K2s+ K9o+ .."`, with `Kx` for every king-high hand.
/// Without `percent` the leading share is left out.
pub fn threshold_text(r: &[f32; NUM_CLASSES], percent: bool) -> String {
    let name = class_name;
    let rank = |i: usize| "23456789TJQKA"[i..i + 1].to_string();
    let on = |i: usize| r[i] > 0.5;
    let mut s = String::new();
    // Pairs, from aces down.
    let mut run = 0usize;
    for v in (0..13usize).rev() {
        if on(v * 14) {
            if v == 0 {
                if run == 12 {
                    s += &format!("{}+ ", name(0));
                } else if run > 0 {
                    s += &format!("{}-{} ", name(run * 14), name(0));
                } else {
                    s += &format!("{} ", name(0));
                }
                run = 0;
            } else {
                run += 1;
            }
        } else {
            if run > 1 && run == 12 - v {
                s += &format!("{}+ ", name(v * 14 + 14));
            } else if run > 1 {
                s += &format!("{}-{} ", name((v + run) * 14), name(v * 14 + 14));
            } else if run == 1 {
                s += &format!("{} ", name(v * 14 + 14));
            }
            run = 0;
        }
    }
    // Per high card: suited hands (step 1 in the table), then offsuit (step 13).
    for hi in (0..13usize).rev() {
        for (base, step) in [(hi * 13, 1usize), (hi, 13usize)] {
            let mut run = 0usize;
            for lo in (0..hi).rev() {
                let i = base + lo * step;
                if on(i) {
                    if lo == 0 {
                        if run > 0 && run == hi - 1 {
                            s += &format!("{}+ ", name(i));
                        } else if run > 0 {
                            s += &format!("{}-{} ", name(i + run * step), name(i));
                        } else {
                            s += &format!("{} ", name(i));
                        }
                        run = 0;
                    } else {
                        run += 1;
                    }
                } else {
                    if run > 1 && run == hi - lo - 1 {
                        s += &format!("{}+ ", name(i + step));
                    } else if run > 1 {
                        s += &format!("{}-{} ", name(i + run * step), name(i + step));
                    } else if run == 1 {
                        s += &format!("{} ", name(i + step));
                    }
                    run = 0;
                }
            }
        }
        if s.ends_with("32s 32o ") {
            s.truncate(s.len() - 8);
            s += "3x ";
        }
        let both = format!("{}+ {}+ ", name(hi * 13), name(hi));
        if s.ends_with(&both) {
            s.truncate(s.len() - both.len());
            s += &format!("{}x ", rank(hi));
        }
        s = s.replace("Ax Kx", "Kx+");
        if hi < 12 {
            let pair = format!("{}x+ {}x ", rank(hi + 1), rank(hi));
            if s.ends_with(&pair) {
                s.truncate(s.len() - pair.len());
                s += &format!("{}x+ ", rank(hi));
            }
        }
    }
    for v in (1..13usize).rev() {
        s = s.replace(
            &format!("-{}x {}x", rank(v), rank(v - 1)),
            &format!("-{}x", rank(v - 1)),
        );
        s = replace_optional_space(
            &s,
            &format!("{}x {}x", rank(v), rank(v - 1)),
            &format!(" {}x-{}x", rank(v), rank(v - 1)),
        );
    }
    if s == "22+ 3x+ " {
        return if percent {
            "100.0%, Any two".into()
        } else {
            "Any two".into()
        };
    }
    if !percent {
        return s;
    }
    // Math.round(float) / 10.0F, appended as Float.toString writes it.
    let share = (range::fraction(r) * 1000.0f32 + 0.5f32).floor() as i32 as f32 / 10.0f32;
    format!("{}%, {}", float_to_string(share), s)
}

/// `s.replaceAll(" ?" + what, with)` for a literal `what`.
fn replace_optional_space(s: &str, what: &str, with: &str) -> String {
    let spaced = format!(" {what}");
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(r) = rest
            .strip_prefix(&spaced)
            .or_else(|| rest.strip_prefix(what))
        {
            out.push_str(with);
            rest = r;
        } else {
            let c = rest.chars().next().expect("not empty");
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// The colour step of a cell (`pb`): -9..9 from the square root of the EV
/// relative to the largest EV of the table, 0 without an EV.
fn level(ev: f32, max: f32) -> i32 {
    if ev.is_nan() {
        return 0;
    }
    let sign = if ev > 0.0 {
        1.0f32
    } else if ev < 0.0 {
        -1.0
    } else {
        ev
    };
    let ratio = jmath::pow(ev.abs() as f64, 0.5) / jmath::pow(max as f64, 0.5);
    let steps = jtext::round(10.0 * ratio).min(9);
    (sign * steps as f32) as i32
}

/// The 13x13 table of one range (`<table class="rangetable">`), aces first.
pub fn range_table(r: &RangeEv, unit: &Unit) -> String {
    let mut max = 0.0f32;
    for &e in &r.ev {
        if max < e.abs() {
            max = e.abs();
        }
    }
    let percent = DecimalFormat::new("0%");
    let mut s = String::from("<table class=\"rangetable\">\n");
    for row in 0..13 {
        s += "<tr>";
        for col in 0..13 {
            let i = (12 - row) * 13 + (12 - col);
            let step = level(r.ev[i], max);
            s += &format!(
                "<td class=\"{}c{}{}\"><pl>{}</pl><br/>{}<br/><ev>{}</ev></td>",
                if r.played[i] as f64 > 0.005 { "" } else { "i" },
                if step > 0 { "g" } else { "r" },
                step.abs(),
                or_none(r.played[i].into(), |x| percent.format(x)),
                class_name(i),
                or_none(r.ev[i].into(), |x| unit.format(x, false)),
            );
        }
        s += "</tr>\n";
    }
    s += "</table>";
    s
}

/// One section of the page: heading, the range as text, the table.
pub fn section(r: &RangeEv, unit: &Unit, title: &str) -> String {
    // HRC puts the title in as typed (kept in HRC mode); otherwise `<`, `>` and `&` are escaped,
    // so a title like "<20bb & 3-bet" shows as written instead of breaking the page.
    let title = if theta_preflop::compat::hrc() {
        title.to_string()
    } else {
        escape_html(title)
    };
    let solved = r.played.map(|x| or_nothing(x.into()) as f32);
    let missing: Vec<String> = (0..NUM_CLASSES).rev().filter(|&i| r.played[i].is_nan()).map(class_name).collect();
    let missing = if missing.is_empty() { String::new() } else { format!("<p>Not solved (n/a below): {}</p>", missing.join(" ")) };
    format!(
        "<h2>{title}</h2>\n\n<p>{}</p>{missing}{}",
        threshold_text(&solved, true),
        range_table(r, unit)
    )
}

/// The template as HRC reads it: every line ended by `\n`.
fn template_lines(template: &str) -> String {
    jtext::lines(template)
        .iter()
        .map(|l| format!("{l}\n"))
        .collect()
}

/// Text as HTML: `&`, `<` and `>` escaped.
fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The HTML page HRC's range view exports (`pb`): `template` is the content
/// of `htmlexport.template`, `title` the description the user typed (escaped,
/// except in HRC mode, where it goes in as typed as in HRC).
pub fn html(template: &str, r: &RangeEv, unit: &Unit, title: &str) -> String {
    template_lines(template)
        .replace("<!--overviewtable-->", "")
        .replace("<!--rangetables-->", &section(r, unit, title))
}

/// Several ranges on one page, each as [`html`] writes its one. HRC has no
/// such export; this is the same page with the sections one after another.
pub fn html_many(template: &str, ranges: &[(String, RangeEv)], unit: &Unit) -> String {
    let body: Vec<String> = ranges
        .iter()
        .map(|(title, r)| section(r, unit, title))
        .collect();
    template_lines(template)
        .replace("<!--overviewtable-->", "")
        .replace("<!--rangetables-->", &body.join("\n\n"))
}

/// The CSV file HRC's range view exports (`iW`): `Hand,Played,EV` and a line
/// per hand class from 22 up, the EV in the display unit.
pub fn csv(r: &RangeEv, unit: &Unit) -> String {
    let mut s = String::from("Hand,Played,EV\n");
    for i in 0..NUM_CLASSES {
        s += &format!(
            "{},{},{}\n",
            class_name(i),
            or_none(r.played[i].into(), |x| fixed(x, 3, false)),
            fixed(r.ev[i] as f64 * unit.factor, 3, false)
        );
    }
    s
}

/// HRC's HTML template, from the data directory (see [`theta_hrc::data::data_file`]).
pub fn template() -> Result<String, String> {
    theta_hrc::data::data_file(TEMPLATE_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_escaped_outside_hrc_mode() {
        assert_eq!(escape_html("<20bb & 3-bet>"), "&lt;20bb &amp; 3-bet&gt;");
    }

    /// The class summaries of a range after the flop, on rows made by hand.
    #[test]
    fn combos_by_class() {
        let table = combos();
        let of = |name: &str| -> (usize, Vec<usize>) {
            let class = (0..NUM_CLASSES).find(|&c| class_name(c) == name).unwrap();
            (
                class,
                (0..NUM_COMBOS)
                    .filter(|&c| table.class[c] as usize == class)
                    .collect(),
            )
        };
        // AA with four combos left: two the player holds, one of them without an EV, and two he never has.
        let (aa, aces) = of("AA");
        let (kk, kings) = of("KK");
        let (qq, _) = of("QQ");
        let row = |combo, reach, strategy, ev| ComboRow {
            combo,
            reach,
            strategy,
            ev,
        };
        let range = ComboRange {
            rows: vec![
                row(aces[0], 0.5, 1.0, Some(4.0)),
                row(aces[1], 1.0, 0.25, None),
                row(aces[2], 0.0, 1.0, Some(100.0)),
                row(aces[3], 0.0, 0.0, None),
                row(kings[0], 0.0, 1.0, None),
                row(kings[1], 0.25, 0.5, Some(-2.0)),
                row(kings[2], 0.75, 0.5, Some(2.0)),
            ],
        };
        let shown = range.by_class();
        // (0.5 * 1 + 1 * 0.25) / 1.5, and the EV of the one combo that has one and is held.
        assert_eq!(shown.played[aa], 0.5);
        assert_eq!(shown.ev[aa], 4.0);
        assert_eq!(shown.played[kk], 0.5);
        assert_eq!(shown.ev[kk], (0.25 * -2.0 + 0.75 * 2.0) as f32);
        // A class without a row is not in the range and has no EV.
        assert_eq!(shown.played[qq], 0.0);
        assert!(shown.ev[qq].is_nan());
        let reached = range.by_class_reached();
        assert_eq!(reached.played[aa], (0.75 / 4.0) as f32);
        assert_eq!(reached.played[kk], (0.5 / 3.0) as f32);
        assert_eq!(reached.ev[aa], shown.ev[aa]);
        assert_eq!(reached.ev[kk], shown.ev[kk]);
        let unit = Unit::for_chip_ev(100, false);
        let text = csv_combos(&range, &unit);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Hand,Class,Reach,Strategy,Played,EV");
        assert_eq!(lines.len(), 8);
        assert!(
            lines[1].ends_with(",AA,0.500,1.000,0.500,4.000")
                && lines[2].ends_with(",AA,1.000,0.250,0.250,n/a"),
            "{text}"
        );
        assert!(lines[6].ends_with(",KK,0.250,0.500,0.125,-2.000"), "{text}");
    }
}
