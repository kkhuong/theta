// theta Postflop: a spot form, a solve with progress, and the strategy of any node on a 13x13
// grid. Everything goes through the HTTP API (postflop_solve as a job, postflop_node).

const $ = (id) => document.getElementById(id);
const RANKS = 'AKQJT98765432';
let handle = null;
let steps = []; // [{token, label}] from the root
let job = null;

async function api(op, args) {
  const r = await fetch(`../api/${op}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(args) });
  const body = await r.json().catch(() => ({}));
  if (!r.ok || body.error) throw new Error(body.error || `HTTP ${r.status}`);
  return body.result;
}

function el(tag, attrs = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'style' && typeof v === 'object') Object.assign(e.style, v);
    else if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (v !== undefined && v !== null && v !== false) e.setAttribute(k, v === true ? '' : v);
  }
  for (const c of children.flat()) if (c !== null && c !== undefined) e.append(c instanceof Node ? c : String(c));
  return e;
}

// Action colours: all-in purple, bets and raises red (bigger darker), call/check green, fold blue.
function colour(a, rank, count) {
  if (a.action === 'fold') return '#6da2c0';
  if (a.action === 'check' || a.action === 'call') return '#a5c9a2';
  if (a.allin) return '#6616bb';
  const reds = ['#7d1414', '#a61c1c', '#c83232', '#e05252', '#ee7d7d', '#f4a3a3'];
  return reds[Math.min(reds.length - 1, Math.round(rank * (count > 1 ? (reds.length - 1) / Math.max(1, count - 1) : 1)))] || reds[2];
}

// Aggressive first: all-in, then bets/raises by size (largest first), then call/check, then fold.
function order(actions) {
  const key = (a) => (a.action === 'fold' ? -2 : a.action === 'check' || a.action === 'call' ? -1 : a.allin ? 1e12 : a.to || 0);
  return actions.map((a, i) => ({ a, i })).sort((x, y) => key(y.a) - key(x.a));
}

function form() {
  const f = new FormData($('spot'));
  const num = (k) => (f.get(k) === '' ? undefined : Number(f.get(k)));
  const board = String(f.get('board')).replace(/\s+/g, '');
  const streets = ['flop', 'turn', 'river'].slice(Math.max(0, board.length / 2 - 3));
  const bets = {};
  for (const s of streets) bets[s] = { bet: String(f.get(`${s}_bet`)), raise: String(f.get(`${s}_raise`)) };
  const args = {
    board, pot: num('pot'), stack: num('stack'), oop_range: f.get('oop_range'), ip_range: f.get('ip_range'), bets,
    accuracy: num('accuracy'), max_iterations: num('max_iterations'), threads: num('threads'),
  };
  // A cash preset fills rake and limits; what is typed here wins.
  if (f.get('cash')) args.cash = f.get('cash');
  if (num('rake') !== undefined) args.rake = { fraction: num('rake') / 100, cap: num('rake_cap') };
  const caps = {};
  if (num('max_bet') !== undefined) caps.max_bet = num('max_bet');
  if (num('max_raises') !== undefined) caps.max_raises_per_street = num('max_raises');
  if (Object.keys(caps).length) args.caps = caps;
  else if (num('cap') !== undefined) args.cap = num('cap');
  return args;
}

async function solve(ev) {
  ev.preventDefault();
  $('solve').disabled = true;
  $('stop').disabled = false;
  $('progress').textContent = 'Building the tree…';
  try {
    if (handle) api('postflop_close', { handle }).catch(() => {});
    const started = await fetch('../api/jobs/postflop_solve', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(form()) });
    const s = await started.json();
    if (!started.ok || s.error) throw new Error(s.error || `HTTP ${started.status}`);
    job = s.job;
    for (;;) {
      await new Promise((r) => setTimeout(r, 500));
      const st = await (await fetch(`../api/jobs/${job}`)).json();
      if (st.progress && st.progress.status) $('progress').textContent = `${st.progress.status} · ${(st.progress.elapsed_ms / 1000).toFixed(1)} s`;
      if (st.state === 'done') {
        const r = st.result;
        handle = r.handle;
        $('progress').textContent = `Done: ${r.iterations} iterations, exploitable for ${r.exploitability_pct.toFixed(3)}% of the pot` +
          `${r.run.cancelled ? ' (stopped)' : ''} · tree ${r.tree.memory_mb} MB, ${r.tree.nodes} nodes` +
          `${r.warnings ? ' · ' + r.warnings.join('; ') : ''}`;
        steps = [];
        await show();
        break;
      }
      if (st.state === 'failed') throw new Error(st.error);
    }
  } catch (e) {
    $('progress').replaceChildren(el('span', { class: 'error' }, e.message));
  } finally {
    $('solve').disabled = false;
    $('stop').disabled = true;
    if (job) fetch(`../api/jobs/${job}`, { method: 'DELETE' }).catch(() => {});
    job = null;
  }
}

async function stop() {
  if (job) await fetch(`../api/jobs/${job}/cancel`, { method: 'POST' });
}

async function show() {
  const line = steps.length ? `r:0:${steps.map((s) => s.token).join(':')}` : '';
  let n;
  try {
    n = await api('postflop_node', { handle, line });
  } catch (e) {
    $('summary').replaceChildren(el('span', { class: 'error' }, e.message));
    return;
  }
  // The line: the root and each step, each a way back.
  const crumbs = [el('button', { onclick: () => { steps = []; show(); } }, 'Root')];
  steps.forEach((s, i) => crumbs.push(el('span', { class: 'sep' }, '›'), el('button', { onclick: () => { steps = steps.slice(0, i + 1); show(); } }, s.label)));
  $('line').replaceChildren(...crumbs);

  const res = n.results;
  const p = n.players;
  const fmt = (x, d = 2) => (x === null || x === undefined ? '–' : Number(x).toFixed(d));
  const who = (k) => `${k.toUpperCase()} ${fmt(p[k].combos, 1)} combos, EV ${fmt(p[k].ev)}, equity ${p[k].equity == null ? '–' : (p[k].equity * 100).toFixed(1) + '%'}`;
  const head = n.type === 'decision' ? `${n.player} to act on ${n.board} · pot ${fmt(n.pot, 1)}${n.to_call ? ` · to call ${fmt(n.to_call, 1)}` : ''}${n.locked ? ' · locked' : ''}`
    : n.type === 'chance' ? `Card to come on ${n.board}` : `End: ${n.what}`;
  $('summary').replaceChildren(el('div', null, el('strong', null, head)), el('div', { class: 'muted' }, `${who('oop')} · ${who('ip')}`),
    el('div', { class: 'muted' }, `Game value OOP ${fmt(res.game_value.oop)} IP ${fmt(res.game_value.ip)} · exploitable ${fmt(res.exploitability_pct, 3)}% pot`));

  if (n.type === 'decision') {
    const ordered = order(n.actions);
    const bets = ordered.filter(({ a }) => (a.action === 'bet' || a.action === 'raise') && !a.allin);
    const colours = new Map(ordered.map(({ a, i }) => [i, colour(a, bets.findIndex((b) => b.i === i), bets.length)]));
    $('actions').replaceChildren(...ordered.map(({ a, i }) => el('button', {
      onclick: () => { steps.push({ token: a.token, label: `${n.player} ${a.label}` }); show(); },
      title: `EV ${fmt(a.ev)}`,
    }, el('span', { class: 'swatch', style: { background: colours.get(i) } }), `${a.label} ${(a.frequency * 100).toFixed(1)}%`)));
    drawGrid(n, ordered, colours);
  } else if (n.type === 'chance') {
    $('actions').replaceChildren(el('div', { class: 'cards' }, ...n.cards.map((c) => el('button', { onclick: () => { steps.push({ token: c, label: c }); show(); } }, c))));
    drawRange(n.players);
  } else {
    $('actions').replaceChildren();
    drawRange(n.players);
  }
}

function classAt(i, j) {
  if (i === j) return RANKS[i] + RANKS[j];
  return i < j ? `${RANKS[i]}${RANKS[j]}s` : `${RANKS[j]}${RANKS[i]}o`;
}
const maxCombos = (c) => (c.length === 2 ? 6 : c.endsWith('s') ? 4 : 12);

function drawGrid(n, ordered, colours) {
  const cells = [];
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) {
    const c = classAt(i, j);
    const cell = n.grid[c];
    const box = el('div', { class: cell ? 'cell' : 'cell none' });
    if (cell) {
      const bars = el('div', { class: 'bars', style: { top: `${100 - Math.min(100, (cell.combos / maxCombos(c)) * 100)}%` } });
      for (const { i: k } of ordered) {
        const f = cell.strategy[k] || 0;
        if (f > 0) bars.append(el('span', { style: { width: `${f * 100}%`, background: colours.get(k) } }));
      }
      box.append(bars);
      box.addEventListener('mouseenter', () => detail(c, cell, n, ordered));
    }
    box.append(el('span', { class: 'name' }, c));
    cells.push(box);
  }
  $('grid').replaceChildren(...cells);
}

function drawRange(players) {
  const cells = [];
  for (let i = 0; i < 13; i++) for (let j = 0; j < 13; j++) {
    const c = classAt(i, j);
    const o = players.oop.grid[c] || 0, p = players.ip.grid[c] || 0;
    const box = el('div', { class: o || p ? 'cell' : 'cell none', title: `${c}: OOP ${o.toFixed(2)} IP ${p.toFixed(2)} combos` });
    const bars = el('div', { class: 'bars' });
    if (o) bars.append(el('span', { style: { width: `${(o / maxCombos(c)) * 50}%`, background: '#6da2c0' } }));
    if (p) bars.append(el('span', { style: { width: `${(p / maxCombos(c)) * 50}%`, background: '#e08a4a' } }));
    box.append(bars, el('span', { class: 'name' }, c));
    cells.push(box);
  }
  $('grid').replaceChildren(...cells);
  $('detail').textContent = 'Ranges here: OOP blue, IP orange (bar length = share of the class).';
}

function detail(c, cell, n, ordered) {
  const fmt = (x, d = 2) => (x === null || x === undefined ? '–' : Number(x).toFixed(d));
  const rows = ordered.map(({ a, i }) => el('tr', null, el('td', null, a.label), el('td', null, `${((cell.strategy[i] || 0) * 100).toFixed(1)}%`), el('td', null, fmt(cell.action_ev && cell.action_ev[i]))));
  $('detail').replaceChildren(
    el('div', null, el('strong', null, c), ` · ${fmt(cell.combos, 2)} combos · EV ${fmt(cell.ev)} · equity ${cell.equity == null ? '–' : (cell.equity * 100).toFixed(1) + '%'}`),
    el('table', null, el('tr', null, el('th', null, 'Action'), el('th', null, 'Freq'), el('th', null, 'EV')), ...rows),
  );
}

$('spot').addEventListener('submit', solve);
$('stop').addEventListener('click', stop);
