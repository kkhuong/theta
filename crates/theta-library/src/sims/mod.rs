//! The Sims Library: ready-made solutions listed by format, stage, players and depth, searched by
//! tokens ("BTN vs BB 25bb ICM bubble"), favourited and opened as a solved sim.
//!
//! Two kinds of source:
//!
//! - **Theta**: theta's own library solves, a folder with an index (`index.json`, format
//!   `theta-library/1`, [`store`]) and the solved files beside it.
//! - **Reference** (read-only): the user's own folders of other solvers' ranges, read in place
//!   ([`pack`]): Range Library packs (one file per solver and depth, compact 2 %-step encoding) and
//!   saved GTO Wizard / Octopi preflop trees (`kk/1`). Nothing of them is copied into theta: an
//!   entry names the file and the line, and every read goes back to the file.
//!
//! Every entry spells out its ante structure (BB ante 1bb vs 0.125bb each, from the stack vs on
//! top), its source, exploitability (% of the pot; none for a pack that gives none), tree,
//! version, download state and file.

pub mod line;
pub mod pack;
pub mod search;
pub mod store;

use serde_json::{json, Value};
use std::sync::Arc;

/// The game an entry is solved for, in the owner's order of the Library's tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Format {
    Cash,
    ChipEv,
    Icm,
    Bounty,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Cash, Format::ChipEv, Format::Icm, Format::Bounty];
    pub fn id(self) -> &'static str {
        match self {
            Format::Cash => "cash",
            Format::ChipEv => "chipev",
            Format::Icm => "icm",
            Format::Bounty => "bounty",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Format::Cash => "Cash",
            Format::ChipEv => "MTT ChipEV",
            Format::Icm => "MTT ICM",
            Format::Bounty => "Bounty",
        }
    }
    pub fn from_id(id: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.id() == id)
    }
    /// Whether entries of this format are split by tournament stage.
    pub fn staged(self) -> bool {
        matches!(self, Format::Icm | Format::Bounty)
    }
}

/// The stage of a tournament (ICM and bounty entries).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    NearBubble,
    Bubble,
    Itm,
    FinalTable,
    /// A pack that does not say its stage.
    Other,
}

impl Stage {
    pub const ALL: [Stage; 5] = [
        Stage::NearBubble,
        Stage::Bubble,
        Stage::Itm,
        Stage::FinalTable,
        Stage::Other,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Stage::NearBubble => "near_bubble",
            Stage::Bubble => "bubble",
            Stage::Itm => "itm",
            Stage::FinalTable => "final_table",
            Stage::Other => "other",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Stage::NearBubble => "Near bubble",
            Stage::Bubble => "Bubble",
            Stage::Itm => "ITM",
            Stage::FinalTable => "Final table",
            Stage::Other => "Other",
        }
    }
    pub fn from_id(id: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|s| s.id() == id)
    }
}

/// Who pays the ante, how much, and whether it comes out of the stacks listed or on top of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ante {
    pub kind: AnteKind,
    /// In big blinds: the big blind's whole ante, or each player's.
    pub bb: f64,
    pub on_top: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnteKind {
    None,
    /// The big blind pays the table's ante.
    BigBlind,
    /// Every player pays.
    Each,
    /// Not stated: whether there is one (`bb` 0), or who pays the `bb` it has.
    NotStated,
}

