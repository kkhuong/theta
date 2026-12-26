// theta app: the Advanced section of a small page (settings of pagesettings.js in one group). What differs from the defaults is
// kept in `more`, an object of the page's own saved settings.
//
//   pageAdvanced({ id, settings, more, form, save })   form() what the settings' reasons need of the page
//                                                      -> { el, refresh(), show(arg), send(args) }  send() throws the first mistake
import { advancedSection } from './advanced.js';
import { isChanged, sendSettings } from './advancedmodel.js';

export function pageAdvanced({ id, settings, more, form = () => ({}), save }) {
  const all = () => ({ ...form(), ...more });
  const list = settings.map((s) => ({ ...s, group: 'all' }));
  const adv = advancedSection({ id, settings: list, groups: [['all', 'Settings']], form: all, onChange: (k, v) => {
    more[k] = v;
    if (!isChanged(list.find((s) => s.key === k), more)) delete more[k];
    save();
  } });
  return { ...adv, send: (args) => { try { return sendSettings(list, all(), args); } catch (e) { if (e.arg) adv.show(e.arg); throw e; } } };
}
