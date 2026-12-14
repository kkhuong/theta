// Ranges and equity: two or three ranges against each other (all-in preflop equity with card
// removal), and the saved ranges of the library file shared with the classic interface.

import { fs, joinPath, run } from '../../js/api.js';
import { parseRange } from '../../js/hand.js';
import { CLASS_NAMES, createHandGrid } from './hgrid.js';
import { card, clear, field, fmt, h, openDialog, textInput, toast } from './ui.js';

const NAMES = ['Hero', 'Villain', 'Third player'];
let saved = { ranges: ['AKo, AQs+, TT+', '22+, A2s+, K9s+, ATo+, KJo+', ''], last: null };

async function libraryFile() {
  try {
    const chosen = JSON.parse(localStorage.getItem('pie.pref.rangesLibrary'));
    if (chosen) return chosen;
  } catch { /* none */ }
  const info = await fs.info();
  return joinPath(info.workspace, 'theta-ranges.json', info.separator);
}

export function rangesPage() {
  const s = saved;
  const el = h('div', { class: 'page' },
    h('div', { class: 'page-head' }, h('div', null, h('h1', null, 'Ranges and equity'), h('p', null, 'All-in equity of two or three ranges, with card removal. Ranges in the usual notation: 22+, A2s+, KTo+, 76s:0.5.'))));
  const inputs = h('div', { class: 'cards-3' });
  const result = h('div');
  const library = h('div');
  el.append(inputs, result, library);
  const areas = [];

  function rangeCard(i) {
    const area = h('textarea', { rows: 3, spellcheck: false, placeholder: i === 2 ? 'Optional' : 'e.g. 77+, AJs+, KQs, AQo+' });
    area.value = s.ranges[i];
    areas[i] = area;
    const info = h('p', { class: 'small muted tnum' });
    const g = createHandGrid({ label: `${NAMES[i]} range`, small: true });
    g.el.querySelectorAll('button').forEach((b) => { b.tabIndex = -1; });
    const draw = () => {
      const classes = parseRange(area.value).classes;
      g.paint((k) => (classes[k] > 0 ? { segments: [{ fraction: classes[k], color: `var(${i === 0 ? '--brand' : i === 1 ? '--a-bet1' : '--a-call'})` }], describe: `${CLASS_NAMES[k]} ${fmt.pct(classes[k], 0)}` } : { empty: true }));
      const combos = Array.from(classes).reduce((a, w, k) => a + w * (CLASS_NAMES[k].length === 2 ? 6 : CLASS_NAMES[k][2] === 's' ? 4 : 12), 0);
      info.textContent = area.value.trim() ? `${fmt.pct(combos / 1326, 1)} of hands, ${fmt.num(combos, 0)} combos` : 'Empty';
    };
    area.addEventListener('input', () => { s.ranges[i] = area.value; draw(); });
    draw();
    const save = h('button', { type: 'button', class: 'btn ghost small' }, 'Save');
    save.addEventListener('click', () => saveRange(area.value).catch((e) => toast(e.message, 'error')));
    return card(NAMES[i], { actions: [save] }, h('div', { class: 'stack' }, field(`${NAMES[i]} range`, area), info, g.el));
  }

  async function calculate() {
    const [hero, villain, third] = s.ranges.map((r) => r.trim());
    if (!hero || !villain) throw new Error('Enter at least the hero and villain ranges.');
    const args = { hero, villain };
    if (third) args.third = third;
    const r = await run('equity', args);
    s.last = { r, three: !!third };
    drawResult();
  }

  function drawResult() {
    clear(result);
    const calc = h('button', { type: 'button', class: 'btn large' }, 'Calculate equity');
    const err = h('div', { class: 'error-box', hidden: true });
    calc.addEventListener('click', async () => {
      err.hidden = true;
      calc.disabled = true;
      try { await calculate(); } catch (e) { err.textContent = e.message; err.hidden = false; } finally { calc.disabled = false; }
    });
    const parts = [h('div', { class: 'row' }, calc), err];
    if (s.last) {
      const eq = s.last.r.equities || [s.last.r.equity, 1 - s.last.r.equity];
      const n = s.last.three ? 3 : 2;
      const bar = h('div', { class: 'strat-bar', role: 'img', 'aria-label': eq.slice(0, n).map((e, i) => `${NAMES[i]} ${fmt.pct(e, 1)}`).join(', ') },
        eq.slice(0, n).map((e, i) => {
          const x = h('i', null, fmt.pct(e, 1));
          x.style.width = `${e * 100}%`;
          x.style.background = `var(${i === 0 ? '--a-fold' : i === 1 ? '--a-bet1' : '--a-call'})`;
          return x;
        }));
      parts.push(h('div', { class: 'stats' }, eq.slice(0, n).map((e, i) => h('div', { class: 'stat' }, h('span', { class: 'v' }, fmt.pct(e, 2)), h('span', { class: 'k' }, NAMES[i])))), bar);
    }
    result.append(card('Equity', null, h('div', { class: 'stack' }, ...parts)));
  }

  async function saveRange(range) {
    if (!range.trim()) throw new Error('The range is empty.');
    const file = await libraryFile();
    const name = textInput('', 'e.g. 6max/BTN/open');
    const ok = await openDialog({
      title: 'Save range', body: h('div', { class: 'stack' }, field('Name', name, `Saved to ${file}. Slashes make folders.`)),
      buttons: [{ label: 'Cancel', value: null }, { label: 'Save', primary: true, onClick: async () => {
        const t = name.value.trim();
        if (!t || t.length > 100) throw new Error('The name must have 1 to 100 characters.');
        if (/[\\'"<>]/.test(t)) throw new Error('The name contains characters that are not allowed.');
        await run('saved_ranges', { file, add_name: t, add_range: range });
        return true;
      } }],
    }).result;
    if (ok) { toast('Range saved'); drawLibrary(); }
  }

  async function drawLibrary() {
    const file = await libraryFile();
    let lib;
    try {
      lib = await run('saved_ranges', { file });
    } catch (e) {
      clear(library).append(card('Saved ranges', null, h('div', { class: 'error-box' }, e.message)));
      return;
    }
    const filter = h('input', { type: 'search', placeholder: 'Filter by name or hand', 'aria-label': 'Filter saved ranges' });
    const body = h('div', { class: 'table-wrap' });
    const draw = () => {
      const t = filter.value.trim().toLowerCase();
      const rows = lib.ranges.filter((r) => !t || `${r.path} ${r.range}`.toLowerCase().includes(t));
      clear(body).append(rows.length ? h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'Name'), h('th', null, 'Range'), h('th', { class: 'num' }, 'Combos'), h('th', null, 'Use as'))),
        h('tbody', null, rows.slice(0, 300).map((r) => h('tr', null,
          h('td', null, r.path), h('td', { class: 'small mono' }, r.range.length > 80 ? `${r.range.slice(0, 80)}...` : r.range),
          h('td', { class: 'num' }, fmt.num(r.combos, 0)),
          h('td', null, h('div', { class: 'row' }, NAMES.map((nm, i) => {
            const b = h('button', { type: 'button', class: 'btn ghost small' }, nm.split(' ')[0]);
            b.addEventListener('click', () => { s.ranges[i] = r.range; areas[i].value = r.range; areas[i].dispatchEvent(new Event('input')); });
            return b;
          }))))))) : h('p', { class: 'muted' }, lib.ranges.length ? 'Nothing matches.' : 'No saved ranges yet. Use Save on a range above.'));
    };
    filter.addEventListener('input', draw);
    draw();
    clear(library).append(card('Saved ranges', { sub: `${lib.count} in ${file}. Shared with the classic interface, which can also rename and delete them.` },
      h('div', { class: 'stack' }, filter, body)));
  }

  inputs.append(rangeCard(0), rangeCard(1), rangeCard(2));
  drawResult();
  drawLibrary();
  return { el };
}
