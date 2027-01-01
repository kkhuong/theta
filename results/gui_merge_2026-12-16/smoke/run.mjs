// Runs the app smoke pages, each in its own node process (a fresh jsdom and storage), and
// prints one line per page: PASS / FAIL, the checks and the runtime errors.
//
//   node run.mjs                 every page in pages/
//   node run.mjs preflop tools   only these
//   node run.mjs refused-preflop@2   the second part of a page that takes long: its file says `export const parts = 6`, and without @ all parts run
//   node run.mjs --one preflop   (internal) run one page in this process, print JSON
//
// Needs a running theta-website (SMOKE_SERVER, default http://127.0.0.1:8799/), started with
// THETA_WEB_DIR=<the web folder> so it serves the files loaded here (see harness.mjs).
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const args = process.argv.slice(2);

if (args[0] === '--one') {
  const [name, part] = args[1].split('@');
  const { setup, loadApp } = await import('./harness.mjs');
  const t = await setup();
  const t0 = Date.now();
  let failure = null;
  try {
    if (!process.env.SMOKE_KEEP_STORAGE) localStorage.clear();
    const page = await import(pathToFileURL(path.join(here, 'pages', `${name}.mjs`)).href);
    t.part = { number: Number(part || 1), of: page.parts || 1 };
    if (page.before) await page.before(t);
    await loadApp(t);
    await page.default(t);
    await t.sleep(300);
  } catch (e) { failure = e?.stack || String(e); }
  const out = { page: args[1], seconds: Math.round((Date.now() - t0) / 100) / 10, checks: t.checks, errors: t.errors, failure, requests: [...new Set(t.requests)] };
  process.stdout.write('\n@@RESULT@@' + JSON.stringify(out) + '\n');
  process.exit(0);
}

// Files some pages open from the theta folder (the server's --root): copied in through the API.
{
  const server = (process.env.SMOKE_SERVER || 'http://127.0.0.1:8799/').replace(/\/?$/, '/');
  const root = path.resolve(here, '../../..');
  const hh = fs.readFileSync(path.join(root, 'crates/theta-api/tests/data/my_hands.txt'), 'utf8');
  const rows = hh.split(/\n\s*\n\s*\n/).filter((s) => s.trim()).map((s) => ({ handhistory: s.trim(), pokersite_id: 2 }));
  try {
    const info = await fetch(`${server}api/fs/info`).then((r) => r.json());
    const sep = info.separator || '/';
    for (const [name, body] of [['my_hands.txt', hh], ['rows.json', JSON.stringify(rows)]]) {
      const r = await fetch(`${server}api/fs/upload?path=${encodeURIComponent(`${info.workspace}${sep}${name}`)}&overwrite=true`, { method: 'POST', body });
      if (!r.ok) console.log(`could not put ${name} in the theta folder: ${r.status}`);
    }
  } catch (e) { console.log(`no server at ${server}: ${e.message}`); process.exit(1); }
}

const all = fs.readdirSync(path.join(here, 'pages')).filter((f) => f.endsWith('.mjs')).map((f) => f.slice(0, -4)).sort();
const partsOf = (name) => Number(fs.readFileSync(path.join(here, 'pages', `${name}.mjs`), 'utf8').match(/^export const parts = (\d+);/m)?.[1] ?? 1);
const names = (args.length ? args : all).flatMap((name) => (name.includes('@') || partsOf(name) === 1 ? [name] : Array.from({ length: partsOf(name) }, (_, i) => `${name}@${i + 1}`)));
const results = [];
for (const name of names) {
  const r = await new Promise((resolve) => {
    const p = spawn(process.execPath, [fileURLToPath(import.meta.url), '--one', name], { env: process.env, stdio: ['ignore', 'pipe', 'pipe'] });
    let out = '';
    let err = '';
    p.stdout.on('data', (d) => { out += d; });
    p.stderr.on('data', (d) => { err += d; });
    const timer = setTimeout(() => p.kill('SIGKILL'), Number(process.env.SMOKE_TIMEOUT || 900) * 1000);
    p.on('close', () => {
      clearTimeout(timer);
      const line = out.split('\n').find((l) => l.startsWith('@@RESULT@@'));
      resolve(line ? JSON.parse(line.slice(10)) : { page: name, checks: [], errors: [], failure: `no result (crashed or timed out)\n${err.slice(-2000)}` });
    });
  });
  const failed = r.checks.filter((c) => !c.ok);
  const ok = !r.failure && !failed.length && !r.errors.length && r.checks.length > 0;
  results.push({ ...r, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name.padEnd(14)} ${r.checks.length - failed.length}/${r.checks.length} checks, ${r.errors.length} runtime errors, ${r.seconds ?? '?'} s`);
  for (const c of failed) console.log(`     x ${c.label}${c.detail ? `: ${c.detail}` : ''}`);
  for (const e of r.errors.slice(0, 8)) console.log(`     ! ${e.split('\n')[0].slice(0, 300)}`);
  if (r.failure) console.log(`     ! ${r.failure.split('\n').slice(0, 4).join(' / ')}`);
}
if (process.env.SMOKE_JSON) fs.writeFileSync(process.env.SMOKE_JSON, JSON.stringify(results, null, 1));
const bad = results.filter((r) => !r.ok).length;
console.log(bad ? `${bad} of ${results.length} pages failed` : `all ${results.length} pages passed`);
process.exit(bad ? 1 : 0);
