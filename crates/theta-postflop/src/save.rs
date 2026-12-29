//! theta's native save of a solved postflop game (`.theta`, kind "postflop"): the settings the
//! caller describes the game with (JSON text: tree config, board, ranges, payoff/ICM, rake,
//! bunching, isomorphism; whatever rebuilds the same `Game`), then every decision's numbers,
//! zstd-compressed in chunks with an index, so a large tree opens by reading only the decisions
//! looked at. The same container as theta-save's preflop `.theta` (theta_save::native), with
//! kind 1.
//!
//! ```text
//! header (64 bytes, kind 1), the summary, the user's notes: `theta_runtime::stored::header`
//! chunks: zstd frames (byte planes of 32-bit words) behind the summary
//! directory (zstd): meta length u32 | meta JSON | per chunk: offset u64, stored u32, raw u32
//!                   | per decision: chunk u32, offset u32, length u32, path length u16, path (UTF-8)
//! ```
//!
//! Decisions are numbered in depth-first order of the built tree (chance children in the order
//! the tree has them). An isomorphic tree (`BuildOptions::isomorphic`) stores only the cards it
//! built; the mirrored ones are not in the file and come back by the same suit swaps on load,
//! so a file saved from an isomorphic game installs only into an isomorphic game of the same
//! settings (the meta says which, and the shape of every decision is checked).
//!
//! A decision's record, in 32-bit words: kind, player, actions, hands, flags (bit 0: the whole
//! node is locked, bit 1: a strategy lock follows, bits 2 and 3 below), then by kind
//! * 1 (`F32`): regrets and strategy sums, `actions x hands` floats each: exact, solvable further;
//! * 2 (packed, a game with `set_compression(true)`): the two scales, then the 16-bit regrets
//!   and strategy sums two per word: exact for that storage;
//! * 3 (`Strategy16`): the average strategy as 16-bit fractions of 65535, two per word: for
//!   viewing; installing it sets the strategy sums to it and the regrets to zero;
//!
//! and with flag bit 1 the lock: `actions x hands` floats and a mask of `hands` bits; then, since 2026-12-23, what the
//! predictive variants (PCFR+ and its family) keep between iterations, in an exact save: with bit 2 the predictions,
//! `actions x hands` floats, with bit 3 the adaptive step's sums, `2 x hands` floats; and since 2026-12-25 with bit 4 the regrets and the
//! strategy sums of the free villain of a trusted read (`rnr`; the meta's `trusted_read`), `actions x hands` floats each (kind 3: his average strategy, u16s as the record's), with bit 5 a mask of
//! `hands` bits: the hands that do not learn (`NodeExtra::frozen`, from a `.cfr` with some hands of a decision locked). Without the predictions a loaded solve went
//! on as if its last iteration had predicted nothing.

use crate::kernel::Aux;
use crate::solver::Game;
use crate::tree::{Node, NodeLock};
use std::io::{Read, Seek, Write};
use theta_runtime::stored;

const KIND_F32: u32 = 1;
const KIND_PACKED: u32 = 2;
const KIND_STRATEGY16: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    /// Everything the solver keeps: lossless.
    F32,
    /// The average strategies in 16 bits: for viewing.
    Strategy16,
}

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
pub(crate) fn millionths(chips: f64) -> [u8; 8] {
    theta_runtime::amount::Amount::near(chips).units().to_le_bytes()
}

/// A rake as a fingerprint takes it: the fraction, the cap (none: the largest number there is; a cap of 1e9 chips or more is none), 1 where pots won by a
/// fold are raked too. Nothing but zeros without a rake.
pub(crate) fn rake_in_a_fingerprint(fraction: f64, cap: f64, folds: bool) -> [u8; 17] {
    let mut out = [0; 17];
    if fraction != 0.0 {
        out[..8].copy_from_slice(&fraction.to_le_bytes());
        out[8..16].copy_from_slice(&if cap >= 1e9 { i64::MAX.to_le_bytes() } else { millionths(cap) });
        out[16] = u8::from(folds);
    }
    out
}

