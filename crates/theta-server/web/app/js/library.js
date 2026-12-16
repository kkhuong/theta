// theta app: the Files page (#/files): the files in the theta folder, upload and download.

import { h } from './ui.js';

export function libraryPage() {
  return { el: h('div', { class: 'empty' }, h('h2', null, 'Files'), h('p', { class: 'muted' }, 'Coming in this change.')) };
}
