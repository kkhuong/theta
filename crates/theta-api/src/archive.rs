//! The `bubble_factors` and `json_export` operations: HRC's bubble factors
//! (`ShowBubbleFactorsCommand`) and its "Export to JSON" (`JsonExportDialog`;
//! `theta_library::archive`) of a saved Monte Carlo hand, of a viewer save, and
//! as `json_export` of `nash` of a hand of the enumerated engine.

use theta_runtime::quality::Quality;
use theta_hrc::HrcSave;
use crate::Output;
use theta_preflop::betting::HandSetup;
use theta_preflop::cards::{Board, CardSet};
use theta_preflop::mc::{Rng, Sampling};
use theta_library::archive::{self, ExportTree, Hand, Scope};
use serde::Deserialize;
use serde_json::{json, Value};
use theta_runtime::warnings::Warning;
use std::io::Write;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BubbleArgs {
    /// A saved hand to take stacks and equity model from, instead of the other arguments.
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    stacks: Vec<f64>,
    #[serde(default)]
    big_blind: f64,
    #[serde(default)]
    small_blind: f64,
    #[serde(default)]
    ante: Option<f64>,
    #[serde(default)]
    ante_type: Option<theta_study::equity::AnteKind>,
    #[serde(default)]
    skip_sb: bool,
    #[serde(default)]
    moving_button: bool,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    equity: Option<crate::nash::EquityArgs>,
}

pub fn bubble_schema() -> Value {
    let nash = crate::nash::schema();
    let of = |name: &str| nash["properties"][name].clone();
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "path": {"type": "string", "description": "A saved hand (.hrcz or .hrcv) to take the stacks and the equity model from; \
                                                       or give stacks and equity."},
            "stacks": of("stacks"),
            "big_blind": {"type": "number", "description": "Accepted as nash takes it; only FGS and continuation go by the blinds."},
            "small_blind": {"type": "number"},
            "ante": {"type": "number", "minimum": 0, "description": "FGS and continuation play the next hands with it and the blinds: there it has to be given, 0 for none."},
            "ante_type": of("ante_type"),
            "skip_sb": of("skip_sb"),
            "moving_button": of("moving_button"),
            "equity": of("equity"),
        }
    })
}

fn number(x: f64) -> Value {
    if x.is_finite() {
        json!(x)
    } else if x.is_nan() {
        json!("NaN")
    } else {
        json!(if x > 0.0 { "Infinity" } else { "-Infinity" })
    }
}

/// The table as text: a row per player, a column per opponent.
fn bubble_text(names: &[String], factors: &[Vec<f64>]) -> String {
    let mut text = String::from("bubble_factor = (equity_base - equity_lose) / (equity_win - equity_base)\n\n      ");
    for name in names {
        text += &format!("{name:>8}");
    }
    for (i, row) in factors.iter().enumerate() {
        text += &format!("\n{:<6}", names[i]);
        for (j, &x) in row.iter().enumerate() {
            text += &if i == j { format!("{:>8}", "-") } else { format!("{x:>8.3}") };
        }
    }
    text
}

pub fn bubble_factors(a: BubbleArgs) -> Result<Output, String> {
    let Factors { names, factors, warnings } = factors_of(a)?;
    let rows: Vec<Value> = factors.iter().map(|row| Value::Array(row.iter().map(|&x| number(x)).collect())).collect();
    let text = bubble_text(&names, &factors);
    let mut out = json!({"seats": names, "bubble_factors": rows});
    if !warnings.is_empty() {
        out["warnings"] = json!(warnings);
    }
    Ok(Output { json: out, text })
}

/// Every pair's bubble factor, `factors[of][against]`.
pub struct Factors {
    pub names: Vec<String>,
    pub factors: Vec<Vec<f64>>,
    warnings: Vec<Warning>,
}

