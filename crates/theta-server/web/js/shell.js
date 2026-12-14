// The frame of the application: menu bar, toolbar, the strip of workspace
// tabs, and the status line with the running calculations. Everything in the
// menus and the toolbar is a command (commands.js); nothing is hard-wired here.

import { context, getCommand, inScope, isEnabled, menuGroups, registerKeys, runCommand, setMenuLayout } from './commands.js';
import { h, clear, duration, store } from './dom.js';
import { cancelRun, runs } from './jobs.js';
import { bus, hands, prefs } from './state.js';
import { createMenuBar, popupMenu } from './widgets/menu.js';
import { toast } from './widgets/toast.js';
import { activateTab, activeTab, closeTab, tabs, tabTitle } from './workspace.js';

const MENUS = ['File', 'Hand', 'Tools', 'Window', 'Help'];
/** Toolbar buttons, by command id. A command scoped to a kind of tab shows only there. */
const TOOLBAR = ['file.newMonteCarlo', 'file.load', 'file.view', 'file.import', 'file.save', 'file.saveAs', 'hand.run', 'import.quickAnalyze'];

/**
 * Where every command stands in its menu, one list per group (a line separates groups). The
 * order follows HRC's menus (plugin.xml): File is new / open / import / save / close; Hand is
 * HRC's menu of a Monte Carlo hand (run, bubble factors and histories, exports, rename and
 * duplicate, postflop, start new) with this interface's additions placed beside their
 * relatives; on an import tab the Hand menu is HRC's menu of an import result instead.
 * 'node' is the context menu of an action. A command that is not named here follows these
 * groups by its own `group` and `order`.
 */
const MENU_LAYOUT = {
  File: [
    ['file.newMonteCarlo', 'file.newEnumerated', 'file.startFromFile'],
    ['file.load', 'file.view'],
    ['file.import', 'file.importFiles', 'file.importTracker'],
    ['file.save', 'file.saveAs', 'file.saveViewer', 'file.download'],
    ['file.recent'],
    ['file.close', 'file.closeAll'],
  ],
  Hand: [
    ['hand.run', 'hand.cancel'],
    ['hand.bubbleFactors', 'hand.nodeDetails', 'hand.histories'],
    ['hand.exportRange', 'hand.exportStrategies', 'hand.pioExport'],
    ['hand.rename', 'hand.duplicate'],
    ['hand.createPostflop', 'hand.changeAbstraction', 'hand.addPostflopData'],
    ['hand.solveBranch', 'hand.addBranch'],
    ['hand.startNew'],
    ['hand.board', 'hand.root', 'hand.displayUnit'],
    ['hand.showFile', 'hand.viewerInfo'],
    // On an import tab (scope 'import'):
    ['import.openHand', 'import.showHistory'],
    ['import.quickAnalyze'],
  ],
  Tools: [
    ['tools.ranges', 'tools.icm', 'tools.bubble'],
    ['tools.structures', 'tools.savedranges', 'tools.rangeEditor'],
    ['tools.preferences'],
    ['tools.console'],
  ],
  Window: [
    ['window.views'],
    ['window.move.left', 'window.move.right', 'window.move.bottom', 'window.hide'],
    ['window.reset'],
  ],
  Help: [
    ['help.home'],
    ['help.changelog'],
    ['help.documentation', 'help.discord'],
    ['help.support'],
    ['help.shortcuts'],
    ['help.checkUpdates', 'help.about'],
  ],
  node: [
    ['node.copyRange', 'node.copyStrategy', 'node.pasteRange', 'node.pasteStrategy'],
    ['node.editRange', 'node.bestResponse', 'node.frequencyLock', 'node.lock', 'node.setStrategy'],
    ['node.hand.nodeDetails'],
    ['node.hand.addBranch', 'node.prune', 'node.pruneChildren', 'node.resetStrategies', 'node.resetRegret'],
    ['node.hand.solveBranch', 'node.hand.createPostflop'],
    ['node.plotHands', 'node.plotBestResponse', 'node.plotPlayers', 'node.plotHotCold'],
    ['node.copyCsv', 'node.exportGrid', 'node.hand.exportRange', 'node.hand.pioExport'],
    ['node.next'],
  ],
};

