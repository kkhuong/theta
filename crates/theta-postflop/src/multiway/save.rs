//! theta's native save of a solved multiway game (`.theta`, kind "multiway"): the JSON arguments
//! the game was solved from (tree, ranges, payoff model, rake, caps, bunching, locks: whatever
//! `json::solve_with` rebuilds the same `Game` from), then every decision's numbers,
//! zstd-compressed in chunks with an index. The same container as theta-save's preflop `.theta`
//! and theta-postflop's 2-way one, kind 2.
//!
//! ```text
//! header (64 bytes, kind 2), the summary, the user's notes: `theta_runtime::stored::header`
//! chunks: zstd frames (byte planes of 32-bit words) behind the summary
//! directory (zstd): meta length u32 | meta JSON | per chunk: offset u64, stored u32, raw u32
//!                   | per decision: chunk u32, offset u32, length u32, path length u16, path (UTF-8)
//! ```
//!
//! Decisions are numbered in depth-first order of the built tree (`tree::walk`'s order; paths as
//! `x-b3-/7h-x`). A suit-isomorphic tree stores only the cards it built: the arguments rebuild
//! the same reduced tree (the isomorphism follows from the board and ranges), and the shape of
//! every decision is checked on load.
//!
//! A decision's record, in 32-bit words: kind, player, actions, hands, flags (bit 1: a lock
//! follows, bit 2: predictive-CFR+ regrets follow, bit 3: the adaptive step's sums follow), then by kind
//! * 1 (`F32`): regrets and strategy sums, `actions x hands` floats each: exact;
//! * 2 (packed, 16-bit storage): the two scales, then the i16 regrets and u16 strategy sums two
//!   per word: exact for that storage;
//! * 3 (`Strategy16`): the average strategy as 16-bit fractions of 65535: for viewing; installing
//!   it sets the strategy sums to it and the regrets to zero;
//!
//! then (bit 2) the predictive regrets as floats, (bit 1) the lock: `actions x hands` floats
//! and a mask of `hands` bits, and last (bit 3, since 2026-12-23) APCFR+ / APDCFR+'s adaptive step: `2 x hands` floats. An
//! older program reads a record without looking past the lock, and goes on with the step started afresh.

use crate::multiway::solver::Game;
use crate::arena::Row;
use crate::multiway::tree::{ActionNode, Lock, Node};
use serde_json::{json, Value};
use std::io::{Read, Seek, Write};
use theta_runtime::stored;

const KIND_F32: u32 = 1;
const KIND_PACKED: u32 = 2;
const KIND_STRATEGY16: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Precision {
    /// Everything the solver keeps: lossless, can be solved further.
    F32,
    /// The average strategies in 16 bits: for viewing.
    Strategy16,
}

