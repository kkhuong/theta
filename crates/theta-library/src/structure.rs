//! Tournament structures: the prizes of a tournament, its bounty mode and its
//! chips, as HRC stores them in a hand's settings and in its structure library.
//!
//! - [`TournamentStructure`] is HRC's `TournamentStructure` (`oL`): the JSON
//!   form (`{"name", "bountyType", "bounty", "progressiveFactor", "chips",
//!   "prizes": {"1": 50, "2": 30, ..}}`) and the payouts the equity models use.
//! - [`StructureEditor`] is `oP`, the structure being edited in HRC's dialog:
//!   it keeps the prize steps tidy, validates and describes them.
//! - [`StructureFolder`] is `oO`, a folder of the library, and the functions
//!   at the end are the library itself (`fr`): the built-in structures HRC
//!   ships and the user's `custom.json` and `lastused.json`.
//!
//! `prizes` is a step function: a key is the first place that gets the value,
//! which holds up to the next key. `{"1": 60, "2": 10, "5": 10}` pays five
//! places; a last entry of 0 marks the first unpaid place.

use crate::jfmt::{fixed, Gson};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use theta_history::jtext;

/// `oM`. In JSON: `"NONE"`, `"KO"`, `"PKO"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BountyType {
    None,
    Ko,
    Pko,
}

impl BountyType {
    pub fn name(self) -> &'static str {
        match self {
            BountyType::None => "NONE",
            BountyType::Ko => "KO",
            BountyType::Pko => "PKO",
        }
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "NONE" => Some(BountyType::None),
            "KO" => Some(BountyType::Ko),
            "PKO" => Some(BountyType::Pko),
            _ => None,
        }
    }
}

/// HRC's `TournamentStructure` (`oL`). `None` is Java's `null`, which the
/// JSON form can produce for every field but `prizes`.
#[derive(Debug, Clone, PartialEq)]
pub struct TournamentStructure {
    /// As stored; [`TournamentStructure::name`] is what HRC shows.
    pub raw_name: Option<String>,
    /// `None` after a JSON `null` or an unknown name.
    pub bounty_type: Option<BountyType>,
    pub bounty: Option<f64>,
    pub progressive_factor: Option<f64>,
    /// Chips in play in the whole tournament.
    pub chips: Option<f64>,
    pub prizes: BTreeMap<i32, f64>,
}

impl Default for TournamentStructure {
    fn default() -> Self {
        TournamentStructure {
            raw_name: None,
            bounty_type: Some(BountyType::None),
            bounty: Some(0.0),
            progressive_factor: Some(0.5),
            chips: None,
            prizes: BTreeMap::new(),
        }
    }
}

/// What Gson's `Double` adapter accepts: a number or a string holding one.
fn gson_double(v: &Value, what: &str) -> Result<Option<f64>, String> {
    match v {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("{what}: not a number")),
        Value::String(s) => jtext::parse_double(Some(s))
            .map(Some)
            .map_err(|_| format!("{what}: \"{s}\" is not a number")),
        _ => Err(format!("{what}: expected a number")),
    }
}

/// What Gson's `String` adapter accepts: a string, a number or a boolean.
fn gson_string(v: &Value, what: &str) -> Result<Option<String>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        Value::Number(n) => Ok(Some(n.to_string())),
        Value::Bool(b) => Ok(Some(b.to_string())),
        _ => Err(format!("{what}: expected a string")),
    }
}

