// The context menu of an action (a row of the decision tree, the range grid):
// every command registered with menu: 'node'. A command runs with
// ctx.node = { hand, entry, decision, action }.
//
// A node command may name `localKeys` ("Ctrl+C"): keys that work while the
// focus is in the tree or the range grid, for combinations that must stay with
// the text fields elsewhere (copy, paste).

import { isEnabled, menuGroups, runCommand } from '../commands.js';
import { svg } from '../dom.js';
import { handTree } from '../hand.js';
import { popupMenu } from '../widgets/menu.js';

/** The mark of a locked range. */
export function lockIcon() {
  return svg('svg', { class: 'lock-icon', viewBox: '0 0 12 12', width: 12, height: 12, role: 'img', 'aria-label': 'locked' },
    svg('title', null, 'Locked: further calculations do not change this range'),
    svg('path', { d: 'M3.5 5.5V4a2.5 2.5 0 0 1 5 0v1.5', fill: 'none', stroke: 'currentColor', 'stroke-width': 1.4 }),
    svg('rect', { x: 2.2, y: 5.4, width: 7.6, height: 5.4, rx: 1.2, fill: 'currentColor' }));
}

/** The selected action of a hand as a node, or null. */
export function selectedNode(hand) {
  if (!hand?.result) return null;
  const tree = handTree(hand);
  const decision = tree.byPath.get(hand.selection.path) || tree.first;
  if (!decision) return null;
  const action = Math.min(hand.selection.action, decision.actions.length - 1);
  return { hand, entry: tree.entryOf(decision.path, action), decision, action };
}

export function nodeMenuItems(hand, node) {
  const items = [];
  for (const group of menuGroups('node')) {
    if (items.length) items.push('separator');
    for (const command of group) {
      items.push({
        label: command.title, keys: command.keys || command.localKeys, title: command.description,
        disabled: !isEnabled(command, { hand, node }), onSelect: () => runCommand(command, { node }),
      });
    }
  }
  return items;
}

/** Opens the menu at a pointer position ({ x, y }) or under a button ({ anchor }). */
export function openNodeMenu(hand, node, where, extra = []) {
  if (!node) return;
  const items = nodeMenuItems(hand, node);
  if (extra.length) items.push('separator', ...extra);
  popupMenu(items, { ...where, label: 'Node commands' });
}

function comboOf(event) {
  const parts = [];
  if (event.ctrlKey || event.metaKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  const key = event.code?.startsWith('Key') ? event.code.slice(3) : event.key;
  if (['Control', 'Meta', 'Alt', 'Shift'].includes(key)) return null;
  parts.push(key.length === 1 ? key.toUpperCase() : key);
  return parts.join('+');
}

/** Makes the local keys of the node commands work inside `el`. */
export function bindNodeKeys(el, hand, getNode) {
  const find = (combo) => menuGroups('node').flat().find((command) => command.localKeys === combo);
  let pasteKeys = 'Ctrl+V';
  el.addEventListener('keydown', (event) => {
    if (/^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName)) return;
    const combo = comboOf(event);
    if (!combo) return;
    // Copying text the user has marked stays the browser's.
    if (combo === 'Ctrl+C' && window.getSelection()?.toString()) return;
    // A paste arrives as the browser's paste event, which carries the text without asking.
    if (combo === 'Ctrl+V' || combo === 'Ctrl+Shift+V') {
      pasteKeys = combo;
      return;
    }
    const command = find(combo);
    const node = command && getNode();
    if (!node) return;
    event.preventDefault();
    event.stopPropagation();
    runCommand(command, { hand, node });
  });
  el.addEventListener('paste', (event) => {
    if (/^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName)) return;
    const command = find(pasteKeys);
    const node = command && getNode();
    pasteKeys = 'Ctrl+V';
    if (!node) return;
    event.preventDefault();
    runCommand(command, { hand, node, text: event.clipboardData?.getData('text') ?? '' });
  });
}
