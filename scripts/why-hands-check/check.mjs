// Checks theta's WHY explanations (`postflop_why`, "Insights") against the solve they explain, with rules of its own
// (poker.mjs) and the words the web UI prints (words.mjs). See README.md in this folder.
//
//   node check.mjs --bin PATH/theta-website [--js DIR] [--only TEXT] [--street flop|turn|river] [--out FILE] [--threads N]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { cards, describe, key, matchups, parseRange, value } from './poker.mjs';
import { start } from './server.mjs';
import { POTS, RANGES, SPOTS } from './spots.mjs';
import { loadWords, pairClaims, sceneClaims } from './words.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));
const opt = { js: path.join(here, '../../crates/theta-server/web/app/js'), threads: '2' };
for (let i = 2; i < process.argv.length; i += 2) opt[process.argv[i].replace(/^--/, '')] = process.argv[i + 1];
const W = await loadWords(opt.js);

const { call, stop } = await start(opt.bin);

// ---------- tallies ----------
const SURFACES = ['hand', 'line', 'class', 'text'];
/** What an error is about: the hands named or described, the numbers, or words that cannot be true of the situation. */
const GROUP = { wording: 'words', 'equity denied on the river': 'words', 'text calls a call a bet': 'words', weight: 'numbers', frequency: 'numbers', gain: 'numbers', combos: 'numbers', 'parts do not add up': 'numbers', 'part amount': 'numbers', 'amount of a named hand': 'numbers', 'rows do not add up to the gain': 'numbers' };
const tally = { total: {}, wrong: {}, groups: {}, reasons: {}, notes: {}, byStreet: {}, spots: [], examples: {} };
for (const s of SURFACES) { tally.total[s] = 0; tally.wrong[s] = 0; tally.reasons[s] = {}; tally.groups[s] = { hands: 0, numbers: 0, words: 0 }; }
let spotNow = null;
const note = (what) => { tally.notes[what] = (tally.notes[what] || 0) + 1; };
/** One explanation: `bad` = [[code, sentence]...]. An explanation is wrong when it has any; each code counts once. */
function record(surface, where, bad) {
  tally.total[surface]++;
  const st = (tally.byStreet[`${surface} ${spotNow.street}`] ??= { total: 0, wrong: 0 });
  st.total++;
  spotNow.count[surface].total++;
  if (!bad.length) return;
  tally.wrong[surface]++;
  st.wrong++;
  spotNow.count[surface].wrong++;
  for (const g of new Set(bad.map((b) => GROUP[b[0]] ?? 'hands'))) tally.groups[surface][g]++;
  for (const code of new Set(bad.map((b) => b[0]))) tally.reasons[surface][code] = (tally.reasons[surface][code] || 0) + 1;
  for (const [code, sentence] of bad) {
    const list = (tally.examples[`${surface}: ${code}`] ??= []);
    // One example a spot, eight in all.
    if (list.length < 8 && !list.some((e) => e.startsWith(spotNow.board + ' '))) list.push(`${spotNow.board} ${where}: ${sentence}`);
  }
}

// --plant N: every Nth hand's answer gets one false statement before it is checked, to see that the checks bite.
const PLANTS = {
  'another kind of hand': (h) => { h.kind = h.kind === 'Set' ? 'Flush' : 'Set'; },
  'a frequency 5 points off': (h) => { h.frequency += h.frequency > 0.5 ? -0.05 : 0.05; },
  'a gain off by 5 % of the pot': (h, n) => { h.gain += 0.05 * n.pot; },
  'a part moved to another': (h, n) => { h.parts.value += 0.05 * n.pot; h.parts.pays -= 0.05 * n.pot; },
  'a named kind the other player does not hold': (h) => { const p = Object.keys(h.who).sort((a, b) => Math.abs(h.parts[b]) - Math.abs(h.parts[a]))[0]; if (!h.who[p]?.length || Math.abs(h.parts[p]) < 0.005) return false; // a part that is printed
    h.who[p].forEach((o) => { o.kind = 'Blocked'; }); },
  'the hand of a card on the board': (h, n) => { h.hand = n.board.slice(0, 2) + h.hand.slice(2); },
};
const planted = {};
let turnOf = 0;
function plant(h, n) {
  if (!opt.plant || ++turnOf % Number(opt.plant)) return null;
  const names = Object.keys(PLANTS);
  const what = names[Math.floor(turnOf / Number(opt.plant)) % names.length];
  return PLANTS[what](h, n) === false ? null : what;
}

