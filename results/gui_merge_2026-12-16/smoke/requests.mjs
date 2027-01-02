// What two versions of the app ask the server, for the same smoke pages: node requests.mjs BEFORE AFTER [AGAIN]
//   BEFORE, AFTER  folders with PAGE/requests (the file of SMOKE_REQUESTS for that page)
//   AGAIN          the version BEFORE a second time: what differs between these two differs by chance (random hands, timing) and is counted only
// Each question counts once a page: how often one is asked depends on the time. Handles, folders, times and seeds are levelled.
import fs from 'node:fs';
import path from 'node:path';

const [before, after, again] = process.argv.slice(2);
const level = (line) => {
  const [url, body] = JSON.parse(line);
  return `${decodeURIComponent(url)} ${body}`
    .replace(/\/(jobs|play)\/\d+/g, '/$1/N')
    .replace(/\blive([/:])[0-9a-f]{16}\b/g, 'live$1ID')
    .replace(/\b(pf|ph|ex|mw|job)\d+-[a-z0-9]+/g, '$1-N')
    .replace(/\/[^\s"&=]*?\/(root|data|home)(?=[/"&\s])/g, 'ROOT/$1')
    .replace(/"seed":\d+/g, '"seed":N')
    .replace(/\d{4}-\d\d-\d\d([T_ ]\d\d[-:.]?\d\d([-:.]?\d\d)?)?/g, 'DATE')
    .replace(/\b1[789]\d{8,11}\b(-[a-z0-9]{4,8}\b)?/g, 'TIME')
    .replace(/\b(smoke|new|dir)(-[a-z0-9]+)*-[a-z0-9]{8}\b/g, '$1-NAME')
    .replace(/"p[0-9a-f]{12}"/g, '"SESSION"')
    .replace(/\s+/g, ' ');
};
const asked = (dir, page) => {
  const file = path.join(dir, page, 'requests');
  return fs.existsSync(file) ? new Set(fs.readFileSync(file, 'utf8').trim().split('\n').filter(Boolean).map(level)) : null;
};
const operation = (q) => q.split(' ')[0];
let differ = 0;
for (const page of fs.readdirSync(after).sort()) {
  const [a, b, c] = [asked(before, page), asked(after, page), again && asked(again, page)];
  if (!a || !b) { if (fs.existsSync(path.join(after, page, 'out'))) console.log(`${page}: no requests kept (${a ? 'after' : 'before'})`); continue; }
  const chance = new Set(c ? [...a, ...c].filter((q) => a.has(q) !== c.has(q)).map(operation) : []);
  const gone = [...a].filter((q) => !b.has(q) && !chance.has(operation(q)));
  const come = [...b].filter((q) => !a.has(q) && !chance.has(operation(q)));
  if (gone.length || come.length) differ++;
  console.log(`${page}: ${[...a].filter((q) => b.has(q)).length} the same, ${gone.length} gone, ${come.length} new${chance.size ? `; by chance: ${[...chance].join(' ')}` : ''}`);
  for (const q of gone) console.log(`  - ${q.slice(0, 600)}`);
  for (const q of come) console.log(`  + ${q.slice(0, 600)}`);
}
process.exitCode = differ ? 1 : 0;
