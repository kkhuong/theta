//! theta's native save of a solved postflop game (`.theta`, kind "postflop"): the settings the
//! caller describes the game with (JSON text: tree config, board, ranges, payoff/ICM, rake,
//! bunching, isomorphism; whatever rebuilds the same `Game`), then every decision's numbers,
//! zstd-compressed in chunks with an index, so a large tree opens by reading only the decisions
//! looked at. The same container as theta-save's preflop `.theta` (theta_save::native), with
//! header flag 1 ("postflop").
//!
//! ```text
//! header (32 bytes): magic "THETASAV" | version u16 = 1, or 2 ([`VERSION_READ`]) | flags u16 = 1 | length of the summary u32 | directory offset u64 | length u64
//! chunks: zstd frames (byte planes of 32-bit words) behind the summary, which starts at byte 32 (`theta_runtime::stored::summary`)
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
//! `hands` bits: the hands that do not learn (`NodeExtra::frozen`, from a `.cfr` with some hands of a decision locked). A file with one of these two is version 2. Without the predictions a loaded solve went
//! on as if its last iteration had predicted nothing. An older program reads a record without looking past the lock.

use crate::kernel::Aux;
use crate::solver::Game;
use crate::tree::{Node, NodeLock};
use std::io::{Read, Seek, SeekFrom, Write};
use theta_runtime::stored;

pub const MAGIC: &[u8; 8] = b"THETASAV";
pub const VERSION: u16 = 1;
/// A file with rows an older program would pass over without a word, and go on to another answer: a trusted read, hands that do not learn. Every
/// other file is still [`VERSION`], which programs from before 2026-12-26 read too.
pub const VERSION_READ: u16 = 2;
/// Header flag of a postflop save.
pub const FLAG_POSTFLOP: u16 = 1;
const HEADER: usize = 32;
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

/// The decisions of a game in file order, with their paths (actions and cards as the solver
/// names them, e.g. `r:0:c:b30:c:Kd`); a shared river deal's from `inst` (`instances`).
fn decisions<'a>(game: &'a Game, inst: &'a [Node]) -> Vec<(String, &'a crate::tree::ActionNode)> {
    decisions_by(game, inst, |_, action, _| action.token())
}

/// The same decisions by the paths everything outside a file looks them up with (`tree::child_id`): a bet by its chips since the start, not on its
/// street. The two differ after a street with a bet, and one's name can be another decision's in the other.
fn looked_up_as(game: &Game, inst: &[Node]) -> Vec<String> {
    decisions_by(game, inst, |a, _, child| crate::tree::child_id(a.invested, child)).into_iter().map(|(p, _)| p).collect()
}

