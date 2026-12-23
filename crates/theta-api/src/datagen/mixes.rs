//! Mixes (`theta/datagen/mixes.json`): frozen recipes. A record is identified by (mix, number); a mix's `recipe`
//! (draw, payoff model, solve settings, accuracy target) is never edited once published: its `sha256` over the
//! canonical recipe is checked on every load, so an edit is refused until it becomes a new mix. `status` and
//! `target_records` sit outside the recipe and may change (proposed -> open -> closed).

use super::draw::{DrawV1, DrawV2, Spot};
use super::draw_v3::DrawV3;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The mixes this build was made with.
pub const MIXES_JSON: &str = include_str!("../../../../datagen/mixes.json");

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MixEntry {
    pub id: u32,
    pub name: String,
    /// proposed (workers refuse it without --allow-proposed), open, closed (workers refuse it).
    pub status: String,
    /// Records wanted (the fleet page's progress); 0: no target.
    #[serde(default)]
    pub target_records: u64,
    pub recipe: Value,
    /// SHA-256 (hex) of the canonical recipe ([`canonical_json`]).
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
struct MixesFile {
    #[allow(dead_code)]
    #[serde(default)]
    about: Value,
    mixes: Vec<MixEntry>,
}

/// What kind of data a mix is: required, frozen in the recipe, copied into every record and shard header, and part
/// of every dataset path (`data/<net>/<players>p/<payoff>/mix-<m>/...`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tags {
    /// The net the data trains: flop-leaf (others later).
    pub net: String,
    /// Players who see the flop (2 or 3), whatever the table size.
    pub pot_players: u32,
    /// Seats dealt in preflop ("2" to "10"), or "any" when the ranges are drawn generically.
    pub table_size: String,
    /// chip, icm, fgs, value-curve; `per-line` only for the legacy mix.
    pub payoff: String,
    /// icm / fgs: the ladder kinds and their shares; null for chip.
    pub payoff_detail: Option<Value>,
    /// icm / fgs: players left in the tournament (inclusive range); null for chip.
    pub players_left: Option<[u32; 2]>,
    /// icm / fgs: how the stacks of the players not in the pot are drawn; null for chip.
    pub others_stacks: Option<String>,
    /// mtt, cash, any (a chip-EV flop is any format's); hu only for heads-up matches (two players at the table).
    pub game: String,
    /// The ante structure behind the spot (the pot is dead money postflop).
    pub ante: String,
    /// The blinds behind the spot: sizes, whether the small blind is dead, straddles or other dead money (or "not
    /// modelled: the flop pot is drawn directly"). Provenance and reweighting only: the flop solve sees pot and
    /// stacks, which already carry it.
    pub blinds: String,
    /// Stack-to-pot ratio range.
    pub spr: [f64; 2],
    /// The postflop tree and sizes.
    pub tree: String,
    /// The solver and the device policy.
    pub solver: String,
    pub device_policy: String,
    pub accuracy_target_pct: f64,
    /// The label format version.
    pub label_schema: u32,
}

impl Mix {
    /// Whether the mix's ranges are by hand class (every combo of a class the same weight): int-v1 draws and
    /// class-level imports. int-v2 and int-v3 draw per combo, so their records need combo1326 ranges.
    pub fn ranges_per_class(&self) -> bool {
        matches!(self.draw, Some(Draw::V1(_))) || self.kind == Kind::Import
    }
}

impl Tags {
    /// The dataset folder of the kind: `<net>/<pot_players>p/<payoff>`.
    pub fn path(&self) -> String {
        format!("{}/{}p/{}", self.net, self.pot_players, self.payoff)
    }

    /// One line for people: "flop-leaf · 2 players to the flop · icm · mtt".
    pub fn label(&self) -> String {
        format!("{} · {} players to the flop · {} · {}", self.net, self.pot_players, self.payoff, self.game)
    }

