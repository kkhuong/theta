//! theta's native save of a solved postflop game (`.theta`, kind "postflop", any number of players): the settings the
//! caller describes the game with (JSON: tree config, board, ranges, payoff/ICM, rake,
//! bunching, isomorphism; whatever rebuilds the same `Game`), then every decision's numbers,
//! zstd-compressed in chunks with an index, so a large tree opens by reading only the decisions
//! looked at. The same container as theta-save's preflop `.theta` (theta_save::native), with
//! kind 1. Here: what every such file has in common, and the game of two players; the game of the solver for any number of them is
//! written and read in `multiway/save.rs`.
//!
//! ```text
//! header (64 bytes, kind 1), the summary, the user's notes: `theta_runtime::stored::header`
//! chunks: zstd frames (byte planes of 32-bit words) behind the summary
//! directory (zstd): meta length u32 | meta JSON | per chunk: offset u64, stored u32, raw u32
//!                   | per decision: chunk u32, offset u32, length u32, path length u16, path (UTF-8)
//! ```
//!
//! Decisions are numbered in depth-first order of the built tree (chance children in the order
//! the tree has them); a decision's record is `decision_numbers.rs`'s. An isomorphic tree (`BuildOptions::isomorphic`) stores only the cards it
//! built; the mirrored ones are not in the file and come back by the same suit swaps on load,
//! so a file saved from an isomorphic game installs only into an isomorphic game of the same
//! settings (the meta says which, and the shape of every decision is checked).

use theta_runtime::error::{Context, Error};
use theta_runtime::stored::FileError;
use crate::other_game::{same_tree, OtherGame};
use theta_runtime::err;
use crate::decision_numbers::{hands_of_two as hands_of, Decision, Free, Numbers};
use crate::file_words::{self, Answer, Bonus, Caller, Layout, Method, Trusted, Words};
use crate::kernel::Aux;
use crate::method::{KeptIn, SolvedBy};
use crate::solver::Game;
use crate::tree::Node;
use serde::Deserialize;
use std::io::{Read, Seek, Write};
use theta_runtime::sha256::Sha256;
use theta_runtime::stored;
use theta_runtime::stored::numbers::{self, ChunkPlace, OneChunk, RecordPlace, Tables};

pub use theta_runtime::stored::Precision;

pub(crate) const WRITER: &str = concat!("theta-postflop ", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub precision: Precision,
    pub level: i32,
    pub chunk_bytes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { precision: Precision::F32, level: 3, chunk_bytes: 1 << 20 }
    }
}

/// Every shared river card's subtree (the compact storage's `crate::rivers`) built as its own nodes, in tree order:
/// `decisions` reads a shared deal's decisions from these (a save of a game with shared rivers holds them while it
/// writes: the river's node metadata once more).
fn instances(game: &Game) -> Vec<Node> {
    fn walk(n: &Node, out: &mut Vec<Node>) {
        match n {
            Node::Action(a) => a.children.iter().for_each(|c| walk(c, out)),
            Node::Chance(c) => match c.instances() {
                Some(v) => out.extend(v),
                None => c.children().iter().for_each(|c| walk(c, out)),
            },
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(&game.root, &mut out);
    out
}

/// An amount of chips in whole millionths, as a fingerprint takes it.
fn millionths(chips: f64) -> [u8; 8] {
    theta_runtime::amount::Amount::near(chips).units().to_le_bytes()
}

/// A rake as a fingerprint takes it: the fraction, the cap (none: the largest number there is; a cap of 1e9 chips or more is none), 1 where pots won by a
/// fold are raked too. Nothing but zeros without a rake.
fn rake_in_a_fingerprint(fraction: f64, cap: f64, folds: bool) -> [u8; 17] {
    let mut out = [0; 17];
    if fraction != 0.0 {
        out[..8].copy_from_slice(&fraction.to_le_bytes());
        out[8..16].copy_from_slice(&if cap >= 1e9 { i64::MAX.to_le_bytes() } else { millionths(cap) });
        out[16] = u8::from(folds);
    }
    out
}

/// What of a game as it was built is in its fingerprint, beside its decisions.
pub(crate) struct GameAsBuilt<'a> {
    pub board: &'a [crate::cards::Card],
    /// Each player's hands by name, with their weights.
    pub hands: Vec<Vec<(String, f32)>>,
    pub rake: RakeInWords,
    pub pot: f64,
    pub stacks: Vec<f64>,
}

/// A rake in chips; no cap: infinity.
#[derive(Clone, Copy)]
pub(crate) struct RakeInWords {
    pub fraction: f64,
    pub cap: f64,
    /// Pots won by a fold are raked too.
    pub folds: bool,
}

/// A decision as a fingerprint has it.
pub(crate) struct DecisionAsBuilt<'a> {
    pub line: &'a str,
    pub player: usize,
    pub pot: f64,
    pub actions: Vec<String>,
}

/// The game as it was built, in one number that is the same on every machine, in every version and by every solver of ours (docs/reference/saves.md): SHA-256
/// over, in this order, the poker game (`theta_runtime::poker`), the board (its cards by name), each player's hands (two cards by name, the weight's four
/// bytes), the rake ([`rake_in_a_fingerprint`]), the pot, each player's stack, and per decision in file order its line, the player, the pot and the actions'
/// names. Numbers are little-endian, texts end with a 0. Amounts of chips are whole millionths (i64): how a program adds up a third of a blind changes no
/// game. What the ends pay is not in it: tournament values come from functions whose last bit differs between machines; what they are computed from is
/// ([`with_the_list`]).
pub(crate) fn fingerprint<'a>(game: &GameAsBuilt, decisions: impl Iterator<Item = DecisionAsBuilt<'a>>) -> String {
    let mut hash = Sha256::new();
    hash.update(theta_runtime::poker::in_a_fingerprint());
    game.board.iter().for_each(|&card| hash.update(crate::cards::card_str(card)));
    hash.update([0]);
    for hands in &game.hands {
        for (name, weight) in hands {
            hash.update(name);
            hash.update(weight.to_le_bytes());
        }
        hash.update([0]);
    }
    hash.update(rake_in_a_fingerprint(game.rake.fraction, game.rake.cap, game.rake.folds));
    // (A pot nobody can bet at has no decision to say it, and a short stack's all-in call is just `c`.)
    std::iter::once(&game.pot).chain(&game.stacks).for_each(|&chips| hash.update(millionths(chips)));
    for decision in decisions {
        hash.update(decision.line);
        hash.update([0, decision.player as u8]);
        hash.update(millionths(decision.pot));
        decision.actions.iter().for_each(|name| {
            hash.update(name);
            hash.update([0]);
        });
    }
    hash.finish_hex()
}