impl Precision {
    pub fn parse(text: &str) -> Result<Precision, String> {
        match text {
            "f32" => Ok(Precision::F32),
            "strategy16" => Ok(Precision::Strategy16),
            other => Err(format!("precision {other:?}: f32 or strategy16")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Precision::F32 => "f32",
            Precision::Strategy16 => "strategy16",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub precision: Precision,
    /// zstd level.
    pub level: i32,
    pub chunk_bytes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { precision: Precision::F32, level: 3, chunk_bytes: 1 << 20 }
    }
}

/// The header flag of a `.theta` file (0: preflop, 1: 2-way postflop, 2: multiway), or None when
/// the file is not one.
pub fn file_kind(path: impl AsRef<std::path::Path>) -> Option<u16> {
    let mut head = [0u8; 12];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).ok()?;
    (head[..8] == *stored::header::MAGIC).then(|| u16::from_le_bytes([head[10], head[11]]))
}

/// The decisions in file order with their paths.
fn decisions(root: &Node, chip: i64) -> Vec<(String, &ActionNode)> {
    let mut out = Vec::new();
    let mut path = Vec::new();
    crate::multiway::tree::walk(root, chip, &mut path, &mut |p, a| out.push((p.join("-"), a)));
    out
}

/// Calls `f` on every decision in file order.
fn for_each_decision(node: &mut Node, f: &mut impl FnMut(&mut ActionNode) -> Result<(), String>) -> Result<(), String> {
    match node {
        Node::Action(a) => {
            f(a)?;
            for child in a.children.iter_mut() {
                for_each_decision(child, f)?;
            }
        }
        Node::Chance(c) => {
            for child in c.children.iter_mut() {
                for_each_decision(child, f)?;
            }
        }
        Node::Terminal(_) => {}
    }
    Ok(())
}

fn hands_of(a: &ActionNode) -> usize {
    let len = match &a.packed {
        Some(p) => p.regrets.len(),
        None => a.regrets.len(),
    };
    len / a.actions.len().max(1)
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

fn record(a: &ActionNode, precision: Precision, out: &mut Vec<u8>) {
    let (actions, hands) = (a.actions.len(), hands_of(a));
    let kind = match (&a.packed, precision) {
        (_, Precision::Strategy16) => KIND_STRATEGY16,
        (Some(_), _) => KIND_PACKED,
        (None, _) => KIND_F32,
    };
    let pred = kind != KIND_STRATEGY16 && !a.pred.is_empty();
    put(out, kind);
    put(out, a.player as u32);
    put(out, actions as u32);
    put(out, hands as u32);
    let acc = pred && !a.acc.is_empty();
    put(out, u32::from(a.lock.is_some()) << 1 | u32::from(pred) << 2 | u32::from(acc) << 3);
    // Low-memory mode (`Game::set_last_iterate`) keeps no strategy sums: the answer, the current strategy (the regret
    // match, without the lock), stands in for them so that every record keeps its full size.
    let (regrets, sums) = a.state();
    let current = || {
        let mut s = vec![0f32; regrets.len()];
        crate::multiway::solver::regret_match(&regrets, actions, hands, &mut s);
        s
    };
    let no_sums = sums.is_empty() && !regrets.is_empty();
    match kind {
        KIND_F32 => {
            put_f32s(out, &a.regrets);
            put_f32s(out, if no_sums { std::borrow::Cow::Owned(current()) } else { sums }.as_ref());
        }
        KIND_PACKED => {
            let p = a.packed.as_ref().unwrap();
            put_f32s(out, &[p.rscale, if no_sums { 1.0 / 65535.0 } else { p.sscale }]);
            put_u16s(out, p.regrets.iter().map(|&r| r as u16));
            if no_sums {
                put_u16s(out, current().iter().map(|&x| (x * 65535.0).round() as u16));
            } else {
                put_u16s(out, p.strat.iter().copied());
            }
        }
        _ => {
            // The average strategy without the lock (the lock is stored on its own).
            let strategy = if no_sums { current() } else { crate::multiway::solver::average(&sums, actions, hands) };
            put_u16s(out, quantize(&strategy, actions, hands));
        }
    }
    if pred {
        put_f32s(out, &a.pred);
    }
    if let Some(lock) = &a.lock {
        put_f32s(out, &lock.strategy);
        let mut words = vec![0u32; hands.div_ceil(32)];
        for (h, &m) in lock.mask.iter().enumerate() {
            if m {
                words[h / 32] |= 1 << (h % 32);
            }
        }
        for w in words {
            put(out, w);
        }
    }
    if acc {
        put_f32s(out, &a.acc);
    }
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

/// Writes `game` with `settings` (the JSON arguments it is rebuilt from).
pub fn save<W: Write + Seek>(game: &Game, settings: &Value, mut w: W, options: Options) -> Result<(), String> {
    use rayon::prelude::*;
    let list = decisions(&game.root, game.ctx.cfg.chip);
    let mut groups = Vec::new();
    let (mut start, mut size) = (0usize, 0usize);
    for (i, (_, a)) in list.iter().enumerate() {
        size += 8 * a.regrets.len().max(a.packed.as_ref().map_or(0, |p| p.regrets.len())) + 32;
        if size >= options.chunk_bytes {
            groups.push((start, i + 1));
            start = i + 1;
            size = 0;
        }
    }
    if start < list.len() {
        groups.push((start, list.len()));
    }
    let chunks: Vec<Result<(Vec<u8>, Vec<(u32, u32)>, u32), String>> = groups
        .par_iter()
        .map(|&(a, b)| {
            let mut raw = Vec::new();
            let mut places = Vec::new();
            for (_, node) in &list[a..b] {
                let at = raw.len();
                record(node, options.precision, &mut raw);
                places.push((at as u32, (raw.len() - at) as u32));
            }
            let stored = stored::pack(&planes(&raw), options.level)?;
            Ok((stored, places, raw.len() as u32))
        })
        .collect();
    // How the game was built, for whoever opens it: docs/reference/saves.md (a new storage or shape: its word here and its row in
    // theta-api `tests/saved_files.rs`).
    let mut meta = json!({
        "format": "theta-save", "kind": "multiway",
        "precision": options.precision.name(),
        "decisions": list.len(), "chunks": groups.len(), "planes": true,
        "players": game.ctx.n, "isomorphic": game.ctx.cfg.iso_swaps.iter().any(|&s| s),
        "compressed": game.packed, "iteration": game.iterations,
        "storage": if game.packed { "16bit" } else { "f32" }, "sums": !game.last_iterate,
        "game": named(game, settings),
        // How it is solved: what a solve that goes on goes by.
        "method": {"algorithm": game.algorithm.name(), "pruning": false, "answer": if game.last_iterate { "last iterate" } else { "average" }, "random_state": (game.drawn != 0).then(|| format!("{:016x}", game.drawn))},
        "fingerprint": crate::save::with_the_list(&fingerprint(game, &list), &settings["inputs"]),
        // Suit twins played alike during the solve (`tree::Twins`, since 2026-12-24). `install` refuses a file without
        // it: a 3-way solve with suits reduced could be far from equilibrium and report a small gain.
        "suit_twins": "equal",
        "writer": concat!("theta multiway ", env!("CARGO_PKG_VERSION")),
        "settings": settings,
    });
    if let Some(s) = meta["settings"].as_object_mut() {
        // (In the game's words.)
        ["payoffs", "mode"].iter().for_each(|k| drop(s.remove(*k)));
    }
    game.notes.write(&mut meta, options.precision == Precision::Strategy16);
    meta["layout"] = layout(game, options.precision);
    let more = meta["settings"].as_object_mut().and_then(|s| s.remove("summary")).unwrap_or_default();
    let summary = serde_json::to_vec(&stored::summary(&meta, &more)).map_err(|e| e.to_string())?;
    let io = |e: std::io::Error| e.to_string();
    let mut offset = stored::header::begin(&mut w, &summary)?;
    let mut table = Vec::new();
    let mut index = Vec::new();
    let mut paths = list.iter().map(|(p, _)| p);
    for (c, chunk) in chunks.into_iter().enumerate() {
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
    }
    let meta = serde_json::to_vec(&meta).map_err(|e| e.to_string())?;
    let mut dir = Vec::new();
    dir.extend((meta.len() as u32).to_le_bytes());
    dir.extend(&meta);
    dir.extend(&table);
    dir.extend(&index);
    let dir = stored::pack(&dir, 9)?;
    stored::header::end(&mut w, stored::header::MULTIWAY, &summary, offset, &dir, &game.notes.remarks)
}

/// The fingerprint a file of `game` has whose list is `list` (`settings.inputs`).
pub fn fingerprint_of(game: &Game, list: &serde_json::Value) -> String {
    crate::save::with_the_list(&fingerprint(game, &decisions(&game.root, game.ctx.cfg.chip)), list)
}

/// The game as it was built, in one number: SHA-256 over the poker game (`theta_runtime::poker`), the board (its cards by name), each player's hands (two cards by name, the weight's four bytes), the
/// rake (`crate::save::rake_in_a_fingerprint`; pots won by a fold are always raked), the pot, each player's stack, the parts of a chip that are counted (i64), and per decision in file order its line, the player, the pot and the actions' names. Numbers are little-endian, amounts of chips whole millionths (i64), texts end with a 0. What
/// the ends pay is not in it (`settings.pot_worth`), as in the two-player file; what it is computed from is (`crate::save::with_the_list`).
fn fingerprint(game: &Game, decisions: &[(String, &ActionNode)]) -> String {
    use sha2::Digest;
    let mut h = sha2::Sha256::new();
    h.update(theta_runtime::poker::in_a_fingerprint());
    let c = &game.ctx.cfg;
    c.board.iter().for_each(|&x| h.update(crate::cards::card_str(x)));
    h.update([0]);
    for (hands, weights) in game.ctx.hands.iter().zip(&game.ctx.init) {
        for (&x, w) in hands.iter().zip(weights) {
            h.update(crate::cards::combo_str(crate::cards::combo_cards(x as usize)));
            h.update(w.to_le_bytes());
        }
        h.update([0]);
    }
    let (fraction, cap) = game.rake.map_or((0.0, 0.0), |r| (r.fraction, r.cap as f64 / c.chip as f64));
    h.update(crate::save::rake_in_a_fingerprint(fraction, cap, true));
    // (A pot nobody can bet at has no decision to say it. A short stack's all-in call is just `c`: its chips stand in no decision. And pots are split and raked in whole parts of a chip.)
    std::iter::once(&c.pot).chain(&c.stacks).for_each(|&s| h.update(crate::save::millionths(s as f64 / c.chip as f64)));
    h.update(c.chip.to_le_bytes());
    for (line, a) in decisions {
        h.update(line);
        h.update([0, a.player as u8]);
        h.update(crate::save::millionths(a.pot as f64 / c.chip as f64));
        a.tokens(c.chip).iter().for_each(|t| {
            h.update(t);
            h.update([0]);
        });
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// How the records lie in the file, in the file's own words (as the 2-way file's `layout`).
fn layout(game: &Game, precision: Precision) -> Value {
    let hands: Vec<String> = game.ctx.hands.iter().map(|h| h.iter().map(|&c| crate::cards::combo_str(crate::cards::combo_cards(c as usize))).collect::<Vec<_>>().join(" ")).collect();
    let numbers = match precision {
        Precision::Strategy16 => json!(["strategy: u16 fractions of 65535, two a word, the first in the low half"]),
        _ if game.packed => json!(["regret_scale: f32", "sum_scale: f32", "regrets: i16, two a word, value = code x regret_scale", "sums: u16, two a word, value = code x sum_scale"]),
        _ => json!(["regrets: f32", "sums: f32"]),
    };
    json!({
        "chunks": "zstd frames behind the summary; each a run of records as byte planes: every first byte of the 32-bit little-endian words, then every second, third and fourth",
        "directory": "zstd frame at the header's offset: length of the meta (u32), the meta, per chunk offset (u64), stored and raw length (u32), per record chunk, offset, length (u32), path length (u16), path",
        "record": ["kind: 1 f32, 2 16-bit, 3 strategies", "player", "actions", "hands", "flags: 2 strategy lock follows, 4 predictions follow, 8 steps follow"],
        "numbers": numbers,
        "after_the_numbers": ["4: predictions (f32)", "2: lock strategy (f32) and a bit per hand", "8: steps (f32, 2 x hands)"],
        "order": "by action, then by hand; facing a bet: fold, call, raises from small to large; else check, then bets from small to large",
        "answer": "the average strategy: a hand's sums divided by their total",
        "paths": "actions from the start joined by '-'; x check, c call, f fold, bN a bet or raise to N chips on the street, a card by '/' and its name",
        "players": "in the order they act, as in settings.players",
        "hands": hands,
    })
}

/// The game in words, defaults too, for a reader who does not know theta's (as the 2-way file's). Nothing opens a file by it.
fn named(game: &Game, settings: &Value) -> Value {
    let c = &game.ctx.cfg;
    let chips = |u: i64| u as f64 / c.chip as f64;
    let menu = |m: &crate::multiway::tree::StreetMenu| json!({"bet_pct": m.bet, "raise_pct": m.raise, "allin": m.allin});
        json!({
        "players": game.ctx.n, "board": c.board.iter().map(|&x| crate::cards::card_str(x)).collect::<String>(),
        "pot": chips(c.pot), "stacks": c.stacks.iter().map(|&s| chips(s)).collect::<Vec<_>>(),
        "bets": c.menus.iter().map(|p| json!({"flop": menu(&p[0]), "turn": menu(&p[1]), "river": menu(&p[2])})).collect::<Vec<_>>(),
        "bets_and_raises_per_street": c.cap, "chip_unit": chips(c.round_to), "allin_threshold": c.allin_threshold,
        "caps": {"max_bet": c.caps.max_bet.map(chips), "max_bet_total": c.caps.max_bet_total.map(chips), "max_raises": c.caps.max_raises,
                 "bet_increment": c.caps.bet_increment.map(chips), "min_bet": c.caps.min_bet.map(chips)},
        "rake": game.rake.map_or(json!("none"), |r| json!({"fraction": r.fraction, "cap": (r.cap < i64::MAX / 4).then(|| chips(r.cap))})),
        // As used, spelled out by the caller (this crate knows the values of a payoff model only).
        "payoffs": if settings["payoffs"].is_object() { settings["payoffs"].clone() } else { json!({"model": "chip_ev"}) },
        "bunching": if game.ctx.bunching.is_some() { "marginal" } else { "none" },
        "mode": settings["mode"],
    })
}

/// Writes `game` to `path` through a temporary file next to it.
pub fn save_file(game: &Game, settings: &Value, path: &str, options: Options) -> Result<u64, String> {
    theta_runtime::files::save_with(std::path::Path::new(path), |e| format!("{path}: {e}"), |out| save(game, settings, out, options))?;
    Ok(std::fs::metadata(path).map(|m| m.len()).unwrap_or(0))
}

/// A multiway save's directory.
pub struct Index {
    /// `settings` (the arguments), `iteration`, `precision`, `compressed`, `isomorphic`, `players`.
    pub meta: Value,
    /// Decision paths in file order.
    pub paths: Vec<String>,
    chunks: Vec<(u64, u32, u32)>,
    places: Vec<(u32, u32, u32)>,
    /// The user's own text and tags; or why they cannot be read.
    pub remarks: Result<stored::header::Remarks, String>,
}

/// One decision as stored.
#[derive(Debug, Clone)]
pub struct Decision {
    pub player: usize,
    pub actions: usize,
    pub hands: usize,
    pub regrets: Option<Vec<f32>>,
    pub strat_sum: Option<Vec<f32>>,
    /// Packed storage: regret scale, strategy scale, regrets, sums.
    pub packed: Option<(f32, f32, Vec<i16>, Vec<u16>)>,
    /// Strategy16: the average strategy (`actions x hands`).
    pub strategy: Option<Vec<f32>>,
    pub pred: Option<Vec<f32>>,
    /// APCFR+ / APDCFR+: `ActionNode::acc` (`2 x hands`).
    pub acc: Option<Vec<f32>>,
    pub lock: Option<Lock>,
}

impl Index {
    /// Whether `game` holds the file's numbers as they were solved: all of them, in the storage they were solved in.
    pub fn same_numbers(&self, game: &Game) -> bool {
        self.meta["contents"] == "full" && self.meta["compressed"] == game.packed && self.iteration() > 0
    }

    pub fn read<R: Read + Seek>(r: &mut R) -> Result<Index, String> {
        use stored::header;
        let (header, _) = header::Header::read(r)?;
        header.expect(header::MULTIWAY)?;
        let remarks = header.remarks(r);
        let dir = stored::directory(r, &header)?;
        let (meta, mut c) = stored::words(&dir)?;
        let mut take = |n: usize| -> Result<&[u8], String> {
            let (h, t) = c.split_at_checked(n).ok_or("the directory ends early")?;
            c = t;
            Ok(h)
        };
        theta_runtime::file_notes::needs(&meta)?;
        // What opening goes by: nothing of it is guessed where a file leaves it out.
        let there: [(&str, fn(&Value) -> bool); 7] = [
            ("contents", |v| v == "full" || v == "strategy"),
            ("compressed", |v| v.is_boolean()),
            ("isomorphic", |v| v.is_boolean()),
            ("iteration", |v| v.is_u64()),
            ("method", |v| v["algorithm"].is_string() && v["answer"].is_string()),
            ("fingerprint", |v| v.is_string()),
            ("layout", |v| v["hands"].is_array()),
        ];
        if let Some((k, _)) = there.iter().find(|(k, is)| !is(&meta[*k])) {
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
            paths.push(String::from_utf8(take(plen)?.to_vec()).map_err(|_| "a path is not UTF-8")?);
        }
        stored::in_order(&chunks, &places, None)?;
        Ok(Index { meta, paths, chunks, places, remarks })
    }

    pub fn read_file(path: &str) -> Result<Index, String> {
        let mut file = std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(path, &e).text(format!("{path}: {e}")))?;
        Index::read(&mut file).map_err(|e| format!("{path}: {e}"))
    }

    /// The arguments the game was solved from.
    pub fn settings(&self) -> &Value {
        &self.meta["settings"]["spot"]
    }

    /// Iterations done when the file was written.
    pub fn iteration(&self) -> u32 {
        self.meta["iteration"].as_u64().unwrap_or(0) as u32
    }

    /// The decisions of the chunks from `chunk` on, as many chunks as are decompressed side by side, in file order: read in turn they take the
    /// memory of one batch, not of the file. Second: the chunk after them.
    fn batch<R: Read + Seek>(&self, r: &mut R, chunk: usize) -> Result<(Vec<Decision>, usize), String> {
        use rayon::prelude::*;
        let end = stored::together(&self.chunks, chunk, rayon::current_num_threads())?;
        let chunks = &self.chunks[chunk..end];
        let mut stored = Vec::with_capacity(chunks.len());
        for &(offset, len, _) in chunks {
            stored.push(stored::read_at(r, offset, len.into()).map_err(|e| format!("the file ends early: {e}"))?);
        }
        let raws: Vec<Result<Vec<u8>, String>> = stored.par_iter().zip(chunks.par_iter()).map(|(b, &(_, _, raw))| decode_chunk(b, raw)).collect();
        let raws = raws.into_iter().collect::<Result<Vec<_>, _>>()?;
        // (Written chunk by chunk: `install` checks it.)
        let first = self.places.partition_point(|&(c, _, _)| (c as usize) < chunk);
        let decisions = self.places[first..]
            .iter()
            .take_while(|&&(c, _, _)| (c as usize) < end)
            .map(|&(c, at, len)| parse(stored::part(&raws[c as usize - chunk], at, len).ok_or("a decision points outside its chunk")?))
            .collect::<Result<_, String>>()?;
        Ok((decisions, end))
    }
}

fn decode_chunk(stored: &[u8], raw_len: u32) -> Result<Vec<u8>, String> {
    Ok(unplanes(&stored::unpack(stored, raw_len.into(), stored::CHUNK_MAX)?))
}

fn parse(rec: &[u8]) -> Result<Decision, String> {
    let mut c = rec;
    let mut word = || -> Result<u32, String> {
        let (h, t) = c.split_at_checked(4).ok_or("a decision record ends early")?;
        c = t;
        Ok(u32::from_le_bytes(h.try_into().unwrap()))
    };
    let (kind, player, actions, hands, flags) = (word()?, word()? as usize, word()? as usize, word()? as usize, word()?);
    crate::save::known_parts(flags, 14)?;
    let m = crate::save::entries(rec, actions, hands)?;
    let floats = |word: &mut dyn FnMut() -> Result<u32, String>, n: usize| -> Result<Vec<f32>, String> {
        (0..n).map(|_| word().map(f32::from_bits)).collect()
    };
    let halves = |word: &mut dyn FnMut() -> Result<u32, String>, n: usize| -> Result<Vec<u16>, String> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n.div_ceil(2) {
            let w = word()?;
            out.push(w as u16);
            out.push((w >> 16) as u16);
        }
        out.truncate(n);
        Ok(out)
    };
    let mut d = Decision { player, actions, hands, regrets: None, strat_sum: None, packed: None, strategy: None, pred: None, acc: None, lock: None };
    match kind {
        KIND_F32 => {
            d.regrets = Some(floats(&mut word, m)?);
            d.strat_sum = Some(floats(&mut word, m)?);
        }
        KIND_PACKED => {
            let s = floats(&mut word, 2)?;
            let r = halves(&mut word, m)?.into_iter().map(|x| x as i16).collect();
            let st = halves(&mut word, m)?;
            d.packed = Some((s[0], s[1], r, st));
        }
        KIND_STRATEGY16 => {
            d.strategy = Some(halves(&mut word, m)?.into_iter().map(|q| q as f32 / 65535.0).collect());
        }
        k => return Err(format!("a decision record of unknown kind {k}")),
    }
    if flags & 4 != 0 {
        d.pred = Some(floats(&mut word, m)?);
    }
    if flags & 2 != 0 {
        let strategy = floats(&mut word, m)?;
        let mut mask = vec![false; hands];
        for i in 0..hands.div_ceil(32) {
            let w = word()?;
            for b in 0..32 {
                if i * 32 + b < hands {
                    mask[i * 32 + b] = w >> b & 1 == 1;
                }
            }
        }
        // (As `Game::lock` refuses them.)
        if strategy.iter().any(|x| !x.is_finite() || *x < 0.0) {
            return Err("a nodelock in the file has a frequency that is negative or not a number".into());
        }
        d.lock = Some(Lock { mask, strategy });
    }
    if flags & 8 != 0 {
        d.acc = Some(floats(&mut word, 2 * hands)?);
    }
    if !c.is_empty() {
        return Err(crate::save::TOO_LONG.into());
    }
    Ok(d)
}

/// Puts a file's numbers into `game`, built from the file's settings (`json::solve_with` with
/// `"load"`): every decision's shape is checked. Returns the directory.
pub fn install<R: Read + Seek>(game: &mut Game, r: &mut R) -> Result<Index, String> {
    let index = Index::read(r)?;
    if index.meta["suit_twins"] != "equal" {
        return Err("saved by a theta from before 2026-12-24, whose 3-way solves with suits reduced could be wrong: solve the spot again".into());
    }
    // Sums averaged with t^3 or t^4 go on under that weight only (and none of the others' under those).
    let (file, here) = (index.meta["method"]["algorithm"].as_str().unwrap_or_default(), game.algorithm.name());
    if file != here && [file, here].iter().any(|a| ["dcfr-g3", "dcfr-g4"].contains(a)) {
        return Err(format!("the file was solved with algorithm {file}, this game uses {here}: averages of two weights do not mix"));
    }
    if index.meta["method"]["algorithm"] == "mccfr" && index.meta["method"].get("random_state").is_none() {
        return Err(theta_runtime::fault::said::file_version(Some(false)).text("saved by an earlier Theta, before files kept where the random numbers of mccfr stand: solve the spot again"));
    }
    if index.places.windows(2).any(|w| w[1].0 < w[0].0) {
        return Err("the decisions are not in the order of their chunks".into());
    }
    let list = decisions(&game.root, game.ctx.cfg.chip);
    let here = crate::save::with_the_list(&fingerprint(game, &list), &index.meta["settings"]["inputs"]);
    let paths: Vec<String> = list.into_iter().map(|(p, _)| p).collect();
    if paths.len() != index.paths.len() {
        return Err(theta_runtime::fault::said::file_tree().text(format!(
            "the file has {} decisions, the tree built from its settings {}: not the same game (another theta version, or a largest bet and an all-in threshold saved before 2026-12-26): solve the spot again",
            index.paths.len(),
            paths.len()
        )));
    }
    if let Some(i) = (0..paths.len()).find(|&i| paths[i] != index.paths[i]) {
        return Err(theta_runtime::fault::said::file_tree().text(format!("decision {i} is '{}' in the file and '{}' in the tree built from its settings (a spot with a largest bet and an all-in threshold saved before 2026-12-26 had other sizes): solve the spot again", index.paths[i], paths[i])));
    }
    // The rows are by place: another order of the hands would put them on other hands, and nothing below would see it.
    let (theirs, ours) = (&index.meta["layout"]["hands"], &layout(game, Precision::F32)["hands"]);
    let sorted = |v: &Value| v.as_array().map(|l| l.iter().map(|h| h.as_str().map(|h| h.split(' ').map(String::from).collect::<std::collections::BTreeSet<_>>())).collect::<Vec<_>>());
    if theirs != ours && sorted(theirs) == sorted(ours) {
        return Err(theta_runtime::fault::said::file_version(Some(true)).text("the file has its hands in another order than this Theta: update Theta"));
    }
    if theirs != ours || index.meta["fingerprint"] != here {
        return Err(theta_runtime::fault::said::file_tree().text(theta_runtime::answers::another("game", &here, &index.meta["fingerprint"])));
    }
    // A low-memory game keeps no strategy sums: a file's (or the current strategy standing in for them) are not taken.
    let no_sums = game.last_iterate;
    let hands_at = game.ctx.hands.clone();
    let mut paths = paths.into_iter();
    let (mut read, mut chunk) = (vec![].into_iter(), 0);
    for_each_decision(&mut game.root, &mut |a| {
        let path = paths.next().ok_or("more decisions than the file")?;
        let d = loop {
            match read.next() {
                Some(d) => break d,
                None if chunk < index.chunks.len() => {
                    let (batch, after) = index.batch(r, chunk)?;
                    (read, chunk) = (batch.into_iter(), after);
                }
                None => return Err("a decision points to a missing chunk".into()),
            }
        };
        let hands = hands_of(a);
        if d.player != a.player || d.actions != a.actions.len() || d.hands != hands {
            return Err(format!(
                "decision '{path}': player {} with {} actions and {} hands in the file, player {} with {} and {} in the tree",
                d.player,
                d.actions,
                d.hands,
                a.player,
                a.actions.len(),
                hands
            ));
        }
        let m = d.actions * d.hands;
        // 16-bit strategies only (for viewing): they are the answer, kept as the sums the viewer reads.
        let viewing = d.strategy.is_some();
        if let (true, Some(p)) = (viewing, a.packed.as_mut()) {
            if p.strat.len() != m {
                p.strat = Row::from(&vec![0u16; m][..]);
            }
        }
        match (&mut a.packed, d.packed, d.regrets, d.strat_sum, d.strategy) {
            // Same storage: bit for bit.
            (Some(p), Some((rs, ss, r, s)), ..) => {
                p.regrets.assign(&r);
                p.strat.assign(&s);
                p.rscale = rs;
                p.sscale = ss;
            }
            (None, _, Some(r), Some(s), _) => {
                a.regrets.assign(&r);
                a.strat_sum.assign(&s);
            }
            // Other storage: through f32.
            (Some(p), None, Some(r), Some(s), _) => p.store(&r, &s),
            (None, Some((rs, ss, r, s)), ..) => {
                a.regrets.assign(&r.iter().map(|&x| x as f32 * rs).collect::<Vec<f32>>());
                a.strat_sum.assign(&s.iter().map(|&x| x as f32 * ss).collect::<Vec<f32>>());
            }
            (packed, None, _, _, Some(strategy)) => match packed {
                Some(p) => p.store(&vec![0.0; m], &strategy),
                None => {
                    a.regrets.assign(&vec![0.0; m]);
                    a.strat_sum.assign(&strategy);
                }
            },
            _ => return Err(format!("decision '{path}': an incomplete record")),
        }
        if no_sums && !viewing {
            a.strat_sum = Row::new();
            if let Some(p) = a.packed.as_mut() {
                p.strat = Row::new();
            }
        }
        if let Some(pred) = d.pred {
            a.pred = pred;
        }
        if let Some(acc) = d.acc {
            a.acc = acc;
        }
        a.lock = None;
        if let Some(l) = d.lock {
            a.set_lock(l, &path, &hands_at[a.player])?;
        }
        // Rows re-encoded in 16 bits are dithered hand by hand.
        a.tie();
        Ok(())
    })?;
    game.iterations = index.iteration();
    game.drawn = match &index.meta["method"]["random_state"] {
        Value::Null => 0,
        v => v.as_str().filter(|s| s.len() == 16).and_then(|s| u64::from_str_radix(s, 16).ok()).filter(|n| *n != 0).ok_or("the state of the random numbers (method.random_state) cannot be read: the file is damaged")?,
    };
    game.notes = theta_runtime::file_notes::Notes::read(&index.meta);
    game.notes.remarks = index.remarks.clone().unwrap_or_default();
    Ok(index)
}

/// [`install`] from a file.
pub fn install_file(game: &mut Game, path: &str) -> Result<Index, String> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(path, &e).text(format!("{path}: {e}")))?);
    install(game, &mut file).map_err(|e| format!("{path}: {e}"))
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
            assert!(e.contains("solve the spot again"), "{e}");
        }
    }
}