impl TournamentStructure {
    /// A structure from its JSON form, as Gson fills the Java class: absent
    /// members keep their defaults, unknown members are ignored.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or("a structure must be a JSON object")?;
        let mut s = TournamentStructure::default();
        if let Some(x) = o.get("name") {
            s.raw_name = gson_string(x, "name")?;
        }
        if let Some(x) = o.get("bountyType") {
            s.bounty_type = gson_string(x, "bountyType")?.and_then(|n| BountyType::from_name(&n));
        }
        if let Some(x) = o.get("bounty") {
            s.bounty = gson_double(x, "bounty")?;
        }
        if let Some(x) = o.get("progressiveFactor") {
            s.progressive_factor = gson_double(x, "progressiveFactor")?;
        }
        if let Some(x) = o.get("chips") {
            s.chips = gson_double(x, "chips")?;
        }
        if let Some(x) = o.get("prizes") {
            let p = x
                .as_object()
                .ok_or("prizes: expected an object of place: prize")?;
            s.prizes.clear();
            for (k, v) in p {
                let place = jtext::parse_int(Some(k))
                    .map_err(|_| format!("prizes: \"{k}\" is not a place"))?;
                let prize = gson_double(v, "prizes")?.ok_or("prizes: a prize is null")?;
                if s.prizes.insert(place, prize).is_some() {
                    return Err(format!("prizes: duplicate place {place}"));
                }
            }
        }
        Ok(s)
    }

    /// Parses the JSON text of one structure.
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::from_json(&serde_json::from_str::<Value>(text).map_err(|e| format!("not JSON: {e}"))?)
    }

    /// The JSON tree HRC writes (`oN`): `bounty` only for knockouts,
    /// `progressiveFactor` only for progressive knockouts, no `bountyType`
    /// without bounties, no `chips` when unknown.
    pub fn to_gson(&self) -> Gson {
        let mut o = Vec::new();
        if let Some(n) = &self.raw_name {
            o.push(("name".to_string(), Gson::Str(n.clone())));
        }
        if let Some(t) = self.bounty_type.filter(|&t| t != BountyType::None) {
            o.push(("bountyType".to_string(), Gson::Str(t.name().into())));
        }
        if let (Some(b), Some(BountyType::Ko)) = (self.bounty, self.bounty_type) {
            o.push(("bounty".to_string(), Gson::Double(b)));
        }
        if let (Some(f), Some(BountyType::Pko)) = (self.progressive_factor, self.bounty_type) {
            o.push(("progressiveFactor".to_string(), Gson::Double(f)));
        }
        if let Some(c) = self.chips {
            o.push(("chips".to_string(), Gson::Double(c)));
        }
        let prizes = self
            .prizes
            .iter()
            .map(|(k, v)| (k.to_string(), Gson::Double(*v)))
            .collect();
        o.push(("prizes".to_string(), Gson::Obj(prizes)));
        Gson::Obj(o)
    }

    /// The name HRC shows (`getName`): the stored one through [`sanitize_name`]
    /// ([`shown_name`] in fixed mode). `None` where HRC fails on a structure without a name.
    pub fn name(&self) -> Option<String> {
        self.raw_name.as_deref().map(shown_name)
    }

    pub fn set_name(&mut self, name: &str) {
        self.raw_name = Some(sanitize_name(name));
    }

    /// Number of paid places (`getPaidSpots`).
    pub fn paid_spots(&self) -> i32 {
        match self.prizes.iter().next_back() {
            None => 0,
            Some((&k, &v)) => {
                if v <= 0.0 {
                    k - 1
                } else {
                    k
                }
            }
        }
    }

    /// Number of distinct prize steps (`getSteps`).
    // Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    pub fn steps(&self) -> usize {
        let Some((&k, &v)) = self.prizes.iter().next_back() else {
            return 0;
        };
        if self.prizes.len() == 1 {
            return 1;
        }
        let before = self.prizes.range(..k).next_back().map(|(_, &b)| b);
        // Double.equals: the same bits, with every NaN alike.
        let same = before.is_some_and(|b| (b.is_nan() && v.is_nan()) || b.to_bits() == v.to_bits());
        if !(v <= 0.0) && !same {
            self.prizes.len()
        } else {
            self.prizes.len() - 1
        }
    }

    /// The prize of every paid place, first place first (`createStructure`).
    /// This is what the equity models are given. An error where HRC throws:
    /// places that start after the first, or below one.
    pub fn payouts(&self) -> Result<Vec<f64>, String> {
        let n = self.paid_spots();
        if n < 0 {
            return Err("the structure pays a negative number of places".into());
        }
        (1..=n)
            .map(|place| {
                self.prizes
                    .range(..=place)
                    .next_back()
                    .map(|(_, &v)| v)
                    .ok_or_else(|| format!("no prize is defined for place {place}"))
            })
            .collect()
    }
}

/// `simplifyPrizes`: drops every entry but the last that repeats the prize
/// of the entry before it.
pub fn simplify_prizes(prizes: &mut BTreeMap<i32, f64>) {
    let Some(&last) = prizes.keys().next_back() else {
        return;
    };
    let mut previous = f64::NAN;
    prizes.retain(|&k, v| {
        if k < last && *v == previous {
            false
        } else {
            previous = *v;
            true
        }
    });
}

