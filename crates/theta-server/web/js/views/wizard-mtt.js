// Wizard page "MTT Stacks" (MTT ICM): the stacks at the other tables, typed,
// pasted or generated, with HRC's summary, its discrepancy warning and the
// chart of the stack distribution.

import { run } from '../api.js';
import { h, clear, copyText, debounce, field, num, plain, svg } from '../dom.js';
import { openModal } from '../widgets/modal.js';
import { toast } from '../widgets/toast.js';

/** Reads one stack per line; throws an Error naming the line that is not a number. */
export function parseStackLines(text) {
  const stacks = [];
  text.split(/\r?\n/).forEach((line, i) => {
    for (const token of line.split(/[\s,;]+/).filter(Boolean)) {
      const value = Number(token);
      if (!Number.isFinite(value) || value <= 0) throw new Error(`Line ${i + 1}: "${token}" is not a stack.`);
      stacks.push(value);
    }
  });
  return stacks;
}

/** Big blinds against stack percentile, one line per series. */
function distributionChart(series, bigBlind) {
  const W = 560;
  const H = 220;
  const pad = { l: 46, r: 24, t: 10, b: 30 };
  const all = series.flatMap((s) => s.stacks);
  const max = Math.max(1, ...all) / bigBlind;
  const x = (p) => pad.l + p * (W - pad.l - pad.r);
  const y = (v) => H - pad.b - (v / max) * (H - pad.t - pad.b);
  const ticks = [0, 0.25, 0.5, 0.75, 1];
  const root = svg('svg', { viewBox: `0 0 ${W} ${H}`, class: 'chart', role: 'img', 'aria-label': `Stack distribution: big blinds against stack percentile. ${series.map((s) => `${s.name}: ${s.stacks.length} stacks`).join(', ')}.` });
  for (const t of ticks) {
    root.append(svg('line', { x1: pad.l, x2: W - pad.r, y1: y(max * t), y2: y(max * t), class: 'chart-grid' }),
      svg('text', { x: pad.l - 6, y: y(max * t) + 4, class: 'chart-tick', 'text-anchor': 'end' }, plain(max * t, 0)),
      svg('text', { x: x(t), y: H - pad.b + 14, class: 'chart-tick', 'text-anchor': 'middle' }, `${t * 100}%`));
  }
  root.append(svg('text', { x: 4, y: pad.t + 8, class: 'chart-tick' }, 'BB'), svg('text', { x: W - pad.r, y: H - 2, class: 'chart-tick', 'text-anchor': 'end' }, 'Stack percentile'));
  series.forEach((s, index) => {
    const sorted = [...s.stacks].sort((a, b) => a - b);
    if (!sorted.length) return;
    const points = sorted.map((v, i) => `${x(sorted.length === 1 ? 0.5 : i / (sorted.length - 1)).toFixed(1)},${y(v / bigBlind).toFixed(1)}`);
    root.append(svg('polyline', { points: points.join(' '), class: `chart-line series-${index + 1}`, fill: 'none' }));
    if (sorted.length <= 40) for (const point of points) root.append(svg('circle', { cx: point.split(',')[0], cy: point.split(',')[1], r: 2.5, class: `chart-dot series-${index + 1}` }));
  });
  return h('div', { class: 'chart-box' }, root,
    h('div', { class: 'key' }, series.map((s, i) => h('span', null, h('span', { class: `swatch series-bg-${i + 1}` }), s.name))));
}

