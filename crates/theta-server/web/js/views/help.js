// The Help menu (HRC's Show Changelog, Online Documentation, Discord
// Community, Support and About), the links of the home page's side panel, the
// keyboard shortcuts dialog, and the question before the page is left.
//
// HRC's links lead to its maker's website. They are plain links that the user
// follows in a new browser tab; the page itself never requests anything from
// another host.

import { allCommands, keyConflicts, keyTables, menuGroups, registerCommand } from '../commands.js';
import { h } from '../dom.js';
import { dealsOf } from '../jobs.js';
import { serverStatus } from '../memory.js';
import { hands, prefs } from '../state.js';
import { leavingForUpdate, updateSentence, updateStatus } from '../update.js';
import { openModal } from '../widgets/modal.js';

/** [command id, menu title, home page title, URL]: the pages HRC's Help menu and home outline open. */
const LINKS = [
  ['help.changelog', 'Show Changelog', 'Latest Changes', 'https://www.holdemresources.net/news'],
  ['help.documentation', 'Online Documentation', 'Help & Documentation', 'https://www.holdemresources.net/docs'],
  ['help.discord', 'Discord Community', 'HRC Discord Community', 'https://www.holdemresources.net/discord'],
  ['help.support', 'Support (FAQ)', 'Support (FAQ)', 'https://www.holdemresources.net/hrc/faq'],
];

const external = (title, url) => h('a', { href: url, target: '_blank', rel: 'noopener noreferrer', class: 'external' }, title);

/** The side panel of the home page: HRC's outline links, and where this program is described. */
export function helpPanel() {
  return h('div', null,
    h('ul', { class: 'plain-list' },
      LINKS.map(([, , title, url]) => h('li', null, external(title, url), h('span', { class: 'hint' }, ' holdemresources.net'))),
      h('li', null, h('button', { type: 'button', class: 'link', onclick: () => shortcutsDialog() }, 'Keyboard Shortcuts')),
      h('li', null, h('button', { type: 'button', class: 'link', onclick: () => aboutDialog() }, 'About theta'))),
    h('p', { class: 'hint' }, 'The first four are the pages HoldemResources Calculator links to; they describe HRC, whose calculations this program reproduces, and open in a new browser tab. README.md of the repository describes this program: the engines, the operations behind each screen and the known differences from HRC; docs/gui-checklist.md lists what this interface covers.'));
}

async function aboutDialog() {
  const [status, updates] = await Promise.all([serverStatus(), updateStatus()]);
  const count = allCommands().length;
  return openModal({
    title: 'About theta', width: 520,
    body: h('div', null,
      h('p', null, h('strong', null, 'theta'), status?.release ? ` version ${status.release}` : status?.version ? ` ${status.version}` : '', ': an open-source poker solver (preflop, ICM and FGS from an HRC 4.1 port; exact heads-up postflop, Pio-style).'),
      h('p', null, 'A Rust reimplementation of HRC\'s engines (enumerated and Monte Carlo Nash calculations, ICM, FGS, postflop abstractions) behind an API of operations, with this page as its interface. The page runs in your browser; every calculation runs in the theta-server process it was loaded from.'),
      h('table', { class: 'data settings' }, h('tbody', null,
        h('tr', null, h('th', { scope: 'row' }, 'Version'), h('td', null, `${status?.release ?? 'unknown'}${updates ? ` · ${updateSentence(updates)}` : ''}`)),
        h('tr', null, h('th', { scope: 'row' }, 'Compatibility'), h('td', null, status?.compat === 'hrc'
          ? 'HRC mode: HRC\'s own bugs are reproduced (theta-server http --compat hrc, or THETA_COMPAT=hrc)'
          : status?.compat === 'fixed' ? 'fixed: HRC\'s known bugs are fixed (the default)' : 'unknown')),
        h('tr', null, h('th', { scope: 'row' }, 'Server'), h('td', null, `${location.host}${status?.pid ? `, process ${status.pid}` : ''}${status?.cores ? `, ${status.cores} cores` : ''}`)),
        h('tr', null, h('th', { scope: 'row' }, 'Commands'), h('td', null, `${count} (Help > Keyboard Shortcuts lists their keys)`)),
        h('tr', null, h('th', { scope: 'row' }, 'Preferences'), h('td', null, 'kept in this browser')))),
      h('p', { class: 'hint' }, 'Not a product of, and not endorsed by, the makers of HoldemResources Calculator. Licence, registration and update functions of HRC are not part of this program; its own updates are described in README.md, "Updates".')),
    buttons: [{ label: 'Close', primary: true, value: true }],
  }).result;
}