    fn check(&self, id: u32) -> Result<(), String> {
        let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !word(&self.net) || !word(&self.payoff) {
            return Err(format!("mix {id}: tags net / payoff must be lowercase words (they are folder names)"));
        }
        if !(2..=3).contains(&self.pot_players) {
            return Err(format!("mix {id}: tags.pot_players must be 2 or 3"));
        }
        let table_ok = self.table_size == "any" || self.table_size.parse::<u32>().is_ok_and(|t| (2..=10).contains(&t) && t >= self.pot_players);
        if !table_ok {
            return Err(format!("mix {id}: tags.table_size {:?} (2-10, at least pot_players, or any)", self.table_size));
        }
        if self.game == "hu" && self.table_size != "2" {
            return Err(format!("mix {id}: game hu is for heads-up matches only (table_size 2)"));
        }
        let tournament = matches!(self.payoff.as_str(), "icm" | "fgs");
        if tournament != (self.players_left.is_some() && self.others_stacks.is_some()) && self.payoff != "per-line" {
            return Err(format!("mix {id}: players_left and others_stacks are required for icm / fgs and null otherwise"));
        }
        if let Some([lo, hi]) = self.players_left {
            if lo < self.pot_players || lo > hi {
                return Err(format!("mix {id}: tags.players_left {lo}-{hi}"));
            }
        }
        if !["chip", "icm", "fgs", "value-curve", "per-line"].contains(&self.payoff.as_str()) {
            return Err(format!("mix {id}: tags.payoff {:?} (chip, icm, fgs, value-curve)", self.payoff));
        }
        if !["mtt", "cash", "hu", "any"].contains(&self.game.as_str()) {
            return Err(format!("mix {id}: tags.game {:?} (mtt, cash, hu, any)", self.game));
        }
        if (self.payoff == "chip") != self.payoff_detail.is_none() && self.payoff != "per-line" {
            return Err(format!("mix {id}: tags.payoff_detail is required for icm / fgs / value-curve and null for chip"));
        }
        if self.pot_players == 3 && self.solver.contains("16-bit") {
            return Err(format!("mix {id}: 3 players to the flop solve with f32 strategy storage, never 16-bit"));
        }
        if self.ante.is_empty() || self.blinds.is_empty() || self.tree.is_empty() || self.solver.is_empty() || self.device_policy.is_empty() {
            return Err(format!("mix {id}: tags ante, blinds, tree, solver and device_policy are required"));
        }
        Ok(())
    }
}

/// A mix's draw: int-v1 (FLOPS44, class ranges) or int-v2 (all canonical flops, per-combo ranges).
#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    V1(DrawV1),
    V2(DrawV2),
    V3(Box<DrawV3>),
}

impl Draw {
    pub fn parse(v: &Value) -> Result<Draw, String> {
        let d = match v.get("version").and_then(Value::as_str) {
            Some("int-v1") => Draw::V1(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?),
            Some("int-v2") => Draw::V2(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?),
            Some("int-v3") => Draw::V3(Box::new(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?)),
            other => return Err(format!("draw version {other:?}: this build knows int-v1, int-v2 and int-v3")),
        };
        match &d {
            Draw::V1(x) => x.check()?,
            Draw::V2(x) => x.check()?,
            Draw::V3(x) => x.check()?,
        }
        Ok(d)
    }

    pub fn draw(&self, n: u64) -> Spot {
        match self {
            Draw::V1(d) => d.draw(n),
            Draw::V2(d) => d.draw(n),
            Draw::V3(d) => d.draw(n),
        }
    }

    pub fn version(&self) -> &str {
        match self {
            Draw::V1(d) => &d.version,
            Draw::V2(d) => &d.version,
            Draw::V3(d) => &d.version,
        }
    }

    pub fn class_order(&self) -> &[usize] {
        match self {
            Draw::V1(d) => &d.class_order,
            Draw::V2(d) => &d.class_order,
            Draw::V3(d) => &d.class_order,
        }
    }

    pub fn spr_centi(&self) -> [u64; 2] {
        match self {
            Draw::V1(d) => d.spr_centi,
            Draw::V2(d) => d.spr_centi,
            Draw::V3(d) => d.spr_centi,
        }
    }

    /// The draw makes spots this build's solve cannot value (int-v3 with MTT ICM): workers refuse the mix.
    pub fn needs_mtt_icm(&self) -> bool {
        matches!(self, Draw::V3(d) if d.needs_mtt_icm())
    }

    pub fn has_tournament(&self) -> bool {
        match self {
            Draw::V1(d) => d.tournament.is_some(),
            Draw::V2(d) => d.tournament.is_some(),
            Draw::V3(d) => d.recipe != "chip",
        }
    }
}

/// What a net being trained accepts: a record of any other kind is refused (e.g. 3-way ICM rows fed to a 2-player
/// chip net).
#[derive(Clone, Debug, PartialEq)]
pub struct NetSpec {
    pub net: String,
    pub pot_players: u32,
    pub payoff: String,
}

