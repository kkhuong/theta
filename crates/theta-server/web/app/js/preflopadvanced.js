// theta app: the Advanced section of the preflop setup forms (Quick MTT, Tournament, Cash, the tournament setup): the
// settings of preflopsettings.js drawn by advanced.js. Only what differs from its default is kept, in the form's `more`,
// so it is saved with the form and goes with the spot.
//
//   preflopAdvanced({ more, context, units, onChange, quick })   more() the form's object; context() what the reasons need;
//                                                          quick: only what can count in the Quick MTT form
//                                                          -> { el, refresh(), show(arg) }
import { advancedSection } from './advanced.js';
import { isChanged } from './advancedmodel.js';
import { PREFLOP_GROUPS, preflopSettings, quickSettings } from './preflopsettings.js';

/** @param {{ more: () => import('./amounts.js').Form, context: () => object, units: import('./preflopsettings.js').Units, onChange: () => void, quick?: boolean }} options */
export function preflopAdvanced({ more, context, units, onChange, quick = false }) {
  const settings = quick ? quickSettings(units) : preflopSettings(units);
  const groups = PREFLOP_GROUPS.filter(([g]) => settings.some((s) => s.group === g));
  return advancedSection({
    id: 'preflop', settings, groups, form: () => ({ ...more(), ...context() }),
    onChange: (key, value) => {
      const m = more();
      m[key] = value;
      const s = settings.find((x) => x.key === key);
    if (s && !isChanged(s, m)) delete m[key];
      onChange();
    },
  });
}
