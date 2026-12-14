// Commands: everything a menu entry, toolbar button or key can start.
//
//   registerCommand({ id: 'file.save', title: 'Save', menu: 'File', group: 2, order: 10,
//                     keys: 'Ctrl+S', enabled: (ctx) => !!ctx.hand, run: (ctx) => .. })
//
// `ctx` is { tab, hand }: the active tab and, if it shows one, its hand. Menus
// are built from the registry each time they open, so a module only has to
// register its commands to appear there (menu: 'File' | 'Hand' | 'Tools' |
// 'Help', or 'node' for the context menu of the decision tree; no menu: key only).
// `keys` is one combination ("Ctrl+Alt+S", "Alt+R"; Ctrl also matches Cmd on a
// Mac) or a chord of two ("Ctrl+H R"). Browsers keep some combinations for
// themselves (Ctrl+W, Ctrl+L, Ctrl+N, Ctrl+T); those cannot be bound here.
//
// Where a command stands in its menu is decided in one place, the layout that
// shell.js passes to setMenuLayout(): { File: [[id, ..], [id, ..]], .. }, one
// list per group. A command the layout does not name comes after those, by its
// `group` and `order`. A command with `scope: 'import'` belongs to the tabs of
// that kind: its menu shows it there instead of the unscoped commands.
//
// Keys that are not commands (inside a tree, a grid, a dialog) are listed for
// the Keyboard Shortcuts dialog by the module that handles them:
//
//   registerKeys('Range editor', [['Ctrl+E', 'Filter by Edge'], ..], 40);

import { bus } from './state.js';

const commands = new Map();
let contextOf = () => ({});

export function setContextProvider(fn) {
  contextOf = fn;
}

export const context = () => contextOf();

export function registerCommand(command) {
  commands.set(command.id, { group: 1, order: 100, ...command });
  bus.emit('commands');
}

export const getCommand = (id) => commands.get(id);

/** Every command, for lists of them (the keyboard shortcuts dialog). */
export const allCommands = () => [...commands.values()];

let layout = {};

/** Sets the order of the menus: { menu: [[command id, ..], ..] }, one list per group. */
export function setMenuLayout(next) {
  layout = next || {};
  bus.emit('commands');
}

/** The tab kinds that commands of a menu are scoped to. */
const scopesOf = (menu) => new Set([...commands.values()].filter((c) => c.menu === menu && c.scope).map((c) => c.scope));

/** Whether a command shows in its menu for this context: a scoped one on tabs of its kind, the others elsewhere. */
export function inScope(command, ctx = contextOf()) {
  const kind = ctx.tab?.kind;
  if (command.scope) return command.scope === kind;
  return !scopesOf(command.menu).has(kind);
}

/** The commands of one menu, grouped: [[command, ..], ..]. With `ctx`, only those in scope there. */
export function menuGroups(menu, ctx = null) {
  const mine = [...commands.values()].filter((c) => c.menu === menu && (!ctx || inScope(c, ctx)));
  const placed = new Set();
  const groups = [];
  for (const ids of layout[menu] || []) {
    const group = ids.map((id) => commands.get(id)).filter((c) => c && mine.includes(c) && !placed.has(c));
    group.forEach((c) => placed.add(c));
    if (group.length) groups.push(group);
  }
  let last = null;
  for (const command of mine.filter((c) => !placed.has(c)).sort((a, b) => a.group - b.group || a.order - b.order)) {
    if (last == null || last !== command.group) groups.push([]);
    last = command.group;
    groups[groups.length - 1].push(command);
  }
  return groups;
}

// ---- keys that are not commands ----

const keySections = new Map();

/** Lists the keys of a part of the page ([[keys, what they do], ..]) for the Keyboard Shortcuts dialog. */
export function registerKeys(section, keys, order = 100) {
  keySections.set(section, { section, keys, order });
}

export const keyTables = () => [...keySections.values()].sort((a, b) => a.order - b.order);

