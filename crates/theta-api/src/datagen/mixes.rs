//! Mixes (`theta/datagen/mixes.json`): frozen recipes. A record is identified by (mix, number); a mix's `recipe`
//! (draw, payoff model, solve settings, accuracy target) is never edited once published: its `sha256` over the
//! canonical recipe is checked on every load, so an edit is refused until it becomes a new mix. `status` and
//! `target_records` sit outside the recipe and may change (proposed -> open -> closed).

use super::draw::{DrawV1, DrawV2};
use super::draw_list::ListDraw;
use super::draw_v3::DrawV3;
use super::draw_v4::DrawV4;
use super::drawn::{CountFolded, Drawn, Stakes};
use super::labels::Labels;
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
pub struct Tags {
    /// The net the data trains: flop-leaf (others later).
    pub net: String,
    /// Players in the pot when the spot starts (2 to 10), whatever the table size.
    pub pot_players: u32,
    /// Seats dealt in preflop ("2" to "10"), or "any" when the ranges are drawn generically.
    pub table_size: String,
    /// The street the spots start on: flop, turn or river.
    pub start: String,
    /// Where the spots come from ([`SOURCES`]), and whether their records may leave the machine that made them: public, or
    /// private (the uploader refuses them).
    pub source: String,
    pub visibility: String,
    /// chip, icm, fgs, bounty; `per-line` only for the legacy mix.
    pub payoff: String,
    /// Under prizes: the ladder kinds and their shares, the bounties; null for chip.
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

/// Where spots come from: shapes we made up, stacks, prizes or antes drawn from real tournaments, real situations from a
/// list, another project's data.
pub const SOURCES: [&str; 4] = ["invented", "tournament", "live", "import"];

/// The solver settings a recipe asks for, beyond `solve`: a record's solve must have run with exactly these.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Engine {
    pub algorithm: String,
    /// The exponent of the averages' weights (`t^averaging`).
    pub averaging: u32,
    pub storage: String,
    pub rounding: String,
    pub check_every: u32,
    pub bunching: CountFolded,
}

impl Tags {
    /// The dataset folder of the kind: `<net>/<pot_players>p/<payoff>`.
    pub fn path(&self) -> String {
        format!("{}/{}p/{}", self.net, self.pot_players, self.payoff)
    }

    /// One line for people: "flop-leaf, 2 players to the flop, icm, mtt".
    pub fn label(&self) -> String {
        format!("{}, {} players to the {}, {}, {}", self.net, self.pot_players, self.start, self.payoff, self.game)
    }

    fn check(&self, id: u32) -> Result<(), String> {
        let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !word(&self.net) || !word(&self.payoff) {
            return Err(format!("mix {id}: tags net / payoff must be lowercase words (they are folder names)"));
        }
        if !(2..=10).contains(&self.pot_players) {
            return Err(format!("mix {id}: tags.pot_players must be 2 to 10"));
        }
        if !["flop", "turn", "river"].contains(&self.start.as_str()) || !SOURCES.contains(&self.source.as_str()) || !["public", "private"].contains(&self.visibility.as_str()) {
            return Err(format!("mix {id}: tags start {:?} (flop, turn, river), source {:?} ({}), visibility {:?} (public, private)", self.start, self.source, SOURCES.join(", "), self.visibility));
        }
        let table_ok = self.table_size == "any" || self.table_size.parse::<u32>().is_ok_and(|t| (2..=10).contains(&t) && t >= self.pot_players);
        if !table_ok {
            return Err(format!("mix {id}: tags.table_size {:?} (2-10, at least pot_players, or any)", self.table_size));
        }
        if self.game == "hu" && self.table_size != "2" {
            return Err(format!("mix {id}: game hu is for heads-up matches only (table_size 2)"));
        }
        let tournament = self.payoff != "chip" && super::drawn::PAYOFFS.contains(&self.payoff.as_str());
        if tournament != (self.players_left.is_some() && self.others_stacks.is_some()) && self.payoff != "per-line" {
            return Err(format!("mix {id}: players_left and others_stacks are required under prizes and null for chips"));
        }
        if let Some([lo, hi]) = self.players_left {
            if lo < self.pot_players || lo > hi {
                return Err(format!("mix {id}: tags.players_left {lo}-{hi}"));
            }
        }
        if self.payoff != "per-line" && !super::drawn::PAYOFFS.contains(&self.payoff.as_str()) {
            return Err(format!("mix {id}: tags.payoff {:?} (chip, icm, fgs, bounty)", self.payoff));
        }
        if !["mtt", "cash", "hu", "any"].contains(&self.game.as_str()) {
            return Err(format!("mix {id}: tags.game {:?} (mtt, cash, hu, any)", self.game));
        }
        if (self.payoff == "chip") != self.payoff_detail.is_none() && self.payoff != "per-line" {
            return Err(format!("mix {id}: tags.payoff_detail is required under prizes and null for chips"));
        }
        if self.ante.is_empty() || self.blinds.is_empty() || self.tree.is_empty() || self.solver.is_empty() || self.device_policy.is_empty() {
            return Err(format!("mix {id}: tags ante, blinds, tree, solver and device_policy are required"));
        }
        Ok(())
    }
}

