// theta app: the start page. Where to begin, the last spots, the keys.

import { h, store } from './ui.js';
import { recent } from './files.js';

export function homePage() {
  const last = store.get('preflop.lastSpot', null);
  const lastPf = store.get('postflop.form', null);
  const files = recent.list().filter((e) => e.kind !== 'multiway').slice(0, 6);
  const start = (href, title, key, text) => h('a', { class: 'start', href }, h('span', { class: 'start-t' }, title, h('kbd', null, key)), h('span', { class: 'start-d' }, text));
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
        h('a', { class: 'start', href: '../?classic' }, h('span', { class: 'start-t' }, 'Classic interface'), h('span', { class: 'start-d' }, 'Hand files (.theta, .hrcz), imports, node details, exports.')))),
    files.length ? h('div', null,
      h('h2', { class: 'sec-t' }, 'Recent files'),
      h('div', { class: 'recent-list' }, files.map((e) => h('a', {
        class: 'recent-item', href: `#/${e.kind === 'postflop' ? 'postflop' : 'preflop'}`, title: e.path,
        onclick: () => store.set('app.pendingOpen', { path: e.path, kind: e.kind === 'postflop' ? 'postflop' : 'preflop' }),
      }, h('span', { class: 'recent-k' }, e.kind === 'postflop' ? 'Postflop' : 'Preflop'), h('span', { class: 'recent-n mono' }, e.path.split(/[\\/]/).pop()), h('span', { class: 'recent-f faint small' }, e.format || ''))))) : null,
    h('p', { class: 'faint small' }, 'Press ? for every keyboard shortcut. Everything runs in theta-server on this machine; nothing leaves it.')));
  return { el };
}