/// [`fingerprint`] of a game of two.
fn fingerprint_of_two(game: &Game, shared_rivers: &[Node]) -> String {
    let hands = |player: usize| hand_names(game, player).zip(&game.t.weights[player]).map(|(name, weight)| (name, *weight)).collect();
    let of = GameAsBuilt {
        board: &game.cfg.board,
        hands: vec![hands(0), hands(1)],
        rake: RakeInWords { fraction: game.rake_fraction, cap: game.rake_cap, folds: game.rake_folds },
        pot: game.cfg.pot,
        stacks: vec![game.cfg.eff_stack; 2],
    };
    let mut asked = vec![];
    visit(game, shared_rivers, &mut |line, decision, before| {
        let actions = decision.actions.iter().map(|action| crate::line::name_of(action, before)).collect();
        // (The pot with what both put in since the start, which this tree counts apart.)
        asked.push((line.to_string(), decision.player, decision.pot + decision.invested[0] + decision.invested[1], actions));
    });
    fingerprint(&of, asked.iter().map(|(line, player, pot, actions): &(String, usize, f64, Vec<String>)| DecisionAsBuilt { line, player: *player, pot: *pot, actions: actions.clone() }))
}

/// A player's hands by name, as the rows have them.
fn hand_names(game: &Game, player: usize) -> impl Iterator<Item = String> + '_ {
    game.t.hands[player].iter().map(|&(a, b)| format!("{}{}", crate::cards::card_str(a), crate::cards::card_str(b)))
}

/// The fingerprint a file of `game` has whose list is `list` (`settings.inputs`).
pub fn fingerprint_of(game: &Game, list: &serde_json::Value) -> String {
    let shared_rivers = instances(game);
    with_the_list(&fingerprint_of_two(game, &shared_rivers), list)
}

/// A file's fingerprint: of the game as it was built (`own`) and of what its list says beside (`theta_runtime::answers`: what the ends pay, who folded).
pub(crate) fn with_the_list(own: &str, list: &serde_json::Value) -> String {
    let mut h = Sha256::new();
    h.update(own);
    h.update(theta_runtime::answers::of_a_list(list));
    h.finish_hex()
}

/// The line below `line` after `name`.
fn below(line: &str, name: &str) -> String {
    if line.is_empty() { name.into() } else { format!("{line}-{name}") }
}

/// Calls `see` on the decisions of a game in file order, each with its line as files write it (`x-b30-c-/Kd`), from the actions themselves (the engine's own
/// names, `tree::child_id`, count a bet over all streets), and each player's chips from the streets before. A shared river deal's from `shared_rivers` (`instances`).
fn visit<'a>(game: &'a Game, shared_rivers: &'a [Node], see: &mut dyn FnMut(&str, &'a crate::tree::ActionNode, f64)) {
    // `before`: None at a street's first decision, which says it.
    fn walk<'a>(node: &'a Node, path: &str, before: Option<f64>, shared_rivers: &'a [Node], next: &mut usize, see: &mut dyn FnMut(&str, &'a crate::tree::ActionNode, f64)) {
        match node {
            Node::Action(decision) => {
                let before = before.unwrap_or(decision.invested[0]);
                see(path, decision, before);
                for (action, child) in decision.actions.iter().zip(&decision.children) {
                    walk(child, &below(path, &crate::line::name_of(action, before)), Some(before), shared_rivers, next, see);
                }
            }
            Node::Chance(deal) if deal.is_shared() => {
                for &card in deal.cards.iter() {
                    let child = &shared_rivers[*next];
                    *next += 1;
                    walk(child, &below(path, &format!("/{}", crate::cards::card_str(card))), None, shared_rivers, next, see);
                }
            }
            Node::Chance(deal) => {
                for (&card, child) in deal.cards.iter().zip(deal.children().iter()) {
                    walk(child, &below(path, &format!("/{}", crate::cards::card_str(card))), None, shared_rivers, next, see);
                }
            }
            _ => {}
        }
    }
    let mut next = 0;
    walk(&game.root, "", None, shared_rivers, &mut next, see);
    debug_assert_eq!(next, shared_rivers.len());
}

/// The decisions of [`visit`] with their lines.
fn decisions<'a>(game: &'a Game, shared_rivers: &'a [Node]) -> Vec<(String, &'a crate::tree::ActionNode)> {
    let mut out = Vec::new();
    visit(game, shared_rivers, &mut |line, decision, _| out.push((line.to_string(), decision)));
    out
}

/// Calls `f` on every decision in file order.
fn for_each_decision(game: &mut Game, f: &mut impl FnMut(&mut crate::tree::ActionNode)) {
    fn walk(node: &mut Node, f: &mut impl FnMut(&mut crate::tree::ActionNode)) {
        match node {
            Node::Action(a) => {
                f(a);
                for child in a.children.iter_mut() {
                    walk(child, f);
                }
            }
            // Shared river subtrees (compact storage): each card's as an instance, its rows copied back.
            Node::Chance(c) => {
                for (_, child) in c.children_iter_mut() {
                    child.with(|child| walk(child, f));
                }
            }
            _ => {}
        }
    }
    walk(&mut game.root, f);
}

/// What the predictive variants keep at every decision, in the order of `decisions`; empty without any.
fn predictions(game: &Game) -> Vec<Option<&Aux>> {
    fn walk<'a>(node: &'a Node, aux: Option<&'a Aux>, out: &mut Vec<Option<&'a Aux>>) {
        let kid = |i: usize| aux.and_then(|x| x.kids.get(i));
        match node {
            Node::Action(a) => {
                out.push(aux.filter(|x| !x.pred.is_empty()));
                a.children.iter().enumerate().for_each(|(i, c)| walk(c, kid(i), out));
            }
            // Shared river subtrees: the shape stands for every card's.
            Node::Chance(c) => match c.shape() {
                Some(shape) => (0..c.cards.len()).for_each(|i| walk(shape, kid(i), out)),
                None => c.children().iter().enumerate().for_each(|(i, c)| walk(c, kid(i), out)),
            },
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Some(aux) = game.predictions() {
        walk(&game.root, Some(aux), &mut out);
    }
    out
}

/// `Aux` for the whole tree from what the file holds per decision (in file order).
fn aux_tree(node: &Node, held: &mut impl Iterator<Item = (Vec<f32>, Vec<f32>)>) -> Aux {
    match node {
        Node::Action(a) => {
            let (pred, acc) = held.next().unwrap_or_default();
            Aux { pred, acc, kids: a.children.iter().map(|c| aux_tree(c, held)).collect() }
        }
        Node::Chance(c) => Aux {
            kids: match c.shape() {
                Some(shape) => (0..c.cards.len()).map(|_| aux_tree(shape, held)).collect(),
                None => c.children().iter().map(|c| aux_tree(c, held)).collect(),
            },
            ..Default::default()
        },
        _ => Aux::default(),
    }
}

/// How numbers solved in `storage` lie in a file, in words.
pub(crate) fn written_as(precision: Precision, storage: KeptIn) -> &'static str {
    match (precision, storage) {
        (Precision::Strategy16, _) => "average strategies in 16 bits",
        (_, KeptIn::Sixteen) => "16-bit regrets and sums with their scales",
        (_, KeptIn::Compact | KeptIn::CompactAvg) => "the f32 numbers the storage's codes stand for",
        (_, KeptIn::F32 | KeptIn::LowMemory) => "f32 regrets and sums",
    }
}