/// A mix's draw: int-v1 (FLOPS44, class ranges), int-v2 (all canonical flops, per-combo ranges), int-v3 (the tournament
/// around the spot), int-v4 (any number of players, street, payoff, ante, rake and folded players: one recipe for the kinds
/// to come), list-v1 (real situations from a file).
#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    V1(DrawV1),
    V2(DrawV2),
    V3(Box<DrawV3>),
    V4(Box<DrawV4>),
    List(ListDraw),
}

impl Draw {
    pub fn parse(v: &Value) -> Result<Draw, String> {
        let d = match v.get("version").and_then(Value::as_str) {
            Some("int-v1") => Draw::V1(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?),
            Some("int-v2") => Draw::V2(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?),
            Some("int-v3") => Draw::V3(Box::new(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?)),
            Some("int-v4") => Draw::V4(Box::new(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?)),
            Some("list-v1") => Draw::List(serde_json::from_value(v.clone()).map_err(|e| e.to_string())?),
            other => return Err(format!("draw version {other:?}: this build knows int-v1, int-v2, int-v3, int-v4 and list-v1")),
        };
        match &d {
            Draw::V1(x) => x.check()?,
            Draw::V2(x) => x.check()?,
            Draw::V3(x) => x.check()?,
            Draw::V4(x) => x.check()?,
            Draw::List(x) => x.check()?,
        }
        Ok(d)
    }

    /// Spot `n` of the two-player draws as they draw it (int-v1 to int-v3).
    pub fn draw(&self, n: u64) -> super::draw::Spot {
        match self {
            Draw::V1(d) => d.draw(n),
            Draw::V2(d) => d.draw(n),
            Draw::V3(d) => d.draw(n),
            _ => panic!("{}: `drawn` gives its spots", self.version()),
        }
    }

    /// Spot `n`, before the mix's solve settings go in.
    pub fn drawn(&self, n: u64) -> Result<Drawn, String> {
        match self {
            Draw::V1(d) => Ok(Drawn::of_spot(&d.version, &d.draw(n), &d.stakes)),
            Draw::V2(d) => Ok(Drawn::of_spot(&d.version, &d.draw(n), &d.stakes)),
            Draw::V3(d) => {
                let spot = d.draw(n);
                let c = spot.v3.as_ref().ok_or("an int-v3 spot without its tournament")?;
                let [sb, bb] = d.blinds_milli.map(|x| x as f64 / 1000.0);
                let stakes = Stakes { sb, bb, ante: super::drawn::Ante { kind: c.ante_type.clone(), bb: c.ante_milli_bb as f64 / 1000.0 } };
                Ok(Drawn::of_spot(&d.version, &spot, &stakes))
            }
            Draw::V4(d) => d.drawn(n),
            Draw::List(d) => d.drawn(n),
        }
    }

