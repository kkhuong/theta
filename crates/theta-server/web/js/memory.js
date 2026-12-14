// The memory monitor and HRC's memory checks. HRC shows the heap of its Java
// process in the status bar and compares a hand's size with the memory it has
// before loading or duplicating it. Here the calculations run in the server, so
// the figures are the server's: GET /api/server gives the memory of its process
// and what the machine has free; the size of a hand is what this program holds
// for its tree plus the lookup tables its run loads (nash with estimate_only:
// memory.own, memory.tables, memory.total). HRC's own estimate of the tree (the
// fields directly under memory) is shown next to it, labelled as HRC's.
//
//   installMemoryMonitor()              the figure in the status line, with a dialog behind it
//   await confirmMemory(hand, 'load')   false if the user decided against it
//   memoryFigures(memory)               {needed, tree, tables, parts, hrc, hrcSize, measured} of a "memory" object
//   memoryNeedLine(memory)              "12.3 MB (tree 11.8 MB + lookup tables 525 KB)"
//   hrcEstimateLine(memory)             "HRC's estimate of the tree: 0.01GB (11.2 MB), without lookup tables"

import { run } from './api.js';
import { h, bytes, clear } from './dom.js';
import { bus, hands, prefs } from './state.js';
import { confirmDialog, openModal } from './widgets/modal.js';

/** {version, pid, cores, memory: {process, total, available}}; null where the server cannot tell. */
export async function serverStatus() {
  try {
    const response = await fetch('api/server');
    return response.ok ? await response.json() : null;
  } catch {
    return null;
  }
}

/**
 * The figures of a "memory" object of the engine: `needed` is what this program uses, the `tree`
 * (memory.own) and the lookup `tables` of the run together; `hrc` is HRC's own estimate of the
 * tree, for reference. A result of an older version has HRC's figure only: it stands in.
 */
export function memoryFigures(memory) {
  if (!memory) return null;
  const tree = memory.own?.bytes ?? memory.allocated_bytes ?? memory.bytes ?? null;
  const tables = memory.tables?.bytes ?? 0;
  return {
    needed: memory.total?.bytes ?? (tree != null ? tree + tables : null), tree, tables, parts: memory.tables?.parts || [],
    hrc: memory.bytes ?? null, hrcSize: memory.size ?? '', measured: !!memory.own?.measured, own: !!memory.own,
  };
}

/** "12.3 MB (tree 11.8 MB + lookup tables 525 KB)". */
export function memoryNeedLine(memory) {
  const f = memoryFigures(memory);
  if (!f || f.needed == null) return '';
  return f.own ? `${bytes(f.needed)} (tree ${bytes(f.tree)} + lookup tables ${bytes(f.tables)})` : bytes(f.needed);
}

/** The secondary line: HRC's figure for the same tree, said to be HRC's. */
export function hrcEstimateLine(memory) {
  const f = memoryFigures(memory);
  return f?.hrc != null ? `HRC's estimate of the tree: ${f.hrcSize} (${bytes(f.hrc)}), without lookup tables` : '';
}

/** The lookup tables one by one, for a tooltip. */
export function tablesTitle(memory) {
  const parts = memory?.tables?.parts || [];
  return parts.length ? `Loaded once per server process and shared by its runs: ${parts.map((p) => `${p.name} ${bytes(p.bytes)}`).join(', ')}` : '';
}

/** The "memory" object of a hand: of its result, or estimated for a Monte Carlo hand; null when there is none (enumerated hands). */
export async function handMemory(hand) {
  if (hand.result?.memory?.bytes != null) return hand.result.memory;
  if (hand.engine !== 'monte_carlo') return null;
  try {
    const { engine, ...args } = hand.args;
    return (await run('nash', { ...args, engine: 'monte_carlo', estimate_only: true })).memory ?? null;
  } catch {
    return null;
  }
}

/** What this program needs for a hand, tree and lookup tables, in bytes; null when there is no figure. */
export async function treeBytes(hand) {
  return memoryFigures(await handMemory(hand))?.needed ?? null;
}

/**
 * HRC's check before a hand is loaded or duplicated: asks when the hand needs more memory than
 * the server's machine has free. Resolves to whether to go on; without figures it does not ask.
 */
export async function confirmMemory(hand, action = 'load') {
  const [needed, status] = await Promise.all([treeBytes(hand), serverStatus()]);
  const available = status?.memory?.available;
  if (needed == null || available == null || needed <= available) return true;
  const verb = action === 'duplicate' ? 'Duplicating' : 'Loading';
  return confirmDialog([
    `${verb} "${hand.name}" requires approximately ${bytes(needed)} of memory; the server's machine only has ${bytes(available)} available.`,
    'It may become very slow or fail. View Hand opens a saved hand with little memory.',
  ], { title: 'Not enough memory', okLabel: action === 'duplicate' ? 'Duplicate anyway' : 'Load anyway', danger: true });
}