/// The game as it was built, in one number that is the same on every machine and in every version (docs/reference/saves.md): SHA-256 over, in this
/// order, the poker game (`theta_runtime::poker`), the board (its cards by name), each player's hands (two cards by name, the weight's four bytes), the rake ([`rake_in_a_fingerprint`]), and per decision in file order its path, the
/// player, the pot, both players' chips in it and the actions' names. Numbers are little-endian, texts end with a 0. Amounts of chips are whole millionths (i64): how a
/// program adds up a third of a blind changes no game. What the ends pay is not
/// in it: tournament values come from functions whose last bit differs between machines; what they are computed from is ([`with_the_list`]).
fn fingerprint(game: &Game, decisions: &[(String, &crate::tree::ActionNode)]) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(theta_runtime::poker::in_a_fingerprint());
    game.cfg.board.iter().for_each(|&c| h.update(crate::cards::card_str(c)));
    h.update([0]);
    for p in 0..2 {
        for (&(a, b), w) in game.t.hands[p].iter().zip(&game.t.weights[p]) {
            h.update(crate::cards::card_str(a));
            h.update(crate::cards::card_str(b));
            h.update(w.to_le_bytes());
        }
        h.update([0]);
    }
    h.update(rake_in_a_fingerprint(game.rake_fraction, game.rake_cap, game.rake_folds));
    for (path, a) in decisions {
        h.update(path);
        h.update([0, a.player as u8]);
        h.update(millionths(a.pot));
        a.invested.iter().for_each(|x| h.update(millionths(*x)));
        a.actions.iter().for_each(|x| {
            h.update(x.token());
            h.update([0]);
        });
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The fingerprint a file of `game` has whose list is `list` (`settings.inputs`).
pub fn fingerprint_of(game: &Game, list: &serde_json::Value) -> String {
    let inst = instances(game);
    with_the_list(&fingerprint(game, &decisions(game, &inst)), list)
}

/// A file's fingerprint: of the game as it was built (`own`) and of what its list says beside (`theta_runtime::answers`: what the ends pay, who folded).
pub(crate) fn with_the_list(own: &str, list: &serde_json::Value) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(own);
    h.update(theta_runtime::answers::of_a_list(list));
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The line below `line` after `name`.
fn below(line: &str, name: &str) -> String {
    if line.is_empty() { name.into() } else { format!("{line}-{name}") }
}

/// The decisions of a game in file order, each with its line as files write it (`line`: `x-b30-c-/Kd`), from the actions themselves: the engine's own
/// names (`tree::child_id`) count a bet over all streets. A shared river deal's from `inst` (`instances`).
fn decisions<'a>(game: &'a Game, inst: &'a [Node]) -> Vec<(String, &'a crate::tree::ActionNode)> {
    // `before`: each player's chips from the streets before; None at a street's first decision, which says it.
    fn walk<'a>(node: &'a Node, path: &str, before: Option<f64>, inst: &'a [Node], next: &mut usize, out: &mut Vec<(String, &'a crate::tree::ActionNode)>) {
        match node {
            Node::Action(a) => {
                out.push((path.to_string(), a));
                let before = before.unwrap_or(a.invested[0]);
                for (action, child) in a.actions.iter().zip(&a.children) {
                    walk(child, &below(path, &crate::line::name_of(action, before)), Some(before), inst, next, out);
                }
            }
            Node::Chance(c) if c.is_shared() => {
                for &card in c.cards.iter() {
                    let child = &inst[*next];
                    *next += 1;
                    walk(child, &below(path, &format!("/{}", crate::cards::card_str(card))), None, inst, next, out);
                }
            }
            Node::Chance(c) => {
                for (&card, child) in c.cards.iter().zip(c.children().iter()) {
                    walk(child, &below(path, &format!("/{}", crate::cards::card_str(card))), None, inst, next, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut next = 0;
    walk(&game.root, "", None, inst, &mut next, &mut out);
    debug_assert_eq!(next, inst.len());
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

fn hands_of(a: &crate::tree::ActionNode) -> usize {
    let n = a.actions.len().max(1);
    let len = match &a.packed {
        Some(p) => p.entries(),
        // Low-memory mode, parked (`Game::park_last_iterate`): the regrets are in `strat_sum`.
        None => a.regrets.len().max(a.strat_sum.len()),
    };
    len / n
}

fn put(out: &mut Vec<u8>, w: u32) {
    out.extend(w.to_le_bytes());
}

fn put_f32s(out: &mut Vec<u8>, v: &[f32]) {
    for x in v {
        out.extend(x.to_le_bytes());
    }
}

fn put_u16s(out: &mut Vec<u8>, v: impl IntoIterator<Item = u16>) {
    let mut pending: Option<u16> = None;
    for x in v {
        match pending.take() {
            None => pending = Some(x),
            Some(lo) => put(out, u32::from(lo) | u32::from(x) << 16),
        }
    }
    if let Some(lo) = pending {
        put(out, u32::from(lo));
    }
}

/// The average strategy (`actions x hands`, action-major) from strategy sums.
fn average(sums: &[f32], actions: usize, hands: usize) -> Vec<f32> {
    let mut out = vec![0f32; actions * hands];
    for h in 0..hands {
        let total: f32 = (0..actions).map(|a| sums[a * hands + h].max(0.0)).sum();
        for a in 0..actions {
            out[a * hands + h] = if total > 0.0 { sums[a * hands + h].max(0.0) / total } else { 1.0 / actions as f32 };
        }
    }
    out
}

fn quantize(strategy: &[f32], actions: usize, hands: usize) -> Vec<u16> {
    let mut q = vec![0u16; actions * hands];
    for h in 0..hands {
        let mut left = 65535i64;
        for a in 0..actions {
            let v = if a + 1 == actions { left } else { ((strategy[a * hands + h] as f64 * 65535.0).round() as i64).clamp(0, left) };
            left -= v;
            q[a * hands + h] = v as u16;
        }
    }
    q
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

/// A decision's rows of the free villain: regrets, sums.
type Free<T> = Option<(T, T)>;

/// A chunk's bytes as stored, its decisions' places in it and its raw length.
type Chunk = (Vec<u8>, Vec<(u32, u32)>, u32);

fn record(a: &crate::tree::ActionNode, aux: Option<&Aux>, free: Free<&[f32]>, precision: Precision, out: &mut Vec<u8>) {
    let (actions, hands) = (a.actions.len(), hands_of(a));
    let kind = match (&a.packed, precision) {
        (_, Precision::Strategy16) => KIND_STRATEGY16,
        // The compact storage's 8-bit rows are saved as f32 (exact: every code is an f32); installed into a compact
        // game they encode back to the same codes.
        (Some(p), _) if p.is_fp8() => KIND_F32,
        // 16-bit rows without sums (a last iterate): decoded, its floored regrets as the sums.
        (Some(p), _) if p.strat.is_empty() => KIND_F32,
        (Some(_), _) => KIND_PACKED,
        (None, _) => KIND_F32,
    };
    put(out, kind);
    put(out, a.player as u32);
    put(out, actions as u32);
    put(out, hands as u32);
    let aux = aux.filter(|_| kind != KIND_STRATEGY16);
    let acc = aux.is_some_and(|x| !x.acc.is_empty());
    put(out, u32::from(a.locked) | u32::from(a.strategy_lock().is_some()) << 1 | u32::from(aux.is_some()) << 2 | u32::from(acc) << 3 | u32::from(free.is_some()) << 4 | u32::from(a.frozen().is_some()) << 5);
    match kind {
        KIND_F32 if a.packed.is_some() => {
            // 8-bit: the decoded regrets, and as the sums the decoded sums (storage compact_avg, `has_sums8`) or, with
            // none held, the regrets again (the last iterate is the answer).
            let pk = a.packed.as_ref().unwrap();
            let mut r = vec![0.0f32; pk.entries()];
            pk.load_regrets(&mut r);
            put_f32s(out, &r);
            if pk.has_sums8() {
                let mut s = vec![0.0f32; pk.entries()];
                pk.load_strat(&mut s);
                put_f32s(out, &s);
            } else {
                if !pk.is_fp8() {
                    r.iter_mut().for_each(|x| *x = x.max(0.0));
                }
                put_f32s(out, &r);
            }
        }
        KIND_F32 => {
            // Low memory: one array is held (the regrets, or parked in `strat_sum`); it is both
            // the regrets and the sums of its last iterate. A normal save of that.
            let r = if a.regrets.is_empty() { &a.strat_sum } else { &a.regrets };
            let clipped: Vec<f32>;
            let s = if a.strat_sum.is_empty() {
                clipped = a.regrets.iter().map(|x| x.max(0.0)).collect();
                &clipped
            } else {
                &a.strat_sum[..]
            };
            put_f32s(out, r);
            put_f32s(out, s);
        }
        KIND_PACKED => {
            let p = a.packed.as_ref().unwrap();
            put_f32s(out, &[p.regret_scale, p.strat_scale]);
            put_u16s(out, p.regrets.iter().map(|&r| r as u16));
            put_u16s(out, p.strat.iter().copied());
        }
        _ => {
            let sums: Vec<f32> = match &a.packed {
                // `sums` gives the floored regrets of 8-bit rows, and of 16-bit ones without sums (a last iterate).
                Some(p) if p.is_fp8() || p.strat.is_empty() => a.sums().into_owned(),
                Some(p) => p.strat.iter().map(|&s| f32::from(s)).collect(),
                // Low memory, not parked, holds no sums: `sums` gives the regrets floored at 0 (the last iterate).
                None => a.sums().into_owned(),
            };
            put_u16s(out, quantize(&average(&sums, actions, hands), actions, hands));
        }
    }
    if let Some(lock) = a.strategy_lock() {
        put_f32s(out, &lock.strategy);
        put_mask(out, &lock.mask);
    }
    if let Some(x) = aux {
        put_f32s(out, &x.pred);
        put_f32s(out, &x.acc);
    }
    match free {
        // (His average, as the record's own: the accuracy of a trusted read is measured against it.)
        Some((_, s)) if kind == KIND_STRATEGY16 => put_u16s(out, quantize(&average(s, actions, hands), actions, hands)),
        Some((r, s)) => {
            put_f32s(out, r);
            put_f32s(out, s);
        }
        None => {}
    }
    if let Some(mask) = a.frozen() {
        put_mask(out, mask);
    }
}

fn put_mask(out: &mut Vec<u8>, mask: &[bool]) {
    let mut words = vec![0u32; mask.len().div_ceil(32)];
    for (h, _) in mask.iter().enumerate().filter(|(_, m)| **m) {
        words[h / 32] |= 1 << (h % 32);
    }
    words.into_iter().for_each(|w| put(out, w));
}

fn planes(words: &[u8]) -> Vec<u8> {
    let n = words.len() / 4;
    let mut out = vec![0u8; words.len()];
    for (i, w) in words.chunks_exact(4).enumerate() {
        for b in 0..4 {
            out[b * n + i] = w[b];
        }
    }
    out
}

fn unplanes(p: &[u8]) -> Vec<u8> {
    let n = p.len() / 4;
    let mut out = vec![0u8; p.len()];
    for i in 0..n {
        for b in 0..4 {
            out[4 * i + b] = p[b * n + i];
        }
    }
    out
}

/// Writes `game` with `settings` (JSON text the caller rebuilds the game from).
pub fn save<W: Write + Seek>(game: &Game, settings: &str, mut w: W, options: Options) -> Result<(), String> {
    use rayon::prelude::*;
    let settings: serde_json::Value = serde_json::from_str(settings).map_err(|e| format!("settings: {e}"))?;
    let inst = instances(game);
    let list = decisions(game, &inst);
    // (Bets lie a ten-thousandth of a chip apart at least and a name has six decimals; an all-in can come nearer to a bet than that.)
    let twice = |a: &crate::tree::ActionNode| {
        let names: Vec<String> = a.actions.iter().map(|x| crate::line::name_of(x, 0.0)).collect();
        (1..names.len()).any(|i| names[..i].contains(&names[i]))
    };
    if let Some((line, _)) = list.iter().find(|(_, a)| twice(a)) {
        return Err(format!("two bets have one name after the line '{line}': they differ by less than a millionth of a chip. Take one of the sizes out, or round the stacks"));
    }
    let kept = predictions(game);
    let free = game.trust_rows();
    let mut groups = Vec::new();
    let (mut start, mut size) = (0usize, 0usize);
    for (i, (_, a)) in list.iter().enumerate() {
        size += 8 * a.regrets.len().max(a.packed.as_ref().map_or(0, |p| p.entries())) + 32;
        if size >= options.chunk_bytes {
            groups.push((start, i + 1));
            start = i + 1;
            size = 0;
        }
    }
    if start < list.len() {
        groups.push((start, list.len()));
    }
    let compress = |&(a, b): &(usize, usize)| -> Result<(Vec<u8>, Vec<(u32, u32)>, u32), String> {
        let mut raw = Vec::new();
        let mut places = Vec::new();
        for (i, (_, node)) in list[a..b].iter().enumerate() {
            let at = raw.len();
            record(node, kept.get(a + i).copied().flatten(), free.get(a + i).copied().flatten(), options.precision, &mut raw);
            places.push((at as u32, (raw.len() - at) as u32));
        }
        let stored = stored::pack(&planes(&raw), options.level)?;
        Ok((stored, places, raw.len() as u32))
    };
    let meta = serde_json::json!({
        "format": "theta-save", "kind": "postflop",
        "precision": if options.precision == Precision::F32 { "f32" } else { "strategy16" },
        "decisions": list.len(), "chunks": groups.len(), "planes": true,
        "isomorphic": game.is_isomorphic(), "compressed": game.is_compressed(), "iteration": game.iteration,
        "writer": concat!("theta-postflop ", env!("CARGO_PKG_VERSION")),
        "settings": settings,
    });
    let mut meta = meta;
    // How the game was built ([`Built`], read by whoever opens the file). A new storage or tree shape gets its word here, a row in the
    // round-trip test (theta-study `spots/round_trip_tests.rs`) and a file in its fixtures (docs/reference/saves.md).
    // Everything by its name, also what is the default today: a file leaves nothing to the defaults of the day it is opened.
    let storage = game.storage_name();
    meta["storage"] = storage.into();
    meta["written_as"] = match (options.precision, storage) {
        (Precision::Strategy16, _) => "average strategies in 16 bits",
        (_, "16bit") => "16-bit regrets and sums with their scales",
        (_, "compact" | "compact_avg") => "the f32 numbers the storage's codes stand for",
        _ => "f32 regrets and sums",
    }
    .into();
    meta["dead_rivers"] = game.has_dead_rivers().into();
    // None: no averages (nothing solved yet, or a last iterate).
    // Nor where the averages are of no power of t: Pio's algorithms, the predictive variants (the weight of a .cfr's note, too).
    let averages = game.iteration > 0 && !["low_memory", "compact"].contains(&storage) && pio(&meta["settings"]).is_none() && game.kernel_options().variant.averaging().is_some();
    meta["averaging"] = serde_json::json!(averages.then(|| game.averaging()));
    // Without it a nodelock nobody solved yet went on, opened again, on averages of the game before it.
    meta["averages_restart"] = game.averages_restart().into();
    // The bonuses on actions (`Game::set_incentives`), by decision.
    let bonuses = |(line, a): &(String, &crate::tree::ActionNode)| Some(serde_json::json!({"line": line, "per_action": a.incentives()?}));
    // The trusted read (`Game::set_trust`), `hero` by his place in the order the players act.
    meta["trusted_read"] = game.trust().map_or("none".into(), |(hero, trust)| {
        serde_json::json!({"hero": hero, "trust": trust})
    });
    meta["incentives"] = list.iter().filter_map(bonuses).collect();
    meta["game"] = named(game, &meta["settings"]);
    // How it is solved: what a solve that goes on goes by. (A report has these words in `game`.)
    meta["method"] = METHOD.iter().map(|k| (k.to_string(), meta["game"].as_object_mut().and_then(|g| g.remove(*k)).unwrap_or_default())).collect::<serde_json::Map<_, _>>().into();
    if let Some(s) = meta["settings"].as_object_mut() {
        // (In the game's words now.)
        ["payoffs", "mode", "table"].iter().for_each(|k| drop(s.remove(*k)));
    }
    game.notes.write(&mut meta, options.precision == Precision::Strategy16);
    meta["layout"] = layout(game, options.precision);
    meta["fingerprint"] = with_the_list(&fingerprint(game, &list), &meta["settings"]["inputs"]).into();
    if let Some((_, solve)) = game.strategies_of.as_ref().filter(|(at, _)| *at == game.iteration) {
        // Read from a small file and not solved since: the names are those of the solve the strategies came from.
        if options.precision == Precision::F32 {
            meta["written_as"] = "strategies alone, as f32 sums: no regrets of a solve".into();
        }
        for k in ["storage", "averaging"] {
            meta[k] = solve[k].clone();
        }
        for k in ["algorithm", "answer", "pruning"] {
            meta["method"][k] = solve[k].clone();
        }
    }
    let more = meta["settings"].as_object_mut().and_then(|s| s.remove("summary")).unwrap_or_default();
    let summary = serde_json::to_vec(&stored::summary(&meta, &more)).map_err(|e| e.to_string())?;
    let io = |e: std::io::Error| e.to_string();
    let mut offset = stored::header::begin(&mut w, &summary)?;
    let mut table = Vec::new();
    let mut index = Vec::new();
    let mut paths = list.iter().map(|(p, _)| p);
    // Compressed in parallel a batch at a time and written in order, so memory holds one batch of chunks, not the
    // whole file (a 14.5 M-node flop tree's file did not fit in memory; the bytes written are the same).
    let batch = 4 * rayon::current_num_threads().max(1);
    let mut c = 0usize;
    for group in groups.chunks(batch) {
        let chunks: Vec<Result<Chunk, String>> = group.par_iter().map(compress).collect();
        for chunk in chunks {
            let (stored, places, raw_len) = chunk?;
            w.write_all(&stored).map_err(io)?;
            table.extend(offset.to_le_bytes());
            table.extend((stored.len() as u32).to_le_bytes());
            table.extend(raw_len.to_le_bytes());
            offset += stored.len() as u64;
            for (at, len) in places {
                let path = paths.next().unwrap();
                index.extend((c as u32).to_le_bytes());
                index.extend(at.to_le_bytes());
                index.extend(len.to_le_bytes());
                index.extend((path.len() as u16).to_le_bytes());
                index.extend(path.as_bytes());
            }
            c += 1;
        }
    }
    let meta = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    let mut dir = Vec::new();
    dir.extend((meta.len() as u32).to_le_bytes());
    dir.extend(&meta);
    dir.extend(&table);
    dir.extend(&index);
    let dir = stored::pack(&dir, 9)?;
    stored::header::end(&mut w, stored::header::TWO_PLAYERS, &summary, offset, &dir, &game.notes.remarks)
}

/// How the records lie in the file, in the file's own words: another program can read it by them (the bytes are in this module's comment).
fn layout(game: &Game, precision: Precision) -> serde_json::Value {
    use serde_json::json;
    let hands = |p: usize| game.t.hands[p].iter().map(|&(a, b)| format!("{}{}", crate::cards::card_str(a), crate::cards::card_str(b))).collect::<Vec<_>>().join(" ");
    let numbers = if precision == Precision::Strategy16 {
        json!(["strategy: u16 fractions of 65535, two a word, the first in the low half"])
    } else if game.is_compressed() {
        json!(["regret_scale: f32", "sum_scale: f32", "regrets: i16, two a word, value = code x regret_scale / 32767", "sums: u16, two a word, value = code x sum_scale / 65535"])
    } else {
        json!(["regrets: f32", "sums: f32"])
    };
    json!({
        "chunks": "zstd frames behind the summary; each a run of records as byte planes: every first byte of the 32-bit little-endian words, then every second, third and fourth",
        "directory": "zstd frame at the header's offset: length of the meta (u32), the meta, per chunk offset (u64), stored and raw length (u32), per record chunk, offset, length (u32), path length (u16), path",
        "record": ["kind: 1 f32, 2 16-bit, 3 strategies", "player", "actions", "hands", "flags: 1 node locked, 2 strategy lock follows, 4 predictions follow, 8 steps follow, 16 a trusted read's free player follows, 32 hands that do not learn follow"],
        "numbers": numbers,
        "after_the_numbers": ["2: lock strategy (f32) and a bit per hand", "4: predictions (f32)", "8: steps (f32, 2 x hands)", "16: his regrets and sums (f32; strategies alone: his strategy, u16)", "32: a bit per hand"],
        "order": "by action, then by hand; facing a bet: fold, call, raises from small to large; else check, then bets from small to large",
        "answer": "the average strategy: a hand's sums divided by their total",
        "paths": "a line of play, empty at the root: x check, c call, f fold, bN a bet or raise to N chips on this street (an all-in too), joined by -; /7h a card, which begins the next street",
        "players": ["out of position", "in position"],
        "hands": [hands(0), hands(1)],
    })
}

/// A line of a file's settings as the engine's operations name it.
pub fn own_name(line: &str) -> Result<String, String> {
    crate::line::from_file(line).map_err(|e| theta_runtime::fault::said::file_unreadable("This file").text(format!("a line of the file cannot be read: {e}")))
}

/// The one of Pio's algorithms the settings name; None: theta's own.
fn pio(settings: &serde_json::Value) -> Option<&str> {
    settings["spot"]["algorithm"].as_str().filter(|a| *a != "theta").map(|a| if a == "auto" { "pio_auto" } else { a })
}

impl Game {
    /// The engine's own name of a decision a file names by `line`: the names its operations look it up with (`tree::child_id`).
    fn name_of_line(&self, line: &str) -> Result<String, String> {
        let mut node = &self.root;
        let mut name = String::from("r:0");
        let mut street = None;
        for t in line.split('-').filter(|t| !t.is_empty()) {
            let missing = || format!("no '{t}' in the line '{line}'");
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
        let inst = instances(self);
        decisions(self, &inst).into_iter().filter(|(_, a)| a.incentives().is_some()).filter_map(|(p, _)| self.name_of_line(&p).ok()).collect()
    }
}

/// The words of `method`: the variant of CFR or Pio's algorithm by the name a call gives it, regrets left out while they are far below 0, whether the
/// answer is the average or the last iterate.
const METHOD: [&str; 3] = ["algorithm", "pruning", "answer"];

/// The game in words, for a reader who does not know theta's defaults. Nothing opens a file by it: the settings do, and [`Built`].
/// `settings.payoffs` is the payoff model spelled out by the caller (this crate knows its values only).
pub fn named(game: &Game, settings: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    let c = &game.cfg;
    let cards = |b: &[crate::cards::Card]| b.iter().map(|&x| crate::cards::card_str(x)).collect::<String>();
    let menu = |s: &crate::tree::StreetSizes| json!({"bet_pct": s.bet, "raise_pct": s.raise, "reraise_pct": s.reraise, "donk_pct": s.donk, "allin": s.allin});
    let rules: Vec<_> = c.runout.rules.iter().map(|r| {
        let dealt: Vec<_> = r.cards.iter().map(|x| x.map(crate::cards::card_str)).collect();
        let street = ["flop", "turn", "river"][r.street.min(2)];
        json!({"street": street, "cards": dealt, "line": r.line, "spr": r.spr, "players": [r.sizes[0].as_ref().map(menu), r.sizes[1].as_ref().map(menu)]})
    }).collect();
    let k = game.kernel_options();
    let equity = Some(&settings["payoffs"]).filter(|p| p.is_object()).unwrap_or(&settings["spot"]["equity"]);
    json!({
        "players": 2, "board": cards(&c.board), "pot": c.pot, "effective_stack": c.eff_stack,
        // The players' own stacks and the others' at the table, which tournament payoffs go by (`settings.table`, the caller's).
        "table": if settings["table"].is_object() { settings["table"].clone() } else { "none".into() },
        "bets": c.sizes.iter().map(|p| json!({"flop": menu(&p[0]), "turn": menu(&p[1]), "river": menu(&p[2])})).collect::<Vec<_>>(),
        "runout_rules": rules, "bets_and_raises_per_street": c.cap, "chip_unit": c.chip_unit, "allin_threshold": c.allin_threshold, "allin_commit": c.allin_commit,
        "caps": {"max_bet": c.caps.max_bet, "max_bet_total": c.caps.max_bet_total, "max_raises": c.caps.max_raises, "bet_increment": c.caps.bet_increment, "min_bet": c.caps.min_bet},
        "rake": {"fraction": game.rake_fraction, "cap": Some(game.rake_cap).filter(|x| x.is_finite()), "folds": game.rake_folds},
        "payoffs": if equity.is_object() { equity.clone() } else { json!({"model": if game.payoff.is_some() { "table" } else { "chip_ev" }}) },
        "bunching": game.bunching().map_or("none".into(), |b| format!("{:?}", b.method).to_lowercase()),
        "mode": settings["mode"], "algorithm": pio(settings).unwrap_or(k.variant.name()), "pruning": k.prune.is_some(), "answer": if k.last_iterate { "last iterate" } else { "average" },
    })
}

/// How the game in a file was built: what an opener builds before it puts the numbers in, whatever today's settings, device or memory
/// would choose (docs/reference/saves.md, "The opening order").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Built {
    /// Suit-isomorphic cards left out, dead-card rivers merged (`Mirror`s of either kind make a tree "isomorphic").
    pub isomorphic: bool,
    pub dead_rivers: bool,
    /// [`Game::storage_name`]. None: a file for viewing (`Strategy16`), which goes into any.
    pub storage: Option<&'static str>,
    /// Whether the rows are averages with the regrets they came from: the storages without sums cannot hold them.
    pub averages: bool,
    /// Strategies alone, for viewing, or nothing solved yet: any storage holds them.
    pub anywhere: bool,
}

/// The storages by name, as postflop_solve's `storage` calls them (`low_memory`: f32 without sums).
pub const STORAGES: [&str; 5] = ["f32", "low_memory", "16bit", "compact", "compact_avg"];

impl Game {
    /// Which of [`STORAGES`] this game keeps its numbers in.
    pub fn storage_name(&self) -> &'static str {
        fn no_sums(n: &Node) -> bool {
            match n {
                // (A parked last iterate has its regrets in the sums' place.)
                Node::Action(a) => a.packed.is_none() && (a.strat_sum.is_empty() || a.regrets.is_empty()),
                Node::Chance(c) => c.built_children().iter().any(no_sums),
                _ => false,
            }
        }
        if self.is_compressed() {
            "16bit"
        } else if self.is_compact() {
            if self.has_compact_sums() { "compact_avg" } else { "compact" }
        } else if no_sums(&self.root) {
            "low_memory"
        } else {
            "f32"
        }
    }
}

/// A postflop save's directory; [`Index::decision`] reads one decision's chunk.
pub struct Index {
    /// The meta, with `settings` (what the game is rebuilt from), `isomorphic`, `compressed`,
    /// `iteration`, `precision`.
    pub meta: serde_json::Value,
    /// Decision paths in file order.
    pub paths: Vec<String>,
    chunks: Vec<(u64, u32, u32)>,
    places: Vec<(u32, u32, u32)>,
    cache: Option<(u32, Vec<u8>)>,
    /// The user's own text and tags; or why they cannot be read.
    pub remarks: Result<stored::header::Remarks, String>,
}

/// One decision as stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub player: usize,
    pub actions: usize,
    pub hands: usize,
    pub locked: bool,
    /// Regrets and strategy sums (`F32`), or `None` for the other kinds.
    pub regrets: Option<Vec<f32>>,
    pub strat_sum: Option<Vec<f32>>,
    /// Packed storage: scales, regrets, sums.
    pub packed: Option<(f32, f32, Vec<i16>, Vec<u16>)>,
    /// The average strategy (`actions x hands`), for every kind.
    pub strategy: Vec<f32>,
    pub lock: Option<NodeLock>,
    /// The predictive variants' predictions (`actions x hands`) and the adaptive step's sums (`2 x hands`); empty
    /// where the file has none.
    pub pred: Vec<f32>,
    pub acc: Vec<f32>,
    /// The free villain's regrets and sums (`actions x hands` each) of a trusted read, at his decisions.
    pub free: Free<Vec<f32>>,
    /// The hands that do not learn.
    pub frozen: Option<Vec<bool>>,
}

impl Decision {
    /// An f32 record of a last iterate (low memory, the compact storage): its sums are its regrets floored at 0.
    fn last_iterate(&self) -> bool {
        match (&self.regrets, &self.strat_sum) {
            (Some(r), Some(s)) => r.len() == s.len() && r.iter().zip(s).all(|(x, y)| x.max(0.0) == *y),
            _ => false,
        }
    }
}

impl Index {
    /// The trusted read the game was solved with: the player who trusts it (0 OOP, 1 IP) and how much.
    pub fn trusted_read(&self) -> Result<Option<(usize, f64)>, String> {
        let t = &self.meta["trusted_read"];
        if t == "none" {
            return Ok(None);
        }
        match (t["hero"].as_u64(), t["trust"].as_f64()) {
            (Some(hero @ 0..=1), Some(p)) => Ok(Some((hero as usize, p))),
            _ => Err(theta_runtime::fault::said::file_unreadable("This file").text("the file's trusted read cannot be read")),
        }
    }

    /// Whether the file holds strategies and no regrets: written small, or such a file saved again in f32.
    pub fn strategies_only(&self) -> bool {
        self.meta["contents"] == "strategy"
    }

    /// The storage it was solved in, one of [`STORAGES`].
    pub fn storage(&self) -> &str {
        self.meta["storage"].as_str().unwrap_or_default()
    }

    /// The decisions with bonuses on their actions.
    pub fn bonuses(&self) -> Vec<&str> {
        self.meta["incentives"].as_array().into_iter().flatten().filter_map(|b| b["line"].as_str()).collect()
    }

    /// The averaging weight's exponent the file's averages were built with (`solver::averaging`). None: it holds no averages (nothing solved yet, a
    /// last iterate), or averages of no power of t.
    pub fn averaging(&self) -> Option<u8> {
        self.meta["averaging"].as_u64().filter(|_| self.meta["iteration"] != 0).map(|g| g as u8)
    }

    /// How it was solved: the name of the variant of CFR or of Pio's algorithm, and whether regrets far below 0 are left out.
    pub fn method(&self) -> (&str, bool) {
        (self.meta["method"]["algorithm"].as_str().unwrap_or_default(), self.meta["method"]["pruning"] == true)
    }

    /// How the game was built, as the file says.
    pub fn built(&self) -> Result<Built, String> {
        let viewing = self.strategies_only();
        let name = self.meta["storage"].as_str().unwrap_or_default();
        let storage = *STORAGES.iter().find(|s| **s == name).ok_or_else(|| {
            theta_runtime::fault::said::file_version(Some(true)).text(format!("the file's storage {name:?} is not one this Theta knows: a newer version made it; update Theta"))
        })?;
        let anywhere = viewing || self.meta["iteration"] == 0;
        let averages = !anywhere && !["low_memory", "compact"].contains(&storage);
        Ok(Built { isomorphic: self.meta["isomorphic"] == true, dead_rivers: self.dead_rivers(), storage: (!viewing).then_some(storage), averages, anywhere })
    }

    pub fn read<R: Read + Seek>(r: &mut R) -> Result<Index, String> {
        use stored::header;
        let (header, _) = header::Header::read(r)?;
        header.expect(header::TWO_PLAYERS)?;
        let remarks = header.remarks(r);
        let dir = stored::directory(r, &header)?;
        let (meta, mut c) = stored::words(&dir)?;
        let mut take = |n: usize| -> Result<&[u8], String> {
            let (h, t) = c.split_at_checked(n).ok_or("the directory ends early")?;
            c = t;
            Ok(h)
        };
        theta_runtime::file_notes::needs(&meta)?;
        // What opening goes by: nothing of it is guessed below where a file leaves it out.
        let there: [(&str, fn(&serde_json::Value) -> bool); 10] = [
            ("contents", |v| v == "full" || v == "strategy"),
            ("storage", |v| v.is_string()),
            ("isomorphic", |v| v.is_boolean()),
            ("dead_rivers", |v| v.is_boolean()),
            ("iteration", |v| v.is_u64()),
            ("averages_restart", |v| v.is_boolean()),
            ("averaging", |v| v.is_null() || v.as_u64().is_some_and(|g| g <= 16)),
            ("incentives", |v| v.is_array()),
            ("trusted_read", |v| !v.is_null()),
            ("method", |v| v["algorithm"].is_string() && v["pruning"].is_boolean()),
        ];
        if let Some((k, _)) = there.iter().find(|(k, is)| meta.get(*k).is_none_or(|v| !is(v))) {
            return Err(theta_runtime::fault::said::file_unreadable("This file").text(format!("the file does not say its {k}, or says it in a way this Theta cannot read: it is damaged")));
        }
        let n = meta["decisions"].as_u64().ok_or("meta has no decision count")? as usize;
        let m = meta["chunks"].as_u64().ok_or("meta has no chunk count")? as usize;
        let mut chunks = Vec::with_capacity(m.min(dir.len() / 16));
        for _ in 0..m {
            let e = take(16)?;
            chunks.push((
                u64::from_le_bytes(e[..8].try_into().unwrap()),
                u32::from_le_bytes(e[8..12].try_into().unwrap()),
                u32::from_le_bytes(e[12..16].try_into().unwrap()),
            ));
        }
        let (mut places, mut paths) = (Vec::with_capacity(n.min(dir.len() / 14)), Vec::with_capacity(n.min(dir.len() / 14)));
        for _ in 0..n {
            let e = take(14)?;
            let word = |i: usize| u32::from_le_bytes(e[i..i + 4].try_into().unwrap());
            places.push((word(0), word(4), word(8)));
            let plen = u16::from_le_bytes([e[12], e[13]]) as usize;
            let line = std::str::from_utf8(take(plen)?).map_err(|_| "a line is not UTF-8")?;
            paths.push(line.into());
        }
        stored::in_order(&chunks, &places, None)?;
        Ok(Index { meta, paths, chunks, places, cache: None, remarks })
    }

    /// Whether the file was saved from a game with dead-card rivers (`Game::has_dead_rivers`).
    pub fn dead_rivers(&self) -> bool {
        self.meta["dead_rivers"] == true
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
    pub fn decision<R: Read + Seek>(&mut self, r: &mut R, i: usize) -> Result<Decision, String> {
        let &(chunk, at, len) = self.places.get(i).ok_or_else(|| format!("the file has {} decisions", self.places.len()))?;
        if self.cache.as_ref().is_none_or(|(c, _)| *c != chunk) {
            let &(offset, stored_len, raw_len) = self.chunks.get(chunk as usize).ok_or("a decision points to a missing chunk")?;
            let stored = stored::read_at(r, offset, stored_len.into()).map_err(|e| format!("the file ends early: {e}"))?;
            self.cache = Some((chunk, decode_chunk(&stored, raw_len)?));
        }
        let raw = &self.cache.as_ref().unwrap().1;
        parse(stored::part(raw, at, len).ok_or("a decision points outside its chunk")?)
    }

    /// The decisions of the chunks from `lo` on that are decompressed side by side ([`stored::together`]), in file order; the file index of the first,
    /// and the chunk after them. Read in turn they take the memory of one batch, not of the file (`install` of a 14.5 M-node tree read every decision
    /// into memory first).
    fn batch<R: Read + Seek>(&self, r: &mut R, lo: usize) -> Result<(usize, Vec<Decision>, usize), String> {
        use rayon::prelude::*;
        let hi = stored::together(&self.chunks, lo, rayon::current_num_threads())?;
        let mut stored = Vec::with_capacity(hi - lo);
        for &(offset, len, _) in &self.chunks[lo..hi] {
            stored.push(stored::read_at(r, offset, len.into()).map_err(|e| format!("the file ends early: {e}"))?);
        }
        let raws: Vec<Result<Vec<u8>, String>> = stored.par_iter().zip(self.chunks[lo..hi].par_iter()).map(|(b, &(_, _, raw))| decode_chunk(b, raw)).collect();
        let raws = raws.into_iter().collect::<Result<Vec<_>, _>>()?;
        // Decisions are written chunk by chunk: those of this batch are contiguous.
        let first = self.places.partition_point(|&(c, _, _)| (c as usize) < lo);
        let mut out = Vec::new();
        for &(c, at, len) in self.places[first..].iter().take_while(|&&(c, _, _)| (c as usize) < hi) {
            let raw = (c as usize).checked_sub(lo).and_then(|c| raws.get(c)).ok_or("the decisions are not in the order of their chunks")?;
            out.push(parse(stored::part(raw, at, len).ok_or("a decision points outside its chunk")?)?);
        }
        Ok((first, out, hi))
    }

    /// Every decision, chunks decompressed side by side.
    pub fn all<R: Read + Seek>(&self, r: &mut R) -> Result<Vec<Decision>, String> {
        use rayon::prelude::*;
        let mut stored = Vec::with_capacity(self.chunks.len());
        for &(offset, len, _) in &self.chunks {
            stored.push(stored::read_at(r, offset, len.into()).map_err(|e| format!("the file ends early: {e}"))?);
        }
        let raws: Vec<Result<Vec<u8>, String>> =
            stored.par_iter().zip(self.chunks.par_iter()).map(|(b, &(_, _, raw))| decode_chunk(b, raw)).collect();
        let raws = raws.into_iter().collect::<Result<Vec<_>, _>>()?;
        self.places
            .iter()
            .map(|&(c, at, len)| {
                let raw = raws.get(c as usize).ok_or("a decision points to a missing chunk")?;
                parse(stored::part(raw, at, len).ok_or("a decision points outside its chunk")?)
            })
            .collect()
    }
}

fn decode_chunk(stored: &[u8], raw_len: u32) -> Result<Vec<u8>, String> {
    Ok(unplanes(&stored::unpack(stored, raw_len.into(), stored::CHUNK_MAX)?))
}

/// `actions` times `hands` of a record, which has two bytes for each at the least.
pub(crate) fn entries(rec: &[u8], actions: usize, hands: usize) -> Result<usize, String> {
    actions.checked_mul(hands).filter(|n| actions > 0 && hands <= rec.len() && *n <= rec.len()).ok_or_else(|| "a decision record ends early".into())
}

/// A part of a record this program does not know is a newer one's, and is not left out without a word.
pub(crate) fn known_parts(flags: u32, known: u32) -> Result<(), String> {
    if flags & !known != 0 {
        return Err(theta_runtime::fault::said::file_version(Some(true)).text("the file has numbers this Theta does not know: update Theta"));
    }
    Ok(())
}

pub(crate) const TOO_LONG: &str = "a decision record goes on after its end";

fn parse(rec: &[u8]) -> Result<Decision, String> {
    let mut c = rec;
    let mut word = || -> Result<u32, String> {
        let (h, t) = c.split_at_checked(4).ok_or("a decision record ends early")?;
        c = t;
        Ok(u32::from_le_bytes(h.try_into().unwrap()))
    };
    let (kind, player, actions, hands, flags) = (word()?, word()? as usize, word()? as usize, word()? as usize, word()?);
    known_parts(flags, 63)?;
    let n = entries(rec, actions, hands)?;
    let mut floats = |k: usize| -> Result<Vec<f32>, String> { (0..k).map(|_| word().map(f32::from_bits)).collect() };
    let mut d = Decision { player, actions, hands, locked: flags & 1 != 0, regrets: None, strat_sum: None, packed: None, strategy: Vec::new(), lock: None, pred: Vec::new(), acc: Vec::new(), free: None, frozen: None };
    let halves = |words: Vec<f32>, k: usize| -> Vec<u16> {
        words.iter().flat_map(|w| {
            let b = w.to_bits();
            [b as u16, (b >> 16) as u16]
        }).take(k).collect()
    };
    match kind {
        KIND_F32 => {
            let r = floats(n)?;
            let s = floats(n)?;
            d.strategy = average(&s, actions, hands);
            d.regrets = Some(r);
            d.strat_sum = Some(s);
        }
        KIND_PACKED => {
            let scales = floats(2)?;
            let r: Vec<i16> = halves(floats(n.div_ceil(2))?, n).into_iter().map(|v| v as i16).collect();
            let s = halves(floats(n.div_ceil(2))?, n);
            d.strategy = average(&s.iter().map(|&v| f32::from(v)).collect::<Vec<_>>(), actions, hands);
            d.packed = Some((scales[0], scales[1], r, s));
        }
        KIND_STRATEGY16 => {
            let q = halves(floats(n.div_ceil(2))?, n);
            d.strategy = q.iter().map(|&v| f32::from(v) / 65535.0).collect();
        }
        k => return Err(format!("a decision record of unknown kind {k}")),
    }
    if flags & 2 != 0 {
        let strategy = floats(n)?;
        let words = floats(hands.div_ceil(32))?;
        let mask = (0..hands).map(|h| words[h / 32].to_bits() >> (h % 32) & 1 == 1).collect();
        d.lock = Some(NodeLock { strategy, mask });
    }
    if flags & 4 != 0 {
        d.pred = floats(n)?;
    }
    if flags & 8 != 0 {
        d.acc = floats(2 * hands)?;
    }
    if flags & 16 != 0 {
        d.free = Some(if kind == KIND_STRATEGY16 {
            let s: Vec<f32> = halves(floats(n.div_ceil(2))?, n).into_iter().map(|v| f32::from(v) / 65535.0).collect();
            (vec![0.0; n], s)
        } else {
            (floats(n)?, floats(n)?)
        });
    }
    if flags & 32 != 0 {
        let words = floats(hands.div_ceil(32))?;
        d.frozen = Some((0..hands).map(|h| words[h / 32].to_bits() >> (h % 32) & 1 == 1).collect());
    }
    if !c.is_empty() {
        return Err(TOO_LONG.into());
    }
    Ok(d)
}

/// One saved decision into a node's own rows (its arenas), so a loaded game keeps the built layout.
fn install_one(a: &mut crate::tree::ActionNode, mut d: Decision, twins: Option<&crate::twins::TwinTable>) {
    a.locked = d.locked;
    a.set_strategy_lock(d.lock.take());
    a.set_frozen(d.frozen.take());
    // A decision without sums (low memory, the compact storage's rows; unparked by `install`) answers with the regret
    // match of its regrets: they get the file's answer, the regrets of a last-iterate file (its sums are its regrets
    // floored at 0) or else the file's average strategy, whose regret match is itself (8-bit rows: to their 4
    // significant bits; of the other files they take only last-iterate ones, `install` refuses the others).
    let no_sums = match a.packed.as_deref() {
        Some(pk) => pk.strat.is_empty(),
        None => a.strat_sum.is_empty() && !a.regrets.is_empty(),
    };
    let (player, board) = (a.player, a.board);
    if no_sums {
        let answer = match &d.regrets {
            Some(r) if d.last_iterate() => r,
            _ => &d.strategy,
        };
        match a.packed.as_deref_mut() {
            // `store`: a compact save's decoded codes come back as the same codes.
            Some(pk) if pk.is_fp8() => pk.store(answer, answer),
            // 16-bit rows held without sums (`store` would give them some, which nothing then updates).
            Some(pk) => {
                pk.store_regrets(answer, 0);
                if let Some(t) = twins {
                    t.round_alike(player, &board, pk, answer, answer);
                }
            }
            None => a.regrets.assign(answer),
        }
        return;
    }
    let sixteen = a.packed.as_ref().is_some_and(|p| !p.is_fp8());
    // Into the game's own rows (its arenas), so a loaded game keeps the built layout.
    match (d.regrets, d.strat_sum, d.packed) {
        // 16-bit rows of a 16-bit record: its codes as they are.
        (_, _, Some((rs, ss, r, s))) if sixteen => {
            let pk = a.packed.as_deref_mut().expect("checked");
            pk.regrets.assign(&r);
            pk.strat.assign(&s);
            pk.regret_scale = rs;
            pk.strat_scale = ss;
        }
        // A 16-bit record into f32 rows (or 8-bit rows with sums): decoded (`Packed::load_regrets` / `load_strat`).
        (_, _, Some((rs, ss, r, s))) => {
            let mut pk = crate::tree::Packed::new16(r.as_slice().into(), s.as_slice().into());
            (pk.regret_scale, pk.strat_scale) = (rs, ss);
            let (mut r, mut s) = (vec![0f32; r.len()], vec![0f32; s.len()]);
            pk.load_regrets(&mut r);
            pk.load_strat(&mut s);
            store_numbers(a, &r, &s, twins);
        }
        // An f32 record into 16-bit rows: the regrets encoded, and as the sums the average strategy (each hand's row
        // sums to 1), since 16 bits of the row's largest raw sum lose the hands of small reach.
        (Some(r), Some(_), _) if sixteen => store_numbers(a, &r, &d.strategy, twins),
        (Some(r), Some(s), _) => store_numbers(a, &r, &s, twins),
        _ => {
            // 16-bit strategies: the average strategy as sums, no regrets.
            let zeros = vec![0f32; d.strategy.len()];
            store_numbers(a, &zeros, &d.strategy, twins);
        }
    }
}

/// Regrets and sums into a decision with sums, in its storage.
fn store_numbers(a: &mut crate::tree::ActionNode, r: &[f32], s: &[f32], twins: Option<&crate::twins::TwinTable>) {
    let (player, board) = (a.player, a.board);
    match a.packed.as_deref_mut() {
        None => {
            a.regrets.assign(r);
            a.strat_sum.assign(s);
        }
        Some(pk) => {
            pk.store(r, s);
            if let Some(t) = twins.filter(|_| !pk.is_fp8()) {
                t.round_alike(player, &board, pk, r, s);
            }
        }
    }
}

/// Puts a file's numbers into `game`, which the caller built from [`Index::settings`] (with the
/// same isomorphism; another storage's numbers are converted, `install_one`). Fails, changing
/// nothing, unless every decision has the file's shape (path, player, actions, hands), or where
/// the compact storage's 8-bit rows cannot hold a file of average strategies.
pub fn install<R: Read + Seek>(game: &mut Game, r: &mut R) -> Result<Index, String> {
    let index = Index::read(r)?;
    install_from(game, r, index, false)
}

/// [`install`] of the strategies alone, to study a full file where its regrets do not fit: into any storage, as a file of strategies.
pub fn install_strategies<R: Read + Seek>(game: &mut Game, r: &mut R) -> Result<Index, String> {
    let mut index = Index::read(r)?;
    index.meta["contents"] = "strategy".into();
    install_from(game, r, index, true)
}

fn install_from<R: Read + Seek>(game: &mut Game, r: &mut R, index: Index, strategies: bool) -> Result<Index, String> {
    // The file's rows are read through this game's suit swaps from now on.
    game.verify_twins()?;
    // A parked low-memory game keeps its regrets in `strat_sum`: back where `install_one` looks for them.
    game.unpark_last_iterate();
    if index.meta["isomorphic"].as_bool() != Some(game.is_isomorphic()) {
        return Err("the file was saved from a game with the other isomorphism setting".into());
    }
    if index.dead_rivers() != game.has_dead_rivers() {
        return Err(format!(
            "the file was saved from a game with dead-card rivers {} (THETA_DEAD_RIVERS=0 turns them off); build the game with them {0} (Game::with_dead_rivers)",
            if index.dead_rivers() { "on" } else { "off" }
        ));
    }

    // Two passes over the file, a batch of chunks at a time: check every decision's shape (nothing is changed
    // unless all match), then install. Memory holds one batch of decisions, not the file.
    if index.places.windows(2).any(|w| w[1].0 < w[0].0) {
        return Err("the decisions are not in chunk order".into());
    }
    {
        // One list of the tree's decisions (paths and nodes) for both checks.
        let inst = instances(game);
        let nodes = decisions(game, &inst);
        // The rows are by place: another order of the hands would put them on other hands, and nothing below would see it.
        if index.meta["layout"]["hands"] != layout(game, Precision::F32)["hands"] {
            return Err(theta_runtime::fault::said::file_version(Some(true)).text("the file has its hands in another order than this Theta: update Theta"));
        }
        if nodes.len() != index.paths.len() || nodes.iter().zip(&index.paths).any(|((p, _), q)| p != q) {
            let i = nodes.iter().zip(&index.paths).take_while(|((p, _), q)| p == *q).count();
            let (theirs, ours) = (index.paths.get(i).map_or("none", String::as_str), nodes.get(i).map_or("none", |n| n.0.as_str()));
            return Err(theta_runtime::fault::said::file_tree().text(format!(
                "the file was solved on another tree ({} decisions) than its settings give today ({}): the first decision that differs is {theirs} in the file and {ours} today. Solve it again \
                 (postflop_load with resolve: true, from its settings)",
                index.paths.len(), nodes.len()
            )));
        }
        let here = with_the_list(&fingerprint(game, &nodes), &index.meta["settings"]["inputs"]);
        if index.meta["fingerprint"] != here {
            return Err(theta_runtime::fault::said::file_tree().text(theta_runtime::answers::another("game", &here, &index.meta["fingerprint"])));
        }
        let mut chunk = 0;
        while chunk < index.chunks.len() {
            let (first, batch, after) = index.batch(r, chunk)?;
            chunk = after;
            for (k, d) in batch.iter().enumerate() {
                let (path, a) = nodes.get(first + k).ok_or("the file has more decisions than the tree")?;
                if (a.player, a.actions.len(), hands_of(a)) != (d.player, d.actions, d.hands) {
                    return Err(theta_runtime::fault::said::file_tree().text(format!("the file was solved on another tree than its settings give today: the decision at {path} has {} actions and {} hands in the file, {} and {} today", d.actions, d.hands, a.actions.len(), hands_of(a))));
                }
                // Another storage's record goes in converted (`install_one`: a 16-bit record decoded into f32 rows,
                // an f32 one encoded into 16-bit rows), except into the compact storage's 8-bit river rows without
                // sums: they hold a last iterate to 4 significant bits, and a file of average strategies (an f32
                // record whose sums are not its floored regrets, a 16-bit one) would not show as saved. (A
                // Strategy16 file, for viewing, goes in to those 4 bits.)
                let average_file = !index.strategies_only() && (d.packed.is_some() || (d.regrets.is_some() && !d.last_iterate()));
                if a.packed.as_ref().is_some_and(|p| p.is_fp8() && !p.has_sums8()) && average_file {
                    return Err(format!(
                        "{path}: the file holds average strategies, the compact storage only a last iterate in 8 bits: open it with another storage"
                    ));
                }
            }
        }
    }
    if let Some(iteration) = index.meta["iteration"].as_u64() {
        game.iteration = iteration as u32;
        // The sums' averaging weight (none: the default's); `settle` starts the averages again if the game asks for another.
        game.set_averaging(Some(index.meta["averaging"].as_u64().map_or(crate::solver::averaging::DEFAULT, |g| g as u8)));
        game.set_averages_restart(index.meta["averages_restart"] == true);
    }
    game.strategies_of = index.strategies_only().then(|| {
        let (m, g) = (&index.meta, &index.meta["method"]);
        let solve = serde_json::json!({"storage": m["storage"], "averaging": m["averaging"], "algorithm": g["algorithm"], "answer": g["answer"], "pruning": g["pruning"]});
        (game.iteration, solve)
    });
    let mut pending: std::collections::VecDeque<Decision> = Default::default();
    let mut chunk = 0usize;
    let mut failed: Option<String> = None;
    let twins = game.tied_twins();
    let mut kept: Vec<(Vec<f32>, Vec<f32>)> = Vec::new();
    let mut free: Vec<Free<Vec<f32>>> = Vec::new();
    for_each_decision(game, &mut |a| {
        if failed.is_some() {
            return;
        }
        if pending.is_empty() {
            match index.batch(r, chunk) {
                Ok((_, b, after)) => {
                    pending.extend(b);
                    chunk = after;
                }
                Err(e) => {
                    failed = Some(e);
                    return;
                }
            }
        }
        // (A batch without a decision: no writer leaves one.)
        let Some(mut d) = pending.pop_front() else {
            failed = Some("the file has fewer decisions than its tree: it is damaged".into());
            return;
        };
        if strategies {
            (d.regrets, d.strat_sum, d.packed) = (None, None, None);
            d.pred.clear();
            d.acc.clear();
        }
        kept.push((std::mem::take(&mut d.pred), std::mem::take(&mut d.acc)));
        free.push(d.free.take());
        install_one(a, d, twins.as_deref());
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let aux = kept.iter().any(|x| !x.0.is_empty()).then(|| aux_tree(&game.root, &mut kept.into_iter()));
    game.set_predictions(aux);
    game.notes = theta_runtime::file_notes::Notes::read(&index.meta);
    game.notes.remarks = index.remarks.clone().unwrap_or_default();
    // (No file of ours holds a nodelock its reduced tree cannot; a changed one is written out in full, not read wrong.)
    game.expand_if_asymmetric();
    match index.trusted_read()? {
        Some((hero, trust)) => game.install_trust(hero, trust, free)?,
        None if free.iter().any(Option::is_some) => {
            return Err(theta_runtime::fault::said::file_unreadable("This file").text("the file holds the free player of a trusted read and does not say who trusts it, or how much (trusted_read)"));
        }
        None => {}
    }
    let unread = || -> String { theta_runtime::fault::said::file_unreadable("This file").text("the file's incentives cannot be read") };
    for b in index.meta["incentives"].as_array().ok_or_else(unread)? {
        let row: Option<Vec<f32>> = b["per_action"].as_array().and_then(|r| r.iter().map(|x| x.as_f64().map(|x| x as f32).filter(|x| x.is_finite())).collect());
        let (Some(line), Some(row)) = (b["line"].as_str(), row) else { return Err(unread()) };
        let name = game.name_of_line(line)?;
        game.set_incentives(&name, Some(row))?;
    }
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;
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
            assert_eq!(d.strategy, average(&a.strat_sum, a.actions.len(), hands_of(a)));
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
        let mut rec: Vec<u8> = [KIND_F32, 0, 2, 1, 0].iter().flat_map(|w| w.to_le_bytes()).collect();
        rec.extend([0u8; 16]);
        assert!(parse(&rec).is_ok());
        let mut newer = rec.clone();
        newer[16] = 64;
        assert!(parse(&newer).err().unwrap().contains("update Theta"));
        rec.extend([0u8; 4]);
        assert_eq!(parse(&rec).err().unwrap(), TOO_LONG);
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
                let (sx, sy) = (average(&x.sums(), k, n), average(&y.sums(), k, n));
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
                let exact = average(&a.sums(), a.actions.len(), hands_of(a));
                assert!(d.strategy.iter().zip(&exact).all(|(x, y)| (x - y).abs() <= 2.0 / 65535.0));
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
            let exact = average(&a.strat_sum, a.actions.len(), hands_of(a));
            assert!(d.strategy.iter().zip(&exact).all(|(x, y)| (x - y).abs() <= 2.0 / 65535.0));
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
            let open = |change: &dyn Fn(&mut serde_json::Value)| {
                let mut back = make();
                let mut file = std::io::Cursor::new(out.get_ref().clone());
                let mut index = Index::read(&mut file).unwrap();
                change(&mut index.meta);
                install_from(&mut back, &mut file, index, false).map(|_| back)
            };
            assert_eq!(open(&|_| ()).unwrap().problem_fingerprint(), g.problem_fingerprint(), "{iso}");
            assert!(open(&|m| m["incentives"][0]["line"] = "b31-c".into()).is_err());
        }
    }
}
