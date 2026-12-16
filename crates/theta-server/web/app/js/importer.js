// theta app: the Import page (#/import): hand histories and tracker databases, browsed and analysed.

import { h } from './ui.js';

export function importPage() {
  return { el: h('div', { class: 'empty' }, h('h2', null, 'Import'), h('p', { class: 'muted' }, 'Coming in this change.')) };
}
