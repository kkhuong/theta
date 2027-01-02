// Run by tests/csv_readers.rs: what "Copy as CSV" (web/app/js/exports.js) and the board's combo list (boardview.js, handdata.js) make of the
// csv exports the server gives.
//
//   node tests/csv_readers.mjs WEB_APP_JS_DIR   stdin: { classes, combos }, two exports' content; stdout: { copied, board }
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

globalThis.document ??= { addEventListener() {}, documentElement: { dataset: {}, style: {}, classList: { toggle() {} } } };
globalThis.window ??= { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) };
globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {} };
const load = (f) => import(pathToFileURL(path.join(process.argv[2], f)).href);
const { withAction } = await load('exports.js');
const { loadBoard } = await load('boardview.js');
const { classes, combos } = JSON.parse(readFileSync(0, 'utf8'));
const board = await loadBoard({ boardView: async () => [combos] }, '', [{}], '');
process.stdout.write(JSON.stringify({ copied: withAction(classes, 'All-in'), board: board.combos.map((c) => c.hand) }));