/// Writes `game` with `settings` (JSON text the caller rebuilds the game from).
pub fn save<W: Write + Seek>(game: &Game, settings: &str, mut writer: W, options: Options) -> Result<(), Error> {
    let settings: serde_json::Value = serde_json::from_str(settings).context("settings")?;
    let shared_rivers = instances(game);
    let list = decisions(game, &shared_rivers);
    // (Bets lie a ten-thousandth of a chip apart at least and a name has six decimals; an all-in can come nearer to a bet than that.)
    let twice = |decision: &crate::tree::ActionNode| {
        let names: Vec<String> = decision.actions.iter().map(|action| crate::line::name_of(action, 0.0)).collect();
        (1..names.len()).any(|index| names[..index].contains(&names[index]))
    };
    if let Some((line, _)) = list.iter().find(|(_, decision)| twice(decision)) {
        return Err(err!("two bets have one name after the line '{line}': they differ by less than a millionth of a chip. Take one of the sizes out, or round the stacks"));
    }
    let kept = predictions(game);
    let free = game.trust_rows();
    let groups = numbers::groups(list.iter().map(|(_, decision)| 8 * decision.regrets.len().max(decision.packed.as_ref().map_or(0, |rows| rows.entries()))), options.chunk_bytes);
    let caller = Caller::of(&settings)?;
    // How the game was built ([`Built`], read by whoever opens the file). A new storage or tree shape gets its word here, a row in the
    // round-trip test (theta-study `spots/round_trip_tests.rs`) and a file in its fixtures (docs/reference/saves.md).
    // Everything by its name, also what is the default today: a file leaves nothing to the defaults of the day it is opened.
    let storage = game.storage();
    let averages = game.iteration > 0 && storage.has_sums() && caller.pio().is_none() && game.kernel_options().variant.averaging().is_some();
    let mut words = Words {
        format: file_words::Format::Save, kind: file_words::Kind::Postflop, players: 2, precision: options.precision, decisions: list.len(), chunks: groups.len(), planes: true,
        isomorphic: game.is_isomorphic(), compressed: game.is_compressed(), iteration: game.iteration, checks: game.checks.clone(), writer: WRITER.into(),
        storage, written_as: written_as(options.precision, storage).into(), dead_rivers: game.has_dead_rivers(),
        averaging: averages.then(|| game.averaging()), averages_restart: game.averages_restart(),
        trusted_read: game.trust().map_or(Trusted::No(file_words::Nobody::None), |(hero, trust)| Trusted::By { hero, trust }),
        incentives: list.iter().filter_map(|(line, decision)| Some(Bonus { line: line.clone(), per_action: decision.incentives()?.to_vec() })).collect(),
        method: method(game, &caller), suit_twins: file_words::Twins::Equal, layout: layout_of_two(game, options.precision),
        fingerprint: with_the_list(&fingerprint_of_two(game, &shared_rivers), &caller.inputs),
    };
    if let Some((_, solve)) = game.strategies_of.as_ref().filter(|(at, _)| *at == game.iteration) {
        // Read from a small file and not solved since: the names are those of the solve the strategies came from.
        if options.precision == Precision::F32 {
            words.written_as = "strategies alone, as f32 sums: no regrets of a solve".into();
        }
        (words.storage, words.averaging, words.method) = (solve.storage, solve.averaging, solve.method.clone());
    }
    let mut meta = serde_json::json!(words);
    // (A report has the words of the method in `game`.)
    meta["game"] = in_words(&game_of_two(game), &caller);
    meta["settings"] = Caller::taken_out(settings);
    game.notes.write(&mut meta, options.precision == Precision::Strategy16);
    let summary = serde_json::to_vec(&stored::summary(&meta, &caller.summary.unwrap_or_default()))?;
    let mut tables = Tables::new(stored::header::begin(&mut writer, &summary)?);
    let row = |index: usize, out: &mut Vec<u8>| Decision::of_two(list[index].1, kept.get(index).copied().flatten(), free.get(index).copied().flatten(), options.precision).write(out);
    tables.write(&mut writer, &groups, options.level, row, |index| Some(&list[index].0))?;
    let directory = tables.directory(&meta, &[])?;
    stored::header::end(&mut writer, stored::header::POSTFLOP, &summary, tables.offset, &directory, &game.notes.remarks)
}

/// How the records lie in the file, in the file's own words: another program can read it by them (the bytes are in this module's comment).
/// `hands`: each player's, in the order of the rows; `sixteen`: the numbers are kept in 16 bits.
pub(crate) fn layout(hands: Vec<String>, sixteen: bool, precision: Precision) -> Layout {
    use serde_json::json;
    let numbers = if precision == Precision::Strategy16 {
        json!(["strategy: u16 fractions of 65535, two a word, the first in the low half"])
    } else if sixteen {
        json!(["regret_scale: f32", "sum_scale: f32", "regrets: i16, two a word, value = code x regret_scale / 32767", "sums: u16, two a word, value = code x sum_scale / 65535"])
    } else {
        json!(["regrets: f32", "sums: f32"])
    };
    Layout {
        chunks: json!("zstd frames behind the summary; each a run of records as byte planes: every first byte of the 32-bit little-endian words, then every second, third and fourth"),
        directory: json!("zstd frame at the header's offset: length of the meta (u32), the meta, per chunk offset (u64), stored and raw length (u32), per record chunk, offset, length (u32), path length (u16), path"),
        record: json!(["kind: 1 f32, 2 16-bit, 3 strategies", "player", "actions", "hands", "flags: 1 node locked, 2 strategy lock follows, 4 predictions follow, 8 steps follow, 16 a trusted read's free player follows, 32 hands that do not learn follow"]),
        numbers,
        after_the_numbers: json!(["2: lock strategy (f32) and a bit per hand", "4: predictions (f32)", "8: steps (f32, 2 x hands)", "16: his regrets and sums (f32; strategies alone: his strategy, u16)", "32: a bit per hand"]),
        order: json!("by action, then by hand; facing a bet: fold, call, raises from small to large; else check, then bets from small to large"),
        answer: json!("the average strategy: a hand's sums divided by their total"),
        paths: json!("a line of play, empty at the root: x check, c call, f fold, bN a bet or raise to N chips on this street (an all-in too), joined by -; /7h a card, which begins the next street"),
        players: json!("in the order they act after the flop, as in settings.inputs"),
        hands,
    }
}

fn layout_of_two(game: &Game, precision: Precision) -> Layout {
    let hands = [0, 1].map(|player| hand_names(game, player).collect::<Vec<_>>().join(" "));
    layout(hands.to_vec(), game.is_compressed(), precision)
}