/// `sanitizeName`: currency signs become letters. HRC then means to drop
/// every character that is not a letter, digit or one of `_+- ()[]&%;:`, but
/// its pattern has a stray `]`, so only such a character directly followed by
/// one or more `]` is dropped, together with them. Reproduced in HRC mode
/// ([`theta_preflop::compat`]); fixed, every character outside the set is dropped.
pub fn sanitize_name(name: &str) -> String {
    let s = name
        .replace('$', "USD")
        .replace('€', "EUR")
        .replace('£', "GBP");
    let allowed = |c: char| c.is_ascii_alphanumeric() || "_+- ()[]&%;:".contains(c);
    if !theta_preflop::compat::hrc() {
        return s.chars().filter(|&c| allowed(c)).collect();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if !allowed(chars[i]) && chars.get(i + 1) == Some(&']') {
            i += 1;
            while chars.get(i) == Some(&']') {
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// A stored name as it is shown. HRC passes it through [`sanitize_name`] again, which with
/// HRC's slip changes almost nothing. Fixed, names are cleaned when they are set, and a stored
/// name is shown with only the currency signs spelled out: HRC's own structures have names
/// such as `60/40` that the full cleaning would turn into `6040`.
pub fn shown_name(name: &str) -> String {
    if theta_preflop::compat::hrc() {
        sanitize_name(name)
    } else {
        name.replace('$', "USD")
            .replace('€', "EUR")
            .replace('£', "GBP")
    }
}

/// The structure being edited (`oP`): what HRC's structure dialog holds and
/// what a hand's settings are read into.
#[derive(Debug, Clone, PartialEq)]
pub struct StructureEditor {
    /// In hundredths of a chip.
    pub total_chips: Option<i64>,
    pub bounty_type: Option<BountyType>,
    pub raw_bounty: Option<f64>,
    pub raw_progressive_factor: Option<f64>,
    pub prizes: BTreeMap<i32, f64>,
}

impl Default for StructureEditor {
    /// Winner takes all: `{1: 100}`.
    fn default() -> Self {
        StructureEditor {
            total_chips: None,
            bounty_type: Some(BountyType::None),
            raw_bounty: Some(0.0),
            raw_progressive_factor: Some(0.5),
            prizes: BTreeMap::from([(1, 100.0)]),
        }
    }
}

/// `checkStructure`: an entry that repeats the prize before it and is not the
/// last one is redundant.
fn check_structure(prizes: &mut BTreeMap<i32, f64>, place: i32) {
    let Some(&v) = prizes.get(&place) else { return };
    let before = place
        .checked_sub(1)
        .and_then(|p| prizes.range(..=p).next_back().map(|(_, &b)| b));
    let after = place
        .checked_add(1)
        .is_some_and(|p| prizes.range(p..).next().is_some());
    if before == Some(v) && after {
        prizes.remove(&place);
    }
}

impl StructureEditor {
    /// `new oP(structure)`: the structure's prizes entered one by one, so
    /// that redundant steps disappear; a first place is added if missing.
    /// An error where HRC throws (a structure whose first entry is a prize of 0).
    pub fn from_structure(s: &TournamentStructure) -> Result<Self, String> {
        let mut e = StructureEditor {
            prizes: BTreeMap::new(),
            ..Default::default()
        };
        for (&place, &prize) in &s.prizes {
            e.set_prize(place, prize)?;
        }
        if e.prizes.is_empty() {
            e.prizes.insert(1, 100.0);
        }
        e.prizes.entry(1).or_insert(0.01);
        e.raw_bounty = s.bounty;
        e.raw_progressive_factor = s.progressive_factor;
        e.bounty_type = s.bounty_type;
        e.total_chips = s.chips.map(|c| jtext::round(c * 100.0));
        Ok(e)
    }

    /// `setStructure`: sets the prize from `place` on. Negative prizes are
    /// ignored, and so is a 0 after the end of a structure that already ends
    /// in 0. HRC throws when the editor has no entry and the prize is 0.
    pub fn set_prize(&mut self, place: i32, prize: f64) -> Result<(), String> {
        if prize < 0.0 {
            return Ok(());
        }
        if prize == 0.0 {
            let Some((&last, &last_prize)) = self.prizes.iter().next_back() else {
                return Err("the first prize of a structure cannot be 0".into());
            };
            if !(place <= last || last_prize != 0.0) {
                return Ok(());
            }
        }
        self.prizes.insert(place, prize);
        check_structure(&mut self.prizes, place);
        check_structure(&mut self.prizes, place.wrapping_sub(1));
        check_structure(&mut self.prizes, place.wrapping_add(1));
        Ok(())
    }

    /// `removeStructure`.
    pub fn remove_prize(&mut self, place: i32) {
        self.prizes.remove(&place);
        check_structure(&mut self.prizes, place);
        check_structure(&mut self.prizes, place.wrapping_sub(1));
        check_structure(&mut self.prizes, place.wrapping_add(1));
    }

    /// Whether a new prize starts at `place` (`isPrizeJump`).
    pub fn is_prize_jump(&self, place: i32) -> bool {
        self.prizes.contains_key(&place)
    }

    /// Number of paid places (`getNumberPrizes`).
    pub fn number_prizes(&self) -> i32 {
        match self.prizes.iter().next_back() {
            None => 0,
            Some((&k, &v)) => k - if v > 0.0 { 0 } else { 1 },
        }
    }

    /// The first unpaid place, or the last paid one (`getBubbleIndex`).
    pub fn bubble_index(&self) -> i32 {
        self.prizes.keys().next_back().copied().unwrap_or(0)
    }

    /// The prize of `place`, 0 beyond the last entry (`getPrize`). `None`
    /// where HRC throws: a place before the first entry.
    pub fn prize(&self, place: i32) -> Option<f64> {
        match self.prizes.keys().next_back() {
            Some(&last) if last >= place => {
                self.prizes.range(..=place).next_back().map(|(_, &v)| v)
            }
            _ => Some(0.0),
        }
    }

    /// The prize of every paid place (`createStructure`).
    pub fn payouts(&self) -> Result<Vec<f64>, String> {
        let n = self.number_prizes();
        if n < 0 {
            return Err("the structure pays a negative number of places".into());
        }
        let mut out = Vec::with_capacity(n as usize);
        for place in 1..=n {
            if place == 1 {
                out.push(self.prizes.get(&1).copied().unwrap_or(0.0));
            } else {
                let v = self.prizes.range(..=place).next_back().map(|(_, &v)| v);
                out.push(v.ok_or_else(|| format!("no prize is defined for place {place}"))?);
            }
        }
        Ok(out)
    }

    /// Sum of the prizes (`getStructureTotal`), added up as Java's
    /// `DoubleStream.sum` does.
    pub fn total(&self) -> Result<f64, String> {
        Ok(stream_sum(&self.payouts()?))
    }

    /// `getBounty`: 0 without bounties.
    pub fn bounty(&self) -> Option<f64> {
        if self.bounty_type == Some(BountyType::None) {
            Some(0.0)
        } else {
            self.raw_bounty
        }
    }

    /// `getProgressiveFactor`: 0.5 if unset.
    pub fn progressive_factor(&self) -> f64 {
        self.raw_progressive_factor.unwrap_or(0.5)
    }

    /// `getStructureData(name)`: the structure to store.
    pub fn structure_data(&self, name: &str) -> TournamentStructure {
        TournamentStructure {
            raw_name: Some(sanitize_name(name)),
            bounty_type: self.bounty_type,
            bounty: self.bounty(),
            progressive_factor: Some(self.progressive_factor()),
            chips: self.total_chips.map(|c| c as f64 / 100.0),
            prizes: self.prizes.clone(),
        }
    }

    /// `getStructureDescription`, the text of HRC's hand setup page.
    pub fn description(&self) -> Result<String, String> {
        let bounty = match self.bounty_type {
            Some(BountyType::None) => String::new(),
            Some(BountyType::Ko) => match self.raw_bounty {
                Some(b) => format!("\n\t{}$ bounty (KO)", fixed(b, 2, false)),
                // "%.2f" of null: Java prints "null" cut to the precision (HRC mode).
                None if theta_preflop::compat::hrc() => "\n\tnu$ bounty (KO)".to_string(),
                None => "\n\tKO, bounty not set".to_string(),
            },
            Some(BountyType::Pko) => {
                let f = self
                    .raw_progressive_factor
                    .ok_or("the progressive factor is not set")?;
                format!("\n\tPKO bounties ({}%)", fixed(100.0 * f, 0, false))
            }
            None => return Err("the bounty type is not set".into()),
        };
        Ok(format!(
            "Structure:\n\t{} spots paid\n\t{}$ total regular prizes {}",
            self.number_prizes(),
            fixed(self.total()?, 2, false),
            bounty
        ))
    }

    /// `verify`: HRC's message if the structure cannot be used, else `None`.
    pub fn verify(&self) -> Result<Option<String>, String> {
        let p = self.payouts()?;
        if p.is_empty() {
            return Ok(Some("Define at least one payout.".into()));
        }
        for i in 1..p.len() {
            if p[i] > p[i - 1] {
                return Ok(Some(format!(
                    "Payout for place {} can't be larger than for place {}.",
                    i + 1,
                    i
                )));
            }
        }
        Ok(None)
    }
}

/// `DoubleStream.sum()`: Kahan summation, with the plain sum as the result
/// when the compensated one is NaN but the plain one is infinite.
pub fn stream_sum(values: &[f64]) -> f64 {
    let (mut sum, mut c, mut simple) = (0.0f64, 0.0f64, 0.0f64);
    for &v in values {
        simple += v;
        let y = v - c;
        let t = sum + y;
        c = (t - sum) - y;
        sum = t;
    }
    let total = sum - c;
    if total.is_nan() && simple.is_infinite() {
        simple
    } else {
        total
    }
}

/// A folder of the structure library (`oO`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StructureFolder {
    pub raw_name: Option<String>,
    pub folders: Vec<StructureFolder>,
    pub structures: Vec<TournamentStructure>,
}

impl StructureFolder {
    pub fn new(name: &str) -> Self {
        StructureFolder {
            raw_name: Some(name.to_string()),
            ..Default::default()
        }
    }

    /// `getName`: through [`sanitize_name`] ([`shown_name`] in fixed mode).
    pub fn name(&self) -> Option<String> {
        self.raw_name.as_deref().map(shown_name)
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v
            .as_object()
            .ok_or("a structure folder must be a JSON object")?;
        let mut f = StructureFolder::default();
        if let Some(x) = o.get("name") {
            f.raw_name = gson_string(x, "name")?;
        }
        if let Some(x) = o.get("folders").filter(|x| !x.is_null()) {
            for e in x.as_array().ok_or("folders: expected an array")? {
                f.folders.push(StructureFolder::from_json(e)?);
            }
        }
        if let Some(x) = o.get("structures").filter(|x| !x.is_null()) {
            for e in x.as_array().ok_or("structures: expected an array")? {
                f.structures.push(TournamentStructure::from_json(e)?);
            }
        }
        Ok(f)
    }

    pub fn to_gson(&self) -> Gson {
        let mut o = Vec::new();
        if let Some(n) = &self.raw_name {
            o.push(("name".to_string(), Gson::Str(n.clone())));
        }
        o.push((
            "folders".to_string(),
            Gson::Arr(self.folders.iter().map(|f| f.to_gson()).collect()),
        ));
        o.push((
            "structures".to_string(),
            Gson::Arr(self.structures.iter().map(|s| s.to_gson()).collect()),
        ));
        Gson::Obj(o)
    }

    /// `getStructureCount`: structures in this folder and below.
    pub fn structure_count(&self) -> usize {
        self.structures.len()
            + self
                .folders
                .iter()
                .map(|f| f.structure_count())
                .sum::<usize>()
    }

    /// Every structure below this folder with its path, folder names joined by `/`.
    pub fn list(&self) -> Vec<(String, &TournamentStructure)> {
        fn walk<'a>(
            f: &'a StructureFolder,
            prefix: &str,
            out: &mut Vec<(String, &'a TournamentStructure)>,
        ) {
            for s in &f.structures {
                out.push((format!("{prefix}{}", s.name().unwrap_or_default()), s));
            }
            for g in &f.folders {
                walk(
                    g,
                    &format!("{prefix}{}/", g.name().unwrap_or_default()),
                    out,
                );
            }
        }
        let mut out = Vec::new();
        walk(self, "", &mut out);
        out
    }
}

/// `parseSharkScopeStructure`: the payouts of a tournament in SharkScope's
/// JSON (`{"CompletedTournament": {"@name": .., "TournamentEntry": [{"@position",
/// "@prize", "@prizeBountyComponent"}, ..]}}`); `None` if the text is not
/// that. A prize is taken without its bounty part, and any bounty part makes
/// the structure a progressive knockout with factor 0.5.
pub fn parse_sharkscope(v: &Value) -> Result<Option<TournamentStructure>, String> {
    let Some(t) = v.get("CompletedTournament") else {
        return Ok(None);
    };
    let t = t
        .as_object()
        .ok_or("CompletedTournament: expected an object")?;
    let name = match t.get("@name") {
        Some(n) => Some(as_string(n).ok_or("@name: expected a string")?),
        None => None,
    };
    let entries = t
        .get("TournamentEntry")
        .and_then(Value::as_array)
        .ok_or("TournamentEntry: expected an array")?;
    let mut editor = StructureEditor::default();
    let mut bounties = false;
    for e in entries {
        let e = e.as_object().ok_or("TournamentEntry: expected objects")?;
        let Some(position) = e.get("@position") else {
            continue;
        };
        let position = as_int(position).ok_or("@position: expected an integer")?;
        let number = |key: &str| -> Result<f64, String> {
            match e.get(key) {
                None => Ok(0.0),
                Some(x) => as_double(x).ok_or_else(|| format!("{key}: expected a number")),
            }
        };
        let prize = number("@prize")?;
        let bounty = number("@prizeBountyComponent")?;
        if bounty > 0.0 {
            bounties = true;
        }
        editor.set_prize(
            position,
            round_to_long(100.0 * (prize - bounty)) as f64 / 100.0,
        )?;
    }
    if bounties {
        editor.bounty_type = Some(BountyType::Pko);
        editor.raw_progressive_factor = Some(0.5);
    } else {
        editor.bounty_type = Some(BountyType::None);
    }
    // HRC fails on a tournament without a name.
    let name = name.ok_or("the tournament has no @name")?;
    Ok(Some(editor.structure_data(&name)))
}

/// `Math.round(double)` including its saturation.
fn round_to_long(x: f64) -> i64 {
    if x.is_nan() {
        0
    } else {
        jtext::round(x)
    }
}

/// `JsonElement.getAsString` of a primitive.
fn as_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// `JsonElement.getAsDouble` of a primitive.
fn as_double(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => jtext::parse_double(Some(s)).ok(),
        _ => None,
    }
}

/// `JsonElement.getAsInt` of a primitive: a number is cut to an integer, a
/// string must be one.
fn as_int(v: &Value) -> Option<i32> {
    match v {
        Value::Number(n) => n
            .as_i64()
            .map(|i| i as i32)
            .or_else(|| n.as_f64().map(|f| f.trunc() as i64 as i32)),
        Value::String(s) => jtext::parse_int(Some(s)).ok(),
        _ => None,
    }
}

/// `parseStructures`: a library file, or a SharkScope tournament, which
/// becomes a folder `/` holding its structure.
pub fn parse_structures(text: &str) -> Result<StructureFolder, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    if !v.is_object() {
        return Err("expected a JSON object".into());
    }
    if let Some(s) = parse_sharkscope(&v)? {
        return Ok(StructureFolder {
            raw_name: Some("/".into()),
            folders: vec![],
            structures: vec![s],
        });
    }
    StructureFolder::from_json(&v)
}

/// `saveStructures`: the text of a library file.
pub fn save_structures(folder: &StructureFolder) -> String {
    folder.to_gson().pretty()
}

/// `addCustomStructure`: files a structure in the user's library under the
/// folders its name spells out (`"MTT/Sunday/180 Man"`, `/` or `\`; parts of
/// fewer than two characters are skipped), creating them as needed, and
/// leaves the last part as its name. An error where HRC throws (no part left).
pub fn add_custom_structure(
    root: &mut StructureFolder,
    mut s: TournamentStructure,
) -> Result<(), String> {
    let name = s.name().ok_or("the structure has no name")?;
    let parts = name_parts(&name);
    let Some((last, folders)) = parts.split_last() else {
        return Err("the structure's name is too short".into());
    };
    let mut at = root;
    for part in folders {
        // HRC reads the name of every sub-folder, and of this folder if none
        // matches, and fails on one without a name.
        let found = at
            .folders
            .iter()
            .any(|f| f.name().as_deref() == Some(part.as_str()));
        if at.folders.iter().any(|f| f.raw_name.is_none()) || (!found && at.raw_name.is_none()) {
            return Err("a folder of the library has no name".into());
        }
        at = descend(
            at,
            part,
            |f| f.name(),
            |f| &mut f.folders,
            StructureFolder::new,
        );
    }
    s.set_name(last);
    at.structures.push(s);
    Ok(())
}

/// The folder walk shared by the structure and range libraries (`fr`, `fq`):
/// the last sub-folder called `part` is entered; if there is none and the
/// current folder is not itself called `part`, one is created.
pub(crate) fn descend<'a, F>(
    at: &'a mut F,
    part: &str,
    name: impl Fn(&F) -> Option<String>,
    folders: impl Fn(&mut F) -> &mut Vec<F>,
    new: impl Fn(&str) -> F,
) -> &'a mut F {
    let found = folders(at)
        .iter()
        .rposition(|f| name(f).as_deref() == Some(part));
    match found {
        Some(i) => &mut folders(at)[i],
        None if name(at).as_deref() == Some(part) => at,
        None => {
            let list = folders(at);
            list.push(new(part));
            list.last_mut().expect("just pushed")
        }
    }
}

