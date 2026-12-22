#!/usr/bin/env node
// Split a GTO Wizard reference dump (poker-coach/tools/gtow_ref.js, GREF.download) into theta's fixtures.
//   node scripts/gtow_fixtures.js <gref dump .json> [out dir = fixtures/gtow]
// One JSON per spot: meta (source, library or custom, solution ids, date, the tree's structure in theta's terms:
// stacks, blinds, ante, ante_type, on_top), the tree menus on every saved line, the per-hand data with hand names
// (preflop: 169 classes in meta.order169; postflop: 1326 combos in GTOW's order, which is theta's, at the roots, and
// per class everywhere) and landmark checks. Format and field definitions: fixtures/gtow/README.md.
'use strict';
const fs = require('fs');
const path = require('path');

const [dumpFile, outDir = path.join(__dirname, '..', 'fixtures', 'gtow')] = process.argv.slice(2);
if (!dumpFile) { console.error('usage: gtow_fixtures.js <gref dump .json> [out dir]'); process.exit(1); }
const dump = JSON.parse(fs.readFileSync(dumpFile, 'utf8'));
fs.mkdirSync(outDir, { recursive: true });
const ORD = dump.meta.order169;
const DATE = dump.meta.date;
const LANDMARKS = ['AA', 'AKs', 'AKo', 'KK', 'T9s', '72o', '32o', '22'];

const EV_DEF = 'EV = the hand\'s expected share of the pot at the node: expected final stack minus the stack behind ' +
  'at the node (GTO Wizard\'s convention; theta\'s Pio-style EV + chips put in since the spot\'s root). Action EVs ' +
  'are the same for that action (fold = 0). bb.';
// GTOW's catalog entry (gameformats[].info), read 2026-12-17
const LIB_INFO = { MTTGeneral: 'GTOW catalog: accuracy 0.3% (of the pot), sizings "3-8", rake none, variant with_limps, ante 0.125', MTTHUGeneral: 'GTOW catalog: accuracy 0.2-0.3% (of the pot), sizings "3-6", rake none, ante 0.125' };
const OURS = { 'UTG': 'U8', 'UTG+1': 'U7', 'LJ': 'LJ', 'HJ': 'HJ', 'CO': 'CO', 'BTN': 'BTN', 'SB': 'SB', 'BB': 'BB' };

function landmarks(spot) {
  const out = {};
  for (const h of LANDMARKS) {
    const i = ORD.indexOf(h);
    out[h] = { index: i, reach: spot.reach[i], strategy: spot.f.map((r) => r[i]), hand_ev: spot.hand_ev[i] };
  }
  return out;
}

