// theta app, the Postflop page: what more than one of its parts uses, and nothing of the page.
import { run } from '../api.js';
import { fmt } from '../ui.js';
import { chosenStorage, treeSize } from '../postflopform.js';

/** @param {string} l An action's label, without its share of the pot. */
export function shortLabel(l) { return l.replace(/\s*\(\d+%\)/, ''); }

/**
 * The tree's memory without building it (postflop_solve estimate_only): `mb` in full precision, `storage` and `storageMb` in the
 * storage the solve takes, which is what has to fit (postflopform.js, treeSize and treeFits).
 * @param {import('#types/operations').Arguments['postflop_solve'] & { memory_mb?: number }} request
 */
export async function treeMemory(request) {
  // The size does not depend on the payouts, and the models that play the next hands are slow to set up.
  const { memory_mb: limitMb, ...args } = request;
  if (['fgs', 'continuation'].includes(args.equity?.model)) { delete args.equity; delete args.table; }
  const mb = (await run('postflop_solve', { ...args, mode: 'default', storage: 'f32', estimate_only: true })).estimate.memory_bytes / 1e6;
  let availableMb = 0;
  try {
    const s = await fetch(new URL('../../../api/server', import.meta.url)).then((r) => r.json());
    availableMb = (s?.memory?.available || 0) / 1e6;
  } catch { /* unknown */ }
  if (limitMb) availableMb = availableMb ? Math.min(availableMb, limitMb) : limitMb;
  // A storage of its own, or a big tree: what the solve will use (storage auto: f32, else 16bit, else compact by the memory limit).
  let e = null;
  if (chosenStorage(args.storage) || mb > 1000 || (availableMb && mb > availableMb * 0.5)) {
    try {
      e = (await run('postflop_solve', { ...args, ...(limitMb ? { memory_mb: limitMb } : {}), estimate_only: true })).estimate;
    } catch { /* f32 */ }
  }
  return { mb, availableMb, ...treeSize(mb, e, args.storage) };
}

/** @param {number} mb */
export function fmtMb(mb) { if (mb < 1) return '< 1 MB'; return mb >= 1000 ? `${fmt.num(mb / 1000, 1)} GB` : `${fmt.num(mb, 0)} MB`; }