/** Key combinations that more than one command claims: [[keys, [command, ..]], ..]. Local keys count within their menu. */
export function keyConflicts() {
  const seen = new Map();
  for (const command of commands.values()) {
    for (const keys of [command.keys, command.localKeys && `${command.menu}: ${command.localKeys}`]) {
      if (!keys) continue;
      if (!seen.has(keys)) seen.set(keys, []);
      seen.get(keys).push(command);
    }
  }
  return [...seen].filter(([, list]) => list.length > 1);
}

export function isEnabled(command, ctx = contextOf()) {
  try {
    return command.enabled ? !!command.enabled(ctx) : true;
  } catch {
    return false;
  }
}

/** Runs a command (by id or the object) if it is enabled. A failure becomes an 'error' event. */
export function runCommand(id, extra) {
  const command = typeof id === 'string' ? commands.get(id) : id;
  if (!command) return;
  const ctx = { ...contextOf(), ...extra };
  if (!isEnabled(command, ctx)) return;
  Promise.resolve().then(() => command.run(ctx)).catch((e) => {
    console.error(e);
    bus.emit('error', e.message || String(e));
  });
}

// ---- keys ----

function comboOf(event) {
  const parts = [];
  if (event.ctrlKey || event.metaKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  let key = event.key;
  // With Alt held, macOS reports the composed character; the physical key says which letter it was.
  if (event.code?.startsWith('Key')) key = event.code.slice(3);
  else if (event.code?.startsWith('Digit')) key = event.code.slice(5);
  if (['Control', 'Meta', 'Alt', 'Shift'].includes(key)) return null;
  parts.push(key.length === 1 ? key.toUpperCase() : key);
  return parts.join('+');
}

let pendingChord = null;

const IS_MAC = /Mac|iPhone|iPad/.test(navigator.platform || '');

export function installKeys() {
  for (const [keys, list] of keyConflicts()) console.warn(`key ${keys} is bound to several commands: ${list.map((c) => c.id).join(', ')}`);
  window.addEventListener('keydown', (event) => {
    const combo = comboOf(event);
    if (!combo) return;
    // A dialog has the keyboard to itself.
    if (document.querySelector('.modal-backdrop')) return;
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName) || event.target.isContentEditable;
    const modified = event.ctrlKey || event.metaKey || event.altKey;
    const candidates = [...commands.values()].filter((c) => c.keys);
    if (pendingChord) {
      const first = pendingChord;
      pendingChord = null;
      bus.emit('status', '');
      const second = combo.replace(/^Ctrl\+/, '');
      const hit = candidates.find((c) => c.keys === `${first} ${second}` || c.keys === `${first} ${combo}`);
      if (hit) {
        event.preventDefault();
        runCommand(hit);
      }
      return;
    }
    // Plain typing belongs to the field it happens in. So does Option with a letter on a Mac,
    // which types a character there (Option+N, Option+E are accents).
    const text = typing && /^(INPUT|TEXTAREA)$/.test(event.target.tagName) && !/^(checkbox|radio|button|range|color|file)$/.test(event.target.type || '');
    if (typing && !modified) return;
    if (text && IS_MAC && event.altKey && !event.ctrlKey && !event.metaKey) return;
    const hit = candidates.find((c) => c.keys === combo);
    // The commands of the decision tree stay out of text fields (Ctrl+D deletes a character there on a Mac).
    if (hit && text && hit.menu === 'node') return;
    if (hit) {
      event.preventDefault();
      runCommand(hit);
      return;
    }
    if (modified && candidates.some((c) => c.keys.startsWith(combo + ' '))) {
      event.preventDefault();
      pendingChord = combo;
      bus.emit('status', `${combo} pressed: waiting for the second key`);
      setTimeout(() => {
        if (pendingChord !== combo) return;
        pendingChord = null;
        bus.emit('status', '');
      }, 3000);
    }
  });
}