    pub fn version(&self) -> &str {
        match self {
            Draw::V1(d) => &d.version,
            Draw::V2(d) => &d.version,
            Draw::V3(d) => &d.version,
            Draw::V4(d) => &d.version,
            Draw::List(d) => &d.version,
        }
    }

    /// Hand classes from strongest to weakest, as frozen in the recipe (a list has none).
    pub fn class_order(&self) -> &[usize] {
        match self {
            Draw::V1(d) => &d.class_order,
            Draw::V2(d) => &d.class_order,
            Draw::V3(d) => &d.class_order,
            Draw::V4(d) => &d.class_order,
            Draw::List(_) => &[],
        }
    }

    /// The stack-to-pot ratios it draws, hundredths (None: whatever the list has).
    pub fn spr_centi(&self) -> Option<[u64; 2]> {
        match self {
            Draw::V1(d) => Some(d.spr_centi),
            Draw::V2(d) => Some(d.spr_centi),
            Draw::V3(d) => Some(d.spr_centi),
            Draw::V4(d) => Some(d.spr_centi),
            Draw::List(_) => None,
        }
    }

    /// Whether this machine can draw it (a list needs its file).
    pub fn here(&self) -> bool {
        !matches!(self, Draw::List(d) if d.spots().is_err())
    }

    /// Whether spot `n` exists (a list ends; the other draws do not).
    pub fn has(&self, n: u64) -> bool {
        match self {
            Draw::List(d) => d.index(n) < d.count,
            _ => true,
        }
    }

