// theta app: the nodelock panel of a postflop decision (operations postflop_lock, postflop_locks, postflop_study).
// MOCKUP for the owner's approval (branch theta-nodelock-parity; design: "Theta Poker redesign" Nodelock.dc.html).
// Left: Set by (Whole range: one slider per action, pin one while the others rescale, hands chosen by EV / Paint
// hands: a mix and presets), Which hands (All hands / Only painted hands), Earlier play (Re-solve the whole hand /
// Keep earlier play fixed / Keep <player>'s earlier play fixed), Every runout (turn / river lines), Undo, Reset.
// Centre: Range | Hand classes | Combos, the range's mix bar, the 13x13 grid with nodelock marks, Nodelock all /
// Unlock all. Right: theory vs nodelocked frequencies, the sim's nodelocks (× removes one, Undo last, Unlock all),
// Nodelock and re-solve.

import { amountUnit } from './simsmodel.js';
import { run } from './api.js';
import { boardCards } from './boardtext.js';
import { CLASS_NAMES, RANKS, cellClass } from './range.js';
import { h, clear, fmt, button, icon, ICONS, kv, problemEl } from './ui.js';
import { about, potPct } from './problem.js';
import { goesTo } from './stoprule.js';
import { inNodeOrder } from './frequencies.js';

const SUIT_ORDER = 'shdc';

/** "AhKh" -> "AKs", "AhKd" -> "AKo", "AhAd" -> "AA" (ranks high first). */
export function classOf(hand) {
  let [r1, s1, r2, s2] = hand;
  if (RANKS.indexOf(r1) < RANKS.indexOf(r2)) [r1, s1, r2, s2] = [r2, s2, r1, s1];
  if (r1 === r2) return r1 + r2;
  return r1 + r2 + (s1 === s2 ? 's' : 'o');
}

const lockIcon = (size = 11) => icon(ICONS.lock, size);

/** Every combo of a hand class ("A4s" -> As4s, Ah4h, Ad4d, Ac4c; "AA" -> 6; "A4o" -> 12), suits in SUIT_ORDER. */
export function combosOf(name) {
  const [r1, r2, t] = name;
  const out = [];
  for (const a of SUIT_ORDER) for (const b of SUIT_ORDER) {
    if (r1 === r2 ? SUIT_ORDER.indexOf(b) <= SUIT_ORDER.indexOf(a) : (t === 's') !== (a === b)) continue;
    out.push(r1 + a + r2 + b);
  }
  return out;
}

/** The board's cards as a set of "Ks", "9d", ... */
export const boardSet = (board) => new Set(boardCards(board));

/** A combo in suit symbols: "As4s" -> "A♠4♠". */
export const comboText = (c) => c.replace(/[shdc]/g, (x) => '♠♥♦♣'[SUIT_ORDER.indexOf(x)]);

const STREETS = { 3: 'flop', 4: 'turn', 5: 'river' };

// Theory: each decision's frequencies (deco order) from the last solve with no nodelock in the sim, by handle and line,
// so that after a nodelocked re-solve the panel still compares with the solve before it.
const THEORY_KEY = 'theta.nodelock.theory';
const theoryOf = (key) => { try { return JSON.parse(sessionStorage.getItem(THEORY_KEY) || '{}')[key] || null; } catch { return null; } };
function keepTheory(key, freqs) {
  try { const all = JSON.parse(sessionStorage.getItem(THEORY_KEY) || '{}'); all[key] = freqs; sessionStorage.setItem(THEORY_KEY, JSON.stringify(all)); } catch { /* refused */ }
}

// Hand classes as theta-cards' categories.rs names them (MADE / DRAWS, best first) and their labels.
const MADE = [['straight_flush', 'Straight flush'], ['quads', 'Quads'], ['full_house', 'Full house'], ['flush', 'Flush'], ['straight', 'Straight'],
  ['set', 'Set'], ['trips', 'Trips'], ['two_pair', 'Two pair'], ['overpair', 'Overpair'], ['top_pair_top_kicker', 'Top pair, top kicker'],
  ['top_pair_good_kicker', 'Top pair, good kicker'], ['top_pair_weak_kicker', 'Top pair, weak kicker'], ['pocket_below_top', 'Pocket pair below top pair'],
  ['middle_pair', 'Middle pair'], ['weak_pair', 'Weak pair'], ['ace_high', 'Ace high'], ['king_high', 'King high'], ['nothing', 'Nothing']];