export function createMttPage(ctx) {
  const area = h('textarea', { rows: 12, spellcheck: false, placeholder: 'One stack per line' });
  const summary = h('div', { class: 'table-wrap' });
  const warning = h('div', { class: 'note warn', role: 'status', hidden: true });
  const chart = h('div');
  const problem = h('p', { class: 'hint' });
  /** The settings of the generator, kept between openings of its dialog. */
  let generator = {};

  const refresh = debounce(async () => {
    const { args } = ctx.model;
    let others;
    try {
      others = parseStackLines(area.value);
      problem.textContent = `${others.length} stacks at the other tables.`;
    } catch (e) {
      problem.textContent = e.message;
      return;
    }
    try {
      const bounty = args.equity?.bounty?.type === 'progressive' ? { bounties: args.equity.bounty.bounties, other_bounty: args.equity.other_bounty } : {};
      const r = await run('mtt_stacks', { stacks: args.stacks, big_blind: args.big_blind, other_stacks: others, ...bounty });
      const s = r.summary;
      const row = (name, v) => h('tr', null, h('th', { scope: 'row' }, name), h('td', { class: 'numeric' }, plain(v.players, 0)), h('td', { class: 'numeric' }, plain(v.chips, 0)),
        h('td', { class: 'numeric' }, plain(v.avg_chips, 1)), h('td', { class: 'numeric' }, plain(v.avg_blinds, 1)),
        h('td', { class: 'numeric' }, v.bounty_pool != null ? num(v.bounty_pool, 2) : ''), h('td', { class: 'numeric' }, v.avg_bounty != null ? num(v.avg_bounty, 2) : ''));
      clear(summary).append(h('table', { class: 'data' },
        h('thead', null, h('tr', null, ['', 'Players', 'Chips', 'Avg. Chips', 'Avg. Blinds', 'Bounty Pool ($)', 'Avg. Bounty ($)'].map((t, i) => h('th', { scope: 'col', class: i ? 'numeric' : '' }, t)))),
        h('tbody', null, row('Other Tables', s.other), row('Active Table', s.active), row('Total', s.total))));
      warning.hidden = !r.warning;
      warning.textContent = r.warning || '';
      clear(chart).append(distributionChart([{ name: 'Other Tables', stacks: others }, { name: 'Active Table', stacks: args.stacks }], args.big_blind || 1));
    } catch (e) {
      problem.textContent = e.message;
    }
  }, 250);
  area.addEventListener('input', refresh);

  async function generate() {
    const { args } = ctx.model;
    const table = args.stacks.reduce((a, b) => a + b, 0);
    const average = table / args.stacks.length;
    const total = h('input', { type: 'number', min: 0, step: 'any', value: generator.total_chips ?? ctx.model.structureChips ?? '' });
    const players = h('input', { type: 'number', min: args.stacks.length + 1, step: 1, value: generator.players ?? args.stacks.length * 2 });
    const avg = h('input', { type: 'number', min: 0, step: 'any', value: generator.average ?? Math.round(average) });
    const randomize = h('input', { type: 'checkbox', checked: !!generator.randomize });
    const autoShape = h('input', { type: 'checkbox', checked: generator.auto_shape !== false });
    const shape = h('input', { type: 'range', min: 0, max: 2, step: 0.01, value: generator.shape ?? 0.5 });
    const shapeText = h('output', null, String(shape.value));
    const preview = h('p', { class: 'hint', 'aria-live': 'polite' });
    // Total chips and the average determine each other through the number of players, as in HRC's dialog.
    total.addEventListener('input', () => { if (total.value && players.value) avg.value = Math.round(Number(total.value) / Number(players.value)); });
    avg.addEventListener('input', () => { if (avg.value && players.value) total.value = Math.round(Number(avg.value) * Number(players.value)); });
    players.addEventListener('input', () => { if (avg.value && players.value) total.value = Math.round(Number(avg.value) * Number(players.value)); });
    const syncShape = () => { shape.disabled = autoShape.checked; shapeText.textContent = autoShape.checked ? 'auto' : Number(shape.value).toFixed(2); };
    shape.addEventListener('input', syncShape);
    autoShape.addEventListener('change', syncShape);
    syncShape();
    if (!total.value) total.value = Math.round(Number(avg.value) * Number(players.value));

    const request = () => {
      const a = { stacks: args.stacks, big_blind: args.big_blind, players: Number(players.value), average: Number(avg.value), randomize: randomize.checked };
      if (!autoShape.checked) a.shape = Number(shape.value);
      if (randomize.checked) a.seed = Math.floor(Math.random() * 2 ** 31);
      return a;
    };
    const result = await openModal({
      title: 'Generate MTT Stacks', width: 520,
      body: h('div', null,
        h('p', { class: 'hint' }, `The active table has ${args.stacks.length} players with ${plain(table, 0)} chips, ${plain(average, 0)} on average.`),
        h('div', { class: 'field-row' }, field('Total Chips', total), field('Remaining Players', players, 'The active table included.'), field('Chip Avg.', avg)),
        field('Randomize', randomize, 'A random sample of the distribution instead of its evenly spaced quantiles.'),
        field('Auto Shape', autoShape, 'Estimate the shape from the chip average and the active table\'s stacks.'),
        h('div', { class: 'field' }, h('label', { for: (shape.id = 'mtt-shape') }, 'Shape of the log-normal distribution (0 to 2): ', shapeText), shape,
          h('p', { class: 'hint' }, 'Higher values spread the stacks more; 0 gives everybody the average.')),
        preview),
      buttons: [{ label: 'Cancel', value: null }, {
        label: 'Generate', primary: true,
        async onClick(modal) {
          if (!(Number(players.value) > args.stacks.length)) {
            modal.showError(`Remaining Players must be more than the ${args.stacks.length} of the active table.`);
            return false;
          }
          return run('mtt_stacks', request());
        },
      }],
    }).result;
    if (!result) return;
    generator = { ...result.settings };
    area.value = result.text ?? result.other_stacks.join('\n');
    refresh();
    toast(`${result.other_stacks.length} stacks generated${result.settings.auto_shape ? ` (shape ${Number(result.settings.shape).toFixed(2)})` : ''}`);
  }

  const el = h('div', { class: 'wizard-mtt', hidden: true },
    h('div', { class: 'panel' }, h('h2', null, 'Stacks at the other tables'),
      h('p', { class: 'hint' }, 'One stack per line, in chips. Paste a column from a spreadsheet, or generate the stacks from the size of the field.'),
      field('Other tables', area), problem,
      h('div', { class: 'tool-row' },
        h('button', { type: 'button', onclick: () => generate().catch((e) => ctx.showError(e.message)) }, 'Generate MTT Stacks...'),
        h('button', { type: 'button', class: 'small', onclick: async () => toast((await copyText(area.value)) ? 'Stacks copied' : 'The browser refused access to the clipboard') }, 'Copy'),
        h('button', {
          type: 'button', class: 'small',
          async onclick() {
            try {
              area.value = (await navigator.clipboard.readText()).trim();
              refresh();
            } catch {
              toast('The browser refused access to the clipboard: paste into the field with the keyboard.', 'error');
            }
          },
        }, 'Paste'),
        h('button', { type: 'button', class: 'small', onclick: () => { area.value = ''; generator = {}; clear(summary); clear(chart); warning.hidden = true; refresh(); } }, 'Clear'))),
    h('div', { class: 'panel' }, h('h2', null, 'Summary'), warning, summary, chart));

  return {
    id: 'mtt', title: 'MTT Stacks', el,
    show({ args }) {
      area.value = (args.equity?.other_stacks || []).join('\n');
    },
    enter: () => refresh(),
    leave({ args }) {
      if (args.equity?.model !== 'mtt_icm') return;
      let others;
      try {
        others = parseStackLines(area.value);
      } catch (e) {
        area.focus();
        throw e;
      }
      if (!others.length) {
        area.focus();
        throw new Error('Enter the stacks of the players at the other tables, or generate them.');
      }
      args.equity.other_stacks = others;
    },
  };
}
