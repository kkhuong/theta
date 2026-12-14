// Hand review: import hand histories and check the push-or-fold decisions against the
// equilibrium (HRC's Quick Analyze), with a plain verdict per hand.

import { fs, run } from '../../js/api.js';
import { parseRange } from '../../js/hand.js';
import { CLASS_NAMES, classOfCards, createHandGrid } from './hgrid.js';
import { defaultForm, seatLabels } from './spot.js';
import { card, cardsEl, clear, field, fmt, h, learnButton, numberInput, parseList, pickFile, segmented, toast } from './ui.js';

const VERB = { push: 'push', call: 'call', overcall: 'overcall' };

let saved = { files: [], payouts: '50, 30, 20', bounty: 0, maxBb: 15, filter: 'reviewed', data: null, selected: null };

export function reviewPage({ openSpot }) {
  const s = saved;
  const el = h('div', { class: 'page' },
    h('div', { class: 'page-head' }, h('div', null, h('h1', null, 'Hand review'), h('p', null, 'Import your tournament hand histories. Every all-in decision with up to 3 players is checked against the push-or-fold equilibrium under ICM.'))));
  const importBox = h('div');
  const results = h('div', { class: 'stack' });
  el.append(importBox, results);

  function drawImport() {
    const fileInput = h('input', { type: 'file', multiple: true, accept: '.txt,.xml', class: 'sr-only' });
    const upload = h('button', { type: 'button', class: 'btn secondary' }, 'Choose files on this computer');
    upload.addEventListener('click', () => fileInput.click());
    fileInput.addEventListener('change', async () => {
      for (const file of fileInput.files) {
        try {
          const put = await fs.upload(file.name, file);
          s.files.push({ name: file.name, path: put.path });
        } catch (e) {
          toast(`${file.name}: ${e.message}`, 'error');
        }
      }
      drawImport();
    });
    const server = h('button', { type: 'button', class: 'btn ghost' }, 'Pick a file on the server');
    server.addEventListener('click', async () => {
      const path = await pickFile({ title: 'Hand history', exts: ['txt', 'xml'] });
      if (path) { s.files.push({ name: path.split(/[\\/]/).pop(), path }); drawImport(); }
    });
    const list = s.files.length
      ? h('ul', { class: 'small' }, s.files.map((f, i) => {
        const rm = h('button', { type: 'button', class: 'linkbtn' }, 'Remove');
        rm.addEventListener('click', () => { s.files.splice(i, 1); drawImport(); });
        return h('li', null, f.name, ' ', rm);
      }))
      : h('p', { class: 'small muted' }, 'PokerStars, GG, Winamax, 888, iPoker, Party and more (.txt, .xml).');
    const payouts = h('textarea', { rows: 2, spellcheck: false });
    payouts.value = s.payouts;
    payouts.addEventListener('input', () => { s.payouts = payouts.value; });
    const bounty = numberInput(s.bounty, { min: 0, step: 1 });
    bounty.addEventListener('input', () => { s.bounty = Number(bounty.value); });
    const maxBb = numberInput(s.maxBb, { min: 2, max: 40, step: 1 });
    maxBb.addEventListener('input', () => { s.maxBb = Number(maxBb.value); });
    const go = h('button', { type: 'button', class: 'btn large', disabled: !s.files.length }, 'Analyze');
    const err = h('div', { class: 'error-box', hidden: true });
    const status = h('p', { class: 'small muted', role: 'status' });
    go.addEventListener('click', async () => {
      err.hidden = true;
      go.disabled = true;
      status.textContent = 'Reading and checking the hands...';
      try {
        await analyze();
        status.textContent = '';
      } catch (e) {
        err.textContent = e.message;
        err.hidden = false;
        status.textContent = '';
      } finally {
        go.disabled = !s.files.length;
      }
    });
    clear(importBox).append(card('Import and settings', { learn: 'review' },
      h('div', { class: 'split' },
        h('div', { class: 'stack' }, h('div', { class: 'row' }, upload, server, fileInput), list),
        h('div', { class: 'stack' },
          field('Payouts of the tournament ($), top first', payouts, 'Equity is measured against these prizes. For a satellite, enter the seat value once per seat.'),
          h('div', { class: 'form-row' }, field('Knockout bounty ($)', bounty, '0 for none.'), field('Deepest stack to check (BB)', maxBb)))),
      h('div', { class: 'row' }, go, status), err));
  }

  async function analyze() {
    const payouts = parseList(s.payouts, 'Payouts');
    if (!payouts.length) throw new Error('Enter the payouts.');
    const hands = [];
    const summary = { reviewed: 0, mistakes: 0, warnings: 0, skipped: 0, failed: 0 };
    for (const f of s.files) {
      const [imp, rev] = await Promise.all([
        run('import_hands', { path: f.path, include_text: true }),
        run('review_hands', { path: f.path, payouts, bounty: s.bounty || 0, max_effective_bb: s.maxBb }),
      ]);
      const byId = new Map(imp.hands.map((x) => [x.id, x]));
      for (const r of rev.hands) hands.push({ ...r, imported: byId.get(r.id) || null, file: f.name });
      for (const k of Object.keys(summary)) summary[k] += rev[k] || 0;
    }
    s.data = { hands, summary, payouts };
    s.selected = null;
    drawResults();
  }

  function verdictBadge(r) {
    if (r.skipped) return h('span', { class: 'badge' }, 'Skipped');
    if (r.verdict === 'mistake') return h('span', { class: 'badge bad' }, 'Mistake');
    if (r.verdict === 'warning') return h('span', { class: 'badge warn' }, 'Close');
    return h('span', { class: 'badge good' }, 'Correct');
  }

  function sentence(r) {
    const verb = VERB[r.decision] || r.decision;
    const you = r.played ? `You ${verb === 'push' ? 'pushed' : verb === 'call' ? 'called' : 'overcalled'}` : 'You folded';
    const nash = r.in_range ? `the equilibrium ${{ push: 'pushes', call: 'calls', overcall: 'overcalls' }[verb] || verb}` : 'the equilibrium folds';
    const diff = r.eq_diff_percent != null ? ` Your play ${r.eq_diff_percent >= 0 ? 'gained' : 'cost'} ${fmt.num(Math.abs(r.eq_diff_percent), 2)}% of the prize pool against the alternative.` : '';
    return `${you} ${r.hero_hand}; ${nash} it.${diff}`;
  }

  function drawResults() {
    clear(results);
    if (!s.data) return;
    const { hands, summary } = s.data;
    results.append(card('Summary', null, h('div', { class: 'stats' },
      stat('Hands checked', summary.reviewed), stat('Mistakes', summary.mistakes), stat('Close calls', summary.warnings), stat('Skipped', summary.skipped))));
    const filter = segmented('Show', [['reviewed', 'Checked'], ['mistake', 'Mistakes'], ['all', 'All hands']], s.filter, (v) => { s.filter = v; drawTable(); });
    const tableBox = h('div', { class: 'table-wrap' });
    const detail = h('div');
    function drawTable() {
      const rows = hands.filter((r) => (s.filter === 'all' ? true : s.filter === 'mistake' ? r.verdict === 'mistake' : !r.skipped));
      clear(tableBox).append(rows.length ? h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Hand'), h('th', null, 'Cards'), h('th', null, 'Decision'), h('th', { class: 'num' }, 'Stack'), h('th', null, 'Verdict'), h('th', { class: 'num' }, 'EQ diff'))),
        h('tbody', null, rows.map((r) => {
          const imp = r.imported;
          const stack = imp ? (imp.effective_stack || 0) / (imp.big_blind || 1) : null;
          const tr = h('tr', { class: 'clickable', tabIndex: 0, 'aria-selected': String(s.selected === r) },
            h('td', null, h('div', null, `#${r.id}`), h('div', { class: 'small muted' }, imp?.date || r.file)),
            h('td', null, r.hero_cards ? cardsEl(r.hero_cards) : ''),
            h('td', null, r.skipped ? h('span', { class: 'small muted' }, r.skipped) : r.decision),
            h('td', { class: 'num' }, stack != null ? fmt.bb(stack) : ''),
            h('td', null, verdictBadge(r)),
            h('td', { class: 'num' }, r.eq_diff_percent != null ? `${fmt.signed(r.eq_diff_percent, 2)}%` : ''));
          const pick = () => { s.selected = r; drawTable(); drawDetail(r, detail); };
          tr.addEventListener('click', pick);
          tr.addEventListener('keydown', (e) => { if (e.key === 'Enter') pick(); });
          return tr;
        }))) : h('p', { class: 'muted' }, 'No hands in this list.'));
    }
    drawTable();
    results.append(h('div', { class: 'split' }, card('Hands', { actions: [filter.el] }, tableBox), detail));
    if (s.selected) drawDetail(s.selected, detail);
  }

  function drawDetail(r, box) {
    clear(box);
    if (r.skipped) {
      box.append(card(`Hand #${r.id}`, null, h('p', { class: 'muted' }, `Not checked: ${r.skipped}`), solveButton(r)));
      return;
    }
    const range = parseRange(r.range || '').classes;
    const heroIdx = classOfCards(r.hero_cards);
    const g = createHandGrid({ label: `Equilibrium ${r.decision} range` });
    g.paint((k) => ({ segments: range[k] > 0 ? [{ fraction: range[k], color: 'var(--a-allin)' }] : [], hero: k === heroIdx, describe: `${CLASS_NAMES[k]}${range[k] > 0 ? ` ${r.decision}` : ' fold'}` }));
    const combos = Array.from(range).reduce((a, w, k) => a + w * (CLASS_NAMES[k].length === 2 ? 6 : CLASS_NAMES[k][2] === 's' ? 4 : 12), 0);
    box.append(card(`Hand #${r.id}`, { actions: [verdictBadge(r)] },
      h('div', { class: 'stack' },
        h('div', { class: 'row' }, cardsEl(r.hero_cards), h('strong', null, r.hero_hand)),
        h('p', { class: `callout ${r.verdict === 'mistake' ? 'bad' : r.verdict === 'warning' ? 'warn' : 'good'}` }, sentence(r)),
        h('h3', null, `Equilibrium ${r.decision} range: ${fmt.pct(combos / 1326, 1)} of hands`),
        g.el,
        h('p', { class: 'small muted mono' }, r.range || 'No hands'),
        h('p', { class: 'small muted' }, 'Your hand is outlined in yellow.'),
        solveButton(r))));
  }

  function solveButton(r) {
    const imp = r.imported;
    if (!imp?.nash) return null;
    const b = h('button', { type: 'button', class: 'btn secondary' }, 'Solve this spot');
    b.addEventListener('click', () => {
      const n = imp.nash.stacks.length;
      if (n > 9) { toast('Spots with more than 9 players are not supported here.', 'error'); return; }
      const bb = imp.nash.big_blind;
      const form = defaultForm();
      form.players = n;
      form.stacks = imp.nash.stacks.map((x) => Math.round((x / bb) * 10) / 10);
      form.sb = imp.nash.small_blind / bb;
      form.anteMode = imp.nash.ante ? 'all' : 'none';
      form.ante = imp.nash.ante ? imp.nash.ante / bb : 0;
      form.model = 'icm';
      form.left = n;
      form.payouts = s.data.payouts.join(', ');
      form.preset = null;
      form.name = `Hand #${r.id}`;
      openSpot('tournament', form);
    });
    return h('div', null, b, h('p', { class: 'small muted' }, 'Opens the table in the spot solver. Check players left and payouts there.'));
  }

  function stat(k, v) {
    return h('div', { class: 'stat' }, h('span', { class: 'v' }, String(v)), h('span', { class: 'k' }, k));
  }

  drawImport();
  drawResults();
  void learnButton;
  return { el };
}
