//! The game of the solver for any number of players, written to and read from a postflop `.theta` file (`crate::save`: what the file is, its index and its
//! fingerprint; `crate::decision_numbers`: a decision's numbers).
//!
//! Decisions are numbered in depth-first order of the built tree (`tree::walk`'s order; paths as
//! `x-b3-/7h-x`). A suit-isomorphic tree stores only the cards it built: the settings rebuild
//! the same reduced tree (the isomorphism follows from the board and ranges), and the shape of
//! every decision is checked on load.

use crate::decision_numbers::{hands_of_many as hands_of, Decision};
use crate::file_words::{self, Answer, Caller, Layout, Method, Nobody, Trusted, Words};
use crate::method::{KeptIn, SolvedBy};
use crate::multiway::solver::Game;
use crate::multiway::tree::{ActionNode, Node};
use crate::other_game::{same_tree, OtherGame};
use crate::save::{GameAsBuilt, DecisionAsBuilt, RakeInWords, GameInWords};
use serde_json::{json, Value};
use std::io::{Read, Seek, Write};
use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use theta_runtime::stored;
use theta_runtime::stored::numbers::{self, Tables};

pub use crate::save::{Index, Options, Precision};

/// The decisions in file order with their paths.
fn decisions(root: &Node, chip: i64) -> Vec<(String, &ActionNode)> {
    let mut out = Vec::new();
    let mut path = Vec::new();
    crate::multiway::tree::walk(root, chip, &mut path, &mut |p, a| out.push((p.join("-"), a)));
    out
}

/// Calls `visit` on every decision in file order.
fn for_each_decision(node: &mut Node, visit: &mut impl FnMut(&mut ActionNode) -> Result<(), Error>) -> Result<(), Error> {
    match node {
        Node::Action(decision) => {
            visit(decision)?;
            for child in decision.children.iter_mut() {
                for_each_decision(child, visit)?;
            }
        }
        Node::Chance(deal) => {
            for child in deal.children.iter_mut() {
                for_each_decision(child, visit)?;
            }
        }
        Node::Terminal(_) => {}
    }
    Ok(())
}

/// Writes `game` with `settings` (the JSON arguments it is rebuilt from).
pub fn save<W: Write + Seek>(game: &Game, settings: &Value, mut writer: W, options: Options) -> Result<(), Error> {
    let list = decisions(&game.root, game.ctx.cfg.chip);
    let groups = numbers::groups(list.iter().map(|(_, decision)| 8 * decision.regrets.len().max(decision.packed.as_ref().map_or(0, |rows| rows.regrets.len()))), options.chunk_bytes);
    // How the game was built, for whoever opens it: docs/reference/saves.md (a new storage or shape: its word here and its row in
    // theta-api `tests/saved_files.rs`).
    let caller = Caller::of(settings)?;
    let storage = match (game.packed, game.last_iterate) {
        (true, _) => KeptIn::Sixteen,
        (false, true) => KeptIn::LowMemory,
        (false, false) => KeptIn::F32,
    };
    let sums = game.iterations > 0 && !game.last_iterate;
    let words = Words {
        format: file_words::Format::Save, kind: file_words::Kind::Postflop, precision: options.precision, decisions: list.len(), chunks: groups.len(), planes: true,
        players: game.ctx.n, isomorphic: game.ctx.cfg.iso_swaps.iter().any(|&swaps| swaps), compressed: game.packed, iteration: game.iterations, checks: game.checks.clone(),
        writer: crate::save::WRITER.into(), storage, written_as: crate::save::written_as(options.precision, storage).into(), dead_rivers: false,
        averaging: game.algorithm.averaging().filter(|_| sums), averages_restart: false, trusted_read: Trusted::No(Nobody::None), incentives: vec![],
        method: Method {
            algorithm: SolvedBy::Variant(game.algorithm), pruning: false, answer: if game.last_iterate { Answer::LastIterate } else { Answer::Average },
            random_state: (game.drawn != 0).then(|| format!("{:016x}", game.drawn)),
        },
        suit_twins: file_words::Twins::Equal, layout: layout(game, options.precision), fingerprint: crate::save::with_the_list(&fingerprint(game, &list), &caller.inputs),
    };
    let mut meta = json!(words);
    meta["game"] = crate::save::in_words(&game_in_words(game), &caller);
    meta["settings"] = Caller::taken_out(settings.clone());
    game.notes.write(&mut meta, options.precision == Precision::Strategy16);
    let summary = serde_json::to_vec(&stored::summary(&meta, &caller.summary.unwrap_or_default()))?;
    let mut tables = Tables::new(stored::header::begin(&mut writer, &summary)?);
    tables.write(&mut writer, &groups, options.level, |index, out| Decision::of_many(list[index].1, options.precision).write(out), |index| Some(&list[index].0))?;
    let directory = tables.directory(&meta, &[])?;
    stored::header::end(&mut writer, stored::header::POSTFLOP, &summary, tables.offset, &directory, &game.notes.remarks)
}