const RANKS = '23456789TJQKA';
const className = ([a, b]) => { const [x, y] = [a, b].sort((p, q) => (q >> 2) - (p >> 2)); return RANKS[x >> 2] + RANKS[y >> 2] + (x >> 2 === y >> 2 ? '' : (x & 3) === (y & 3) ? 's' : 'o'); };
const near = (a, b, tol) => Math.abs(a - b) <= tol;
const louder = (a) => (a.action === 'fold' ? 0 : a.action === 'check' || a.action === 'call' ? 1 : 2 + (a.to ?? a.amount ?? 0));
const PLAYED = 0.05; // the products' own bar for an action whose line is solved
const kindOfAction = (a) => (a.action === 'fold' || a.action === 'check' || a.action === 'call' ? a.action : 'bet');

async function runSpot(spec) {
  const t0 = Date.now();
  const pot = POTS[spec.pot];
  const handle = 'why-check';
  spotNow = { board: spec.board, texture: spec.texture, street: spec.street, ranges: spec.ranges, pot: spec.pot, count: Object.fromEntries(SURFACES.map((s) => [s, { total: 0, wrong: 0 }])), nodes: 0, pairs: 0, numbers: 0 };
  const solved = await call('postflop_solve', {
    handle, board: spec.board, pot: pot.pot, stack: pot.stack, oop_range: RANGES[spec.ranges].oop, ip_range: RANGES[spec.ranges].ip,
    bets: spec.bets, cap: spec.cap, accuracy: spec.accuracy, max_iterations: spec.max_iterations, device: 'cpu', threads: Number(opt.threads),
  });
  spotNow.exploitability_pct = solved.exploitability_pct;
  spotNow.iterations = solved.iterations;

  // ---------- the solve, read node by node ----------
  const cache = new Map();
  const node = async (p) => {
    if (!cache.has(p)) {
      const n = await call('postflop_node', { handle, line: p, hands: true });
      if (n.type === 'decision') {
        n.by = new Map(n.hands.map((x) => [key(...cards(x.hand)), x]));
        n.p = n.player === 'OOP' ? 0 : 1;
      }
      cache.set(p, n);
    }
    return cache.get(p);
  };
  const board0 = cards(spec.board);
  const start = ['oop', 'ip'].map((k) => [...parseRange(RANGES[spec.ranges][k]).values()].filter((h) => !h.cards.some((c) => board0.includes(c))));
  /** Both ranges at a decision by the checker's own bookkeeping: the starting weights times the strategies on the way. */
  async function ranges(p) {
    const toks = p.split(':').slice(2);
    let at = 'r:0';
    const out = start.map((l) => l.map((h) => ({ cards: h.cards, w: h.weight })));
    for (const t of toks) {
      const n = await node(at);
      if (n.type === 'decision') {
        const k = n.actions.findIndex((a) => a.token === t);
        for (const h of out[n.p]) h.w *= n.by.get(key(...h.cards))?.strategy[k] ?? 0;
      } else {
        const c = cards(t)[0];
        for (const l of out) for (const h of l) if (h.cards.includes(c)) h.w = 0;
      }
      at += `:${t}`;
    }
    return out.map((l) => l.filter((h) => h.w > 0));
  }

  /** EV of hero hand h against villain hand v after `p` (both on the solve's strategies), in chips from the root. */
  async function pairValues(p, hero, H, V) {
    const n = await node(p);
    const nh = H.length, nv = V.length;
    const out = new Float64Array(nh * nv);
    const chips = new Float64Array(nh * nv); // what the hero has put in when the hand ends
    if (n.type === 'end') {
      // The last decision, its action, and a card dealt after an all-in.
      const toks = p.split(':');
      const dealt = /^[2-9TJQKA][cdhs]$/.test(toks.at(-1)) ? cards(toks.pop()) : [];
      const last = toks.pop();
      const parent = await node(toks.join(':'));
      const inv = [parent.invested.oop, parent.invested.ip];
      const dead = parent.pot - inv[0] - inv[1];
      if (last === 'f') {
        const won = parent.p !== hero;
        out.fill(won ? dead + inv[1 - hero] : -inv[hero]);
        chips.fill(inv[hero]);
        return { ev: out, chips };
      }
      const put = Math.max(...inv);
      const board = [...cards(parent.board), ...dealt];
      const runs = board.length === 5 ? [[]] : [...Array(52).keys()].filter((c) => !board.includes(c)).map((c) => [c]);
      if (board.length < 4) throw new Error('values against single hands are worked out on turns and rivers only');
      const cnt = new Float64Array(nh * nv);
      for (const run of runs) {
        const st = (l) => l.map((h) => (run.length && h.cards.includes(run[0]) ? -1 : value([...board, ...run, ...h.cards])));
        const [x, y] = [st(H), st(V)];
        for (let i = 0; i < nh; i++) for (let j = 0; j < nv; j++) {
          if (x[i] < 0 || y[j] < 0) continue;
          cnt[i * nv + j]++;
          out[i * nv + j] += x[i] > y[j] ? dead + put : x[i] < y[j] ? -put : dead / 2;
        }
      }
      for (let k = 0; k < out.length; k++) { out[k] = cnt[k] ? out[k] / cnt[k] : 0; chips[k] = put; }
      return { ev: out, chips };
    }
    if (n.type === 'chance') {
      const cnt = new Float64Array(nh * nv);
      for (const c of n.cards) {
        const r = await pairValues(`${p}:${c}`, hero, H, V);
        const x = cards(c)[0];
        for (let i = 0; i < nh; i++) for (let j = 0; j < nv; j++) {
          if (H[i].cards.includes(x) || V[j].cards.includes(x)) continue;
          cnt[i * nv + j]++;
          out[i * nv + j] += r.ev[i * nv + j];
          chips[i * nv + j] += r.chips[i * nv + j];
        }
      }
      for (let k = 0; k < out.length; k++) if (cnt[k]) { out[k] /= cnt[k]; chips[k] /= cnt[k]; }
      return { ev: out, chips };
    }
    for (const [k, a] of n.actions.entries()) {
      const r = await pairValues(`${p}:${a.token}`, hero, H, V);
      const mine = n.p === hero;
      const s = (mine ? H : V).map((h) => n.by.get(key(...h.cards))?.strategy[k] ?? 1 / n.actions.length);
      for (let i = 0; i < nh; i++) for (let j = 0; j < nv; j++) {
        const f = mine ? s[i] : s[j];
        out[i * nv + j] += f * r.ev[i * nv + j];
        chips[i * nv + j] += f * r.chips[i * nv + j];
      }
    }
    return { ev: out, chips };
  }

  // ---------- one decision ----------
  async function decision(p) {
    const n = await node(p);
    if (n.type !== 'decision') return;
    const board = cards(n.board);
    const river = board.length === 5;
    const hero = n.p;
    const own = await ranges(p);
    const H = own[hero];
    const V = own[1 - hero];
    if (!H.length || !V.length) return;
    spotNow.nodes++;
    const dH = H.map((h) => describe(board, h.cards));
    const dV = V.map((h) => describe(board, h.cards));
    const m = matchups(board, H.map((h) => h.cards), V.map((h) => h.cards));
    const nv = V.length;
    const index = new Map(H.map((h, i) => [key(...h.cards), i]));
    const level = (k) => m.tie[k] > 0.5 && Math.abs(m.eq[k] - 0.5) < 0.05;
    const kindV = (i, j) => (level(i * nv + j) ? 'the same hand' : dV[j].name);
    const ok = (a) => a.action === 'fold' || a.frequency >= PLAYED;
    const pairs = [];
    n.actions.forEach((b, x) => n.actions.forEach((t, y) => { if (x !== y && louder(b) < louder(t) && ok(b) && ok(t)) pairs.push([x, y]); }));
    for (const [x, y] of pairs) {
      const [b, t] = [n.actions[x], n.actions[y]];
      const w = await call('postflop_why', { handle, line: p, base: b.token, target: t.token, aside: false });
      spotNow.pairs++;
      const where = `${n.player} at ${p}, ${t.label} over ${b.label}`;
      const closes = t.action === 'call';
      const baseIs = kindOfAction(b);
      // What the other player does against the target, hand by hand: [fold, call, raise].
      const reply = closes ? null : await node(`${p}:${t.token}`);
      const does = V.map((h) => {
        if (closes) return [0, 1, 0];
        const s = reply.by.get(key(...h.cards))?.strategy;
        const r = [0, 0, 0];
        if (s) reply.actions.forEach((a, k) => { r[a.action === 'fold' ? 0 : a.action === 'call' || a.action === 'check' ? 1 : 2] += s[k]; });
        return r;
      });
      // On the river a better hand may also fold after its raise, to a raise back (USAGE.md, `bluff`).
      const ACT = { value: [1, 2], bluff: river ? [0, 2] : [0], denial: [0], draw: [1, 2], lost: [0], pays: [1], raised: [2], bloat: [1], split: [1, 2] };
      const numbers = river || (spec.recompute && board.length >= 4) ? await recompute(p, x, y, { hero, H, V, m, closes, river, reply, kindV }) : null;
      if (numbers) spotNow.numbers++;
      /** Why the sentence about `part` is not true of any of the hero's hands `is` against the other player's `kind`, or null.
       *  A hand counts for the kind when it is in his range, meets the hero's hand and takes the reply the part is about at
       *  least 0.5 % of the time. */
      const named = (part, kind, is, text) => {
        const claims = pairClaims(text);
        let why = 'not in his range';
        for (const i of is) for (let j = 0; j < nv; j++) {
          const k = i * nv + j;
          if (Number.isNaN(m.eq[k]) || kindV(i, j) !== kind) continue;
          if (why === 'not in his range') why = `never ${ACT[part].map((a) => ['folds', 'calls', 'raises'][a]).join(' or ')}`;
          if (ACT[part].reduce((s, a) => s + does[j][a], 0) < 0.005) continue;
          const f = kind === 'the same hand' ? [] : claims.map((c) => c({ eq: m.eq[k], now: m.now[k], river })).filter(Boolean);
          if (!f.length) return null;
          why = f[0];
        }
        return why;
      };
      const words = (part, surface) => W.words(part, { river, closes, base: baseIs, surface });
      const betWord = (word, i, dh, parts, amounts) => {
        const says = [];
        // The largest gain names the bet.
        const want = { value: /^value bet$/, bluff: /bluff/, denial: /equity denial|folds out (worse|the same hand)/, draw: /^draw$|block bet|gains against better/, split: /splits the pot/ };
        const best = Math.max(...Object.keys(want).map((k) => parts[k]));
        const named2 = Object.keys(want).find((k) => want[k].test(word));
        if (!closes && best > 0.005 && !(named2 && parts[named2] >= best - 1e-6)) says.push(['bet not named by its largest gain', `"${word}" for ${dh.name.toLowerCase()}, gains ${Object.keys(want).map((k) => `${k} ${parts[k].toFixed(2)}`).join(', ')}`]);
        const same = (amounts.denial || []).filter((o) => o.kind === 'the same hand').reduce((s, o) => s + o.amount, 0);
        if (/folds out/.test(word) && /same/.test(word) !== same > parts.denial / 2) says.push(['folds out the wrong hands', `"${word}" for ${dh.name.toLowerCase()}: ${same.toFixed(3)} of ${parts.denial.toFixed(3)} from the same hand`]);
        if (closes && word === 'value call' && parts.split > parts.value) says.push(['bet not named by its largest gain', `"${word}" for ${dh.name.toLowerCase()} that gains ${parts.split.toFixed(2)} by splits and ${parts.value.toFixed(2)} from worse hands`]);
        if (/^(draw|semi-bluff|drawing call)$/.test(word) && !dh.draw) says.push(['hand called a draw, has none', `"${word}" for ${dh.name.toLowerCase()} without a flush or straight draw`]);
        if (/block/.test(word) && numbers && !numbers.cheaper(i)) says.push(['block bet that costs more', `"${word}", but against the better hands that call it puts in more chips than the check`]);
        if (/equity denial/.test(word) && river) says.push(['equity denied on the river', `"${word}" with no card to come`]);
        if (/float/.test(word) && (dh.made || dh.draw)) says.push(['float with a hand', `"${word}" for ${dh.name.toLowerCase()}`]);
        if (/improve/.test(word)) {
          // "a made hand that is behind now and catches up": behind on this board the hands its largest part comes from.
          const top = (amounts.draw || []).slice().sort((a, b2) => b2.amount - a.amount)[0]?.kind;
          let behind = false;
          for (let j = 0; j < nv; j++) if (kindV(i, j) === top && m.now[i * nv + j] < 0) behind = true;
          if (!behind) says.push(['call to improve while ahead', `"${word}" with ${dh.name.toLowerCase()}, ahead now of ${top?.toLowerCase()}`]);
        }
        return says;
      };

      // ---------- 1. one hand, as My Hands prints it ----------
      const seen = new Set();
      for (const h of w.hands) {
        if (h.weight < 0.01) continue; // under one percent of a combo: nobody holds it here
        const trick = plant(h, n);
        const held = tally.wrong.hand;
        const c = cards(h.hand);
        const i = index.get(key(...c));
        const bad = [];
        if (i == null) { bad.push(['hand not in the range', `${h.hand} is not in ${n.player}'s range here`]); record('hand', where, bad); if (trick) { (planted[trick] ??= [0, 0])[0]++; planted[trick][1]++; } continue; }
        seen.add(i);
        const x0 = n.by.get(key(...c));
        const name = h.hand;
        if (c.some((q) => board.includes(q))) bad.push(['card on the board', name]);
        if (!near(h.weight, H[i].w, 1e-3)) bad.push(['weight', `${name}: weight ${h.weight}, ${H[i].w} by the line`]);
        if (h.kind !== dH[i].name) bad.push(['hand described wrongly', `${name} is called ${h.kind}; it is ${dH[i].name}`]);
        if (!near(h.frequency, x0.strategy[y], 1e-3)) bad.push(['frequency', `${name}: ${h.frequency}, solve ${x0.strategy[y]}`]);
        const gain = x0.action_ev[y] - x0.action_ev[x];
        if (Number.isFinite(gain) && !near(h.gain, gain, 3e-3 * n.pot)) bad.push(['gain', `${name}: ${h.gain}, EVs ${gain}`]);
        if (!near(Object.values(h.parts).reduce((a, q) => a + q, 0), h.gain, 1e-3 * n.pot)) bad.push(['parts do not add up', name]);
        for (const [part, v] of Object.entries(h.parts)) {
          if (numbers && !near(v, numbers.parts[i][part], 4e-3 * n.pot)) bad.push(['part amount', `${name}: ${part} ${v.toFixed(3)}, recomputed ${numbers.parts[i][part].toFixed(3)}`]);
          if (Math.abs(v) < 0.005) continue;
          const text = words(part, 'hand');
          const line = `${text.label}: ${text.tip}`;
          for (const f of sceneClaims(line, { river, base: baseIs })) bad.push(['wording', `${name}: "${line}": ${f}`]);
          const top = W.model?.handNames ? W.model.handNames(h, part).map((k) => h.who[part].find((o) => o.kind === k)) : (h.who[part] || []).filter((o) => Math.abs(o.amount) >= 5e-4).sort((q, r) => Math.abs(r.amount) - Math.abs(q.amount)).slice(0, 2);
          note(top.length ? 'parts of 0.005 bb or more with a hand named' : 'parts of 0.005 bb or more with nobody named');
          for (const o of top) {
            note('hands named');
            const f = named(part, o.kind, [i], line);
            if (f) bad.push(['names a hand that does not belong', `${name} (${dH[i].name}): "${text.label}" from ${o.kind} ("${text.tip}"): ${f}`]);
            // "A bigger pot to draw to, or a cheaper showdown" against hands this one never catches (under 2 % equity): only the
            // cheaper showdown is left, and that can be counted where the split is recomputed.
            if (!river && /bigger pot to draw to/.test(line)) {
              let dead = true;
              for (let j = 0; j < nv; j++) if (kindV(i, j) === o.kind && m.eq[i * nv + j] >= 0.02) dead = false;
              if (dead) {
                note(`draw / block from hands it cannot catch, ${numbers ? (numbers.cheaper(i) ? 'at a cheaper price' : 'at no cheaper price') : 'price not worked out'}`);
                if (numbers && !numbers.cheaper(i)) bad.push(['names a hand that does not belong', `${name} (${dH[i].name}): "${line}" from ${o.kind}: it has under 2 % equity against them and pays more than after the ${baseIs}`]);
              }
            }
            if (numbers && !near(o.amount, numbers.who[i][part][o.kind] ?? 0, 4e-3 * n.pot)) bad.push(['amount of a named hand', `${name}: ${part} from ${o.kind} ${o.amount.toFixed(3)}, recomputed ${(numbers.who[i][part][o.kind] ?? 0).toFixed(3)}`]);
          }
        }
        note(`${spotNow.street}${numbers ? '' : ' (not recomputed)'}: "${h.bet}"`);
        bad.push(...betWord(h.bet, i, dH[i], h.parts, h.who).map(([c2, s]) => [c2, `${name}: ${s}`]));
        record('hand', where, bad);
        if (trick) { const p2 = (planted[trick] ??= [0, 0]); p2[0]++; if (tally.wrong.hand > held) p2[1]++; }
      }
      for (const [i, h] of H.entries()) if (h.w >= 0.011 && !seen.has(i)) record('hand', where, [['hand missing', h.cards.join()]]);

      // ---------- 2. a kind of hand, as the Insights panel prints it (its line and tooltip) ----------
      if (!closes) {
        for (const l of w.lines.filter((q) => q.combos > 0.05)) {
          const is = H.map((_, i) => i).filter((i) => dH[i].name === l.kind && !V.every((_, j) => Number.isNaN(m.eq[i * nv + j])));
          const bad = [];
          const combos = is.reduce((s, i) => s + H[i].w, 0);
          const f = is.reduce((s, i) => s + H[i].w * n.by.get(key(...H[i].cards)).strategy[y], 0) / combos;
          if (!near(l.combos, combos, 5e-3 * Math.max(1, combos))) bad.push(['combos', `${l.kind}: ${l.combos}, counted ${combos}`]);
          else if (!near(l.frequency, f, 2e-3)) bad.push(['frequency', `${l.kind}: ${l.frequency}, solve ${f}`]);
          const top = Object.entries(l.bet_parts).filter(([q, v]) => v > 0 && ['value', 'bluff', 'denial', 'draw', 'split'].includes(q)).sort((q, r) => r[1] - q[1])[0];
          if (top) {
            const text = words(top[0], 'line');
            const line = `${text.label}: ${text.tip}`;
            for (const g of sceneClaims(line, { river, base: baseIs })) bad.push(['wording', `${l.kind}: "${line}": ${g}`]);
            const who = W.model?.lineNames ? W.model.lineNames(l, top[0]) : l.from[top[0]].slice(0, 2).map((o) => o.kind);
            for (const k of who) {
              const g = named(top[0], k, is.filter((i) => n.by.get(key(...H[i].cards)).strategy[y] > 0), line);
              if (g) bad.push(['names a hand that does not belong', `${l.kind}: "${text.label}" from ${k}: ${g}`]);
              const o = l.from[top[0]].find((q) => q.kind === k);
              if (o.amount < 0.02 * top[1]) bad.push(['names a hand that brings under 2 %', `${l.kind}: "Mostly ${text.label.toLowerCase()} from ${who.join(', ')}": ${k} brings ${(100 * o.amount / top[1]).toFixed(1)} % of it`]);
            }
          }
          record('line', where, bad);
        }
      }

      // ---------- 3. a cell of the grid, as the Sims page's Insights prints it ----------
      if (!closes) {
        const cls = new Map();
        for (const h of w.hands) { const c = className(cards(h.hand)); if (!cls.has(c)) cls.set(c, []); cls.get(c).push(h); }
        for (const [c, rows] of cls) {
          const wt = rows.reduce((s, r) => s + r.weight, 0);
          if (wt < 0.01) continue;
          const v = W.model?.classWhy ? W.model.classWhy(rows) : legacyClass(rows);
          const bad = [];
          // The columns the table shows, to the two digits it prints.
          const sum = Object.entries(v.parts).reduce((s, q) => s + q[1], 0);
          if (Math.abs(sum - v.gain) > 0.02) bad.push(['rows do not add up to the gain', `${c}: ${sum.toFixed(2)} against ${v.gain.toFixed(2)}`]);
          // Every combo is what the heading says, or the heading says it is not true of all.
          const off = (field, list) => rows.filter((r) => r.weight >= 0.01 && !list.includes(r[field]));
          const [k2, b2] = [off('kind', v.kinds), off('bet', v.bets)];
          if (k2.length) bad.push(['heading true of some combos only', `${c} is headed "${v.kinds.join(' / ')}"; ${k2[0].hand} is ${k2[0].kind}`]);
          if (b2.length) bad.push(['heading true of some combos only', `${c} is headed "${v.bets.join(' / ')}"; ${b2[0].hand} is a ${b2[0].bet}`]);
          record('class', where, bad);
        }
      }

      // ---------- 4. the operation's own text ----------
      const bad = [];
      if (closes && /% bet\b/.test(w._text)) bad.push(['text calls a call a bet', w._text.split('\n')[1]?.trim()]);
      record('text', where, bad);
    }
  }

  /** The split worked out again from the solve's strategies, one pair of hands at a time (docs: the table in theta-postflop's
   *  why.rs), in chips per hand the hero can meet. */
  async function recompute(p, x, y, { hero, H, V, m, closes, river, reply, kindV }) {
    const n = await node(p);
    const nv = V.length;
    const at = `${p}:${n.actions[y].token}`;
    const b = await pairValues(`${p}:${n.actions[x].token}`, hero, H, V);
    const replies = [];
    if (closes) replies.push({ kind: 1, f: V.map(() => 1), v: await pairValues(at, hero, H, V), fold: null });
    else for (const [k, a] of reply.actions.entries()) {
      const child = `${at}:${a.token}`;
      const kind = a.action === 'fold' ? 0 : a.action === 'call' || a.action === 'check' ? 1 : 2;
      const c = kind === 2 && river ? await node(child) : null;
      const back = c?.type === 'decision' && c.p === hero ? c.actions.find((z) => z.action === 'fold') : null;
      replies.push({ kind, f: V.map((h) => reply.by.get(key(...h.cards))?.strategy[k] ?? 0), v: await pairValues(child, hero, H, V), ...(await (async () => { const q = back ? await pairValues(`${child}:${back.token}`, hero, H, V) : null; return { fold: q?.ev ?? null, foldChips: q?.chips ?? null }; })()) });
    }
    const NAMES = ['value', 'denial', 'bluff', 'draw', 'lost', 'pays', 'bloat', 'raised', 'split'];
    const parts = H.map(() => Object.fromEntries(NAMES.map((q) => [q, 0])));
    const who = H.map(() => Object.fromEntries(NAMES.map((q) => [q, {}])));
    for (let i = 0; i < H.length; i++) {
      let d = 0;
      for (let j = 0; j < nv; j++) if (!Number.isNaN(m.eq[i * nv + j])) d += V[j].w;
      if (!d) continue;
      for (let j = 0; j < nv; j++) {
        const k = i * nv + j;
        if (Number.isNaN(m.eq[k])) continue;
        const same = m.tie[k] > 0.5 && Math.abs(m.eq[k] - 0.5) < 0.05;
        const ahead = m.eq[k] > 0.5;
        const put = (part, g) => { const a = (g * V[j].w) / d; parts[i][part] += a; const kd = kindV(i, j); who[i][part][kd] = (who[i][part][kd] || 0) + a; };
        for (const r of replies) {
          const g = r.f[j] * (r.v.ev[k] - b.ev[k]);
          if (g > 0) {
            if (r.kind === 0) put(same || ahead ? 'denial' : 'bluff', g);
            else if (same) put('split', g);
            else if (ahead) put('value', g);
            else if (r.kind === 2 && river) {
              const more = r.fold ? Math.min(g, Math.max(0, r.f[j] * (r.v.ev[k] - r.fold[k]))) : g;
              put('bluff', more);
              put('draw', g - more);
            } else put('draw', g);
          } else if (g < 0) put(r.kind === 0 ? 'lost' : r.kind === 2 ? 'raised' : same || ahead ? 'bloat' : 'pays', g);
        }
      }
    }
    return {
      parts, who,
      /** Against the better hands that call or raise and still leave a gain, does the hero put in fewer chips than after the
       *  base? Not the same hand (a chop gives the chips back). A river raise counts as far as the hand gains by folding to it:
       *  chips put in by raising back belong to the bluff part. */
      cheaper(i) {
        let s = 0;
        for (let j = 0; j < nv; j++) {
          const k = i * nv + j;
          if (Number.isNaN(m.eq[k]) || m.eq[k] > 0.5) continue;
          if (m.tie[k] > 0.5 && Math.abs(m.eq[k] - 0.5) < 0.05) continue;
          for (const r of replies) {
            if (r.kind === 0 || !(r.f[j] * (r.v.ev[k] - b.ev[k]) > 0)) continue;
            if (r.kind === 2 && river && r.fold) { if (r.fold[k] > b.ev[k]) s += V[j].w * r.f[j] * (r.foldChips[k] - b.chips[k]); } else s += V[j].w * r.f[j] * (r.v.chips[k] - b.chips[k]);
          }
        }
        return s <= 0;
      },
    };
  }

  // ---------- which decisions ----------
  // On the spot's own street: every decision. Below it (flop spots): the turn after check-check and after bet-call, one card each.
  async function visit(p, deep) {
    const n = await node(p);
    if (n.type === 'end') return;
    if (n.type === 'chance') {
      if (!deep) return;
      const c = n.cards[(p.length * 7) % n.cards.length];
      const q = `${p}:${c}`;
      await decision(q);
      const next = await node(q);
      if (next.type === 'decision') for (const a of next.actions) { const r = await node(`${q}:${a.token}`); if (r.type === 'decision') await decision(`${q}:${a.token}`); }
      return;
    }
    await decision(p);
    for (const a of n.actions) if (a.frequency >= PLAYED) await visit(`${p}:${a.token}`, deep);
  }
  await visit('r:0', spec.street === 'flop');
  await call('postflop_close', { handle });
  spotNow.seconds = Math.round((Date.now() - t0) / 1000);
  tally.spots.push(spotNow);
  const c = spotNow.count;
  console.log(`${spec.board.padEnd(11)} ${spec.street.padEnd(5)} ${spec.ranges.padEnd(6)} ${spec.pot.padEnd(6)} expl ${Number(solved.exploitability_pct).toFixed(2)} % it ${solved.iterations}  nodes ${spotNow.nodes} comparisons ${spotNow.pairs}  ${SURFACES.map((s) => `${s} ${c[s].wrong}/${c[s].total}`).join('  ')}  ${spotNow.seconds} s`);
}

