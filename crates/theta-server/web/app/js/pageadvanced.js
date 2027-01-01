// theta app: the Advanced section of a small page (settings of pagesettings.js in one group). What differs from the defaults is
// kept in `more`, an object of the page's own saved settings.
//
//   pageAdvanced({ id, settings, more, form, save })   form() what the settings' reasons need of the page
//                                                      -> { el, refresh(), show(arg), send(args) }  send() throws the first mistake
import { advancedSection } from './advanced.js';
import { isChanged, sendSettings } from './advancedmodel.js';
import { asProblem } from './problem.js';

/** @param {{ id: string, settings: import('#types/settings').Setting[], more: import('./amounts.js').Form, form?: () => object, save: () => void }} options */
export function pageAdvanced({ id, settings, more, form = () => ({}), save }) {
  const all = () => ({ ...form(), ...more });
  const list = settings.map((s) => ({ ...s, group: 'all' }));
  const adv = advancedSection({ id, settings: list, groups: [['all', 'Settings']], form: all, onChange: (/** @type {string} */ k, /** @type {unknown} */ v) => {
    more[k] = v;
    const s = list.find((x) => x.key === k);
    if (s && !isChanged(s, more)) delete more[k];
    save();
  } });
  return { ...adv, send: (/** @type {object} */ args) => { try { return sendSettings(list, all(), args); } catch (e) { const { field } = asProblem(e); if (field) adv.show(field); throw e; } } };
}