pub fn factors_of(a: BubbleArgs) -> Result<Factors, String> {
    use theta_study::equity::{amount, check_table, grain_of, rounding_warnings, table_amounts};
    let mut warnings = Vec::new();
    let (setup, model) = match &a.path {
        Some(path) => {
            if !a.stacks.is_empty() || a.equity.is_some() {
                return Err("give either path or stacks and equity".into());
            }
            theta_hrc::settings::hand_of(&theta_hrc::files::settings_of_file(path)?)?
        }
        None => {
            if a.stacks.is_empty() {
                return Err("missing field `stacks`: give stacks and equity, or the path of a saved hand".into());
            }
            if !(2..=10).contains(&a.stacks.len()) {
                return Err("stacks: two to ten positive numbers (or give path)".into());
            }
            let equity = a.equity.ok_or("missing field `equity`: bubble factors need ICM, MTT ICM or FGS")?;
            theta_study::spots::blinds::ante_is_said(a.ante, a.ante_type, equity.raised_ante(), equity.plays_next_hands())?;
            let ante = a.ante.unwrap_or(0.0);
            let mut amounts = table_amounts(&a.stacks, a.big_blind, a.small_blind, ante, 0.0);
            amounts.extend(equity.amounts());
            let grain = grain_of(&amounts, Some(a.big_blind), theta_preflop::compat::mode());
            // The blinds are optional here: only the stacks count.
            check_table(&a.stacks, 1.0, 0.0, ante, 0.0, grain)?;
            amount("big_blind", a.big_blind, grain)?;
            amount("small_blind", a.small_blind, grain)?;
            warnings = rounding_warnings(&amounts, grain);
            let units = |chips: f64| grain.units(chips);
            let mut setup = HandSetup::new(a.stacks.iter().map(|&s| units(s)).collect(), units(a.big_blind), units(a.small_blind), units(ante))
                .with_compat(theta_preflop::compat::mode())
                .with_grain(grain);
            setup.ante_type = a.ante_type.unwrap_or_default().into();
            setup.skip_sb = a.skip_sb;
            setup.moving_button = a.moving_button;
            let players = setup.players();
            (setup, equity.into_model(players, grain)?)
        }
    };
    let factors = theta_preflop::bubble::bubble_factors(&setup, &model)?;
    let n = setup.players();
    let names: Vec<String> = theta_preflop::positions::hrc_names(n, setup.skip_sb).unwrap_or_else(|| (0..n).map(|p| format!("P{p}")).collect());
    Ok(Factors { names, factors, warnings })
}

/// The export's settings, HRC's dialog's.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct ExportOptions {
    #[serde(default)]
    output: Option<String>,
    #[serde(default = "d_scope")]
    scope: String,
    #[serde(default)]
    depth: usize,
    #[serde(default)]
    node: Option<String>,
    #[serde(default)]
    nodes: Vec<String>,
    #[serde(default = "d_threshold")]
    threshold: f64,
    #[serde(default)]
    pretty: bool,
    #[serde(default)]
    board: Option<String>,
    #[serde(default = "d_format")]
    format: String,
    #[serde(default = "d_display")]
    display: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportArgs {
    path: String,
    #[serde(default)]
    output: Option<String>,
    #[serde(default = "d_scope")]
    scope: String,
    #[serde(default)]
    depth: usize,
    #[serde(default)]
    node: Option<String>,
    #[serde(default)]
    nodes: Vec<String>,
    #[serde(default = "d_threshold")]
    threshold: f64,
    #[serde(default)]
    pretty: bool,
    #[serde(default)]
    board: Option<String>,
    #[serde(default = "d_format")]
    format: String,
    #[serde(default = "d_display")]
    display: String,
}

fn d_display() -> String {
    "table_equity".into()
}

fn d_scope() -> String {
    "all".into()
}
fn d_threshold() -> f64 {
    0.1
}
fn d_format() -> String {
    "json".into()
}