async function showMemory() {
  const body = h('div', null, h('p', { class: 'hint' }, 'Reading...'));
  const modal = openModal({ title: 'Memory', width: 620, body, buttons: [{ label: 'Refresh', onClick: async () => { await draw(); return false; } }, { label: 'Close', primary: true, value: true }] });
  async function draw() {
    const status = await serverStatus();
    const rows = [];
    for (const hand of hands.values()) rows.push([hand, memoryFigures(await handMemory(hand))]);
    // The lookup tables are loaded once and shared: the largest set counts once.
    const total = rows.reduce((a, [, f]) => a + (f?.tree || 0), 0) + rows.reduce((a, [, f]) => Math.max(a, f?.tables || 0), 0);
    const hrcTotal = rows.reduce((a, [, f]) => a + (f?.hrc || 0), 0);
    const m = status?.memory || {};
    // No answer at all is not the same as a system that reports no figures.
    const none = status ? 'not reported' : 'the server does not answer';
    const fact = (label, value) => h('tr', null, h('th', { scope: 'row' }, label), h('td', { class: 'numeric' }, value));
    clear(body).append(...[
      h('table', { class: 'data settings' }, h('tbody', null,
        fact('Memory of the server process', m.process != null ? bytes(m.process) : status ? 'not reported by this system' : none),
        fact('Free on the server\'s machine', m.available != null ? bytes(m.available) : none),
        fact('Memory of the server\'s machine', m.total != null ? bytes(m.total) : none),
        fact('Processor cores', status?.cores != null ? String(status.cores) : none),
        fact('Enumerated hands the server keeps in memory', status?.live ? `${status.live.count} of at most ${status.live.max_sessions}, ${bytes(status.live.bytes)}` : none),
        fact('Trees of the open hands with their lookup tables', bytes(total)),
        fact('HRC\'s estimate of those trees', bytes(hrcTotal)))),
      rows.length ? h('div', { class: 'table-wrap' }, h('table', { class: 'data' },
        h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'Open hand'), h('th', { scope: 'col' }, 'Engine'), h('th', { scope: 'col', class: 'numeric' }, 'Tree'), h('th', { scope: 'col', class: 'numeric' }, 'Lookup tables'), h('th', { scope: 'col', class: 'numeric' }, 'HRC\'s estimate'))),
        h('tbody', null, rows.map(([hand, f]) => h('tr', null, h('th', { scope: 'row' }, hand.name), h('td', null, hand.engine === 'monte_carlo' ? 'Monte Carlo' : 'enumerated'), h('td', { class: 'numeric' }, f?.tree != null ? bytes(f.tree) : 'no estimate'), h('td', { class: 'numeric' }, f ? bytes(f.tables) : ''), h('td', { class: 'numeric' }, f?.hrc != null ? bytes(f.hrc) : '')))))) : null,
      h('p', { class: 'hint' }, `A Monte Carlo hand is in the server\'s memory only while one of its requests runs: it is read from its file for each calculation and written back, so the process is small between calculations and grows to about the tree size during one. An enumerated hand has no file: the server keeps its tree in memory while the hand is open here, and forgets it when the hand is closed, after ${status?.live ? Math.round(status.live.idle_seconds / 60) : 60} minutes without use, or when there are more such hands than it keeps (the hand is then calculated again from its recorded session when it is next used). HRC keeps every loaded hand in memory. Tree is what this program holds for the hand\'s nodes (the same to the byte whether predicted or measured); the lookup tables (card abstractions, hand evaluator, with FGS the equity tables) are loaded once and shared by all runs. HRC\'s estimate is HRC\'s own formula for the tree, modelled on its Java process: within a few percent of the tree either way, and without tables.`),
    ].filter(Boolean));
  }
  await draw();
  return modal.result;
}

export function installMemoryMonitor() {
  const bar = document.querySelector('.statusbar');
  if (!bar) return;
  const button = h('button', { type: 'button', class: 'quiet memory-monitor', title: 'Memory of the server process / free on its machine. Click for details.', onclick: () => showMemory() });
  bar.append(button);
  let timer = null;
  let last = 0;
  async function tick(force) {
    const on = prefs.get('memoryMonitor') !== false;
    button.hidden = !on;
    // While a calculation runs the figure follows it, but never faster than every two seconds.
    if (!on || document.hidden || (force !== true && Date.now() - last < 2000)) return;
    last = Date.now();
    const status = await serverStatus();
    const m = status?.memory;
    if (!m || (m.process == null && m.available == null)) {
      button.textContent = status ? 'Memory: not reported' : 'Server not reachable';
      button.classList.toggle('low', !status);
      return;
    }
    button.textContent = `Server ${m.process != null ? bytes(m.process) : '?'}${m.available != null ? ` · ${bytes(m.available)} free` : ''}`;
    button.classList.toggle('low', m.available != null && m.total != null && m.available < m.total * 0.08);
  }
  const start = () => { clearInterval(timer); timer = setInterval(tick, 5000); tick(true); };
  bus.on('prefs', (key) => { if (key === 'memoryMonitor') tick(true); });
  bus.on('run', () => tick());
  document.addEventListener('visibilitychange', tick);
  start();
}