impl NetSpec {
    /// From `<net>/<pot_players>p/<payoff>`, the dataset folder form (e.g. flop-leaf/2p/chip).
    pub fn parse(s: &str) -> Result<NetSpec, String> {
        let bad = || format!("{s:?}: <net>/<pot_players>p/<payoff>, e.g. flop-leaf/2p/chip");
        let [net, p, payoff] = s.split('/').collect::<Vec<_>>()[..] else { return Err(bad()) };
        let pot_players = p.strip_suffix('p').and_then(|p| p.parse().ok()).ok_or_else(bad)?;
        Ok(NetSpec { net: net.into(), pot_players, payoff: payoff.into() })
    }

    pub fn accepts(&self, t: &Tags) -> bool {
        self.net == t.net && self.pot_players == t.pot_players && self.payoff == t.payoff
    }
}

/// What a mix's records are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// leafnet_data's lines from before the fleet (mix 0): readable, never generated again.
    Legacy,
    /// Flop values with 2 players to the flop, in chips.
    HuChips,
    /// Flop values with 2 players to the flop under the spot's tournament (ICM).
    HuIcm,
    /// Records converted from another project's published data (`source`: dataset, revision, licence,
    /// attribution); never drawn or solved here.
    Import,
}

/// A mix ready to use: the entry plus its parsed recipe.
#[derive(Clone, Debug)]
pub struct Mix {
    pub entry: MixEntry,
    pub kind: Kind,
    pub tags: Tags,
    /// None for the legacy mix.
    pub draw: Option<Draw>,
    /// The flop solve settings (theta-preflop realization's `Settings`, frozen in full).
    pub solve: Option<theta_preflop::realize::Settings>,
    /// The record schema its records are written in: 1, or 2 for int-v3 (adds `inputs.context`).
    pub record_schema: u32,
    /// The accuracy a record must reach (exploitability, % of the pot).
    pub accuracy_target_pct: f64,
    /// A solve that stopped above the target is solved again with this many iterations (0: no second try).
    pub retry_max_iterations: u32,
    /// Import mixes: where the data comes from (dataset, revision, license, attribution, url).
    pub source: Option<Value>,
}

impl Mix {
    pub fn id(&self) -> u32 {
        self.entry.id
    }
}

/// JSON with every object's keys sorted, compact: the bytes a recipe's hash is taken over.
pub fn canonical_json(v: &Value) -> String {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                Value::Object(keys.into_iter().map(|k| (k.clone(), sorted(&m[k]))).collect())
            }
            Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
            x => x.clone(),
        }
    }
    serde_json::to_string(&sorted(v)).expect("JSON")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// The recipe hash a mix entry should carry.
pub fn recipe_sha(recipe: &Value) -> String {
    sha256_hex(canonical_json(recipe).as_bytes())
}

/// All mixes of `text` (mixes.json), each checked: ids unique, hash matches the recipe, recipe parses.
pub fn parse(text: &str) -> Result<Vec<Mix>, String> {
    let file: MixesFile = serde_json::from_str(text).map_err(|e| format!("mixes.json: {e}"))?;
    let mut out: Vec<Mix> = Vec::new();
    for e in file.mixes {
        if out.iter().any(|m| m.entry.id == e.id) {
            return Err(format!("mixes.json: mix {} listed twice", e.id));
        }
        let sha = recipe_sha(&e.recipe);
        if sha != e.sha256 {
            return Err(format!("mix {} ({}): recipe edited (sha256 {sha}, listed {}): a changed recipe is a new mix", e.id, e.name, e.sha256));
        }
        if !["proposed", "open", "closed"].contains(&e.status.as_str()) {
            return Err(format!("mix {}: status {:?} (proposed, open or closed)", e.id, e.status));
        }
        out.push(build(e)?);
    }
    Ok(out)
}