fn num_text(x: f64) -> String {
    let t = format!("{x:.3}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl Ante {
    pub const NONE: Ante = Ante {
        kind: AnteKind::None,
        bb: 0.0,
        on_top: false,
    };

    /// "BB ante 1bb · from stack", "0.125bb each · on top", "No ante".
    pub fn text(&self) -> String {
        let place = if self.on_top { "on top" } else { "from stack" };
        match self.kind {
            AnteKind::None => "No ante".into(),
            AnteKind::BigBlind => format!("BB ante {}bb · {place}", num_text(self.bb)),
            AnteKind::Each => format!("{}bb each · {place}", num_text(self.bb)),
            AnteKind::NotStated if self.bb > 0.0 => format!("Ante {}bb · who pays it is not stated · {place}", num_text(self.bb)),
            AnteKind::NotStated => "Ante not stated".into(),
        }
    }
    /// The short form for a table cell: "BB 1bb", "0.125 each", "No ante".
    pub fn short(&self) -> String {
        match self.kind {
            AnteKind::None => "No ante".into(),
            AnteKind::BigBlind => format!("BB {}bb", num_text(self.bb)),
            AnteKind::Each => format!("{} each", num_text(self.bb)),
            AnteKind::NotStated if self.bb > 0.0 => format!("{}bb, whose?", num_text(self.bb)),
            AnteKind::NotStated => "Not stated".into(),
        }
    }
    pub fn to_json(&self) -> Value {
        let kind = match self.kind {
            AnteKind::None => "none",
            AnteKind::BigBlind => "bb",
            AnteKind::Each => "each",
            AnteKind::NotStated => "not_stated",
        };
        json!({"type": kind, "bb": self.bb, "on_top": self.on_top})
    }
    pub fn from_json(v: &Value) -> Result<Ante, String> {
        let kind = match v["type"].as_str().unwrap_or("not_stated") {
            "none" => AnteKind::None,
            "bb" => AnteKind::BigBlind,
            "each" => AnteKind::Each,
            "not_stated" => AnteKind::NotStated,
            other => return Err(format!("ante type {other:?}: none, bb, each or not_stated")),
        };
        let bb = v["bb"].as_f64().unwrap_or(0.0);
        if matches!(kind, AnteKind::BigBlind | AnteKind::Each) && !(bb > 0.0 && bb.is_finite()) {
            return Err("ante: bb must be above 0".into());
        }
        Ok(Ante {
            kind,
            bb: if kind == AnteKind::None { 0.0 } else { bb },
            on_top: v["on_top"].as_bool().unwrap_or(false),
        })
    }
    /// Reads a Range Library pack's text ("1bb BB ante, from the stack", "0.125bb ante from each
    /// player, on top of the stack", "no ante"). What it does not say is not stated: no text, or an ante without who pays it ("1bb ante").
    pub fn from_text(text: &str) -> Ante {
        let t = text.to_ascii_lowercase();
        let words: Vec<&str> = t.split_whitespace().map(|w| w.trim_matches([',', '.', ':', ';', '(', ')'])).collect();
        if t.contains("no ante") || t.contains("without ante") || t.contains("without an ante") || words.contains(&"none") {
            return Ante::NONE;
        }
        // (After a number they are its unit: "1 bb ante" does not say who pays.)
        let after_a_number = |i: usize| i > 0 && words[i - 1].parse::<f64>().is_ok();
        let big_blind = |i: usize| matches!(words[i], "bb" | "bba") || (words[i] == "big" && words.get(i + 1).is_some_and(|w| w.starts_with("blind")));
        let the_big_blind = (0..words.len()).any(|i| big_blind(i) && !after_a_number(i));
        let sizes: Vec<f64> = t.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|w| w.parse::<f64>().ok()).collect();
        let bb = sizes.iter().copied().find(|x| *x > 0.0).unwrap_or(0.0);
        if bb == 0.0 && !sizes.is_empty() {
            return Ante::NONE;
        }
        let kind = if t.contains("each") || t.contains("every") || t.contains("regular") {
            AnteKind::Each
        } else if the_big_blind {
            AnteKind::BigBlind
        } else {
            AnteKind::NotStated
        };
        let kind = if bb > 0.0 { kind } else { AnteKind::NotStated };
        Ante {
            kind,
            bb,
            on_top: t.contains("on top"),
        }
    }
}

/// Where an entry comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    Theta,
    RangeLibrary,
    GtowPack,
    OctopiPack,
}

impl Source {
    pub const ALL: [Source; 4] = [
        Source::Theta,
        Source::RangeLibrary,
        Source::GtowPack,
        Source::OctopiPack,
    ];
    pub fn id(self) -> &'static str {
        match self {
            Source::Theta => "theta",
            Source::RangeLibrary => "range_library",
            Source::GtowPack => "gtow",
            Source::OctopiPack => "octopi",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Source::Theta => "Theta",
            Source::RangeLibrary => "Range Library",
            Source::GtowPack => "GTOW pack",
            Source::OctopiPack => "Octopi pack",
        }
    }
    pub fn from_id(id: &str) -> Option<Source> {
        Source::ALL.into_iter().find(|s| s.id() == id)
    }
    pub fn reference(self) -> bool {
        self != Source::Theta
    }
}

/// Whether an entry's solution is on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Ships with Theta.
    Included,
    Downloaded,
    /// Listed, downloads when opened.
    Remote,
    /// In a reference folder of the user.
    Local,
}

impl State {
    pub fn id(self) -> &'static str {
        match self {
            State::Included => "included",
            State::Downloaded => "downloaded",
            State::Remote => "remote",
            State::Local => "local",
        }
    }
    pub fn from_id(id: &str) -> Option<State> {
        [
            State::Included,
            State::Downloaded,
            State::Remote,
            State::Local,
        ]
        .into_iter()
        .find(|s| s.id() == id)
    }
    pub fn on_disk(self) -> bool {
        self != State::Remote
    }
}