/// The fingerprint a file of `game` has whose list is `list` (`settings.inputs`).
pub fn fingerprint_of(game: &Game, list: &serde_json::Value) -> String {
    crate::save::with_the_list(&fingerprint(game, &decisions(&game.root, game.ctx.cfg.chip)), list)
}

/// [`crate::save::fingerprint`] of the game.
fn fingerprint(game: &Game, decisions: &[(String, &ActionNode)]) -> String {
    let config = &game.ctx.cfg;
    let chips = |units: i64| units as f64 / config.chip as f64;
    let hands = (0..game.ctx.n).map(|player| hand_names(game, player).zip(&game.ctx.init[player]).map(|(name, weight)| (name, *weight)).collect());
    let of = GameAsBuilt { board: &config.board, hands: hands.collect(), rake: rake(game), pot: chips(config.pot), stacks: config.stacks.iter().map(|&stack| chips(stack)).collect() };
    crate::save::fingerprint(&of, decisions.iter().map(|(line, decision)| DecisionAsBuilt { line, player: decision.player, pot: chips(decision.pot), actions: decision.tokens(config.chip) }))
}

/// (Every pot is raked, one won by a fold too.)
fn rake(game: &Game) -> RakeInWords {
    let (fraction, cap) = game.rake.map_or((0.0, f64::INFINITY), |rake| (rake.fraction, if rake.cap < i64::MAX / 4 { rake.cap as f64 / game.ctx.cfg.chip as f64 } else { f64::INFINITY }));
    RakeInWords { fraction, cap, folds: true }
}

/// A player's hands by name, as the rows have them.
fn hand_names(game: &Game, player: usize) -> impl Iterator<Item = String> + '_ {
    game.ctx.hands[player].iter().map(|&combo| crate::cards::combo_str(crate::cards::combo_cards(combo as usize)))
}

fn layout(game: &Game, precision: Precision) -> Layout {
    let hands = (0..game.ctx.n).map(|player| hand_names(game, player).collect::<Vec<_>>().join(" "));
    crate::save::layout(hands.collect(), game.packed, precision)
}

fn game_in_words(game: &Game) -> GameInWords<'_> {
    let config = &game.ctx.cfg;
    let chips = |units: i64| units as f64 / config.chip as f64;
    GameInWords {
        board: &config.board, pot: chips(config.pot), stacks: config.stacks.iter().map(|&stack| chips(stack)).collect(), menus: &config.menus, runout_rules: vec![], bets_and_raises_per_street: config.cap,
        chip_unit: chips(config.round_to), allin_threshold: config.allin_threshold, allin_commit: config.allin_commit,
        caps: json!({"max_bet": config.caps.max_bet.map(chips), "max_bet_total": config.caps.max_bet_total.map(chips), "max_raises": config.caps.max_raises,
            "bet_increment": config.caps.bet_increment.map(chips), "min_bet": config.caps.min_bet.map(chips)}),
        rake: rake(game),
        // (As used, spelled out by the caller: this crate knows the values of a payoff model only.)
        payoffs: "chip_ev",
        bunching: if game.ctx.bunching.is_some() { "marginal" } else { "none" }.into(),
    }
}

/// Writes `game` to `path` through a temporary file next to it.
pub fn save_file(game: &Game, settings: &Value, path: &str, options: Options) -> Result<u64, Error> {
    theta_runtime::files::save_with(std::path::Path::new(path), |e| Error::from(e).context(path), |out| save(game, settings, out, options))?;
    Ok(std::fs::metadata(path).map(|m| m.len()).unwrap_or(0))
}

/// Whether `game` holds the numbers of `file` as they were solved: all of them, in the storage they were solved in.
pub fn same_numbers(file: &Index, game: &Game) -> bool {
    !game.notes.strategy_only && file.words.compressed == game.packed && file.iteration() > 0
}