/// `name.split("[/\\\\]")`, each part trimmed, parts shorter than two
/// characters dropped.
pub(crate) fn name_parts(name: &str) -> Vec<String> {
    let mut parts: Vec<&str> = name.split(['/', '\\']).collect();
    // String.split drops trailing empty strings.
    while parts.last() == Some(&"") && parts.len() > 1 {
        parts.pop();
    }
    parts
        .into_iter()
        .map(jtext::trim)
        .filter(|p| jtext::utf16_len(p) > 1)
        .map(str::to_string)
        .collect()
}

/// The content of `lastused.json` for the structure in the editor
/// (`saveLastUsedStructure`).
pub fn last_used_text(editor: &StructureEditor) -> String {
    let mut s = editor.structure_data("Unnamed");
    s.set_name("LastUsed");
    save_structures(&StructureFolder {
        raw_name: Some("saved".into()),
        folders: vec![],
        structures: vec![s],
    })
}

/// `loadLastUsedStructure` given the content of `lastused.json` (`None` if
/// there is no file): its first structure, else winner takes all.
pub fn last_used(text: Option<&str>) -> TournamentStructure {
    text.and_then(|t| parse_structures(t).ok())
        .and_then(|f| f.structures.into_iter().next())
        .unwrap_or_else(|| StructureEditor::default().structure_data("Unnamed"))
}