/// A line of a file's settings as the engine's operations name it.
pub fn own_name(line: &str) -> Result<String, Error> {
    crate::line::from_file(line).map_err(|e| theta_runtime::fault::said::file_unreadable("This file").error(format!("a line of the file cannot be read: {e}")).caused_by(e))
}

impl Game {
    /// The engine's own name of a decision a file names by `line`: the names its operations look it up with (`tree::child_id`).
    fn name_of_line(&self, line: &str) -> Result<String, Error> {
        let mut node = &self.root;
        let mut name = String::from("r:0");
        let mut street = None;
        for t in line.split('-').filter(|t| !t.is_empty()) {
            let missing = || err!("no '{t}' in the line '{line}'");
            let (own, child) = match node {
                Node::Action(a) => {
                    let before = *street.get_or_insert(a.invested[0]);
                    let i = a.actions.iter().position(|x| crate::line::name_of(x, before) == t).ok_or_else(missing)?;
                    (crate::tree::child_id(a.invested, &a.children[i]), &a.children[i])
                }
                Node::Chance(c) => {
                    street = None;
                    let card = t.strip_prefix('/').ok_or_else(missing)?;
                    let i = c.cards.iter().position(|&x| crate::cards::card_str(x) == card).ok_or_else(missing)?;
                    (card.to_string(), c.shape().unwrap_or_else(|| &c.children()[i]))
                }
                _ => return Err(missing()),
            };
            name = format!("{name}:{own}");
            node = child;
        }
        Ok(name)
    }

    /// The decisions with incentives, by the engine's own names.
    pub fn incentives_set(&self) -> Vec<String> {
        let shared_rivers = instances(self);
        decisions(self, &shared_rivers).into_iter().filter(|(_, decision)| decision.incentives().is_some()).filter_map(|(line, _)| self.name_of_line(&line).ok()).collect()
    }
}

fn method(game: &Game, caller: &Caller) -> Method {
    let k = game.kernel_options();
    let answer = if k.last_iterate { Answer::LastIterate } else { Answer::Average };
    Method { algorithm: caller.pio().map_or(SolvedBy::Variant(k.variant), SolvedBy::Pio), pruning: k.prune.is_some(), answer, random_state: None }
}

/// The game in words with how it is solved, for a reader who does not know theta's defaults. Nothing opens a file by it: the settings do, and [`Built`].
/// `settings.payoffs` is the payoff model spelled out by the caller (this crate knows its values only).
pub fn named(game: &Game, settings: &serde_json::Value) -> Result<serde_json::Value, Error> {
    let caller = Caller::of(settings)?;
    let (mut game_in_words, method) = (in_words(&game_of_two(game), &caller), serde_json::json!(method(game, &caller)));
    if let (Some(g), serde_json::Value::Object(m)) = (game_in_words.as_object_mut(), method) {
        g.extend(m);
    }
    Ok(game_in_words)
}

fn menu_in_words(s: &crate::tree::StreetSizes) -> serde_json::Value {
    serde_json::json!({"bet_pct": s.bet, "raise_pct": s.raise, "reraise_pct": s.reraise, "donk_pct": s.donk, "allin": s.allin})
}

/// A player's bet sizes by street, for the game in words of a file (any number of players).
fn menus_in_words(player: &[crate::tree::StreetSizes; 3]) -> serde_json::Value {
    let [flop, turn, river] = player.each_ref().map(menu_in_words);
    serde_json::json!({"flop": flop, "turn": turn, "river": river})
}

/// A game's numbers for its words in a file, amounts in chips.
pub(crate) struct GameInWords<'a> {
    pub board: &'a [crate::cards::Card],
    pub pot: f64,
    /// Each player's, as the tree plays them.
    pub stacks: Vec<f64>,
    pub menus: &'a [[crate::tree::StreetSizes; 3]],
    pub runout_rules: Vec<serde_json::Value>,
    pub bets_and_raises_per_street: u32,
    pub chip_unit: f64,
    pub allin_threshold: f64,
    pub allin_commit: [f64; 3],
    pub caps: serde_json::Value,
    pub rake: RakeInWords,
    /// What its ends pay, where the caller says nothing of it.
    pub payoffs: &'static str,
    pub bunching: String,
}

fn game_of_two(game: &Game) -> GameInWords<'_> {
    use serde_json::json;
    let config = &game.cfg;
    let runout_rules = config.runout.rules.iter().map(|rule| {
        let dealt: Vec<_> = rule.cards.iter().map(|x| x.map(crate::cards::card_str)).collect();
        let street = ["flop", "turn", "river"][rule.street.min(2)];
        json!({"street": street, "cards": dealt, "line": rule.line, "spr": rule.spr, "players": rule.sizes.each_ref().map(|s| s.as_ref().map(menu_in_words))})
    });
    GameInWords {
        board: &config.board, pot: config.pot, stacks: vec![config.eff_stack; 2], menus: &config.sizes, runout_rules: runout_rules.collect(), bets_and_raises_per_street: config.cap, chip_unit: config.chip_unit,
        allin_threshold: config.allin_threshold, allin_commit: config.allin_commit,
        caps: json!({"max_bet": config.caps.max_bet, "max_bet_total": config.caps.max_bet_total, "max_raises": config.caps.max_raises, "bet_increment": config.caps.bet_increment, "min_bet": config.caps.min_bet}),
        rake: RakeInWords { fraction: game.rake_fraction, cap: game.rake_cap, folds: game.rake_folds },
        payoffs: if game.payoff.is_some() { "table" } else { "chip_ev" },
        bunching: game.bunching().map_or("none".into(), |b| format!("{:?}", b.method).to_lowercase()),
    }
}

/// The game in words, defaults too, for a reader who does not know theta's. Nothing opens a file by it.
pub(crate) fn in_words(game: &GameInWords, caller: &Caller) -> serde_json::Value {
    use serde_json::json;
    let mut largest = game.stacks.clone();
    largest.sort_by(|a, b| b.total_cmp(a));
    json!({
        "players": game.stacks.len(), "board": game.board.iter().map(|&card| crate::cards::card_str(card)).collect::<String>(), "pot": game.pot, "stacks": game.stacks,
        // What the second largest stack can win or lose.
        "effective_stack": largest.get(1),
        // The players' own stacks and the others' at the table, which tournament payoffs go by (the caller's).
        "table": caller.table.clone().unwrap_or("none".into()),
        "bets": game.menus.iter().map(menus_in_words).collect::<Vec<_>>(),
        "runout_rules": game.runout_rules, "bets_and_raises_per_street": game.bets_and_raises_per_street, "chip_unit": game.chip_unit, "allin_threshold": game.allin_threshold, "allin_commit": game.allin_commit,
        "caps": game.caps,
        "rake": {"fraction": game.rake.fraction, "cap": Some(game.rake.cap).filter(|cap| cap.is_finite()), "folds": game.rake.folds},
        "payoffs": caller.paid().cloned().unwrap_or_else(|| json!({"model": game.payoffs})),
        "bunching": game.bunching,
    })
}