/// Puts a file's numbers into `game`, built from the file's settings (`json::solve_with` with
/// `"load"`): every decision's shape is checked. Returns the directory.
pub fn install<R: Read + Seek>(game: &mut Game, reader: &mut R) -> Result<Index, Error> {
    // (A tree of two players too, whoever solved it: the fingerprint and every decision's shape say whether it is this one.)
    let index = Index::read(reader)?;
    // Sums averaged with t^3 or t^4 go on under that weight only (and none of the others' under those).
    let (file, here) = (index.words.variant()?, game.algorithm);
    if file != here && (file.averages_apart() || here.averages_apart()) {
        return Err(OtherGame::Averages { file: file.name(), here: here.name() }.into());
    }
    let list = decisions(&game.root, game.ctx.cfg.chip);
    let here = crate::save::with_the_list(&fingerprint(game, &list), &Caller::of(index.settings())?.inputs);
    let paths: Vec<String> = list.into_iter().map(|(line, _)| line).collect();
    same_tree(&index.paths, paths.iter(), " (with bet limits or an all-in threshold, and saved before 2026-12-30, its sizes can have been others)")?;
    // The rows are by place: another order of the hands would put them on other hands, and nothing below would see it.
    let (theirs, ours) = (&index.words.layout.hands, &layout(game, Precision::F32).hands);
    let sorted = |lists: &[String]| lists.iter().map(|hands| hands.split(' ').map(String::from).collect::<std::collections::BTreeSet<_>>()).collect::<Vec<_>>();
    if theirs != ours && sorted(theirs) == sorted(ours) {
        return Err(OtherGame::OrderOfHands.into());
    }
    if theirs != ours || index.words.fingerprint != here {
        return Err(OtherGame::Fingerprint { file: index.words.fingerprint.clone(), today: here }.into());
    }
    let last_iterate = game.last_iterate;
    let hands_at = game.ctx.hands.clone();
    let mut paths = paths.into_iter();
    let (mut read, mut chunk) = (vec![].into_iter(), 0);
    for_each_decision(&mut game.root, &mut |node| {
        let path = paths.next().ok_or("more decisions than the file")?;
        let decision = loop {
            match read.next() {
                Some(decision) => break decision,
                None if chunk < index.chunks() => {
                    let (_, batch, after) = index.batch(reader, chunk)?;
                    (read, chunk) = (batch.into_iter(), after);
                }
                None => return Err("a decision points to a missing chunk".into()),
            }
        };
        let hands = hands_of(node);
        if decision.player != node.player || decision.actions != node.actions.len() || decision.hands != hands {
            return Err(err!(
                "decision '{path}': player {} with {} actions and {} hands in the file, player {} with {} and {} in the tree",
                decision.player,
                decision.actions,
                decision.hands,
                node.player,
                node.actions.len(),
                hands
            ));
        }
        decision.into_many(node, &path, &hands_at[node.player], last_iterate)?;
        Ok(())
    })?;
    game.iterations = index.iteration();
    game.drawn = index.words.drawn()?;
    game.checks = index.words.checks.clone();
    game.notes = theta_runtime::file_notes::Notes::read(&index.meta);
    game.notes.remarks = index.remarks.clone().unwrap_or_default();
    Ok(index)
}

/// [`install`] from a file.
pub fn install_file(game: &mut Game, path: &str) -> Result<Index, Error> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(path, &e).error(format!("{path}: {e}")).caused_by(e))?);
    install(game, &mut file).context(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `install` refuses a file that does not say its suit twins played alike (written before 2026-12-24).
    #[test]
    #[cfg_attr(miri, ignore = "zstd is foreign code")]
    fn a_file_without_equal_suit_twins_is_refused() {
        let mut g = crate::multiway::solver::zero_reach_tests::river();
        (0..3).for_each(|_| g.iterate());
        let mut file = std::io::Cursor::new(vec![]);
        save(&g, &serde_json::json!({}), &mut file, Options::default()).unwrap();
        let file = file.into_inner();
        // The directory (the metadata first) is one zstd block at the end; the header holds where and how long.
        let at = u64::from_le_bytes(file[16..24].try_into().unwrap()) as usize;
        let dir = zstd::stream::decode_all(&file[at..]).unwrap();
        let load = |from: &str, to: &str| {
            assert_eq!(from.len(), to.len());
            let k = dir.windows(from.len()).position(|w| w == from.as_bytes()).expect("the metadata says so");
            let mut dir = dir.clone();
            dir[k..k + to.len()].copy_from_slice(to.as_bytes());
            let packed = zstd::bulk::compress(&dir, 9).unwrap();
            let mut file = file[..at].to_vec();
            file[24..32].copy_from_slice(&(packed.len() as u64).to_le_bytes());
            file.extend(packed);
            stored::header::seal(&mut file);
            install(&mut crate::multiway::solver::zero_reach_tests::river(), &mut std::io::Cursor::new(file)).map(|_| ())
        };
        load("suit_twins", "suit_twins").unwrap();
        for (from, to) in [("suit_twins", "other_name"), ("\"equal\"", "\"apart\"")] {
            let e = load(from, to).unwrap_err();
            assert!(e.to_string().contains("suit_twins"), "{e}");
        }
    }
}
