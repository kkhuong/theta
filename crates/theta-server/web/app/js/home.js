// theta app: the start page. Where to begin, the last spots, the keys.

import { h, store } from './ui.js';

export function homePage() {
  const last = store.get('preflop.lastSpot', null);
  const lastPf = store.get('postflop.form', null);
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
        h('a', { class: 'start', href: '../?classic' }, h('span', { class: 'start-t' }, 'Classic interface'), h('span', { class: 'start-d' }, 'Hand files (.hrcz), imports, node details, exports.')))),
    h('p', { class: 'faint small' }, 'Press ? for every keyboard shortcut. Everything runs in theta-server on this machine; nothing leaves it.')));
  return { el };
}