function menuItems(menu) {
  const ctx = context();
  const items = [];
  for (const group of menuGroups(menu, ctx)) {
    if (items.length) items.push('separator');
    for (const command of group) {
      if (command.items) {
        // A command may stand for a list made on the spot (recent files).
        if (!isEnabled(command, ctx)) {
          items.push({ label: command.title, disabled: true, title: command.description });
          continue;
        }
        const made = command.items(ctx);
        if (made.length && command.title) items.push({ heading: command.title });
        items.push(...made);
        continue;
      }
      items.push({ label: command.title, keys: command.keys, disabled: !isEnabled(command, ctx), title: command.description, onSelect: () => runCommand(command) });
    }
  }
  return items;
}

const THEMES = ['system', 'light', 'dark'];

function applyTheme() {
  const theme = prefs.get('theme');
  if (theme === 'system' || !THEMES.includes(theme)) delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
}

export function buildShell(root) {
  setMenuLayout(MENU_LAYOUT);
  registerKeys('Workspace tabs', [['← →', 'previous / next tab, when a tab has the focus'], ['Delete or Backspace', 'close the tab'], ['Middle click', 'close the tab'], ['Shift+F10 or right click', 'Close, Close the others']], 20);
  // An older version kept the theme under another key.
  const old = store.get('pie.theme');
  if (old && store.get('pie.pref.theme') === undefined) prefs.set('theme', old);
  applyTheme();

  const themeButton = h('button', { type: 'button', class: 'quiet', title: 'Switch between the system, light and dark colour schemes' });
  const drawTheme = () => { themeButton.textContent = `Theme: ${prefs.get('theme')}`; };
  themeButton.addEventListener('click', () => {
    prefs.set('theme', THEMES[(THEMES.indexOf(prefs.get('theme')) + 1) % THEMES.length]);
    applyTheme();
    drawTheme();
  });
  drawTheme();

  // The switch to theta Studio, the other interface (studio/); remembered per browser (js/ui-choice.js).
  const studioButton = h('button', { type: 'button', class: 'quiet', title: 'Switch to theta Studio, the simpler interface. Your choice is remembered in this browser.' }, 'Studio interface');
  studioButton.addEventListener('click', () => {
    store.set('pie.ui', 'studio');
    window.location.href = 'studio/';
  });
  const labButton = h('button', { type: 'button', class: 'quiet', title: 'Switch to theta Lab, the dark interface with the matrix and the table side by side. Your choice is remembered in this browser.' }, 'Lab interface');
  labButton.addEventListener('click', () => {
    store.set('pie.ui', 'lab');
    window.location.href = 'lab/';
  });
  const appButton = h('button', { type: 'button', class: 'quiet', title: 'Switch to the theta app: preflop and postflop study and the range editor. Your choice is remembered in this browser.' }, 'theta app');
  appButton.addEventListener('click', () => {
    store.set('pie.ui', 'app');
    window.location.href = 'app/';
  });

  const toolbar = h('div', { class: 'toolbar', role: 'toolbar', 'aria-label': 'Toolbar' });
  const strip = h('div', { class: 'worktabs', role: 'tablist', 'aria-label': 'Open hands and tools' });
  const views = h('main', { id: 'views' });
  const statusText = h('span', { class: 'status-text', role: 'status' });
  // HRC's status line of a hand: the selected range as text and remarks on the selected node.
  const selectionText = h('span', { class: 'status-selection' });
  const jobsBox = h('div', { class: 'status-jobs' });
  const fatal = h('div', { id: 'fatal', class: 'error', role: 'alert', hidden: true });

  // In a narrow window the menu bar gives way to one button that lists the menus.
  const menuToggle = h('button', { type: 'button', class: 'menubar-toggle', 'aria-haspopup': 'menu', 'aria-label': 'Main menu', title: 'Main menu' }, '☰ Menu');
  menuToggle.addEventListener('click', () => popupMenu(
    MENUS.map((label) => ({ label: `${label}  ›`, onSelect: () => popupMenu(menuItems(label), { anchor: menuToggle, label }) })),
    { anchor: menuToggle, label: 'Main menu' }));

  root.append(
    h('header', { class: 'top' },
      h('div', { class: 'brand' }, 'theta'),
      menuToggle,
      createMenuBar(MENUS.map((label) => ({ label, items: () => menuItems(label) }))),
      toolbar,
      appButton,
      studioButton,
      labButton,
      themeButton),
    strip, fatal, views,
    h('footer', { class: 'statusbar' }, statusText, selectionText, jobsBox));

  function drawToolbar() {
    const ctx = context();
    clear(toolbar);
    for (const id of TOOLBAR) {
      const command = getCommand(id);
      if (!command || (command.scope && !inScope(command, ctx))) continue;
      toolbar.append(h('button', {
        type: 'button', class: command.id === 'hand.run' ? 'primary' : '', disabled: !isEnabled(command, ctx),
        title: (command.description || command.title) + (command.keys ? ` (${command.keys})` : ''), onclick: () => runCommand(command),
      }, command.toolbarTitle || command.title));
    }
  }

  function drawTabs() {
    const current = activeTab();
    clear(strip);
    for (const tab of tabs) {
      const hand = tab.params?.handId ? hands.get(tab.params.handId) : null;
      const title = tabTitle(tab);
      const selected = tab === current;
      const button = h('button', {
        type: 'button', role: 'tab', class: 'worktab-button', 'aria-selected': String(selected), tabIndex: selected ? 0 : -1, title: hand?.file?.path || title,
        onclick: () => activateTab(tab.id),
      }, hand?.run ? h('span', { class: 'spinner', 'aria-label': 'calculating' }) : null, (hand?.dirty ? '• ' : '') + title);
      button.addEventListener('keydown', (e) => {
        const at = tabs.indexOf(tab);
        const next = e.key === 'ArrowRight' ? tabs[(at + 1) % tabs.length] : e.key === 'ArrowLeft' ? tabs[(at - 1 + tabs.length) % tabs.length] : null;
        if (next) {
          e.preventDefault();
          activateTab(next.id);
          strip.querySelector('[aria-selected="true"]')?.focus();
        } else if ((e.key === 'Delete' || e.key === 'Backspace') && tab.closable) {
          e.preventDefault();
          closeTab(tab.id);
        }
      });
      button.addEventListener('auxclick', (e) => { if (e.button === 1 && tab.closable) closeTab(tab.id); });
      button.addEventListener('contextmenu', (e) => {
        if (!tab.closable) return;
        e.preventDefault();
        popupMenu([
          { label: 'Close', onSelect: () => closeTab(tab.id) },
          { label: 'Close the others', onSelect: async () => { for (const t of [...tabs]) if (t !== tab && t.closable) await closeTab(t.id); } },
        ], { x: e.clientX, y: e.clientY });
      });
      strip.append(h('div', { class: 'worktab' + (selected ? ' current' : '') }, button,
        tab.closable ? h('button', { type: 'button', class: 'quiet icon worktab-close', tabIndex: -1, 'aria-label': `Close ${title}`, title: 'Close', onclick: () => closeTab(tab.id) }, '×') : null));
    }
    document.title = current && current.kind !== 'home' ? `${tabTitle(current)} - theta` : 'theta';
  }

  function drawJobs() {
    clear(jobsBox);
    for (const hand of runs) {
      const run = hand.run;
      if (!run) continue;
      const bar = h('span', { class: 'bar wide' + (run.fraction == null ? ' indeterminate' : '') }, h('span'));
      bar.firstChild.style.width = `${Math.round(Math.max(0, Math.min(1, run.fraction ?? 0)) * 100)}%`;
      jobsBox.append(h('div', { class: 'status-job' },
        h('button', { type: 'button', class: 'link', title: 'Show this hand', onclick: () => activateTab(`hand:${hand.id}`) }, hand.name),
        bar,
        h('span', { class: 'status-job-text' }, run.status || '', run.timeLeftMs != null ? `, ${duration(run.timeLeftMs)} left` : ''),
        h('button', { type: 'button', class: 'small', disabled: run.state === 'cancelling', onclick: () => cancelRun(hand) }, 'Cancel')));
    }
  }

  let statusTimer;
  bus.on('status', (text) => {
    statusText.textContent = text || '';
    clearTimeout(statusTimer);
    if (text) statusTimer = setTimeout(() => { statusText.textContent = ''; }, 15000);
  });
  bus.on('error', (text) => toast(text, 'error'));
  bus.on('selection', (text) => {
    selectionText.textContent = text || '';
    selectionText.title = text || '';
  });
  bus.on('tabs', () => {
    drawTabs();
    drawToolbar();
    // The line belongs to the hand on screen; a hand's editor writes it when it is shown.
    if (!activeTab()?.params?.handId) bus.emit('selection', '');
  });
  bus.on('hand', () => { drawTabs(); drawToolbar(); });
  bus.on('commands', drawToolbar);
  bus.on('run', drawJobs);
  drawTabs();
  drawToolbar();

  return { views, fatal };
}