function preflopFixture(key, p) {
  const lib = p.src.lib;
  const first = Object.values(p.spots)[0];
  const players = first.players;
  const n = players.length;
  const stacks = players.map((x) => x.stack);
  const posted = players.map((x) => +(x.stack - x.behind).toFixed(4));
  let theta, anteNote;
  if (lib) {
    // Library: every seat posts 0.125bb out of a stack of depth + 0.125 (GTOW's "20bb" is 20.125 before posting).
    theta = { stacks, big_blind: 1, small_blind: 0.5, ante: 0.125, ante_type: 'regular', on_top: false };
    anteNote = `GTOW library ${lib.gametype} ${lib.depth}: every player antes 0.125bb (total ${0.125 * n}bb) out of a ` +
      `stack of ${lib.depth}bb, so each has ${lib.depth - 0.125}bb behind before the blinds (posted at the root: ` +
      `${posted.join(' / ')}; pot ${first.pot}). In theta: stacks ${lib.depth}, ante 0.125, ante_type regular, from ` +
      `the stack (equivalently "${lib.depth - 0.125}bb with the ante on top").`;
  } else {
    const ante = Math.max(...posted) - 1; // the BB posts blind + ante
    theta = { stacks, big_blind: 1, small_blind: 0.5, ante: +ante.toFixed(4), ante_type: 'bb_blind_first', on_top: false };
    anteNote = `GTOW custom tree: only the BB posts a ${ante}bb ante (BB ante), out of its stack (posted at the root: ` +
      `${posted.join(' / ')}; pot ${first.pot}). In theta: ante ${ante}, ante_type bb_blind_first or bb_ante_first ` +
      `(identical here: no stack is short of blind + ante; GTOW's order for a short BB is not verified), from the stack.`;
  }
  const spots = {};
  for (const [name, s] of Object.entries(p.spots)) {
    spots[name] = {
      line: s.line, actor: s.actor, actor_ours: OURS[s.actor] || s.actor, pot: s.pot,
      players: s.players, actions: s.actions, range_ev: s.range_ev,
      strategy: s.f, action_ev: s.ev, hand_ev: s.hand_ev, reach: s.reach,
      check: s.check, landmarks: null,
    };
    spots[name].landmarks = landmarks(s);
  }
  const depth = lib ? lib.depth : stacks[0];
  const anteTag = lib ? 'regular_ante' : 'bb_ante';
  const isHu = n === 2;
  const name = isHu ? `pushfold_lib_hu_${depth}bb.json` : `preflop_${lib ? 'lib' : 'custom'}_8max_${Math.round(depth)}bb_${anteTag}.json`;
  const meta = {
    format: 'theta-gtow-ref/1', source: 'GTOW', kind: lib ? 'library' : 'custom', street: 'preflop', date: DATE,
    label: p.label, solution: lib ? { gametype: lib.gametype, depth: lib.depth, stacks_type: isHu ? null : 'SYMMETRIC' } : { custom_solution_id: p.sol },
    model: 'chip_ev', rake: null, players: n, seats: players.map((x) => x.pos), seats_ours: players.map((x) => OURS[x.pos] || x.pos),
    theta, ante: anteNote,
    accuracy: lib ? LIB_INFO[lib.gametype] : 'GTOW custom solve, default accuracy (not stated in the API)',
    units: 'bb', order169: ORD, strategy: 'percent of the hands reaching the spot, per action (actions order), per class',
    ev: EV_DEF, eq_eqr: 'GTOW reports no preflop EQ or EQR: players_info hand_eqs / hand_eqrs are all 0 and the UI shows "-" (checked 2026-12-17 on this tree and on the heads-up library, also facing an all-in)',
    tree_note: 'tree = the action menu (codes, raise-to sizes in bb, all-in flag) at every node on the saved lines (each saved line and all its prefixes). R<x> = raise to x bb on the street; RAI / R<stack> = all-in.',
  };
  return [name, { meta, tree: p.tree, spots }];
}