/// How the game in a file was built: what an opener builds before it puts the numbers in, whatever today's settings, device or memory
/// would choose (docs/reference/saves.md, "The opening order").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Built {
    /// Suit-isomorphic cards left out, dead-card rivers merged (`Mirror`s of either kind make a tree "isomorphic").
    pub isomorphic: bool,
    pub dead_rivers: bool,
    /// [`Game::storage`]. None: a file for viewing (`Strategy16`), which goes into any.
    pub storage: Option<KeptIn>,
    /// Whether the rows are averages with the regrets they came from: the storages without sums cannot hold them.
    pub averages: bool,
    /// Strategies alone, for viewing, or nothing solved yet: any storage holds them.
    pub anywhere: bool,
}

impl Game {
    /// What this game keeps its numbers in.
    pub fn storage(&self) -> KeptIn {
        fn no_sums(n: &Node) -> bool {
            match n {
                // (A parked last iterate has its regrets in the sums' place.)
                Node::Action(a) => a.packed.is_none() && (a.strat_sum.is_empty() || a.regrets.is_empty()),
                Node::Chance(c) => c.built_children().iter().any(no_sums),
                _ => false,
            }
        }
        if self.is_compressed() {
            KeptIn::Sixteen
        } else if self.is_compact() {
            if self.has_compact_sums() { KeptIn::CompactAvg } else { KeptIn::Compact }
        } else if no_sums(&self.root) {
            KeptIn::LowMemory
        } else {
            KeptIn::F32
        }
    }
}

/// A postflop save's directory; [`Index::decision`] reads one decision's chunk.
pub struct Index {
    /// What the file says of its numbers.
    pub words: Words,
    /// Its notes say so, or its opener takes no more.
    only_strategies: bool,
    /// All it says, for the readers of the rest (`file_words`).
    pub meta: serde_json::Value,
    /// Decision paths in file order.
    pub paths: Vec<String>,
    chunks: Vec<ChunkPlace>,
    places: Vec<RecordPlace>,
    last_read: OneChunk,
    /// The user's own text and tags; or why they cannot be read.
    pub remarks: Result<stored::header::Remarks, Error>,
}

/// Of the solve the strategies of a file of strategies came from.
#[derive(Clone, Debug)]
pub(crate) struct SolvedAs {
    storage: KeptIn,
    averaging: Option<u8>,
    method: Method,
}

impl Index {
    /// The trusted read the game was solved with: the player who trusts it (0 OOP, 1 IP) and how much.
    pub fn trusted_read(&self) -> Option<(usize, f64)> {
        match self.words.trusted_read {
            Trusted::No(_) => None,
            Trusted::By { hero, trust } => Some((hero, trust)),
        }
    }

    /// Whether the file holds strategies and no regrets: written small, or such a file saved again in f32.
    pub fn strategies_only(&self) -> bool {
        self.only_strategies
    }

    /// The storage it was solved in.
    pub fn storage(&self) -> KeptIn {
        self.words.storage
    }

    /// The decisions with bonuses on their actions.
    pub fn bonuses(&self) -> Vec<&str> {
        self.words.incentives.iter().map(|b| b.line.as_str()).collect()
    }

    /// The averaging weight's exponent the file's averages were built with. None: it holds no averages, or averages of no power of t.
    pub fn averaging(&self) -> Option<u8> {
        self.words.averaging.filter(|_| self.words.iteration != 0)
    }

    /// How it was solved, and whether regrets far below 0 are left out.
    pub fn method(&self) -> (SolvedBy, bool) {
        (self.words.method.algorithm, self.words.method.pruning)
    }

    /// How the game was built, as the file says.
    pub fn built(&self) -> Result<Built, Error> {
        let viewing = self.strategies_only();
        let storage = self.words.storage;
        let anywhere = viewing || self.words.iteration == 0;
        let averages = !anywhere && storage.has_sums();
        Ok(Built { isomorphic: self.words.isomorphic, dead_rivers: self.dead_rivers(), storage: (!viewing).then_some(storage), averages, anywhere })
    }

    pub fn read<R: Read + Seek>(r: &mut R) -> Result<Index, Error> {
        use stored::header;
        let (header, _) = header::Header::read(r)?;
        header.expect(header::POSTFLOP)?;
        let remarks = header.remarks(r);
        let dir = stored::directory(r, &header)?;
        let (meta, mut c) = stored::words(&dir)?;
        theta_runtime::file_notes::whole(&meta)?;
        let words = Words::read(&meta)?;
        let chunks = numbers::read_chunk_table(&mut c, words.chunks)?;
        let (places, paths) = numbers::read_line_table(&mut c, words.decisions)?;
        stored::in_order(&chunks, &places, None)?;
        Ok(Index { only_strategies: theta_runtime::file_notes::Notes::read(&meta).strategy_only, words, meta, paths, chunks, places, last_read: OneChunk::default(), remarks })
    }

    pub fn read_file(path: &str) -> Result<Index, Error> {
        let mut file = std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(path, &e).error(format!("{path}: {e}")).caused_by(e))?;
        Index::read(&mut file).context(path)
    }

    /// Itself, where it has two players: the 2-way engine's.
    pub fn of_two(self) -> Result<Index, FileError> {
        self.of(Pot::TwoPlayers)
    }

    /// Itself, where the solver for any number of players made it.
    pub fn of_many(self) -> Result<Index, FileError> {
        self.of(Pot::ThreeAndMore)
    }

    fn of(self, want: Pot) -> Result<Index, FileError> {
        let is = Pot::of(&self);
        if (is == Pot::TwoPlayers) == (want == Pot::TwoPlayers) { Ok(self) } else { Err(is.instead_of(want)) }
    }

    /// Iterations done when the file was written.
    pub fn iteration(&self) -> u32 {
        self.words.iteration
    }

    pub fn isomorphic(&self) -> bool {
        self.words.isomorphic
    }

    /// Whether the file was saved from a game with dead-card rivers (`Game::has_dead_rivers`).
    pub fn dead_rivers(&self) -> bool {
        self.words.dead_rivers
    }

    /// The settings the game was saved with (the caller rebuilds the game from them).
    pub fn settings(&self) -> &serde_json::Value {
        &self.meta["settings"]
    }

    /// The decision at a line (as files write it), or `None` when the file has none there.
    pub fn find(&self, path: &str) -> Option<usize> {
        self.paths.iter().position(|p| p == path)
    }

    /// Decision `i` in file order, reading (and keeping) its chunk.
    pub fn decision<R: Read + Seek>(&mut self, reader: &mut R, index: usize) -> Result<Decision<'static>, Error> {
        let &place = self.places.get(index).ok_or_else(|| err!("the file has {} decisions", self.places.len()))?;
        Decision::read(self.last_read.record(reader, &self.chunks, place)?)
    }

    /// The decisions of the chunks from `from` on that are unpacked side by side ([`numbers::records_from`]).
    pub(crate) fn batch<R: Read + Seek>(&self, reader: &mut R, from: usize) -> Result<(usize, Vec<Decision<'static>>, usize), Error> {
        numbers::records_from(reader, &self.chunks, &self.places, from, Decision::read)
    }

    pub(crate) fn chunks(&self) -> usize {
        self.chunks.len()
    }
}