    fn pays_prizes(&self) -> Option<bool> {
        match self {
            Draw::V1(d) => Some(d.tournament.is_some()),
            Draw::V2(d) => Some(d.tournament.is_some()),
            Draw::V3(d) => Some(d.recipe != "chip"),
            Draw::V4(d) => Some(d.payoff.kind != "chip"),
            Draw::List(_) => None,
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
    /// Any spot theta solves: its draw (int-v4 or a list) says which, its tags agree.
    Solve,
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
    /// The other solver settings it asks for, and the label version its solver must be listed under (`labels`; 0: imports).
    pub engine: Option<Engine>,
    pub label_version: u32,
    /// The accuracy a record must reach (exploitability, % of the pot).
    pub accuracy_target_pct: f64,
    /// A solve still above the target at the settings' cap goes on to this many iterations (0: it stops there).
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
        Some("solve") => Kind::Solve,
        Some("import") => Kind::Import,
        k => return Err(format!("mix {}: kind {k:?} unknown to this build", e.id)),
    };
    let tags: Tags = serde_json::from_value(field("tags")?.clone()).map_err(|x| format!("mix {}: tags: {x}", e.id))?;
    tags.check(e.id)?;
    if kind == Kind::Legacy {
        return Ok(Mix { entry: e, kind, tags, draw: None, solve: None, engine: None, label_version: 0, accuracy_target_pct: f64::INFINITY, retry_max_iterations: 0, source: None });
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
        return Ok(Mix { entry: e, kind, tags, draw: None, solve: None, engine: None, label_version: 0, accuracy_target_pct, retry_max_iterations: 0, source: Some(source) });
    }
    let draw = Draw::parse(field("draw")?).map_err(|x| format!("mix {}: draw: {x}", e.id))?;
    if kind != Kind::Solve {
        let want = if kind == Kind::HuIcm { "icm" } else { "chip" };
        if tags.pot_players != 2 || tags.payoff != want || tags.start != "flop" || !matches!(draw, Draw::V1(_) | Draw::V2(_) | Draw::V3(_)) {
            return Err(format!("mix {}: a {:?} mix is tagged {}p {} from the {} (want 2p {want} from the flop, drawn by int-v1 to int-v3)", e.id, kind, tags.pot_players, tags.payoff, tags.start));
        }
    }
    if let (Some(t), Some(pl)) = (draw_players(field("draw")?), tags.players_left) {
        if t != pl {
            return Err(format!("mix {}: tags.players_left {pl:?} but the draw has {t:?}", e.id));
        }
    }
    if draw.pays_prizes().is_some_and(|x| x == (tags.payoff == "chip")) {
        return Err(format!("mix {}: tagged {}, but its draw {} prizes", e.id, tags.payoff, if tags.payoff == "chip" { "pays" } else { "has no" }));
    }
    match &draw {
        Draw::V4(d) => d.agrees(&tags).map_err(|x| format!("mix {}: {x}", e.id))?,
        Draw::List(d) => {
            if tags.source != "live" || tags.visibility != d.visibility {
                return Err(format!("mix {}: a list of real situations is tagged live and {}", e.id, d.visibility));
            }
        }
        _ => {}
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
    let engine: Engine = serde_json::from_value(field("engine")?.clone()).map_err(|x| format!("mix {}: engine: {x}", e.id))?;
    if engine.check_every == 0 || !["16-bit", "f32"].contains(&engine.storage.as_str()) || tags.pot_players > 2 && engine.storage != "f32" || (engine.storage == "f32") != (engine.rounding == "none") {
        return Err(format!("mix {}: engine: checks at least every iteration; 16-bit storage with its rounding named or f32 with rounding none, three players and more in f32", e.id));
    }
    let label_version = field("label_version")?.as_u64().and_then(|v| u32::try_from(v).ok()).filter(|v| Labels::builtin().has(*v)).ok_or(format!("mix {}: label_version must be one of label_versions.json", e.id))?;
    if field("record_schema")?.as_u64() != Some(super::record::SCHEMA as u64) {
        return Err(format!("mix {}: record_schema must be {}", e.id, super::record::SCHEMA));
    }
    if tags.accuracy_target_pct != accuracy_target_pct || tags.label_schema != super::record::SCHEMA {
        return Err(format!("mix {}: tags.accuracy_target_pct / label_schema disagree with the recipe", e.id));
    }
    if let Some(spr) = draw.spr_centi().map(|s| s.map(|c| c as f64 / 100.0)).filter(|s| *s != tags.spr) {
        return Err(format!("mix {}: tags.spr {:?} but the draw is {spr:?}", e.id, tags.spr));
    }
    Ok(Mix { entry: e, kind, tags, draw: Some(draw), solve: Some(solve), engine: Some(engine), label_version, accuracy_target_pct, retry_max_iterations, source: None })
}

fn draw_players(draw: &Value) -> Option<[u32; 2]> {
    let p = draw.get("tournament")?.get("players")?.as_array()?;
    Some([p.first()?.as_u64()? as u32, p.get(1)?.as_u64()? as u32])
}

/// The mixes of this program: those built in ([`MIXES_JSON`]) and, where THETA_DATAGEN_MIXES names a file of the same form,
/// that file's too (trials, private lists; ids of their own). A new kind of spot is a recipe there and no new program.
pub fn builtin() -> &'static [Mix] {
    static M: std::sync::OnceLock<Vec<Mix>> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let mut all = parse(MIXES_JSON).unwrap_or_else(|e| panic!("built-in {e}"));
        if let Some(path) = std::env::var_os("THETA_DATAGEN_MIXES").filter(|p| !p.is_empty()) {
            let more = std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| parse(&t)).unwrap_or_else(|e| panic!("THETA_DATAGEN_MIXES {}: {e}", std::path::Path::new(&path).display()));
            if let Some(m) = more.iter().find(|m| all.iter().any(|a| a.id() == m.id())) {
                panic!("THETA_DATAGEN_MIXES: mix {} is a built-in one's id", m.id());
            }
            all.extend(more);
        }
        all
    })
}

pub fn find(mixes: &[Mix], id: u32) -> Option<&Mix> {
    mixes.iter().find(|m| m.entry.id == id)
}