const DRAWS = [['combo_draw', 'Combo draw'], ['nut_flush_draw', 'Nut flush draw'], ['flush_draw', 'Flush draw'], ['oesd', 'Open-ended'],
  ['gutshot', 'Gutshot'], ['backdoor_flush', 'Backdoor flush draw'], ['overcards', 'Overcards']];
const CLASS_LABEL = new Map([...MADE, ...DRAWS]);
const CLASS_RANK = new Map([...MADE, ...DRAWS].map(([k], i) => [k, i]));
/** Rows of a class map in strength order, labelled. */
const ranked = (m) => [...m].sort(([a], [b]) => (CLASS_RANK.get(a) ?? 99) - (CLASS_RANK.get(b) ?? 99)).map(([k, xs]) => [CLASS_LABEL.get(k) || k, xs]);

/** An action's short name: Check, Call, Fold, All-in, bNN / rNN (% of the pot). */
export function actName(a) {
  if (a.allin) return 'All-in';
  if (a.action === 'bet' || a.action === 'raise') return `${a.action === 'raise' ? 'r' : 'b'}${Math.round(a.pct_pot ?? 0)}`;
  return a.action ? a.action[0].toUpperCase() + a.action.slice(1) : a.label;
}

/**
 * Opens the panel. node: postflop_node with hands; deco: decorate(node.actions); runLock(args): runs postflop_lock as
 * a job with the page's progress and resolves when solved; goingOn: what those runs name of how to solve (postflopform.js againArgs); onDone(): after any change.
 */