/// How many players a postflop file at `path` has, by its summary: which page and which operation it goes to. None: not a postflop file, or not whole.
pub fn players_of_file(path: impl AsRef<std::path::Path>) -> Option<usize> {
    #[derive(serde::Deserialize)]
    struct Said {
        #[allow(dead_code)]
        kind: file_words::Kind,
        players: usize,
    }
    let summary = stored::read_summary(&mut std::fs::File::open(path).ok()?).ok()?;
    Said::deserialize(summary).ok().map(|said| said.players)
}

/// Whose file it is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pot {
    TwoPlayers,
    /// Two players, solved by `postflop_solve_multiway`: what was typed is that operation's.
    TwoAsMore,
    ThreeAndMore,
}

impl Pot {
    fn of(file: &Index) -> Pot {
        match file.words.players {
            2 if Caller::of(file.settings()).is_ok_and(|caller| caller.lists_players()) => Pot::TwoAsMore,
            2 => Pot::TwoPlayers,
            _ => Pot::ThreeAndMore,
        }
    }

    fn named(self) -> (&'static str, &'static str) {
        match self {
            Pot::TwoPlayers => ("a postflop spot with two players", "Postflop"),
            Pot::TwoAsMore => ("a pot with two players solved as one with more", "3-way"),
            Pot::ThreeAndMore => ("a pot with three or more players", "3-way"),
        }
    }

    fn instead_of(self, want: Pot) -> FileError {
        let (is, page) = self.named();
        FileError::OtherKind { is, page: Some(page), want: want.named().0 }
    }
}

/// Puts a file's numbers into `game`, which the caller built from [`Index::settings`] (with the
/// same isomorphism; another storage's numbers are converted, `Decision::into_two`). Fails, changing
/// nothing, unless every decision has the file's shape (path, player, actions, hands), or where
/// the compact storage's 8-bit rows cannot hold a file of average strategies.
pub fn install<R: Read + Seek>(game: &mut Game, reader: &mut R) -> Result<Index, Error> {
    let index = Index::read(reader)?.of_two()?;
    install_from(game, reader, index, false)
}

/// [`install`] of the strategies alone, to study a full file where its regrets do not fit: into any storage, as a file of strategies.
pub fn install_strategies<R: Read + Seek>(game: &mut Game, reader: &mut R) -> Result<Index, Error> {
    let mut index = Index::read(reader)?.of_two()?;
    index.only_strategies = true;
    install_from(game, reader, index, true)
}