/// One action of a decision with its overall frequency.
#[derive(Clone, Debug, PartialEq)]
pub struct GridAction {
    /// The pack's code: F, C, X, R2, R25.
    pub code: String,
    /// % of the range that takes it (0..100).
    pub freq: f64,
    pub allin: bool,
    /// Raise to / call amount in big blinds (0 for a fold or check).
    pub size: f64,
}

impl GridAction {
    /// "All-in 25bb", "Raise to 2bb", "Call", "Check", "Fold".
    pub fn label(&self) -> String {
        let bb = format!("{}bb", num_text(self.size));
        match self.code.chars().next() {
            Some('F') => "Fold".into(),
            Some('X') => "Check".into(),
            Some('C') if self.allin => format!("Call all-in {bb}"),
            Some('C') => "Call".into(),
            _ if self.allin => format!("All-in {bb}"),
            _ => format!("Raise to {bb}"),
        }
    }
    /// The order of charts: all-in, raises big to small, call / check, fold.
    fn rank(&self) -> (u8, i64) {
        match self.code.chars().next() {
            _ if self.allin && !self.code.starts_with('C') => (0, 0),
            Some('R') => (1, -(self.size * 1000.0) as i64),
            Some('C') | Some('X') => (2, 0),
            _ => (3, 0),
        }
    }
}

/// The 169 hand classes in the order of a 13x13 chart (AA AKs .. A2s / AKo KK .. / .. 22: row r,
/// column c: a pair on the diagonal, suited above it, offsuit below).
pub fn grid_classes() -> Vec<String> {
    const R: &[u8; 13] = b"AKQJT98765432";
    let mut out = Vec::with_capacity(169);
    for (i, &row) in R.iter().enumerate() {
        for (j, &col) in R.iter().enumerate() {
            let (a, b) = (row as char, col as char);
            out.push(match i.cmp(&j) {
                std::cmp::Ordering::Equal => format!("{a}{b}"),
                std::cmp::Ordering::Less => format!("{a}{b}s"),
                std::cmp::Ordering::Greater => format!("{b}{a}o"),
            });
        }
    }
    out
}

/// A decision's strategy by hand class: its actions (chart order) and, per action, the share of
/// each of the 169 classes (grid order, 0..1) that takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub actions: Vec<GridAction>,
    pub shares: Vec<Vec<f32>>,
}