fn build(e: MixEntry) -> Result<Mix, String> {
    let r = &e.recipe;
    let field = |k: &str| r.get(k).ok_or_else(|| format!("mix {}: recipe has no {k}", e.id));
    let kind = match field("kind")?.as_str() {
        Some("legacy") => Kind::Legacy,
        Some("hu_chips") => Kind::HuChips,
        Some("hu_icm") => Kind::HuIcm,
        Some("import") => Kind::Import,
        k => return Err(format!("mix {}: kind {k:?} unknown to this build", e.id)),
    };
    let tags: Tags = serde_json::from_value(field("tags")?.clone()).map_err(|x| format!("mix {}: tags: {x}", e.id))?;
    tags.check(e.id)?;
    if kind == Kind::Legacy {
        return Ok(Mix { entry: e, kind, tags, draw: None, solve: None, record_schema: 1, accuracy_target_pct: f64::INFINITY, retry_max_iterations: 0, source: None });
    }
    if kind == Kind::Import {
        let source = field("source")?.clone();
        for k in ["dataset", "revision", "license", "attribution", "url"] {
            if !source.get(k).is_some_and(Value::is_string) {
                return Err(format!("mix {}: an import's source needs {k} (the licence's attribution travels with every shard)", e.id));
            }
        }
        if field("record_schema")?.as_u64() != Some(super::record::SCHEMA as u64) || tags.label_schema != super::record::SCHEMA {
            return Err(format!("mix {}: record_schema and tags.label_schema must be {}", e.id, super::record::SCHEMA));
        }
        let accuracy_target_pct = tags.accuracy_target_pct;
        return Ok(Mix { entry: e, kind, tags, draw: None, solve: None, record_schema: 1, accuracy_target_pct, retry_max_iterations: 0, source: Some(source) });
    }
    let want = if kind == Kind::HuIcm { "icm" } else { "chip" };
    if tags.pot_players != 2 || tags.payoff != want {
        return Err(format!("mix {}: a {:?} mix is tagged {}p {} (want 2p {want})", e.id, kind, tags.pot_players, tags.payoff));
    }
    if let (Some(t), Some(pl)) = (draw_players(field("draw")?), tags.players_left) {
        if t != pl {
            return Err(format!("mix {}: tags.players_left {pl:?} but the draw has {t:?}", e.id));
        }
    }
    let draw = Draw::parse(field("draw")?).map_err(|x| format!("mix {}: draw: {x}", e.id))?;
    if (kind == Kind::HuIcm) != draw.has_tournament() {
        return Err(format!("mix {}: an hu_icm mix draws a tournament, an hu_chips mix none", e.id));
    }
    let solve_v = field("solve")?.clone();
    let solve: theta_preflop::realize::Settings = serde_json::from_value(solve_v.clone()).map_err(|x| format!("mix {}: solve: {x}", e.id))?;
    // Every key must be one the settings know (an unknown one would be silently ignored, the recipe lying).
    let back = serde_json::to_value(&solve).expect("settings serialise");
    if canonical_json(&back) != canonical_json(&solve_v) {
        return Err(format!("mix {}: solve settings must list exactly the fields theta-preflop writes: {}", e.id, canonical_json(&back)));
    }
    if solve.flops != 1 || solve.leafnet || solve.leafnet3 {
        return Err(format!("mix {}: solve must be one exact flop (flops 1, no leaf nets)", e.id));
    }
    let accuracy_target_pct = field("accuracy_target_pct")?.as_f64().filter(|x| x.is_finite() && *x > 0.0).ok_or(format!("mix {}: accuracy_target_pct", e.id))?;
    let retry_max_iterations = field("retry_max_iterations")?.as_u64().ok_or(format!("mix {}: retry_max_iterations", e.id))? as u32;
    // int-v3 mixes write record v2 (inputs.context); every older draw writes v1.
    let record_schema = if matches!(draw, Draw::V3(_)) { super::record::SCHEMA_V2 } else { super::record::SCHEMA };
    if field("record_schema")?.as_u64() != Some(record_schema as u64) {
        return Err(format!("mix {}: record_schema must be {record_schema}", e.id));
    }
    if tags.accuracy_target_pct != accuracy_target_pct || tags.label_schema != record_schema {
        return Err(format!("mix {}: tags.accuracy_target_pct / label_schema disagree with the recipe", e.id));
    }
    let lo = draw.spr_centi()[0] as f64 / 100.0;
    let hi = draw.spr_centi()[1] as f64 / 100.0;
    if tags.spr != [lo, hi] {
        return Err(format!("mix {}: tags.spr {:?} but the draw is {lo}-{hi}", e.id, tags.spr));
    }
    Ok(Mix { entry: e, kind, tags, draw: Some(draw), solve: Some(solve), record_schema, accuracy_target_pct, retry_max_iterations, source: None })
}

fn draw_players(draw: &Value) -> Option<[u32; 2]> {
    let p = draw.get("tournament")?.get("players")?.as_array()?;
    Some([p.first()?.as_u64()? as u32, p.get(1)?.as_u64()? as u32])
}

/// The mixes built in ([`MIXES_JSON`]).
pub fn builtin() -> &'static [Mix] {
    static M: std::sync::OnceLock<Vec<Mix>> = std::sync::OnceLock::new();
    M.get_or_init(|| parse(MIXES_JSON).unwrap_or_else(|e| panic!("built-in {e}")))
}

pub fn find(mixes: &[Mix], id: u32) -> Option<&Mix> {
    mixes.iter().find(|m| m.entry.id == id)
}