fn decisions_by<'a>(game: &'a Game, inst: &'a [Node], name: fn(&crate::tree::ActionNode, &crate::tree::Action, &Node) -> String) -> Vec<(String, &'a crate::tree::ActionNode)> {
    type Name = fn(&crate::tree::ActionNode, &crate::tree::Action, &Node) -> String;
    fn walk<'a>(node: &'a Node, path: &str, inst: &'a [Node], name: Name, next: &mut usize, out: &mut Vec<(String, &'a crate::tree::ActionNode)>) {
        match node {
            Node::Action(a) => {
                out.push((path.to_string(), a));
                for (action, child) in a.actions.iter().zip(&a.children) {
                    walk(child, &format!("{path}:{}", name(a, action, child)), inst, name, next, out);
                }
            }
            Node::Chance(c) if c.is_shared() => {
                for &card in c.cards.iter() {
                    let child = &inst[*next];
                    *next += 1;
                    walk(child, &format!("{path}:{}", crate::cards::card_str(card)), inst, name, next, out);
                }
            }
            Node::Chance(c) => {
                for (&card, child) in c.cards.iter().zip(c.children().iter()) {
                    walk(child, &format!("{path}:{}", crate::cards::card_str(card)), inst, name, next, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut next = 0;
    walk(&game.root, "r:0", inst, name, &mut next, &mut out);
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

/// The refusal of a `.theta` file of a `version` this program does not read, `newest` the last it does.
pub(crate) fn another_version(version: u16, newest: u16) -> String {
    let what = if version > newest { format!("a .theta file of a newer version ({version}; this Theta reads up to {newest}): update Theta") } else { format!("a .theta file of another version ({version})") };
    theta_runtime::fault::said::file_version(Some(version > newest)).text(what)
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
    let kept = predictions(game);
    let free = game.trust_rows();
    let version = if free.is_empty() && list.iter().all(|(_, a)| a.frozen().is_none()) { VERSION } else { VERSION_READ };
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
        let stored = zstd::bulk::compress(&planes(&raw), options.level).map_err(|e| format!("zstd: {e}"))?;
        Ok((stored, places, raw.len() as u32))
    };
    let meta = serde_json::json!({
        "format": "theta-save", "version": version, "kind": "postflop",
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
    // Without it a nodelock nobody solved yet went on, opened again, on averages of the game before it (until 2026-12-25).
    meta["averages_restart"] = game.averages_restart().into();
    // The bonuses on actions (`Game::set_incentives`), by decision: until 2026-12-25 they were in no file, and a solve went on without them.
    // `decision`: its place in the file, `path`: as it is looked up (`looked_up_as`). A file without `decision` has the file's own names there: a
    // bonus facing a bet on a later street did not open, or went to another decision (until 2026-12-26).
    let set: Vec<(usize, &[f32])> = list.iter().enumerate().filter_map(|(i, (_, a))| Some((i, a.incentives()?))).collect();
    let paths = if set.is_empty() { vec![] } else { looked_up_as(game, &inst) };
    // The trusted read (`Game::set_trust`): in no file until 2026-12-25 either.
    meta["trusted_read"] = game.trust().map_or("none".into(), |(hero, trust)| {
        let hero = if hero == 0 { "OOP" } else { "IP" };
        serde_json::json!({"hero": hero, "trust": trust})
    });
    meta["incentives"] = set.iter().map(|&(i, row)| serde_json::json!({"decision": i, "path": paths[i], "per_action": row})).collect();
    meta["game"] = named(game, &meta["settings"]);
    if let Some(s) = meta["settings"].as_object_mut() {
        // (In the game's words now.)
        ["payoffs", "mode"].iter().for_each(|k| drop(s.remove(*k)));
    }
    game.notes.write(&mut meta, options.precision == Precision::Strategy16);
    meta["layout"] = layout(game, options.precision);
    if let Some((_, solve)) = game.strategies_of.as_ref().filter(|(at, _)| *at == game.iteration) {
        // Read from a small file and not solved since: the names are those of the solve the strategies came from.
        meta["strategies_only"] = true.into();
        if options.precision == Precision::F32 {
            meta["written_as"] = "strategies alone, as f32 sums: no regrets of a solve".into();
        }
        for k in ["storage", "averaging"] {
            meta[k] = solve[k].clone();
        }
        for k in ["algorithm", "answer", "pruning"] {
            meta["game"][k] = solve[k].clone();
        }
    }
    let more = meta["settings"].as_object_mut().and_then(|s| s.remove("summary")).unwrap_or_default();
    let summary = serde_json::to_vec(&stored::summary(&meta, &more)).map_err(|e| e.to_string())?;
    let io = |e: std::io::Error| e.to_string();
    w.write_all(&[0u8; HEADER]).map_err(io)?;
    w.write_all(&summary).map_err(io)?;
    let mut offset = (HEADER + summary.len()) as u64;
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
    let dir = zstd::bulk::compress(&dir, 9).map_err(|e| format!("zstd: {e}"))?;
    w.write_all(&dir).map_err(io)?;
    let mut header = Vec::with_capacity(HEADER);
    header.extend(MAGIC);
    header.extend(version.to_le_bytes());
    header.extend(FLAG_POSTFLOP.to_le_bytes());
    header.extend((summary.len() as u32).to_le_bytes());
    header.extend(offset.to_le_bytes());
    header.extend((dir.len() as u64).to_le_bytes());
    w.seek(SeekFrom::Start(0)).map_err(io)?;
    w.write_all(&header).map_err(io)?;
    w.flush().map_err(io)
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
        "record": ["kind: 1 f32, 2 16-bit, 3 strategies", "player", "actions", "hands", "flags: 1 node locked, 2 strategy lock follows, 4 predictions follow, 8 steps follow"],
        "numbers": numbers,
        "after_the_numbers": ["2: lock strategy (f32) and a bit per hand", "4: predictions (f32)", "8: steps (f32, 2 x hands)"],
        "order": "by action, then by hand; facing a bet: fold, call, raises from small to large; else check, then bets from small to large",
        "answer": "the average strategy: a hand's sums divided by their total",
        "paths": "actions from the root r:0 joined by ':'; c check or call, f fold, bN a bet or raise to N chips in all, a card by its name",
        "players": ["out of position", "in position"],
        "hands": [hands(0), hands(1)],
    })
}

/// The one of Pio's algorithms the settings name; None: theta's own.
fn pio(settings: &serde_json::Value) -> Option<&str> {
    settings["spot"]["algorithm"].as_str().filter(|a| *a != "theta").map(|a| if a == "auto" { "pio_auto" } else { a })
}

impl Game {
    /// The decisions with incentives, by the paths they are looked up with.
    pub fn incentives_set(&self) -> Vec<String> {
        let inst = instances(self);
        let set: Vec<usize> = decisions(self, &inst).iter().enumerate().filter(|(_, (_, a))| a.incentives().is_some()).map(|(i, _)| i).collect();
        if set.is_empty() {
            return vec![];
        }
        let paths = looked_up_as(self, &inst);
        set.into_iter().map(|i| paths[i].clone()).collect()
    }
}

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
    /// [`Game::storage_name`]. None: a file from before 2026-12-25 that does not say, or one for viewing (`Strategy16`), which goes into any.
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
    /// The trusted read the game was solved with: the player who trusts it (0 OOP, 1 IP) and how much. None: none, or a file from before
    /// 2026-12-25, which did not say.
    pub fn trusted_read(&self) -> Result<Option<(usize, f64)>, String> {
        let t = &self.meta["trusted_read"];
        if t.is_null() || t == "none" {
            return Ok(None);
        }
        match (t["hero"].as_str(), t["trust"].as_f64()) {
            (Some(hero @ ("OOP" | "IP")), Some(p)) => Ok(Some((usize::from(hero == "IP"), p))),
            _ => Err(theta_runtime::fault::said::file_unreadable("This file").text("the file's trusted read cannot be read")),
        }
    }

    /// Whether the file holds strategies and no regrets: written small, or such a file saved again in f32.
    pub fn strategies_only(&self) -> bool {
        self.meta["precision"] == "strategy16" || self.meta["strategies_only"] == true || self.meta["contents"] == "strategy"
    }

    /// The averaging weight's exponent the file's averages were built with (`solver::averaging`; a file from before
    /// 2026-12-25 does not name the default's, 2). None: the file holds no averages (nothing solved yet, or a last iterate: low memory, the compact storage).
    pub fn averaging<R: Read + Seek>(&mut self, r: &mut R) -> Result<Option<u8>, String> {
        if self.meta["iteration"].as_u64().unwrap_or(0) == 0 {
            return Ok(None);
        }
        // (Null: the file says that it holds none, or averages of no power of t.)
        if let Some(g) = self.meta.get("averaging") {
            return Ok(g.as_u64().map(|g| g as u8));
        }
        // A last iterate says so in every record; one record that does not is enough (a nodelocked one can hold zeros only).
        for i in 0..self.paths.len().min(64) {
            if !self.decision(r, i)?.last_iterate() {
                return Ok(Some(crate::solver::averaging::DEFAULT));
            }
        }
        Ok(None)
    }

    /// How the game was built. A file from before 2026-12-25 does not name its storage: 16 bits it shows (`compressed`), of the others
    /// only whether they are averages.
    pub fn built<R: Read + Seek>(&mut self, r: &mut R) -> Result<Built, String> {
        let viewing = self.strategies_only();
        let named = self.meta["storage"].as_str();
        let storage = match named {
            Some(name) => Some(*STORAGES.iter().find(|s| **s == name).ok_or_else(|| {
                theta_runtime::fault::said::file_version(Some(true)).text(format!("the file's storage {name:?} is not one this theta knows: a newer version made it; update theta"))
            })?),
            None => (self.meta["compressed"] == true).then_some("16bit"),
        };
        let anywhere = viewing || self.meta["iteration"] == 0;
        let averages = match storage {
            _ if anywhere => false,
            Some(s) => !["low_memory", "compact"].contains(&s),
            None => self.averaging(r)?.is_some(),
        };
        Ok(Built { isomorphic: self.meta["isomorphic"].as_bool().unwrap_or(true), dead_rivers: self.dead_rivers(), storage: storage.filter(|_| !viewing), averages, anywhere })
    }

    pub fn read<R: Read + Seek>(r: &mut R) -> Result<Index, String> {
        let io = |e: std::io::Error| theta_runtime::fault::said::file_unreadable("This file").text(format!("the file ends early: {e}"));
        let mut header = [0u8; HEADER];
        r.seek(SeekFrom::Start(0)).map_err(io)?;
        r.read_exact(&mut header).map_err(io)?;
        if &header[..8] != MAGIC {
            return Err(theta_runtime::fault::said::file_unreadable("This file").text("not a .theta file"));
        }
        let version = u16::from_le_bytes([header[8], header[9]]);
        if ![VERSION, VERSION_READ].contains(&version) {
            return Err(another_version(version, VERSION_READ));
        }
        if u16::from_le_bytes([header[10], header[11]]) != FLAG_POSTFLOP {
            return Err(theta_runtime::fault::said::file_kind("a hand solved from preflop", Some("Preflop")).text("a .theta file of a hand solved from before the flop, not a postflop game"));
        }
        let dir = stored::directory(r, &header)?;
        let mut c = &dir[..];
        let mut take = |n: usize| -> Result<&[u8], String> {
            let (h, t) = c.split_at_checked(n).ok_or("the directory ends early")?;
            c = t;
            Ok(h)
        };
        let meta_len = u32::from_le_bytes(take(4)?.try_into().unwrap()) as usize;
        let meta: serde_json::Value = serde_json::from_slice(take(meta_len)?).map_err(|e| format!("meta: {e}"))?;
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
            paths.push(String::from_utf8(take(plen)?.to_vec()).map_err(|_| "a path is not UTF-8")?);
        }
        stored::in_order(&chunks, &places, None)?;
        Ok(Index { meta, paths, chunks, places, cache: None })
    }

    /// Whether the file was saved from a game with dead-card rivers (`Game::has_dead_rivers`; absent: off).
    pub fn dead_rivers(&self) -> bool {
        self.meta["dead_rivers"].as_bool().unwrap_or(false)
    }

    /// The settings the game was saved with (the caller rebuilds the game from them).
    pub fn settings(&self) -> &serde_json::Value {
        &self.meta["settings"]
    }

    /// The decision at a path, or `None` when the file has none there.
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

fn parse(rec: &[u8]) -> Result<Decision, String> {
    let mut c = rec;
    let mut word = || -> Result<u32, String> {
        let (h, t) = c.split_at_checked(4).ok_or("a decision record ends early")?;
        c = t;
        Ok(u32::from_le_bytes(h.try_into().unwrap()))
    };
    let (kind, player, actions, hands, flags) = (word()?, word()? as usize, word()? as usize, word()? as usize, word()?);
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
    Ok(d)
}

/// One saved decision into a node's own rows (its arenas), so a loaded game keeps the built layout.
fn install_one(a: &mut crate::tree::ActionNode, mut d: Decision, twins: &mut Option<crate::solver::Orbits>) {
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
fn store_numbers(a: &mut crate::tree::ActionNode, r: &[f32], s: &[f32], twins: &mut Option<crate::solver::Orbits>) {
    let (player, board) = (a.player, a.board);
    match a.packed.as_deref_mut() {
        None => {
            a.regrets.assign(r);
            a.strat_sum.assign(s);
        }
        Some(pk) => {
            pk.store(r, s);
            if let Some(t) = twins.as_mut().filter(|_| !pk.is_fp8()) {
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
    let mut paths = vec![];
    {
        // One list of the tree's decisions (paths and nodes) for both checks.
        let inst = instances(game);
        if index.meta["incentives"].as_array().is_some_and(|l| !l.is_empty()) {
            paths = looked_up_as(game, &inst);
        }
        let nodes = decisions(game, &inst);
        if nodes.len() != index.paths.len() || nodes.iter().zip(&index.paths).any(|((p, _), q)| p != q) {
            let i = nodes.iter().zip(&index.paths).take_while(|((p, _), q)| p == *q).count();
            let (theirs, ours) = (index.paths.get(i).map_or("none", String::as_str), nodes.get(i).map_or("none", |n| n.0.as_str()));
            return Err(theta_runtime::fault::said::file_tree().text(format!(
                "the file was solved on another tree ({} decisions) than its settings give today ({}): the first decision that differs is {theirs} in the file and {ours} today. A flop solve saved \
                 before 2026-12-21, when theta left out river cards it should not have, or a spot with a largest bet (caps) and an all-in threshold saved before 2026-12-26, whose sizes were others: \
                 solve it again (postflop_load with resolve: true, from its settings)",
                index.paths.len(), nodes.len()
            )));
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
    // (A small file from before 2026-12-25 does not say how it was solved: null.)
    game.strategies_of = index.strategies_only().then(|| {
        let (m, g) = (&index.meta, &index.meta["game"]);
        let solve = serde_json::json!({"storage": m["storage"], "averaging": m["averaging"], "algorithm": g["algorithm"], "answer": g["answer"], "pruning": g["pruning"]});
        (game.iteration, solve)
    });
    let mut pending: std::collections::VecDeque<Decision> = Default::default();
    let mut chunk = 0usize;
    let mut failed: Option<String> = None;
    let mut twins = game.orbits();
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
        install_one(a, d, &mut twins);
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let aux = kept.iter().any(|x| !x.0.is_empty()).then(|| aux_tree(&game.root, &mut kept.into_iter()));
    game.set_predictions(aux);
    game.notes = theta_runtime::file_notes::Notes::read(&index.meta);
    // A file written before 2026-12-21 may hold a nodelock its reduced tree could not.
    game.expand_if_asymmetric();
    match index.trusted_read()? {
        Some((hero, trust)) => game.install_trust(hero, trust, free)?,
        None if free.iter().any(Option::is_some) => {
            return Err(theta_runtime::fault::said::file_unreadable("This file").text("the file holds the free player of a trusted read and does not say who trusts it, or how much (trusted_read)"));
        }
        None => {}
    }
    let unread = || -> String { theta_runtime::fault::said::file_unreadable("This file").text("the file's incentives cannot be read") };
    let bonuses = match index.meta.get("incentives") {
        None => &[][..],
        Some(list) => list.as_array().ok_or_else(unread)?,
    };
    for b in bonuses {
        let row: Option<Vec<f32>> = b["per_action"].as_array().and_then(|r| r.iter().map(|x| x.as_f64().map(|x| x as f32).filter(|x| x.is_finite())).collect());
        // (By the file's own name for it, in one from before 2026-12-26.)
        let at = match b.get("decision") {
            Some(i) => i.as_u64().map(|i| i as usize),
            None => b["path"].as_str().and_then(|p| index.paths.iter().position(|q| q == p)),
        };
        let (Some(path), Some(row)) = (at.and_then(|i| paths.get(i)), row) else { return Err(unread()) };
        game.set_incentives(path, Some(row))?;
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
    /// the other's in a lookup. They come back where they were, also from a file of before 2026-12-26, which has the file's names only.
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
            // As it was written before: the file's name, no place.
            let names = Index::read(&mut std::io::Cursor::new(out.get_ref().clone())).unwrap().paths;
            let old = open(&|m| {
                for b in m["incentives"].as_array_mut().unwrap() {
                    let i = b.as_object_mut().unwrap().remove("decision").unwrap().as_u64().unwrap();
                    b["path"] = names[i as usize].clone().into();
                }
            }).unwrap();
            assert_eq!(old.problem_fingerprint(), g.problem_fingerprint(), "{iso}");
            assert!(open(&|m| m["incentives"][0]["decision"] = 1_000_000.into()).is_err());
        }
    }
}