function postflopFixture(board, o) {
  const lib = o.src ? o.src.lib : { gametype: 'MTTGeneral', depth: 40.125 };
  const root = o.nodes['flop root'];
  const oop = root.range.find((r) => r.oop_ip === 'OOP'), ip = root.range.find((r) => r.oop_ip === 'IP');
  const pl = root.players;
  // per street sizes seen in the saved tree (bb and fraction of the pot as GTOW gives it)
  const sizes = {};
  for (const [k, m] of Object.entries(o.tree)) {
    if (m.not_served) continue;
    const st = m.street.toLowerCase();
    sizes[st] ||= {};
    for (const a of m.actions) if (a.code !== 'X' && a.code !== 'C' && a.code !== 'F') {
      const kind = a.allin ? 'allin' : (m.actions.some((b) => b.code === 'F') ? 'raise' : 'bet');
      const who = m.actor;
      (sizes[st][who + ' ' + kind] ||= new Set()).add(a.allin ? 'all-in' : a.pct);
    }
  }
  for (const st of Object.keys(sizes)) for (const k of Object.keys(sizes[st])) sizes[st][k] = [...sizes[st][k]];
  const meta = {
    format: 'theta-gtow-ref/1', source: 'GTOW', kind: 'library', street: 'postflop', date: DATE, label: o.label, texture: o.texture,
    solution: { gametype: lib.gametype, depth: lib.depth, stacks_type: 'SYMMETRIC', preflop_actions: o.pre, board: o.board },
    model: 'chip_ev', rake: null,
    spot: `8-max MTT ChipEV library ${lib.depth}bb (ante 0.125bb each, from the stack): UTG-CO fold, BTN opens to 2.3bb, SB folds, BB calls. Flop ${o.board}, BB (OOP) vs BTN (IP).`,
    theta: { board: o.board, pot: root.pot, stack: Math.min(...pl.map((x) => x.behind)), oop: 'BB', ip: 'BTN', preflop_stacks: lib.depth, ante: 0.125, ante_type: 'regular', on_top: false,
      note: 'Postflop the ante is part of the pot: pot 6.1 = 2 x 2.3 + SB 0.5 + 8 x 0.125; 37.7bb behind each.' },
    runout: { turn: o.turn, river: o.river, line: 'flop X, the main c-bet, C; turn X X; river' },
    sizes_seen: sizes,
    accuracy: LIB_INFO.MTTGeneral,
    units: 'bb', order169: ORD, combos: dump.meta.combos + ' (theta\'s order too)',
    ev: EV_DEF + ' Range EV / EQ / EQR are GTOW\'s totals.',
    eq: 'EQ = the hand\'s equity against the other player\'s range at the node (GTOW hand_eqs).',
    eqr: 'EQR = EV / (EQ x pot), pot = everything in the middle at the node (GTOW hand_eqrs; checked: AsAh 10.356 / (0.8912 x 6.1) = 1.905).',
    per_combo: 'flop root, flop IP after check, flop OOP vs the c-bet, turn root and river root carry 1326-combo arrays (range, hand_ev, hand_eq, hand_eqr of both players; combo_strategy and combo_ev of the actor); every node carries per-class values.',
    tree_note: 'tree: key "<board> <flop actions>|<turn actions>|<river actions>" -> the actor\'s menu: code, size (bb put in on the street, raise-to), pct (GTOW betsize_by_pot: bet / pot, raise = (to - call) / pot after calling), all-in flag, end (the action ends the hand or goes to showdown).',
  };
  const nodes = {};
  for (const [name, n] of Object.entries(o.nodes)) {
    nodes[name] = n;
    if (n.combo_strategy) {
      const lm = {};
      for (const c of ['AsAh', 'KhKd', '7h6h', '5s4s', 'Td9d', '3d2d']) {
        const COMBOS = []; const RU = '23456789TJQKA', cards = []; for (const r of RU) for (const s of 'cdhs') cards.push(r + s);
        for (let i = 1; i < 52; i++) for (let j = 0; j < i; j++) COMBOS.push(cards[i] + cards[j]);
        let k = COMBOS.indexOf(c); if (k < 0) k = COMBOS.indexOf(c.slice(2) + c.slice(0, 2));
        const me = n.range.find((r) => r.pos === n.actor);
        if (me.range[k] > 0) lm[c] = { index: k, reach: me.range[k], strategy: n.combo_strategy.map((r) => r[k]), ev: me.hand_ev[k], eq: me.hand_eq[k], eqr: me.hand_eqr[k] };
      }
      nodes[name].landmarks = lm;
    }
  }
  const name = `postflop_lib_8max_40bb_btn_bb_${o.board}.json`;
  return [name, { meta, tree: o.tree, nodes }];
}

const written = [];
for (const [key, p] of Object.entries(dump.preflop)) {
  const root = p.tree[''];
  if (Object.values(p.spots)[0].players.length === 2 && root.actions.some((a) => a.code !== 'F' && !a.allin)) { console.log(`skip ${key}: heads-up but not push/fold (${root.actions.map((a) => a.code).join(' ')})`); continue; }
  const [n, f] = preflopFixture(key, p); fs.writeFileSync(path.join(outDir, n), JSON.stringify(f)); written.push(n); }
for (const [b, o] of Object.entries(dump.postflop)) { const [n, f] = postflopFixture(b, o); fs.writeFileSync(path.join(outDir, n), JSON.stringify(f)); written.push(n); }
for (const n of written) console.log(n, (fs.statSync(path.join(outDir, n)).size / 1024).toFixed(0) + ' KB');