/// Reads a library file; a missing file is an empty folder `Custom`, as in HRC.
pub fn read_library(path: &Path) -> Result<StructureFolder, String> {
    if !path.exists() {
        return Ok(StructureFolder::new("Custom"));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_structures(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// `writeStructure`: writes a library file through a temporary file next to it.
pub fn write_library(path: &Path, folder: &StructureFolder) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, save_structures(folder)).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Name of the file with HRC's built-in structures, in the data directory.
pub const BUILTIN_FILE: &str = "structures.json";

/// The structures HRC ships (`getDefaultStructures`): folders "STT Short",
/// "STT Full", "MTSNG", "MTT" and "Bounty". The file is HRC's
/// `net/holdemresources/calculator/structuredata/structures.json`, looked for
/// in `$THETA_DATA_DIR` and then in `theta-preflop`'s `data` directory.
pub fn builtin() -> Result<StructureFolder, String> {
    let text = theta_hrc::data::data_file(BUILTIN_FILE)?;
    parse_structures(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn steps_and_payouts() {
        let s = TournamentStructure::from_json(
            &json!({"name": "Fifty50", "prizes": {"1": 60, "2": 10, "5": 10}}),
        )
        .unwrap();
        assert_eq!(s.payouts().unwrap(), vec![60.0, 10.0, 10.0, 10.0, 10.0]);
        assert_eq!(s.paid_spots(), 5);
        assert_eq!(s.steps(), 2);
        let e = StructureEditor::from_structure(&s).unwrap();
        assert_eq!(e.payouts().unwrap(), vec![60.0, 10.0, 10.0, 10.0, 10.0]);
        assert_eq!(
            e.description().unwrap(),
            "Structure:\n\t5 spots paid\n\t100.00$ total regular prizes "
        );
        assert_eq!(e.verify().unwrap(), None);
    }

    #[test]
    fn names() {
        assert_eq!(sanitize_name("$10 <b> a.]]b"), "USD10 <b> ab");
        assert_eq!(
            name_parts(" MTT / a /Sunday\\180 Man/"),
            vec!["MTT", "Sunday", "180 Man"]
        );
    }
}
