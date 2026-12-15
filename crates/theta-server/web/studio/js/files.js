// Open and save: solved hands (.theta, theta's format, or .hrcz / .hrcv, HRC's) and spot setups (.json hand configs),
// the recent list, and what each kind of file is.

import { run, splitPath } from '../../js/api.js';
import { forget, recentList, remember } from './recent.js';
import * as solver from './solve.js';
import { seatLabels } from './spot.js';
import { card, clear, h, pickFile, toast } from './ui.js';

/** A spot made from nash arguments alone (a file that is not one of ours). */
export function spotFromArgs(args, name, path) {
  const model = args.equity?.model || 'chip_ev';
  const payouts = args.equity?.payouts || [];
  const flat = payouts.length > 1 && payouts.every((p) => p === payouts[0]);
  const bounties = args.equity?.bounty?.bounties || [];
  return {
    kind: model === 'chip_ev' ? 'cash' : 'tournament', name, args, file: path,
    engine: args.engine === 'monte_carlo' ? 'monte_carlo' : 'enumerated',
    iterations: args.engine === 'monte_carlo' ? 10_000_000 : 300,
    seats: seatLabels(args.stacks.length), bb: args.big_blind,
    model: model === 'chip_ev' ? 'chip' : model === 'fgs' ? 'fgs' : flat ? 'satellite' : 'icm',
    form: flat ? { satValue: payouts[0] } : null,
    prizePool: model === 'chip_ev' ? null : payouts.reduce((a, b) => a + b, 0) + bounties.reduce((a, b) => a + b, 0),
  };
}

/** Opens a file: a solved hand shows its results, a spot setup opens in its form. */
export async function openFile(path, { openSpot, startSolve, entry }) {
  const { ext, stem } = splitPath(path);
  if (ext === 'hrcz' || ext === 'theta' || ext === 'hrcv') {
    const cfg = await run('hand_config', { path });
    const spot = spotFromArgs(cfg.nash, entry?.name || stem, path);
    spot.engine = 'monte_carlo';
    spot.open = path;
    if (entry?.form) spot.form = entry.form;
    remember({ name: spot.name, path, kind: spot.kind, form: entry?.form || null, engine: 'monte_carlo' });
    startSolve(spot);
    return;
  }
  if (ext === 'json') {
    if (entry?.form) {
      openSpot(entry.kind, entry.form);
      return;
    }
    const cfg = await run('hand_config', { path });
    const spot = spotFromArgs(cfg.nash, stem, path);
    remember({ name: spot.name, path, kind: spot.kind, form: null, engine: spot.engine });
    startSolve(spot);
    return;
  }
  throw new Error('Open a solved hand (.theta, .hrcz, .hrcv) or a spot (.json).');
}

export function filesPage({ openSpot, startSolve }) {
  const el = h('div', { class: 'page' },
    h('div', { class: 'page-head' }, h('div', null, h('h1', null, 'Open and save'), h('p', null, 'Solved hands and spot setups on the machine that runs the solver.'))));
  const recentBox = h('div');

  const open = h('button', { type: 'button', class: 'btn' }, 'Open a file');
  open.addEventListener('click', async () => {
    try {
      const path = await pickFile({ title: 'Open a hand or spot', exts: ['theta', 'hrcz', 'hrcv', 'json'] });
      if (path) await openFile(path, { openSpot, startSolve, entry: recentList().find((e) => e.path === path) });
    } catch (e) {
      toast(e.message, 'error');
    }
  });

  const run = solver.current;
  el.append(
    h('div', { class: 'cards-2' },
      card('Open', null, h('div', { class: 'stack' },
        h('p', null, 'A solved hand (.theta, or HRC\'s .hrcz / .hrcv) opens with its results; you can continue sampling it (not a viewer save). A spot (.json) opens its setup.'),
        h('p', { class: 'small muted' }, 'HRC’s own .hrcz files open too. The file dialog can also upload a file from this computer.'),
        h('div', null, open))),
      card('Save', null, h('div', { class: 'stack' },
        h('p', null, 'Save from the results page. A full hand (Monte Carlo) is saved with everything it learned: theta\'s .theta by default (about a quarter of the size), or HRC\'s .hrcz. A push-or-fold spot is saved as its setup (.json): it solves again in seconds.'),
        run ? h('p', { class: 'small muted' }, `Now on screen: ${run.spot.name}.`) : null,
        h('div', null, h('a', { class: 'btn secondary', href: '#/results' }, 'Go to results'))))),
    recentBox);

  function drawRecent() {
    const list = recentList();
    clear(recentBox).append(card('Recent', { sub: 'Kept in this browser.' }, list.length
      ? h('div', { class: 'table-wrap' }, h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Name'), h('th', null, 'Kind'), h('th', null, 'File'), h('th', { class: 'num' }, 'Saved'), h('th', null, ''))),
        h('tbody', null, list.map((e) => {
          const o = h('button', { type: 'button', class: 'btn secondary small' }, 'Open');
          o.addEventListener('click', () => openFile(e.path, { openSpot, startSolve, entry: e }).catch((err) => toast(err.message, 'error')));
          const rm = h('button', { type: 'button', class: 'btn ghost small' }, 'Remove');
          rm.addEventListener('click', () => { forget(e.path); drawRecent(); });
          return h('tr', null,
            h('td', null, e.name || splitPath(e.path).stem),
            h('td', { class: 'small' }, `${e.kind === 'cash' ? 'Cash' : 'Tournament'}, ${e.engine === 'monte_carlo' ? 'full hand' : 'push or fold'}`),
            h('td', { class: 'small muted mono' }, e.path),
            h('td', { class: 'num small' }, new Date(e.at).toLocaleString()),
            h('td', null, h('div', { class: 'row end' }, o, rm)));
        }))))
      : h('p', { class: 'muted' }, 'Nothing saved or opened yet.')));
  }
  drawRecent();
  return { el };
}