fn option_properties() -> Value {
    json!({
        "output": {"type": "string", "description": "Write the archive (a zip; with format text, the text) to this file \
                                                     instead of returning the contents."},
        "scope": {"type": "string", "enum": ["all", "depth", "through", "selected"], "default": "all",
                  "description": "HRC's export scope. all: every decision the filter lets through; depth: those at most \
                                  depth actions deep (folds before the flop do not count); through: as depth, and only \
                                  lines through the decision node; selected: exactly the decisions nodes, unfiltered."},
        "depth": {"type": "integer", "minimum": 0, "default": 0, "description": "For depth and through; 0 is no limit."},
        "node": {"type": "string", "description": "For through: a decision, by path (\"R250, C\") or position among the decisions."},
        "nodes": {"type": "array", "items": {"type": "string"}, "description": "For selected: decisions, by path or position."},
        "threshold": {"type": "number", "minimum": 0, "maximum": 100, "default": 0.1,
                      "description": "HRC's \"Node Filter Threshold %\": lines are cut at an action played with less than \
                                      this percentage of hands. 0 keeps everything."},
        "pretty": {"type": "boolean", "default": false, "description": "HRC's \"PrettyPrint JSON\"."},
        "board": {"type": "string", "description": "Board cards (\"As9c7h\", with turn, with river): for a whole hand, lets \
                                                    selected decisions after the flop be exported per combo; for a postflop \
                                                    calculation, extends its own board to later streets."},
        "display": {"type": "string", "enum": ["table_equity", "regular_prizes"], "default": "table_equity",
                    "description": "The unit of the EVs of a tournament hand: percent of the table's equity before the hand \
                                    or of the regular prizes (named in equity.json's equityUnit). HRC, and HRC mode \
                                    (THETA_COMPAT=hrc), always export table equity."},
        "format": {"type": "string", "enum": ["json", "text"], "default": "json",
                   "description": "json: the archive (settings.json, equity.json, nodes/N.json). text: HRC's plain-text \
                                   list of the ranges of every action before the flop."}
    })
}

pub fn export_schema() -> Value {
    let mut properties = option_properties();
    properties["path"] = json!({"type": "string", "description": "An .hrcz file (a hand solved with the Monte Carlo engine) or an \
                                .hrcv file (a viewer save: the decisions of its first street have strategies)."});
    json!({"type": "object", "additionalProperties": false, "required": ["path"], "properties": properties})
}

/// The schema of `json_export` of the `nash` operation.
pub fn options_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "properties": option_properties(),
        "description": "Enumerated engine: also export the solved hand as HRC's \"Export to JSON\" does (the json_export \
                        operation's settings, without path). A saved Monte Carlo hand is exported by the json_export operation."
    })
}

/// A hand as the export gets it.
struct Source<'a> {
    tree: &'a dyn ExportTree,
    /// The text of `settings.json`.
    settings: &'a str,
    pre_hand: &'a [f64],
    /// The board of a postflop calculation.
    own: Option<Vec<CardSet>>,
    /// The decision a text names.
    decision: &'a dyn Fn(&str) -> Result<usize, String>,
    /// The bucket of every combo on a street of a board, for a player.
    buckets: &'a mut dyn FnMut(&[CardSet], usize, usize) -> Result<Vec<i32>, String>,
    quality: Quality,
}

/// The buckets of a saved hand's own abstraction, read when first needed.
fn saved_buckets(settings: &Value) -> impl FnMut(&[CardSet], usize, usize) -> Result<Vec<i32>, String> + '_ {
    let mut source: Option<Option<theta_preflop::abstraction::AbstractionSet>> = None;
    move |boards: &[CardSet], street: usize, player: usize| {
        if source.is_none() {
            source = Some(crate::nash::bucket_source(settings)?);
        }
        match source.as_ref().and_then(Option::as_ref) {
            None => Ok(theta_preflop::hands::combos().class.iter().map(|&c| i32::from(c)).collect()),
            Some(set) => {
                let boards = boards.get(..=street).ok_or_else(|| format!("the board has no cards for street {street}"))?;
                set.combo_buckets(street, boards, player)?.ok_or_else(|| format!("the abstraction has no buckets on street {street}"))
            }
        }
    }
}

