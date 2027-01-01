// theta app: tournament structures in the preflop form (ported from Classic's hand wizard): pick a
// built-in or saved structure, load one from a file (HRC's JSON or a SharkScope tournament), save
// the form's payouts and bounty as a structure, clear. Operations `structures` and `structure`.
// Custom structures live in the structures library file (Settings; default theta-structures.json in
// the theta folder); the Tools page manages them.
//
//   pickStructure()                 a dialog; resolves to a structure or null (structures.js)
//   loadStructureFile()             asks for a file; resolves to a structure or null
//   saveStructureAs(args)           asks for a name; args as the structure operation takes them
//   structureLibraryPath()

import { run, fs, joinPath } from './api.js';
import { settings } from './settings.js';
import { fileIn } from './files.js';
import { h, clear, fmt, field, dialog, toast } from './ui.js';

export async function structureLibraryPath() {
  const chosen = settings.get('structuresLibrary');
  if (chosen) return chosen;
  const info = await fs.info();
  return joinPath(info.workspace, 'theta-structures.json', info.separator);
}

/** @param {{ bounty_type?: string | null }} s */
const bountyText = (s) => (s.bounty_type === 'ko' ? 'KO' : s.bounty_type === 'pko' ? 'PKO' : '');

/** The structure picker is the Tools page's (structures.js): one list for the form, ICM and bubble factors. */
export { pickStructure } from './structures.js';

export async function loadStructureFile() {
  const input = h('input', { type: 'text', class: 'mono', 'aria-label': 'File' });
  const ok = await dialog({ title: 'Load a structure from a file', body: [field('File (a bare name is in the theta folder)', input), h('p', { class: 'small muted' }, 'A structure in HRC\'s JSON form or a SharkScope "CompletedTournament" (.json).')], buttons: [['Cancel', null], ['Load', true, 'primary']] });
  if (!ok || !input.value.trim()) return null;
  const path = await fileIn(input.value.trim());
  const s = await run('structure', { structure: await fs.readText(path) });
  if (s.problem) toast(s.problem);
  return s;
}

/** @param {import('#types/operations').Arguments['structure']} args */
export async function saveStructureAs(args) {
  const library = await structureLibraryPath();
  const input = h('input', { type: 'text', 'aria-label': 'Name' });
  const ok = await dialog({ title: 'Save the structure as', body: [field('Name', input, 'A name like "MTT/Sunday/180 Man" makes folders.'), h('p', { class: 'small muted' }, `Saved under Custom in ${library}.`)], buttons: [['Cancel', null], ['Save', true, 'primary']] });
  if (!ok) return null;
  const name = input.value.trim();
  if (name.length < 3 || /[\\'"<>]/.test(name)) { toast('The name needs at least 3 characters and no \\ \' " < >.', 'error'); return null; }
  const saved = await run('structure', { ...args, name, save_to: library });
  toast(`Saved "${saved.name}" to ${library}`);
  return saved;
}