/** The Sims page's cell before `whymodel.js`: the first combo names the cell, and there is no Split row. */
function legacyClass(rows0) {
  const rows = rows0.filter((r) => r.weight > 0);
  const w = rows.reduce((s, r) => s + r.weight, 0);
  const P = (k) => rows.reduce((s, r) => s + r.weight * (r.parts[k] || 0), 0) / w;
  return { parts: { value: P('value'), bluff: P('bluff'), denial: P('denial'), draw: P('draw'), costs: P('pays') + P('bloat') + P('raised') + P('lost') }, gain: rows.reduce((s, r) => s + r.weight * r.gain, 0) / w, kinds: [rows[0].kind], bets: [rows[0].bet] };
}

let failed = null;
try {
  for (const s of SPOTS) if ((!opt.only || opt.only.split(',').some((q) => s.board.startsWith(q))) && (!opt.street || opt.street === s.street)) await runSpot(s);
} catch (e) { failed = e; }
stop();
if (failed) throw failed;
for (const s of SURFACES) if (tally.total[s]) console.log(`${s}: ${tally.wrong[s]} wrong of ${tally.total[s]} (${(100 * tally.wrong[s] / tally.total[s]).toFixed(1)} %)`, tally.groups[s], tally.reasons[s]);
console.log('notes', tally.notes);
if (opt.plant) console.log('planted errors, [made, caught]', planted);
if (opt.out) fs.writeFileSync(opt.out, JSON.stringify(tally, null, 1));
