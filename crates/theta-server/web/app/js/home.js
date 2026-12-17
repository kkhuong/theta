// theta app: the start page. Where to begin, the last spots and files, the tools, the version and
// the theta folder.

import { h, clear, store } from './ui.js';
import { recent } from './files.js';
import { fs } from './api.js';

const TOOLS = [
  ['#/tools', 'Tools', 'K', 'ICM and satellites, bubble factors, range equity, tournament structures, the API console.'],
  ['#/hands', 'My hands', 'M', 'Your hand histories checked against theta: mistakes, leaks, replays.'],
  ['#/import', 'Import', 'I', 'Hand-history files and tracker databases: browse, filter, Quick analyze, open a hand.'],
  ['#/files', 'Files', 'D', 'Everything in the theta folder: open, download, upload.'],
  ['#/play', 'Play', 'G', 'Heads-up against theta, with a review of every decision.'],
  ['#/models', 'Models', 'O', 'Player models for the exploit tools: presets, your profiles, VAULT.'],
];

export function homePage() {
  const last = store.get('preflop.lastSpot', null);
  const lastPf = store.get('postflop.form', null);
  const start = (href, title, key, text) => h('a', { class: 'start', href }, h('span', { class: 'start-t' }, title, key ? h('kbd', null, key) : null), h('span', { class: 'start-d' }, text));
  const recentEl = h('div');
  function drawRecent() {
    const files = recent.list().filter((e) => e.kind !== 'multiway').slice(0, 6);
    clear(recentEl, files.length ? [
      h('h2', { class: 'sec-t' }, 'Recent files'),
      h('div', { class: 'recent-list' }, files.map((e) => {
        const page = e.kind === 'postflop' ? 'postflop' : 'preflop';
        const x = h('button', { type: 'button', class: 'btn ghost sm fr-x', title: 'Remove from the list (the file stays)', 'aria-label': `Remove ${e.path.split(/[\\/]/).pop()} from the recent files` }, '×');
        x.addEventListener('click', (ev) => { ev.preventDefault(); recent.remove(e.path); drawRecent(); });
        return h('div', { class: 'fr-row' }, h('a', {
          class: 'recent-item', href: `#/${page}`, title: e.path,
          onclick: () => store.set('app.pendingOpen', { path: e.path, kind: page }),
        }, h('span', { class: 'recent-k' }, page === 'postflop' ? 'Postflop' : 'Preflop'), h('span', { class: 'recent-n mono' }, e.path.split(/[\\/]/).pop()), h('span', { class: 'recent-f faint small' }, e.format || '')), x);
      })),
    ] : null);
  }
  drawRecent();
  const about = h('p', { class: 'faint small sh-home-about' }, 'Press ? for every keyboard shortcut. Everything runs in theta-website on this machine; nothing leaves it.');
  (async () => {
    try {
      const [s, info] = await Promise.all([fetch(new URL('../../api/server', import.meta.url)).then((r) => r.json()), fs.info()]);
      about.append(h('br'), `theta ${s.release != null ? `release ${s.release}` : s.version || ''} · theta folder `, h('span', { class: 'mono' }, info.workspace), ' · ', h('a', { href: '#/help' }, 'Help'));
    } catch { /* an older server */ }
  })();
  const el = h('div', { class: 'page' }, h('div', { class: 'home' },
    h('div', null,
      h('h1', null, 'Study a spot'),
      h('p', { class: 'home-lead' }, 'Set up a hand, solve it on this machine, then walk the tree action by action and read each player\'s strategy and range.')),
    h('div', { class: 'starts' },
      start('#/preflop', 'Preflop', 'P', 'Tournament (ICM, FGS, satellites, bounties) or cash. Push/fold or full trees.'),
      start('#/postflop', 'Postflop', 'F', 'Heads-up from the flop, turn or river with your bet sizes, rake and node locks.'),
      start('#/ranges', 'Range editor', 'R', 'Paint, paste or import a range; copy it as HRC, Pio or GTO Wizard text.')),
    h('div', null,
      h('h2', { class: 'sec-t' }, 'Continue'),
      h('div', { class: 'starts' },
        last ? start('#/preflop', last.name || 'Last preflop spot', 'P', last.summary || '') : h('div', { class: 'start' }, h('span', { class: 'start-d' }, 'Your last preflop spot will be here.')),
        lastPf ? start('#/postflop', `Board ${lastPf.board || ''}`, 'F', `Pot ${lastPf.pot}, stack ${lastPf.stack}`) : h('div', { class: 'start' }, h('span', { class: 'start-d' }, 'Your last postflop spot will be here.')),
        start('#/files', 'Open a file', 'D', 'Solved hands (.theta, .hrcz, .hrcv), spots (.json) and Pio trees (.cfr) in the theta folder.'))),
    recentEl,
    h('div', null,
      h('h2', { class: 'sec-t' }, 'Tools'),
      h('div', { class: 'starts sh-tools' }, TOOLS.map(([href, t, k, d]) => start(href, t, k, d)))),
    about));
  return { el };
}