export function openNodelock({ handle, path, node, deco, goingOn, runLock, onDone, names = {} }) {
  const n = node.actions.length;
  /** A player by position (BB, BTN, ...) when the spot has them, else OOP / IP. */
  const seat = (p) => names[p] || p;
  const side = node.player;
  const who = seat(side);
  const live = (node.hands || []).filter((x) => x.weight > 0);
  const total = live.reduce((s, x) => s + x.weight, 0) || 1;
  const current = deco.map((a) => a.frequency ?? 0); // as solved now (with the sim's nodelocks, if any)
  const tkey = `${handle}|${path}`;
  let theory = theoryOf(tkey) || current;
  /** Theory as text: unknown when the sim was nodelocked before this page saw it solved without. */
  const theoryText = (i) => (theoryOf(tkey) || !st.simLocked ? fmt.pct1(theory[i]) : '–');
  const onBoard = boardSet(node.board);
  const byHand = new Map();
  for (const x of live) { byHand.set(x.hand, x); byHand.set(x.hand.slice(2) + x.hand.slice(0, 2), x); }
  const dealt = path.split(':').slice(2).some((t) => /^[2-9TJQKA][shdc]$/.test(t));
  const st = {
    mode: 'range', tab: 'range', scope: 'all', earlier: 'none', runouts: false,
    simLocked: false, shares: current.slice(), pin: null, moved: false, set: [],
    says: [], // what the server warns of for the shares as set
    paint: deco.map((a, i) => (i === deco.length - 1 ? 1 : 0)),
    painted: new Map(), // key (class "AKs" or combo "AhKh") -> mix by action index
    inSim: new Set(), // combos the sim already holds nodelocked here (postflop_locks)
    hist: [], hand: null, suits: 'all', study: null, locks: null, busy: false,
  };

  // ---------- the mix each combo would play ----------
  let fill = null; // what the server would nodelock for the shares as set: { "AhKh": [share per action] }
  let asked = 0; // the last one asked for counts
  let fillRead = Promise.resolve();
  const rangeFill = () => (st.mode === 'range' && st.moved ? fill : null);
  /** The action moved last and a pinned one are set; the others are left to the hands (null), whose shares the answer says. */
  const sharesAsked = () => inNodeOrder(deco, st.shares.map((x, i) => (st.set.includes(i) ? x : null)));
  /** Asks for the hands of the shares as set; until they are there the grid shows the ones before. */
  function readFill() {
    const mine = ++asked;
    if (!st.moved) { fill = null; st.says = []; return; }
    const current = () => mine === asked && dlg.open;
    fillRead = run('postflop_lock', { handle, line: path, frequencies: sharesAsked(), preview: true }).then((r) => {
      if (!current()) return;
      fill = r.strategy;
      st.says = r.warnings || [];
      const now = mean(live);
      st.shares = st.shares.map((x, i) => (st.set.includes(i) ? x : now[deco[i].index]));
      draw();
    }, (e) => {
      if (!current()) return;
      fill = null; // (not the hands of other numbers)
      st.says = [];
      draw();
      right.prepend(problemEl(about('Nodelock', e), { small: true }));
    });
  }
  function mixOf(x) {
    const p = st.painted.get(x.hand) || st.painted.get(classOf(x.hand));
    if (p) return p;
    const f = rangeFill();
    if (f && f[x.hand]) return f[x.hand];
    return x.strategy || new Array(n).fill(0);
  }
  const isPainted = (x) => st.painted.has(x.hand) || st.painted.has(classOf(x.hand));
  /** Painted here, or nodelocked in the sim already. */
  const isMarked = (x) => isPainted(x) || st.inSim.has(x.hand);
  const mean = (xs) => {
    const m = new Array(n).fill(0);
    const w = xs.reduce((s, x) => s + x.weight, 0);
    if (!w) return m;
    for (const x of xs) mixOf(x).forEach((v, i) => { m[i] += (v * x.weight) / w; });
    return m;
  };
  const byClass = new Map();
  for (const x of live) {
    const c = classOf(x.hand);
    if (!byClass.has(c)) byClass.set(c, []);
    byClass.get(c).push(x);
  }

  // ---------- edits ----------
  const snapshot = () => ({ painted: new Map(st.painted), shares: st.shares.slice(), moved: st.moved, set: st.set.slice() });
  const push = () => { st.hist.push(snapshot()); if (st.hist.length > 100) st.hist.shift(); };
  function undo() {
    const last = st.hist.pop();
    if (!last) return;
    Object.assign(st, last);
    readFill();
    draw();
  }
  function reset() { push(); st.painted.clear(); st.shares = current.slice(); st.moved = false; st.pin = null; readFill(); draw(); }
  /** The paint mix by action index (st.paint is in deco order). */
  function paintMix() { const m = new Array(n).fill(0); deco.forEach((a, i) => { m[a.index] = st.paint[i]; }); return m; }
  function paintKeys(keys) { push(); for (const k of keys) st.painted.set(k, paintMix()); st.mode = 'hands'; draw(); }
  function unpaintKeys(keys) { push(); for (const k of keys) st.painted.delete(k); draw(); }
  /** Moves one action's share of the range; the others (but a pinned one) rescale to keep 100%. */
  function setShare(i, v) {
    push();
    const s = st.shares.slice();
    const fixed = st.pin != null && st.pin !== i ? st.pin : null;
    const room = 1 - (fixed != null ? s[fixed] : 0);
    v = Math.max(0, Math.min(room, v));
    const others = deco.map((_, j) => j).filter((j) => j !== i && j !== fixed);
    const was = others.reduce((t, j) => t + s[j], 0);
    s[i] = v;
    for (const j of others) s[j] = was > 1e-9 ? (s[j] / was) * (room - v) : (room - v) / others.length;
    st.shares = s; st.moved = true; st.set = fixed != null ? [i, fixed] : [i];
    readFill();
    draw();
  }

  // ---------- panel ----------
  const dlg = h('dialog', { class: 'dlg nl-dlg', 'aria-label': `Nodelock ${who}` });
  const left = h('section', { class: 'nl-col nl-left', 'aria-label': 'Nodelock settings' });
  const centre = h('section', { class: 'nl-col nl-centre', 'aria-label': 'Range' });
  const right = h('section', { class: 'nl-right', 'aria-label': 'Result' });
  dlg.append(h('header', null, h('h2', null, `Nodelock ${who}`), h('span', { class: 'small muted' }, kv(['Board', node.board], ['Pot', `${fmt.bb(node.pot)} ${amountUnit()}`])),
    h('span', { style: { flex: '1' } }), h('button', { type: 'button', class: 'btn ghost icon-only', 'aria-label': 'Close', onclick: () => close() }, icon(ICONS.close))),
  h('div', { class: 'nl-body' }, left, centre, right));
  document.body.append(dlg);
  dlg.addEventListener('cancel', (e) => { e.preventDefault(); close(); });
  dlg.showModal();
  function close() { dlg.close(); dlg.remove(); }

  const swatch = (a) => h('span', { class: 'sw', style: { background: a.color } });
  const bar = (m, cls = 'nl-bar') => h('span', { class: cls }, deco.map((a) => (m[a.index] > 0.0005 ? h('span', { style: { width: `${m[a.index] * 100}%`, background: a.color }, title: `${actName(a)} ${fmt.pct1(m[a.index])} of the time` }) : null)));
  const radio = (on, t, sub, tip, go, disabled = false) => h('button', { type: 'button', class: `nl-opt${on ? ' on' : ''}`, title: tip, disabled, onclick: go },
    h('span', { class: 'nl-dot' }), h('span', null, h('b', null, t), h('span', { class: 'small muted' }, sub)));
  const label = (t) => h('div', { class: 'nl-label' }, t);

  function drawLeft() {
    const seg = h('div', { class: 'seg nl-seg', role: 'radiogroup', 'aria-label': 'Set by' },
      [['range', 'Whole range', 'Set how often the whole range takes each action; Theta picks the hands by EV'], ['hands', 'Paint hands', 'Choose a mix, then click hands, classes or combos to give them that mix']]
        .map(([v, t, tip]) => h('button', { type: 'button', role: 'radio', 'aria-checked': String(st.mode === v), title: tip, onclick: () => { st.mode = v; if (v === 'range') st.scope = 'all'; draw(); } }, t)));
    let body;
    if (st.mode === 'range') {
      body = h('div', { class: 'nl-rows' }, deco.map((a, i) => {
        const sl = h('input', { type: 'range', min: 0, max: 100, step: 0.5, value: st.shares[i] * 100, 'aria-label': `${a.label}, % of the time` });
        sl.addEventListener('change', () => setShare(i, Number(sl.value) / 100));
        const pinned = st.pin === i;
        return h('div', { class: 'nl-row4' },
          h('span', null, h('span', { class: 'nl-act' }, swatch(a), actName(a)), h('span', { class: 'small muted', title: a.label }, `theory ${theoryText(i)}`)),
          sl, h('span', { class: 'num' }, fmt.pct1(st.shares[i])),
          h('button', { type: 'button', class: `nl-pin${pinned ? ' on' : ''}`, 'aria-pressed': String(pinned), title: pinned ? `Unpin ${a.label}` : `Pin ${a.label} while the others move`, onclick: () => { st.pin = pinned ? null : i; draw(); } }, icon(pinned ? ICONS.lock : ICONS.unlock, 13)));
      }));
    } else {
      const setPaint = (i, v) => {
        const p = st.paint.slice();
        const others = p.map((_, j) => j).filter((j) => j !== i);
        const was = others.reduce((t, j) => t + p[j], 0);
        p[i] = v;
        for (const j of others) p[j] = was > 1e-9 ? (p[j] / was) * (1 - v) : (1 - v) / others.length;
        st.paint = p; draw();
      };
      body = h('div', { class: 'nl-rows' }, bar(paintMix()),
        deco.map((a, i) => {
          const sl = h('input', { type: 'range', min: 0, max: 100, step: 5, value: st.paint[i] * 100, 'aria-label': `Paint ${a.label}, %` });
          sl.addEventListener('change', () => setPaint(i, Number(sl.value) / 100));
          return h('div', { class: 'nl-row3' }, h('span', { class: 'nl-act', title: a.label }, swatch(a), actName(a)), sl, h('span', { class: 'num' }, `${Math.round(st.paint[i] * 100)}%`));
        }),
        h('div', { class: 'row nl-presets' }, deco.map((a, i) => button(`Always ${actName(a)}`, () => { st.paint = deco.map((_, j) => (j === i ? 1 : 0)); draw(); }, { kind: 'sm' })),
          n === 2 ? button('50 / 50', () => { st.paint = [0.5, 0.5]; draw(); }, { kind: 'sm' }) : null));
    }
    clear(left,
      h('div', null, label('SET BY'), seg), body,
      h('div', null, label('WHICH HANDS'),
        radio(st.scope === 'all', 'All hands', 'unpainted hands keep their solved mix', 'The whole decision is nodelocked: hands you did not paint keep the mix they have now and do not adjust', () => { st.scope = 'all'; draw(); }),
        radio(st.scope === 'painted', 'Only painted hands', 'other hands keep solving', 'Only the hands you painted are nodelocked; the rest of the range keeps solving (PioSOLVER\'s combo_lock_node)', () => { st.scope = 'painted'; draw(); }, st.mode === 'range')),
      h('div', null, label('EARLIER PLAY'),
        radio(st.earlier === 'none', 'Re-solve the whole hand', 'earlier streets adjust too', 'Every decision that is not nodelocked re-solves, before and after this one (PioSOLVER\'s default; GTO Wizard: Don\'t lock previous nodes)', () => { st.earlier = 'none'; draw(); }),
        radio(st.earlier === 'line', 'Keep earlier play fixed', 'only later decisions adjust', 'Both players\' decisions on the way here stay as solved, so both ranges arrive here as now (GTO Wizard: Lock all previous nodes)', () => { st.earlier = 'line'; draw(); }),
        radio(st.earlier === 'player', `Keep ${who}'s earlier play fixed`, `the other player's earlier play adjusts`, `Only ${who}'s decisions on the way here stay as solved (GTO Wizard: Lock this player's previous nodes)`, () => { st.earlier = 'player'; draw(); })),
      dealt ? h('label', { class: 'chk small', title: 'The same nodelock at this line under every turn and river card, not only the cards shown (PioSOLVER\'s lock_line)' },
        h('input', { type: 'checkbox', checked: st.runouts, onchange: (e) => { st.runouts = e.target.checked; draw(); } }), ' Every runout') : null,
      h('div', { class: 'row' }, button('Undo', undo, { kind: 'sm', disabled: !st.hist.length, title: 'Undo the last change here' }), button('Reset', reset, { kind: 'sm', title: 'Back to the strategy as solved now' })));
  }

  function drawCentre() {
    const tabs = h('div', { class: 'seg nl-tabs', role: 'tablist' }, [['range', 'Range'], ['class', 'Hand classes'], ['combo', 'Combos']]
      .map(([v, t]) => h('button', { type: 'button', role: 'tab', 'aria-selected': String(st.tab === v), onclick: () => { st.tab = v; if (v === 'class') loadStudy(); draw(); } }, t)));
    const paintedN = [...byClass.keys()].filter((c) => byClass.get(c).some(isPainted)).length;
    const head = h('div', { class: 'row nl-head' }, tabs, h('span', { style: { flex: '1' } }),
      paintedN ? h('span', { class: 'small muted' }, `${paintedN} of ${byClass.size} hands nodelocked`) : null,
      button('Nodelock all', async () => { await fillRead; if (st.mode === 'range' && st.moved && !fill) return; push(); for (const x of live) st.painted.set(x.hand, mixOf(x).slice()); st.mode = 'hands'; draw(); }, { kind: 'sm', title: 'Nodelock every hand at the mix shown here' }),
      button('Unlock all', () => { push(); st.painted.clear(); st.shares = current.slice(); st.moved = false; readFill(); draw(); }, { kind: 'sm', title: 'Remove every hand\'s nodelock here' }));
    let body;
    if (st.tab === 'range') body = grid();
    else if (st.tab === 'class') body = classes();
    else body = combos();
    clear(centre, head, bar(mean(live), 'nl-bar nl-total'), body);
  }

  function grid() {
    const g = h('div', { class: 'nl-grid' });
    for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) {
      const name = CLASS_NAMES[cellClass(i, j)];
      const xs = byClass.get(name) || [];
      if (!xs.length) { g.append(h('span', { class: 'nl-cell out', title: `${name}: not in ${who}'s range` }, h('span', { class: 'nl-n' }, name))); continue; }
      const m = mean(xs);
      let x0 = 0;
      const stops = [];
      for (const a of deco) { const v = m[a.index] * 100; if (v <= 0.05) continue; stops.push(`${a.color} ${x0}%`, `${a.color} ${x0 + v}%`); x0 += v; }
      const some = xs.filter(isMarked).length;
      const locked = some === xs.length || (st.mode === 'range' && st.moved);
      const partial = !locked && some > 0;
      const c = h('button', { type: 'button', class: 'nl-cell', style: { background: `linear-gradient(to right, ${stops.join(', ')})` },
        title: `${name}: ${deco.filter((a) => m[a.index] > 0.0005).map((a) => `${actName(a)} ${fmt.pct1(m[a.index])}`).join(', ')}` },
      h('span', { class: 'nl-n' }, name), locked ? h('span', { class: 'nl-mark' }, lockIcon(10)) : null,
      partial ? h('span', { class: 'nl-pdot', title: `${some} of ${xs.length} combos nodelocked` }) : null);
      c.addEventListener('click', () => { st.hand = name; if (st.mode === 'hands') paintKeys([name]); else { st.tab = 'combo'; draw(); } });
      g.append(c);
    }
    return g;
  }

  async function loadStudy() {
    if (st.study) return;
    st.study = 'loading';
    try { st.study = await run('postflop_study', { handle, line: path }); } catch (e) { st.study = { error: e.message }; }
    if (st.tab === 'class') draw();
  }

  function classes() {
    const s = st.study;
    if (!s || s === 'loading') return h('p', { class: 'small muted' }, 'Reading the hands…');
    if (s.error) return h('p', { class: 'small err' }, s.error);
    const curve = s.players?.[side === 'OOP' ? 'oop' : 'ip']?.curve || [];
    const info = new Map(curve.map((p) => [p.hand, p]));
    const look = (x) => info.get(x.hand) || info.get(x.hand.slice(2) + x.hand.slice(0, 2));
    const suitOk = (x) => st.suits === 'all' || (st.suits === 'suited') === (x.hand[1] === x.hand[3]);
    const groups = [];
    const made = new Map(); const draws = new Map(); const buckets = new Map();
    const BK = [['Best', 0.75, 1.01], ['Good', 0.5, 0.75], ['Weak', 0.25, 0.5], ['Trash', 0, 0.25]];
    for (const x of live) {
      const p = look(x);
      if (!p) continue;
      const add = (m, k) => { if (!m.has(k)) m.set(k, []); m.get(k).push(x); };
      add(made, p.made || 'No made hand');
      for (const d of (p.draws?.length ? p.draws : ['No draw'])) add(draws, d);
      const b = BK.find(([, lo, hi]) => p.equity >= lo && p.equity < hi);
      if (b) add(buckets, b[0]);
    }
    groups.push(['HANDS', ranked(made)], ['DRAWS', ranked(draws)], ['EQUITY', BK.map(([k]) => [k, buckets.get(k) || []]).filter(([, xs]) => xs.length)]);
    const suits = h('div', { class: 'row' }, label('SUITS'), [['all', 'All suits'], ['suited', 'Suited only'], ['offsuit', 'Offsuit only']]
      .map(([v, t]) => h('button', { type: 'button', class: `btn sm${st.suits === v ? ' on' : ''}`, 'aria-pressed': String(st.suits === v), onclick: () => { st.suits = v; draw(); } }, t)));
    return h('div', { class: 'nl-classes' }, suits, groups.map(([t, rows]) => h('div', null, label(t), rows.map(([name, xs]) => {
      const w = xs.reduce((a, x) => a + x.weight, 0);
      const all = xs.length > 0 && xs.every(isPainted);
      return h('div', { class: 'nl-crow' }, h('span', null, name), bar(mean(xs)), h('span', { class: 'num', title: `Share of ${who}'s range` }, fmt.pct1(w / total)),
        h('button', { type: 'button', class: `nl-pin${all ? ' on' : ''}`, title: all ? `Unlock ${name}` : `Nodelock ${name} to the mix you are painting`, 'aria-label': all ? `Unlock ${name}` : `Nodelock ${name}`,
          onclick: () => { const keys = xs.filter(suitOk).map((x) => x.hand); if (all) unpaintKeys(keys); else paintKeys(keys); } }, icon(all ? ICONS.lock : ICONS.unlock, 13)));
    }))));
  }

  function combos() {
    const name = st.hand || [...byClass.keys()][0];
    const pick = h('div', { class: 'row' }, label('HAND'), h('b', null, name), h('span', { class: 'small muted' }, 'pick another in the Range tab'));
    const suitCol = { s: '#1a1a1a', h: '#c0392b', d: '#2c5aa0', c: '#2e7d4f' };
    const card = (t) => h('span', { style: { color: suitCol[t[1]] } }, comboText(t));
    const row = (c) => {
      const x = byHand.get(c);
      const cards = h('td', { class: 'nl-combo' }, card(c.slice(0, 2)), card(c.slice(2)),
        x && !isPainted(x) && st.inSim.has(x.hand) ? h('span', { class: 'nl-insim', title: 'Nodelocked in the sim' }, lockIcon(10)) : null);
      const dead = onBoard.has(c.slice(0, 2)) || onBoard.has(c.slice(2));
      if (dead || !x) {
        return h('tr', { class: 'nl-out', title: dead ? 'Shares a card with the board' : `Not in ${who}'s range here` }, cards,
          h('td', { class: 'small muted' }, dead ? 'blocked by the board' : 'not in range'), h('td'), h('td'), h('td'), h('td'), h('td'));
      }
      const on = isPainted(x);
      const toggle = () => (st.painted.has(x.hand) ? unpaintKeys([x.hand]) : paintKeys([x.hand]));
      return h('tr', { class: on ? 'nl-on' : '' }, cards,
        h('td', null, h('button', { type: 'button', class: 'nl-cbar', title: on ? `Unlock ${comboText(c)}` : `Nodelock ${comboText(c)} to the mix you are painting`, onclick: toggle }, bar(mixOf(x)))),
        h('td', { class: 'num' }, fmt.num(x.weight, 2)), h('td', { class: 'num' }, fmt.num(x.ev, 2)), h('td', { class: 'num' }, fmt.pct1(x.equity)),
        h('td', { class: 'num' }, x.eqr == null ? '–' : fmt.pct1(x.eqr)),
        h('td', null, h('button', { type: 'button', class: `nl-pin${on ? ' on' : ''}`, 'aria-pressed': String(on), 'aria-label': on ? `Unlock ${comboText(c)}` : `Nodelock ${comboText(c)}`, onclick: toggle }, icon(on ? ICONS.lock : ICONS.unlock, 13))));
    };
    return h('div', null, pick, h('table', { class: 'tbl nl-ctbl' },
      h('thead', null, h('tr', null, h('th', null, 'Combo'), h('th', null, 'Strategy'), h('th', { class: 'num' }, 'Weight'), h('th', { class: 'num', title: node.ev_units === 'payout' ? 'Expected value in prize money' : `Expected value, ${amountUnit()}` }, 'EV'), h('th', { class: 'num', title: 'Equity' }, 'EQ'), h('th', { class: 'num', title: 'Equity realization' }, 'EQR'), h('th', null, ''))),
      h('tbody', null, combosOf(name).map(row))));
  }

  async function loadLocks() {
    try { st.locks = await run('postflop_locks', { handle, line: path }); } catch { st.locks = { details: [], held: [] }; }
    st.simLocked = (st.locks.locked || []).length > 0;
    if (!st.simLocked) { theory = current; keepTheory(tkey, current); }
    const here = (st.locks.details || []).find((d) => d.path === path);
    st.inSim = new Set(!here ? [] : here.kind === 'all' ? live.map((x) => x.hand) : (here.hands || []).flatMap((c) => [c, c.slice(2) + c.slice(0, 2)]));
    drawCentre();
    drawRight();
  }

  /** postflop_lock's arguments for the panel as set. */
  function lockArgs() {
    const args = { handle, line: path, earlier: st.earlier, all_runouts: st.runouts || undefined };
    if (st.mode === 'range' && st.moved) return { ...args, frequencies: sharesAsked() };
    if (st.painted.size) return { ...args, strategy: Object.fromEntries(st.painted), partial: st.scope === 'painted' };
    return args; // as solved
  }

  /** Nodelock and re-solve, once. */
  async function apply() {
    if (st.busy) return;
    if (await serverEdit(lockArgs(), 'Nodelock')) close();
  }

  async function serverEdit(args, what) {
    let failed = null; // shown once the panel is drawn again
    st.busy = true; drawRight();
    try { await runLock({ handle, ...args }); await onDone?.(); await loadLocks(); } catch (e) { failed = about(what, e); } finally { st.busy = false; drawRight(); if (failed) right.prepend(problemEl(failed, { small: true })); }
    return !failed;
  }

  /** "A♠4♠ · Check 100%", "6 hands · b75 40% · Check 60%", "all hands · Check 100%". */
  function lockedText(d) {
    const partial = d.kind === 'partial';
    const mix = partial && d.locked_mix ? (d.actions || []).map((a, i) => ({ ...a, frequency: d.locked_mix[i] })) : d.actions || [];
    const hands = partial ? (d.hands ? d.hands.map(comboText).join(' ') : `${d.hands_locked} hands`) : 'all hands';
    return [hands, ...mix.filter((a) => a.frequency > 0.0005).map((a) => `${actName(a)} ${fmt.pct(a.frequency)}`)].join(', ');
  }

  function drawRight() {
    const now = mean(live);
    const changed = st.painted.size > 0 || st.moved;
    // Nodelocked: the mix being set here, else (the sim already has nodelocks) this decision as re-solved with them.
    const nl = changed ? (a) => now[a.index] : st.simLocked ? (a) => current[deco.indexOf(a)] : null;
    const cmp = h('div', { class: 'nl-card' }, h('h3', null, `${who} at this spot`),
      deco.map((a) => h('div', { class: 'nl-cmp' }, h('span', { class: 'nl-act', title: a.label }, swatch(a), actName(a)), h('span', { class: 'muted', title: 'The solve before any nodelock' }, theoryText(deco.indexOf(a))),
        h('b', { class: nl && Math.abs(nl(a) - theory[deco.indexOf(a)]) > 0.0005 ? 'nl-changed' : '' }, nl ? fmt.pct1(nl(a)) : '–'))),
      h('div', { class: 'nl-cmp small muted' }, h('span'), h('span', null, 'theory'), h('span', null, 'nodelocked')));
    const L = st.locks;
    const list = h('div', { class: 'nl-card' }, h('h3', null, 'Nodelocks in this sim'),
      !L ? h('p', { class: 'small muted' }, 'Reading…') : null,
      L && !(L.details || []).length && !(L.held || []).length ? h('p', { class: 'small muted' }, 'None yet') : null,
      (L?.details || []).map((d) => h('div', { class: `nl-item${d.path === path ? ' here' : ''}` }, lockIcon(11),
        h('span', { class: 'nl-item-t' }, h('b', { title: d.board }, `${seat(d.player)} ${STREETS[boardSet(d.board).size] || ''}`), h('span', { class: 'small muted' }, lockedText(d))),
        h('button', { type: 'button', class: 'btn ghost icon-only', title: 'Remove this nodelock', 'aria-label': 'Remove this nodelock', disabled: st.busy, onclick: () => serverEdit({ line: d.path, unlock: true }, 'Unlock') }, '×'))),
      L?.held?.length ? h('p', { class: 'small muted', title: L.held.join('\n') }, `${L.held.length} earlier decision${L.held.length === 1 ? '' : 's'} kept as solved`) : null,
      L && (L.locked || []).length ? h('div', { class: 'row' }, button('Undo last', () => serverEdit({ undo: true }, 'Undo'), { kind: 'sm', disabled: st.busy || !L.edits, title: 'Undo the last nodelock change and re-solve' }),
        button('Unlock all', () => serverEdit({ unlock_all: true }, 'Unlock all'), { kind: 'sm danger', disabled: st.busy, title: 'Remove every nodelock and re-solve' })) : null);
    const goal = goesTo(goingOn, L?.target);
    const applyCard = h('div', { class: 'nl-card' },
      st.mode === 'range' ? st.says.map((text) => h('p', { class: 'small warn-text', role: 'status' }, `${text[0].toUpperCase()}${text.slice(1)}.`)) : null,
      button(st.busy ? 'Re-solving…' : 'Nodelock and re-solve', apply, { kind: 'primary nl-apply', disabled: st.busy }),
      h('div', { class: 'row small muted', style: { justifyContent: 'space-between' } }, h('span', null, goal == null ? '' : `to ${potPct(goal)} of the pot`)),
      button('Cancel', () => close(), { kind: 'sm' }));
    clear(right, cmp, list, applyCard);
  }

  function draw() { drawLeft(); drawCentre(); drawRight(); }
  draw();
  loadLocks();
  return { close };
}