impl Grid {
    /// Puts the actions in chart order (most aggressive first).
    pub fn sorted(mut self) -> Grid {
        let mut order: Vec<usize> = (0..self.actions.len()).collect();
        order.sort_by_key(|&i| self.actions[i].rank());
        self.actions = order.iter().map(|&i| self.actions[i].clone()).collect();
        self.shares = order.iter().map(|&i| self.shares[i].clone()).collect();
        self
    }
    pub fn to_json(&self) -> Value {
        json!({
            "classes": grid_classes(),
            "actions": self.actions.iter().zip(&self.shares).map(|(a, s)| json!({
                "code": a.code, "label": a.label(), "freq": round(a.freq, 2), "allin": a.allin, "size": a.size,
                "shares": s.iter().map(|x| round(*x as f64, 4)).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }
    pub fn from_json(v: &Value) -> Result<Grid, String> {
        let list = v["actions"].as_array().ok_or("grid: no actions")?;
        let mut actions = Vec::new();
        let mut shares = Vec::new();
        for a in list {
            let s: Vec<f32> = a["shares"]
                .as_array()
                .ok_or("grid: an action without shares")?
                .iter()
                .map(|x| x.as_f64().unwrap_or(0.0) as f32)
                .collect();
            if s.len() != 169 {
                return Err(format!("grid: {} shares, not 169", s.len()));
            }
            actions.push(GridAction {
                code: a["code"].as_str().unwrap_or("?").to_string(),
                freq: a["freq"].as_f64().unwrap_or(0.0),
                allin: a["allin"].as_bool().unwrap_or(false),
                size: a["size"].as_f64().unwrap_or(0.0),
            });
            shares.push(s);
        }
        Ok(Grid { actions, shares }.sorted())
    }
    /// A small form for lists of charts: per action its code and, in `enc`, 169 characters (the index in
    /// `0-9A-Za-z` times 2 %, the Range Library's encoding).
    pub fn compact(&self) -> Value {
        const AL: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
        json!({
            "actions": self.actions.iter().map(|a| json!({"code": a.code, "allin": a.allin, "freq": round(a.freq, 2)})).collect::<Vec<_>>(),
            "enc": self.shares.iter().map(|r| r.iter().map(|x| AL[((*x as f64) * 50.0).round().clamp(0.0, 50.0) as usize] as char).collect::<String>()).collect::<Vec<_>>(),
        })
    }

    /// Each action's label and overall frequency: what a row shows beside its chart.
    pub fn totals(&self) -> Value {
        Value::Array(
            self.actions
                .iter()
                .map(|a| json!({"code": a.code, "label": a.label(), "freq": round(a.freq, 2)}))
                .collect(),
        )
    }
}

pub(crate) fn round(x: f64, digits: i32) -> f64 {
    let m = 10f64.powi(digits);
    (x * m).round() / m
}

/// One spot of the Library.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// `theta:<id>` or `ref:<pack>#<line>` (`pack`: its path inside the reference folder, `/` between folders): what the operations take.
    pub id: String,
    pub title: String,
    pub sub: String,
    pub hero: String,
    pub villain: Option<String>,
    pub kind: line::Kind,
    /// The preflop line before the decision, pack tokens ("F-F-F-F-F-R2-F").
    pub line: String,
    pub format: Format,
    pub stage: Option<Stage>,
    pub players: usize,
    pub depth: f64,
    pub source: Source,
    /// The pack within the source ("GTOW · 2026-12-08"); for Theta the library's name.
    pub pack: String,
    /// Exploitability in % of the pot; none when the source does not give it.
    pub exploitability_pct: Option<f64>,
    pub ante: Ante,
    /// The betting tree in words ("Open 2bb · 3-bet 5bb · all-in").
    pub tree: String,
    /// Theta's version that solved it, or the pack's date.
    pub version: String,
    pub state: State,
    /// Size of the download.
    pub bytes: Option<u64>,
    /// The file of the solution (absolute).
    pub path: String,
    /// The strategy at the decision, when the index or pack has it (shared with the pack).
    pub grid: Option<Arc<Grid>>,
}

impl Entry {
    pub fn read_only(&self) -> bool {
        self.source.reference()
    }
    /// "0.04% pot", or "—".
    pub fn expl_text(&self) -> String {
        match self.exploitability_pct {
            Some(x) if x < 0.01 => "<0.01% pot".into(),
            Some(x) => format!("{}% pot", num_text(round(x, 2))),
            None => "—".into(),
        }
    }
    pub fn state_text(&self) -> String {
        match self.state {
            State::Included => "Included".into(),
            State::Downloaded => "Downloaded".into(),
            State::Local => "Local".into(),
            State::Remote => match self.bytes {
                Some(b) => format!("↓ {} MB", ((b as f64) / 1e6).ceil().max(1.0)),
                None => "↓".into(),
            },
        }
    }
    /// Everything the app shows, labels spelled out; `grid` only when asked (it is large).
    pub fn to_json(&self, favourite: bool, with_grid: bool) -> Value {
        let mut v = json!({
            "id": self.id,
            "title": self.title,
            "sub": self.sub,
            "hero": self.hero,
            "villain": self.villain,
            "kind": self.kind.id(),
            "kind_label": self.kind.label(),
            "line": self.line,
            "format": self.format.id(),
            "format_label": self.format.label(),
            "stage": self.stage.map(Stage::id),
            "stage_label": self.stage.map(Stage::label),
            "players": self.players,
            "players_label": players_label(self.players),
            "depth": self.depth,
            "source": self.source.id(),
            "source_label": self.source.label(),
            "pack": self.pack,
            "read_only": self.read_only(),
            "exploitability_pct": self.exploitability_pct,
            "expl_text": self.expl_text(),
            "ante": self.ante.to_json(),
            "ante_text": self.ante.text(),
            "ante_short": self.ante.short(),
            "tree": self.tree,
            "version": self.version,
            "state": self.state.id(),
            "state_text": self.state_text(),
            "bytes": self.bytes,
            "path": self.path,
            "favourite": favourite,
            "totals": self.grid.as_deref().map(Grid::totals),
        });
        if with_grid {
            v["grid"] = self
                .grid
                .as_deref()
                .map(Grid::to_json)
                .unwrap_or(Value::Null);
        }
        v
    }
}

/// "8-max", "6-max", "Heads-up", "3-handed".
pub fn players_label(players: usize) -> String {
    match players {
        2 => "Heads-up".into(),
        6..=10 => format!("{players}-max"),
        n => format!("{n}-handed"),
    }
}