pub fn json_export(a: ExportArgs) -> Result<Output, String> {
    let options = ExportOptions {
        output: a.output,
        scope: a.scope,
        depth: a.depth,
        node: a.node,
        nodes: a.nodes,
        threshold: a.threshold,
        pretty: a.pretty,
        board: a.board,
        format: a.format,
        display: a.display,
    };
    // "live:<id>": the hand of a live session, read where it is.
    let held = crate::live::live_hand(&a.path)?;
    let live = held.as_ref().map(|h| h.read()).transpose()?;
    if live.is_none() && crate::nash::exact::is_one(&a.path) {
        let hand = crate::nash::exact::open(&a.path)?;
        let value = json_export_of_nash(&hand.solver, &theta_save::inputs::without_ours(&hand.settings), &options, crate::nash::quality::of_exact(&hand.solver)?)?;
        let text = value["text"].as_str().unwrap_or_default().to_string();
        return Ok(Output { json: value, text });
    }
    let save = match &live {
        Some(hand) => hand.header(),
        None => theta_save::Save::read_file(&a.path)?,
    };
    // The settings as the file spells them: Gson keeps the text of every number.
    let settings = if let Some(hand) = &live {
        hand.settings_text()
    } else {
        theta_hrc::files::settings_text_of_file(&a.path)?
    };
    let mut buckets = saved_buckets(&save.settings);
    if !save.is_complete() {
        // A viewer save: HRC's dialog runs on a hand opened in its viewer too.
        let tree = crate::viewed::ViewerTree::new(&save)?;
        let pre_hand = match save.before() {
            list if list.len() >= ExportTree::setup(&tree).players() => list,
            _ => return Err("the file has no equities before the hand".into()),
        };
        let own = tree.own_boards().map(<[CardSet]>::to_vec);
        let decision = |text: &str| tree.decision_named(text);
        let source = Source { tree: &tree, settings: &settings, pre_hand: &pre_hand, own, decision: &decision, buckets: &mut buckets, quality: crate::nash::quality::of_save(&save)? };
        return export_of(source, &options);
    }
    let solver = crate::live::Solved::of(live.as_ref(), || {
        let (abstraction, _) = crate::nash::abstraction_of(&save.settings)?;
        save.solver(abstraction, Sampling::default(), Rng::new([1, 2, 3, 4]))
    })?;
    let solver = &*solver;
    let own = solver.subtree().map(|s| s.boards.clone());
    let pre_hand = match save.before() {
        list if list.len() >= solver.setup.players() => list,
        _ => solver.start_equity()?,
    };
    let quality = match &live {
        Some(_) => crate::nash::quality::of_solver(solver)?,
        None => crate::nash::quality::of_save(&save)?,
    };
    let decision = |text: &str| crate::nash::decision_named(&solver, text);
    export_of(Source { tree: solver, settings: &settings, pre_hand: &pre_hand, own, decision: &decision, buckets: &mut buckets, quality }, &options)
}

/// `json_export` of the `nash` operation: a hand of the enumerated engine, as
/// HRC's dialog exports a `NashCalculation`. `settings` is what HRC keeps as
/// the hand's settings (`HandSetupWizard`: `handdata`, `eqmodel`,
/// `treeconfig` and `engine`).
pub(crate) fn json_export_of_nash(solver: &theta_preflop::nash::Solver, settings: &Value, a: &ExportOptions, quality: Quality) -> Result<Value, String> {
    let settings = serde_json::to_string(settings).map_err(|e| e.to_string())?;
    let pre_hand = solver.start_equity()?;
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    let normal = |path: &str| path.trim().trim_start_matches('[').trim_end_matches(']').replace(' ', "");
    let decision = |text: &str| -> Result<usize, String> {
        let text = text.trim();
        match text.parse::<usize>() {
            Ok(index) => decisions.get(index).copied().ok_or_else(|| format!("there are only {} decisions", decisions.len())),
            Err(_) if text.is_empty() => Ok(0),
            Err(_) => decisions
                .iter()
                .copied()
                .find(|&i| normal(&solver.nodes[i].path_string()) == normal(text))
                .ok_or_else(|| format!("no decision is reached by \"{text}\"")),
        }
    };
    let mut buckets =
        |_: &[CardSet], _: usize, _: usize| -> Result<Vec<i32>, String> { Err("a hand of the enumerated engine has no board".into()) };
    if a.board.is_some() {
        return Err("board: a hand of the enumerated engine has no decisions after the flop".into());
    }
    let source = Source { tree: solver, settings: &settings, pre_hand: &pre_hand, own: None, decision: &decision, buckets: &mut buckets, quality };
    Ok(export_of(source, a)?.json)
}