/** HRC's key bindings (plugin.xml and its dialogs) and the command they are here. */
const HRC_KEYS = [
  ['Ctrl+W M', 'New Monte Carlo Hand', 'file.newMonteCarlo'], ['Ctrl+W E', 'New Enumerated Hand', 'file.newEnumerated'],
  ['Ctrl+W S', 'Start Hand from Save File', 'file.startFromFile'], ['Ctrl+W H', 'Start Hand From Calculation', 'hand.startNew'],
  ['Ctrl+L', 'Load Hand', 'file.load'], ['Alt+V', 'View Hand', 'file.view'], ['Ctrl+S', 'Save', 'file.save'], ['Ctrl+Alt+S', 'Save As', 'file.saveAs'],
  ['Ctrl+H R', 'Rename Hand', 'hand.rename'], ['Ctrl+H E', 'Export Strategies', 'hand.exportStrategies'], ['Ctrl+H B', 'Show Bubble Factors', 'hand.bubbleFactors'],
  ['Alt+R', 'Run Nash Calculation', 'hand.run'], ['Ctrl+C', 'Copy Range', 'node.copyRange'], ['Ctrl+V', 'Paste Range', 'node.pasteRange'],
  ['Alt+E', 'Edit Range', 'node.editRange'], ['Alt+L', 'Lock/Unlock Range', 'node.lock'], ['Alt+B', 'Best Response', 'node.bestResponse'],
  ['Ctrl+Shift+C', 'Copy Strategy', 'node.copyStrategy'], ['Ctrl+Shift+V', 'Paste Strategy', 'node.pasteStrategy'], ['Ctrl+D', 'Prune Action', 'node.prune'],
  ['Ctrl+Shift+D', 'Prune Children', 'node.pruneChildren'], ['Ctrl+Shift+A', 'Add Action', 'hand.addBranch'],
  ['Alt+A', 'Quick Analyze', 'import.quickAnalyze'], ['Alt+O', 'Open Hand', 'import.openHand'],
];

/** Why a key of HRC is another one here. */
const WHY = [
  [/^Ctrl\+W/, 'browsers close the tab with Ctrl+W'], [/^Ctrl\+L$/, 'browsers use Ctrl+L for the address bar'],
  [/^Ctrl\+Shift\+A$/, 'Chrome searches its tabs with Ctrl+Shift+A'],
];

const MENU_TITLES = { File: 'File menu', Hand: 'Hand menu', Tools: 'Tools menu', Help: 'Help menu' };

