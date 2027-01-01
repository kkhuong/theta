// theta app: Settings > This computer (operation tune): what was measured here, what each automatic choice is now and where it
// comes from, measuring again (quick, default or thorough) and going back to the built-in choices.
import { run } from './api.js';
import { asProblem } from './problem.js';
import { h, clear, button, dialog, progressBar, runJob, select, toast } from './ui.js';

/** @import { Arguments, Answers } from '#types/operations' @type {Array<[string, string]>} */

const PROFILES = [['quick', 'Quick, about a minute'], ['default', 'Default, a few minutes'], ['thorough', 'Thorough, up to an hour']];
/** @param {unknown} v */
const text = (v) => (v == null ? 'not measured' : typeof v === 'object' ? JSON.stringify(v) : String(v));

/** The rows of `tune show`: what, now, where from. @param {Answers['tune']} r */
export const tuneRows = (r) => Object.entries(r.knobs || {}).map(([id, k]) => ({ id, what: k.what || id, now: text(k.value), from: k.source || '', def: text(k.default) }));
/** "Measured 2026-12-24, quick, 24 s", or why there is nothing. @param {Answers['tune']} r */
export function tunedText(r) {
  if (r.state === 'missing') return 'Not measured yet: the built-in choices are used.';
  if (r.state !== 'valid') return `The built-in choices are used: ${r.state}`;
  return `Measured ${new Date(Number(r.tuned_at) * 1000).toISOString().slice(0, 10)}, ${r.profile}, ${Math.round(Number(r.seconds))} s.`;
}

export function tuneSection() {
  const state = h('p', { class: 'small muted', role: 'status' }, 'Reading…');
  const table = h('div');
  const pb = progressBar();
  pb.el.hidden = true;
  const profile = select(PROFILES, 'quick', null, { label: 'How thorough' });
  /** @type {ReturnType<typeof runJob<'tune'>> | null} */
  let job = null;
  const measure = button('Measure', async () => {
    if (job) { job.cancel(); return; }
    pb.el.hidden = false; pb.set(null, 'Measuring: leave the computer alone meanwhile'); measure.textContent = 'Stop';
    job = runJob('tune', { profile: /** @type {Arguments['tune']['profile']} */ (profile.value) }, (p) => pb.set(p.fraction ?? null, p.status || 'Measuring'));
    try { await job.promise; toast('Measured'); } catch (e) { toast(e, 'error'); } finally { job = null; pb.el.hidden = true; measure.textContent = 'Measure'; }
    show();
  }, { kind: 'sm' });
  const reset = button('Forget', async () => {
    const ok = await dialog({ title: 'Forget what was measured?', body: h('p', null, 'The built-in choices are used until it is measured again; the next long solve may measure on its own.'), buttons: [['Cancel', null], ['Forget', true, 'danger']] });
    if (!ok) return;
    try { await run('tune', { reset: true }); } catch (e) { toast(e, 'error'); }
    show();
  }, { kind: 'ghost sm' });
  async function show() {
    try {
      const r = await run('tune', { show: true });
      state.textContent = tunedText(r);
      reset.disabled = r.state !== 'valid';
      clear(table, h('details', { class: 'sec-more' }, h('summary', null, 'The automatic choices'), h('div', { class: 'sec-more-b rp-scroll' }, h('table', { class: 'tbl' },
        h('thead', null, h('tr', null, h('th', null, 'What'), h('th', null, 'Now'), h('th', null, 'From'), h('th', null, 'Built in'))),
        h('tbody', null, tuneRows(r).map((x) => h('tr', { title: x.id }, h('td', null, x.what), h('td', null, x.now), h('td', null, x.from), h('td', null, x.def))))))));
    } catch (e) { state.textContent = asProblem(e).message; }
  }
  show();
  return h('section', { class: 'sh-sec', 'data-section': 'tune' }, h('h3', { class: 'sec-t' }, 'This computer'),
    h('p', { class: 'small muted' }, 'Theta measures which threads, storage and device are fastest here; the answers are the same.'), state,
    h('div', { class: 'row', style: { alignItems: 'center' } }, profile, measure, reset), pb.el, table);
}