/// An answer with how good it is.
fn with(quality: &Quality, mut json: Value, mut text: String) -> Output {
    quality.put(&mut json, &mut text);
    Output { json, text }
}

fn export_of(source: Source, a: &ExportOptions) -> Result<Output, String> {
    let Source { tree, settings, pre_hand, own, decision, buckets: buckets_on, quality } = source;
    let boards = match &a.board {
        Some(text) => {
            let board = Board::parse(text).filter(|b| b.streets.len() > 1).ok_or("board: three to five cards, like As9c7h")?.streets;
            // HRC refuses a board that does not continue the calculation's own.
            if own.as_ref().is_some_and(|own| own.len() > board.len() || own.iter().zip(&board).any(|(a, b)| a != b)) {
                return Err("board: it must start with the board of the calculation".into());
            }
            board
        }
        None => own.clone().unwrap_or_default(),
    };
    let scope = match a.scope.as_str() {
        "all" => Scope::All,
        "depth" => Scope::Depth(a.depth),
        "through" => Scope::Through { node: decision(a.node.as_deref().ok_or("node: scope through needs a decision")?)?, depth: a.depth },
        "selected" => Scope::Selected(a.nodes.iter().map(|n| decision(n)).collect::<Result<_, _>>()?),
        _ => return Err("scope must be all, depth, through or selected".into()),
    };
    if !(0.0..=100.0).contains(&a.threshold) {
        return Err("threshold: a percentage between 0 and 100".into());
    }
    let threshold = a.threshold / 100.0;
    let regular_prizes = match a.display.as_str() {
        "table_equity" => false,
        "regular_prizes" => true,
        _ => return Err("display must be table_equity or regular_prizes".into()),
    };
    let hand = Hand { tree, settings, pre_hand, boards: &boards, subtree: own.is_some(), regular_prizes };
    if a.format == "text" {
        let text = format!("{}\n{}", quality.text, archive::text(&hand, &scope, threshold)?);
        return Ok(match &a.output {
            Some(file) => {
                std::fs::write(file, &text).map_err(|e| format!("{file}: {e}"))?;
                with(&quality, json!({"file": file}), format!("wrote {file}"))
            }
            None => Output { json: json!({"text": text, "quality": quality}), text },
        });
    }
    if a.format != "json" {
        return Err("format must be json or text".into());
    }
    let nodes = archive::nodes(&hand, &scope, threshold)?;
    let mut buckets = |street: usize, player: usize| buckets_on(&boards, street, player);
    let mut files = archive::files(&hand, &nodes, a.pretty, &mut buckets)?;
    files.push(("quality.json".into(), serde_json::to_string(&quality).map_err(|e| e.to_string())?));
    let listed: Vec<Value> = nodes
        .iter()
        .enumerate()
        .map(|(i, &n)| json!({"file": format!("nodes/{i}.json"), "node": theta_preflop::betting::format_path(tree.path(n))}))
        .collect();
    let text = format!("{} decisions exported", nodes.len());
    match &a.output {
        Some(file) => {
            let out = std::fs::File::create(file).map_err(|e| format!("{file}: {e}"))?;
            let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(out));
            // "Made by Unix" on every OS: the same bytes wherever written (theta-hrc's writer says why).
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .system(zip::System::Unix);
            for (name, text) in &files {
                zip.start_file(name.as_str(), options).map_err(|e| format!("{file}: {e}"))?;
                zip.write_all(text.as_bytes()).map_err(|e| format!("{file}: {e}"))?;
            }
            zip.finish().map_err(|e| format!("{file}: {e}"))?;
            Ok(with(&quality, json!({"file": file, "nodes": listed}), format!("{text} to {file}")))
        }
        None => {
            let contents: serde_json::Map<String, Value> = files.into_iter().map(|(name, text)| (name, json!(text))).collect();
            Ok(with(&quality, json!({"nodes": listed, "files": contents}), text))
        }
    }
}
