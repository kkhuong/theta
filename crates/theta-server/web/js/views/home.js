// The home page: what HRC's start page offers, the hands that are open, and
// the files used recently.

import { fs, splitPath } from '../api.js';
import { getCommand, runCommand } from '../commands.js';
import { h, clear } from '../dom.js';
import { openPath, showHand } from '../files.js';
import { handSummary } from '../hand.js';
import { serverStatus } from '../memory.js';
import { bus, hands, recent } from '../state.js';
import { registerView } from '../workspace.js';
import { helpPanel } from './help.js';
import { SUPPORTED_FORMATS } from './import.js';
import { toolList } from './tools.js';

const STARTS = [
  ['file.newMonteCarlo', 'New Monte Carlo Hand', 'Any number of players per pot, raises and calls, betting after the flop. Results are sampled and get more exact the longer the calculation runs.'],
  ['file.newEnumerated', 'New Enumerated Hand', 'Exact preflop calculation with at most three players per pot. Deterministic, and it reports how exploitable each range is.'],
  ['file.load', 'Load Hand', 'Open a saved hand (.theta or .hrcz) to look at it and to calculate further, a viewer save (.hrcv) or a hand config (.json).'],
  ['file.view', 'View Hand', 'Open a saved hand read-only.'],
  ['file.startFromFile', 'Start Hand from Save File', 'Set up a new hand from the settings of a saved one.'],
  ['file.importFiles', 'Import from Hand History Files', 'Read tournament hand histories, open a hand in the hand setup, review the hero\'s push-or-fold decisions with Quick Analyze.'],
  ['file.importTracker', 'Import from SQL Database', 'The query for a PokerTracker 4 or Hold\'em Manager 2 database, and the import of what it returned.'],
];

export function registerHome() {
  registerView('home', {
    title: () => 'Home',
    create() {
      const openList = h('ul', { class: 'plain-list' });
      const recentList = h('ul', { class: 'plain-list' });
      const where = h('p', { class: 'hint' });
      const version = h('p', { class: 'hint' }, 'Poker calculations ported from HoldemResources Calculator 4.1.0.');
      serverStatus().then((status) => { if (status?.release || status?.version) version.textContent = `Version ${status.release || status.version}. Poker calculations ported from HoldemResources Calculator 4.1.0.`; });

      function draw() {
        clear(openList);
        for (const hand of hands.values()) {
          openList.append(h('li', null,
            h('button', { type: 'button', class: 'link', onclick: () => showHand(hand) }, hand.name),
            h('span', { class: 'hint' }, ` ${handSummary(hand)}${hand.viewer ? ', viewing' : ''}${hand.dirty ? ', not saved' : ''}`)));
        }
        if (!hands.size) openList.append(h('li', { class: 'hint' }, 'No hands are open.'));
        clear(recentList);
        for (const item of recent.list()) {
          const { name, dir } = splitPath(item.path);
          recentList.append(h('li', null,
            h('button', {
              type: 'button', class: 'link', title: item.path,
              onclick: () => openPath(item.path).catch((e) => {
                recent.remove(item.path);
                bus.emit('error', e.message);
              }),
            }, name),
            h('span', { class: 'hint' }, ` ${dir}`)));
        }
        if (!recent.list().length) recentList.append(h('li', { class: 'hint' }, 'Nothing yet.'));
      }
      bus.on('hand', draw);
      bus.on('tabs', draw);
      bus.on('recent', draw);
      draw();
      fs.info().then((info) => {
        where.textContent = `Files are read and written on the machine the server runs on. File dialogs start in ${info.workspace}; hands that are not saved yet are kept in ${info.work}.`;
      }, () => {});

      const el = h('div', { class: 'home' },
        h('div', { class: 'panel home-start' },
          h('h1', null, 'theta'),
          version,
          h('div', { class: 'start-grid' }, STARTS.map(([id, title, text]) => h('button', { type: 'button', class: 'start-card', onclick: () => runCommand(id) },
            h('strong', null, title), h('span', null, text), getCommand(id)?.keys ? h('span', { class: 'menu-keys' }, getCommand(id).keys) : null))),
          h('p', null, h('a', { href: 'postflop/' }, 'Postflop solver'), ': heads-up postflop, exact (Pio-style): solve a spot and browse its strategies.'),
          h('details', { class: 'more' }, h('summary', null, 'The two engines'),
            h('p', null, 'The enumerated engine computes all-in equities between hand classes exactly. It handles push-or-fold and preflop trees with raises and calls, with at most three players in a pot, and stops at the flop.'),
            h('p', null, 'The Monte Carlo engine deals cards and learns by regret minimisation. It handles any tree, including betting after the flop on an abstraction of the hands, and its results carry sampling noise that shrinks with the number of samples.')),
          h('details', { class: 'more' }, h('summary', null, 'Supported hand-history formats'), h('p', null, `${SUPPORTED_FORMATS}.`)),
          where),
        h('div', { class: 'home-side' },
          h('div', { class: 'panel' }, h('h2', null, 'Open hands'), openList),
          h('div', { class: 'panel' }, h('h2', null, 'Recent files'), recentList),
          h('div', { class: 'panel' }, h('h2', null, 'Tools'),
            h('ul', { class: 'plain-list' }, toolList().map((tool) => h('li', null,
              h('button', { type: 'button', class: 'link', onclick: () => runCommand(`tools.${tool.id}`) }, tool.title),
              h('span', { class: 'hint' }, tool.description ? ` ${tool.description}` : ''))))),
          h('div', { class: 'panel' }, h('h2', null, 'Help'),
            helpPanel())));
      return { el, onShow: draw };
    },
  });
}
