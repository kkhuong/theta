// Resolves a file's conflicts by side: node pick.mjs FILE=o (ours), t (theirs), b (both, ours first); one letter for all of the
// file's conflicts, or one per conflict in order (FILE=ot). Stops if the count is another one.
import { readFileSync, writeFileSync } from 'node:fs';
const C = /<<<<<<< [^\n]*\n([\s\S]*?)=======\n([\s\S]*?)>>>>>>> [^\n]*\n/g;
for (const arg of process.argv.slice(2)) {
  const at = arg.lastIndexOf('='), f = arg.slice(0, at), sides = arg.slice(at + 1), s = readFileSync(f, 'utf8');
  const n = [...s.matchAll(C)].length;
  if (!n || (sides.length > 1 && sides.length !== n)) throw new Error(`${f}: ${n} conflicts for "${sides}"`);
  let i = 0;
  writeFileSync(f, s.replace(C, (w, a, b) => ({ o: a, t: b, b: a + b })[sides.length > 1 ? sides[i++] : sides]));
}