export function shortcutsDialog() {
  const commands = allCommands();
  const byId = new Map(commands.map((c) => [c.id, c]));
  const kbd = (keys) => h('kbd', null, keys);
  const title = (c) => String(c.title || c.id).replace(/\.\.\.$/, '');
  const head = (text) => h('tr', null, h('th', { colSpan: 2, scope: 'colgroup', class: 'keys-group' }, text));
  const row = (keys, text, hint) => h('tr', null, h('td', null, kbd(keys)), h('td', null, text, hint ? h('span', { class: 'hint' }, ` ${hint}`) : null));
  const section = (name, rows) => (rows.length ? h('tbody', null, head(name), rows) : null);

  // Every command that has a key, in the order of its menu. Nothing here is written by hand:
  // a command that gains a key shows up, and so does a module's own key table (registerKeys).
  const sections = Object.keys(MENU_TITLES).map((menu) => section(MENU_TITLES[menu],
    menuGroups(menu).flat().filter((c) => c.keys && !c.alias).map((c) => row(c.keys, title(c), c.scope === 'import' ? 'on an import tab' : c.description))));
  const node = menuGroups('node').flat().filter((c) => c.keys || c.localKeys);
  sections.push(section('Selected action of a hand (decision tree, range grid; also their context menu)',
    node.map((c) => row(c.keys || c.localKeys, title(c), c.keys ? c.description : `${c.description ? `${c.description}; ` : ''}with the focus in the tree or the grid`))));
  sections.push(section('Without a menu entry', commands.filter((c) => c.keys && !c.menu && !c.alias).map((c) => row(c.keys, title(c), c.description))));
  const others = commands.filter((c) => c.alias && c.keys);
  const parts = keyTables().map(({ section: name, keys }) => section(name, keys.map(([k, text]) => row(k, text))));

  const hrc = HRC_KEYS.map(([keys, name, id]) => {
    const command = byId.get(id);
    const mine = command?.keys || command?.localKeys;
    const here = command ? (mine ? kbd(mine) : `${command.menu === 'node' ? 'context menu of an action' : `${command.menu} menu`}, no key`) : 'not in this interface';
    const why = !command || mine === keys ? '' : WHY.find(([re]) => re.test(keys))?.[1] || '';
    return h('tr', null, h('td', null, kbd(keys)), h('td', null, name), h('td', null, here, why ? h('span', { class: 'hint' }, ` ${why}`) : null));
  });
  const conflicts = keyConflicts();
  return openModal({
    title: 'Keyboard Shortcuts', width: 820, className: 'keys-modal',
    body: h('div', { class: 'keys-dialog' },
      h('p', { class: 'hint' }, 'Ctrl is Cmd on a Mac. A chord like "Ctrl+H R" is two keys in a row: Ctrl+H, then R. Command keys do nothing while a dialog is open; keys without Ctrl or Alt do nothing while typing in a field, and neither do the keys of the selected action. On a Mac, Option with a letter types a character in a text field and starts no command there.',
        others.length ? ` This list also opens with ${others.map((c) => c.keys.replace('Shift+?', '?')).join(', ')}.` : ''),
      conflicts.length ? h('div', { class: 'note warn' }, `Bound more than once: ${conflicts.map(([keys, list]) => `${keys} (${list.map(title).join(', ')})`).join('; ')}.`) : null,
      h('h3', null, 'Commands'),
      h('table', { class: 'data keys-table' }, sections),
      h('h3', null, 'In the parts of the page'),
      h('table', { class: 'data keys-table' }, parts),
      h('h3', null, 'HRC\'s key bindings and what they are here'),
      h('table', { class: 'data keys-table' }, h('thead', null, h('tr', null, h('th', { scope: 'col' }, 'HRC'), h('th', { scope: 'col' }, 'Command'), h('th', { scope: 'col' }, 'Here'))), h('tbody', null, hrc)),
      h('p', { class: 'hint' }, 'HRC\'s Delete, F2, Ctrl+F and Ctrl+S of the Structure Manager and of the bookmarked ranges, and the range editor\'s Ctrl+1 to Ctrl+4, Ctrl+E, Ctrl+Z and Ctrl+B are the same keys here; they are listed with their parts above.')),
    buttons: [{ label: 'Close', primary: true, value: true }],
  }).result;
}

/**
 * Whether leaving the page is worth a question: a calculation is running, or a hand has calculated
 * results that are not saved. A hand that is saved, was only opened, or has not been calculated is not.
 */
export function unsavedWork() {
  for (const hand of hands.values()) {
    // A step applied to a hand or a session being repeated is not the user's calculation.
    if (hand.run && !hand.run.quiet && !hand.run.restoring) return true;
    if (hand.viewer || !hand.dirty || !hand.result) continue;
    if (dealsOf(hand.result) > 0 || hand.result.iterations > 0) return true;
  }
  return false;
}

export function registerHelp() {
  for (const [id, title, , url] of LINKS) {
    registerCommand({ id, title, menu: 'Help', group: id === 'help.changelog' ? 2 : id === 'help.support' ? 4 : 3, order: 10 + LINKS.findIndex((l) => l[0] === id), description: `Opens ${url} (HoldemResources website) in a new browser tab`, run: () => { window.open(url, '_blank', 'noopener,noreferrer'); } });
  }
  registerCommand({ id: 'help.shortcuts', title: 'Keyboard Shortcuts', menu: 'Help', group: 5, order: 10, keys: 'F1', description: 'Every key of this page, and HRC\'s bindings', run: shortcutsDialog });
  registerCommand({ id: 'help.shortcuts2', alias: true, keys: 'Shift+?', run: shortcutsDialog });
  registerCommand({ id: 'help.about', title: 'About', menu: 'Help', group: 6, order: 10, run: aboutDialog });

  // HRC asks "Do you want to close the program?"; a page can only let the browser ask.
  window.addEventListener('beforeunload', (event) => {
    // (Not for the reload after an update: the hands come back from the session.)
    if (leavingForUpdate() || prefs.get('confirmLeave') === false || !unsavedWork()) return;
    event.preventDefault();
    event.returnValue = '';
  });
}