fn install_from<R: Read + Seek>(game: &mut Game, reader: &mut R, index: Index, strategies: bool) -> Result<Index, Error> {
    // The file's rows are read through this game's suit swaps from now on.
    game.verify_twins()?;
    // A parked low-memory game keeps its regrets in `strat_sum`: back where `Decision::into_two` looks for them.
    game.unpark_last_iterate();
    if index.words.isomorphic != game.is_isomorphic() {
        return Err(OtherGame::Isomorphism.into());
    }
    if index.dead_rivers() != game.has_dead_rivers() {
        return Err(OtherGame::DeadRivers { in_the_file: index.dead_rivers() }.into());
    }

    // Two passes over the file, a batch of chunks at a time: check every decision's shape (nothing is changed
    // unless all match), then install. Memory holds one batch of decisions, not the file.
    {
        // One list of the tree's decisions (paths and nodes) for both checks.
        let shared_rivers = instances(game);
        let nodes = decisions(game, &shared_rivers);
        // The rows are by place: another order of the hands would put them on other hands, and nothing below would see it.
        if index.words.layout.hands != layout_of_two(game, Precision::F32).hands {
            return Err(OtherGame::OrderOfHands.into());
        }
        same_tree(&index.paths, nodes.iter().map(|node| &node.0), " (postflop_load with resolve: true, from its settings)")?;
        let here = with_the_list(&fingerprint_of_two(game, &shared_rivers), &Caller::of(index.settings())?.inputs);
        if index.words.fingerprint != here {
            return Err(OtherGame::Fingerprint { file: index.words.fingerprint.clone(), today: here }.into());
        }
        let mut chunk = 0;
        while chunk < index.chunks.len() {
            let (first, batch, after) = index.batch(reader, chunk)?;
            chunk = after;
            for (in_batch, decision) in batch.iter().enumerate() {
                let (path, node) = nodes.get(first + in_batch).ok_or("the file has more decisions than the tree")?;
                if (node.player, node.actions.len(), hands_of(node)) != (decision.player, decision.actions, decision.hands) {
                    return Err(OtherGame::Decision { path: path.clone(), file: (decision.actions, decision.hands), today: (node.actions.len(), hands_of(node)) }.into());
                }
                // Another storage's record goes in converted (`Decision::into_two`: a 16-bit record decoded into f32 rows,
                // an f32 one encoded into 16-bit rows), except into the compact storage's 8-bit river rows without
                // sums: they hold a last iterate to 4 significant bits, and a file of average strategies (an f32
                // record whose sums are not its floored regrets, a 16-bit one) would not show as saved. (A
                // Strategy16 file, for viewing, goes in to those 4 bits.)
                let average_file = !index.strategies_only() && decision.numbers.averages();
                if node.packed.as_ref().is_some_and(|rows| rows.is_fp8() && !rows.has_sums8()) && average_file {
                    return Err(OtherGame::AveragesIntoCompact { path: path.clone() }.into());
                }
            }
        }
    }
    let words = &index.words;
    game.iteration = words.iteration;
    game.checks = words.checks.clone();
    // The sums' averaging weight (none: the default's); `settle` starts the averages again if the game asks for another.
    game.set_averaging(Some(words.averaging.unwrap_or(crate::solver::averaging::DEFAULT)));
    game.set_averages_restart(words.averages_restart);
    game.strategies_of = index.strategies_only().then(|| (game.iteration, SolvedAs { storage: words.storage, averaging: words.averaging, method: words.method.clone() }));
    let mut pending: std::collections::VecDeque<Decision<'static>> = Default::default();
    let mut chunk = 0usize;
    let mut failed: Option<Error> = None;
    let twins = game.tied_twins();
    let mut kept: Vec<(Vec<f32>, Vec<f32>)> = Vec::new();
    let mut free: Vec<Free<Vec<f32>>> = Vec::new();
    for_each_decision(game, &mut |node| {
        if failed.is_some() {
            return;
        }
        if pending.is_empty() {
            match index.batch(reader, chunk) {
                Ok((_, batch, after)) => {
                    pending.extend(batch);
                    chunk = after;
                }
                Err(error) => {
                    failed = Some(error);
                    return;
                }
            }
        }
        // (A batch without a decision: no writer leaves one.)
        let Some(mut decision) = pending.pop_front() else {
            failed = Some("the file has fewer decisions than its tree: it is damaged".into());
            return;
        };
        if strategies {
            decision.numbers = Numbers::Strategy(decision.strategy().into_owned().into());
            (decision.predictions, decision.steps) = Default::default();
        }
        kept.push((std::mem::take(&mut decision.predictions).into_owned(), std::mem::take(&mut decision.steps).into_owned()));
        // (His average alone: no regrets to go on from.)
        free.push(decision.free.take().map(|(regrets, sums)| (if regrets.is_empty() { vec![0.0; sums.len()] } else { regrets.into_owned() }, sums.into_owned())));
        decision.into_two(node, twins.as_deref());
    });
    if let Some(error) = failed {
        return Err(error);
    }
    let aux = kept.iter().any(|of_node| !of_node.0.is_empty()).then(|| aux_tree(&game.root, &mut kept.into_iter()));
    game.set_predictions(aux);
    game.notes = theta_runtime::file_notes::Notes { strategy_only: index.only_strategies, ..theta_runtime::file_notes::Notes::read(&index.meta) };
    game.notes.remarks = index.remarks.clone().unwrap_or_default();
    // (No file of ours holds a nodelock its reduced tree cannot; a changed one is written out in full, not read wrong.)
    game.expand_if_asymmetric();
    match index.trusted_read() {
        Some((hero, trust)) => game.install_trust(hero, trust, free)?,
        None if free.iter().any(Option::is_some) => {
            return Err(theta_runtime::fault::said::file_unreadable("This file").error("the file holds the free player of a trusted read and does not say who trusts it, or how much (trusted_read)"));
        }
        None => {}
    }
    for bonus in &index.words.incentives {
        let name = game.name_of_line(&bonus.line)?;
        game.set_incentives(&name, Some(bonus.per_action.clone()))?;
    }
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::positive_shares;
    use crate::range::Range;
    use crate::tree::{StreetSizes, TreeConfig};

    fn game(iso: bool) -> Game {
        // A monotone turn: three suits are interchangeable, so the isomorphic tree leaves cards out.
        let mut cfg = TreeConfig { board: crate::cards::parse_board("Qh Jh 2h 8h").unwrap(), pot: 100.0, eff_stack: 200.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = StreetSizes { bet: vec![50.0], raise: vec![100.0], reraise: vec![], donk: None, allin: true };
            }
        }
        let r = Range::parse("AA,KK,QQ,AK,AQ,KQ,JT,T9s,22").unwrap();
        let opts = crate::solver::BuildOptions { isomorphic: iso, ..Default::default() };
        let mut g = Game::with_options(cfg, [&r, &r], opts).unwrap();
        for _ in 0..20 {
            g.iterate();
        }
        g
    }

    /// Each way the decisions are read says the same of a file cut behind what was read of it, with its code.
    #[test]
    fn a_file_cut_short_says_so_wherever_it_is_read() {
        let mut file = std::io::Cursor::new(Vec::new());
        save(&game(false), "{}", &mut file, Options::default()).unwrap();
        let mut index = Index::read(&mut file).unwrap();
        let mut cut = std::io::Cursor::new(file.into_inner()[..stored::header::LEN].to_vec());
        for e in [index.decision(&mut cut, 0).err(), index.batch(&mut cut, 0).err()].map(Option::unwrap) {
            assert!(matches!(e.case(), Some(FileError::EndsEarly(_))) && e.is(theta_runtime::fault::Code::FileUnreadable), "{e:?}");
        }
    }

    #[test]
    fn round_trip_is_exact() {
        for iso in [false, true] {
            let g = game(iso);
            let mut file = std::io::Cursor::new(Vec::new());
            save(&g, r#"{"test": true}"#, &mut file, Options { chunk_bytes: 4096, ..Options::default() }).unwrap();
            let mut fresh = game(iso);
            // Change the fresh game so the install is seen.
            for_each_decision(&mut fresh, &mut |a| {
                a.regrets.iter_mut().for_each(|v| *v = 0.0);
                a.strat_sum.iter_mut().for_each(|v| *v = 0.0);
            });
            file.set_position(0);
            let index = install(&mut fresh, &mut file).unwrap();
            assert_eq!(index.settings()["test"], true);
            assert_eq!(index.meta["isomorphic"], iso);
            for ((p, a), (_, b)) in decisions(&g, &instances(&g)).into_iter().zip(decisions(&fresh, &instances(&fresh))) {
                assert_eq!(a.regrets, b.regrets, "{p}");
                assert_eq!(a.strat_sum, b.strat_sum, "{p}");
            }
            assert_eq!(g.ev(), fresh.ev());
            // One decision at a time, by path.
            let mut index = Index::read(&mut file).unwrap();
            let last = index.paths.len() - 1;
            let d = index.decision(&mut file, last).unwrap();
            let (_, a) = &decisions(&g, &[])[last];
            assert_eq!(d.strategy()[..], positive_shares(&a.strat_sum, a.actions.len(), hands_of(a)));
            // A game of the other isomorphism does not take the file.
            file.set_position(0);
            assert!(install(&mut game(!iso), &mut file).is_err());
        }
    }

    /// The compact storage saved as `Strategy16` (theta-study's ladder saves its steps so) and opened again into the
    /// compact storage: its 8-bit river rows got zero regrets, so every river played uniformly. They get the saved
    /// strategies as regrets now, whose regret match is the strategy to the rows' 4 significant bits.
    /// A record with a part of a newer program, or with more behind its end, is refused: read without it, the solve would be another.
    #[test]
    fn a_record_with_more_than_is_known_is_refused() {
        let mut rec: Vec<u8> = [1u32, 0, 2, 1, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
        rec.extend([0u8; 16]);
        assert!(Decision::read(&rec).is_ok());
        let mut newer = rec.clone();
        newer[16] = 64;
        assert!(Decision::read(&newer).err().unwrap().to_string().contains("update Theta"));
        rec.extend([0u8; 4]);
        assert_eq!(Decision::read(&rec).err().unwrap().to_string(), "a record of the file's numbers goes on for 4 bytes after its end");
    }

    #[test]
    fn strategy16_of_the_compact_storage_opens_in_it() {
        use crate::kernel::{CfrVariant, KernelOptions};
        let li = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        let build = || {
            let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, || game(false));
            g.set_kernel_options(li);
            g
        };
        let mut g = build();
        for _ in 0..60 {
            g.iterate();
        }
        let mut file = std::io::Cursor::new(Vec::new());
        save(&g, "{}", &mut file, Options { precision: Precision::Strategy16, ..Options::default() }).unwrap();
        let mut h = build();
        file.set_position(0);
        install(&mut h, &mut file).unwrap();
        let (mut worst, mut rivers) = (0.0f32, 0);
        let (a, b) = (decisions(&g, &[]), decisions(&h, &[]));
        for ((path, x), (_, y)) in a.iter().zip(&b) {
            if x.board.len() == 5 {
                rivers += 1;
                let (n, k) = (hands_of(x), x.actions.len());
                let (sx, sy) = (positive_shares(&x.sums(), k, n), positive_shares(&y.sums(), k, n));
                let gap = sx.iter().zip(&sy).map(|(p, q)| (p - q).abs()).fold(0.0, f32::max);
                assert!(gap < 0.1, "{path}: a frequency off by {gap}");
                worst = worst.max(gap);
            }
        }
        assert!(rivers > 0, "no river decision");
        println!("{rivers} river decisions, largest frequency gap {worst}");
    }

    /// A low-memory game between steps (not parked: no sums, the regrets are the last iterate) saved as
    /// `Strategy16`: it read the empty sums and panicked (index out of bounds). The same for 16-bit rows, which drop their sums since 2026-12-24.
    #[test]
    fn strategy16_of_an_unparked_last_iterate() {
        use crate::kernel::{CfrVariant, KernelOptions};
        for compressed in [false, true] {
            let mut g = game(compressed);
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            for _ in 0..10 {
                g.iterate();
            }
            let mut file = std::io::Cursor::new(Vec::new());
            save(&g, "{}", &mut file, Options { precision: Precision::Strategy16, ..Options::default() }).unwrap();
            let mut index = Index::read(&mut file).unwrap();
            for (i, (_, a)) in decisions(&g, &[]).iter().enumerate() {
                let d = index.decision(&mut file, i).unwrap();
                let exact = positive_shares(&a.sums(), a.actions.len(), hands_of(a));
                assert!(d.strategy().iter().zip(&exact).all(|(x, y)| (x - y).abs() <= 2.0 / 65535.0));
            }
        }
    }

    /// A save opened into a game of the other compression (`storage: "auto"` decides again at the load, with another
    /// memory limit): a 16-bit record's regrets were dropped and its average strategy put in as sums, so a solve
    /// continued from zero regrets. Now the record is converted: decoded into f32 rows (the same numbers), encoded
    /// into 16-bit ones.
    #[test]
    fn compression_mismatch_converts() {
        let mut g = game(false);
        g.set_compression(true);
        g.iterate();
        let mut file = std::io::Cursor::new(Vec::new());
        save(&g, "{}", &mut file, Options::default()).unwrap();
        file.set_position(0);
        let mut h = game(false);
        install(&mut h, &mut file).unwrap();
        for ((path, x), (_, y)) in decisions(&g, &[]).iter().zip(&decisions(&h, &[])) {
            let pk = x.packed.as_deref().unwrap();
            let (mut r, mut s) = (vec![0f32; pk.entries()], vec![0f32; pk.entries()]);
            pk.load_regrets(&mut r);
            pk.load_strat(&mut s);
            assert!(y.packed.is_none() && y.regrets[..] == r[..] && y.strat_sum[..] == s[..], "{path}");
        }
        // And the reverse: an f32 save into 16-bit rows, to their precision.
        let mut f = game(false);
        for _ in 0..20 {
            f.iterate();
        }
        let mut file = std::io::Cursor::new(Vec::new());
        save(&f, "{}", &mut file, Options::default()).unwrap();
        file.set_position(0);
        let mut c = game(false);
        c.set_compression(true);
        install(&mut c, &mut file).unwrap();
        let (e, e16) = (f.exploitability_fast().0, c.exploitability_fast().0);
        assert!((e - e16).abs() < 1e-3 * f.cfg.pot, "{e} -> {e16}");
        // A 16-bit strategy file still installs into any storage.
        let mut small = std::io::Cursor::new(Vec::new());
        save(&g, "{}", &mut small, Options { precision: Precision::Strategy16, ..Options::default() }).unwrap();
        small.set_position(0);
        install(&mut game(false), &mut small).unwrap();
    }

    #[test]
    fn strategy16_is_close_and_smaller() {
        let g = game(true);
        let (mut full, mut small) = (std::io::Cursor::new(Vec::new()), std::io::Cursor::new(Vec::new()));
        save(&g, "{}", &mut full, Options::default()).unwrap();
        save(&g, "{}", &mut small, Options { precision: Precision::Strategy16, ..Options::default() }).unwrap();
        assert!(small.get_ref().len() < full.get_ref().len());
        let mut index = Index::read(&mut small).unwrap();
        for (i, (_, a)) in decisions(&g, &[]).iter().enumerate() {
            let d = index.decision(&mut small, i).unwrap();
            let exact = positive_shares(&a.strat_sum, a.actions.len(), hands_of(a));
            assert!(d.strategy().iter().zip(&exact).all(|(x, y)| (x - y).abs() <= 2.0 / 65535.0));
        }
    }

    /// Bonuses on later streets, facing a bet: river bets of 30 and 60 after a turn bet of 30 are 60 and 90 since the start, so the file's name of one is
    /// the other's in a lookup. They come back where they were.
    #[test]
    fn bonuses_on_a_later_street_come_back_where_they_were() {
        // (A bonus after a heart keeps the reduced tree, one after a club writes it out.)
        for (iso, card) in [(true, "3h"), (false, "3c")] {
            let mut cfg = TreeConfig { board: crate::cards::parse_board("Qh Jh 2h 8h").unwrap(), pot: 100.0, eff_stack: 400.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                cfg.sizes[p][1].bet = vec![30.0];
                cfg.sizes[p][2].bet = vec![18.75, 37.5];
            }
            let r = Range::parse("AA,KK,QQ,AK,AQ,KQ,JT,T9s,22").unwrap();
            let make = || Game::with_options(cfg.clone(), [&r, &r], crate::solver::BuildOptions { isomorphic: iso, ..Default::default() }).unwrap();
            let mut g = make();
            g.set_incentives(&format!("r:0:b30:c:{card}:b60"), Some(vec![5.0, 0.0])).unwrap();
            g.set_incentives(&format!("r:0:b30:c:{card}:c:b90"), Some(vec![0.0, 7.0])).unwrap();
            g.set_incentives(&format!("r:0:b30:c:{card}"), Some(vec![0.0, 0.0, 2.0])).unwrap();
            assert_eq!(g.is_isomorphic(), iso);
            let set = g.incentives_set();
            assert!(set.contains(&format!("r:0:b30:c:{card}:b60")) && set.contains(&format!("r:0:b30:c:{card}:c:b90")), "{set:?}");
            let mut out = std::io::Cursor::new(vec![]);
            save(&g, "{}", &mut out, Options::default()).unwrap();
            let open = |change: &dyn Fn(&mut Words)| {
                let mut back = make();
                let mut file = std::io::Cursor::new(out.get_ref().clone());
                let mut index = Index::read(&mut file).unwrap();
                change(&mut index.words);
                install_from(&mut back, &mut file, index, false).map(|_| back)
            };
            assert_eq!(open(&|_| ()).unwrap().problem_fingerprint(), g.problem_fingerprint(), "{iso}");
            assert!(open(&|w| w.incentives[0].line = "b31-c".into()).is_err());
        }
    }
}
