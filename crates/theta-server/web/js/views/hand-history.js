// The "Hand History" page of a hand: the text of the imported hand the
// calculation came from. A hand set up from a pasted hand history carries it
// (hand.history = { text, name, players }); for any other hand a history can be
// attached here, which reads it with `import_hands`.

import { run as callOp } from '../api.js';
import { h, clear, copyText } from '../dom.js';
import { bus, updateHand } from '../state.js';
import { openModal } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';

async function attach(hand) {
  const area = h('textarea', { rows: 14, spellcheck: false, class: 'mono', placeholder: 'Paste the hand history of this hand here', 'aria-label': 'Hand history text' });
  const read = await openModal({
    title: `Hand history of ${hand.name}`, width: 680, body: h('div', null, area),
    buttons: [{ label: 'Cancel', value: null }, {
      label: 'Attach', primary: true,
      async onClick(modal) {
        const result = await callOp('import_hands', { text: area.value, include_text: true });
        const first = (result.hands || [])[0];
        if (!first) {
          modal.showError('No hand was recognised in this text.');
          return false;
        }
        return first;
      },
    }],
  }).result;
  if (!read) return;
  updateHand(hand, { history: { text: read.text || '', name: read.name || read.id || '', players: read.players || [] } });
}

function historyPanel(ctx) {
  const { hand } = ctx;
  const head = h('div', { class: 'tool-row' });
  const text = h('pre', { class: 'output history-text', tabIndex: 0, 'aria-label': 'Hand history' });
  const note = h('p', { class: 'hint' });

  function update() {
    const history = hand.history;
    clear(head);
    const attachButton = h('button', { type: 'button', class: 'small', onclick: () => attach(hand).catch((e) => bus.emit('error', e.message)) }, history ? 'Replace...' : 'Attach hand history...');
    if (!history?.text) {
      text.hidden = true;
      note.textContent = 'This hand was not set up from a hand history. One can be attached, to keep the played hand next to its calculation.';
      head.append(attachButton);
      return;
    }
    text.hidden = false;
    text.textContent = history.text;
    const players = (history.players || []).map((p) => `${p.name} (${p.stack})${p.cards ? ` [${p.cards}]` : ''}`).join(', ');
    note.textContent = `${history.name ? `Hand ${history.name}. ` : ''}${players ? `Players: ${players}.` : ''}`;
    head.append(
      h('button', { type: 'button', class: 'small', onclick: async () => toast((await copyText(history.text)) ? 'Hand history copied' : 'The browser refused access to the clipboard') }, 'Copy'),
      attachButton,
      h('button', { type: 'button', class: 'small', onclick: () => updateHand(hand, { history: null }) }, 'Remove'));
  }

  return { el: h('div', null, head, note, text), update };
}

export function registerHistoryPanel(registerHandPanel) {
  registerHandPanel({ id: 'history', title: 'Hand History', order: 50, create: historyPanel });
}
