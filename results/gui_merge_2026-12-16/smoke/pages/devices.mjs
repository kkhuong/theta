// The device and platform check of the Sims pages in real browsers (../devices.mjs with DEVICES_QUICK: Chromium at
// a phone, a tablet with touch, a laptop, a desktop and 200% zoom; WebKit at a phone; Firefox at a laptop), run from
// the smoke so the web gate runs it. Each engine and kind's PASS / FAIL line is a check; a missing `playwright-core`
// (npm install in the smoke folder) or engine is a note, not a failure, so a machine without them still gates.
import { spawn } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));

export default async function (t) {
  const out = await new Promise((resolve) => {
    const p = spawn(process.execPath, [path.join(here, '..', 'devices.mjs')], { env: { ...process.env, DEVICES_QUICK: '1' }, stdio: ['ignore', 'pipe', 'pipe'] });
    let s = '';
    p.stdout.on('data', (d) => { s += d; });
    p.stderr.on('data', (d) => { s += d; });
    p.on('close', (code) => resolve({ s, code }));
  });
  const lines = out.s.split('\n');
  if (lines.some((l) => l.startsWith('devices: skipped'))) {
    t.check('devices: skipped (no playwright-core in the smoke folder)', true, lines.find((l) => l.startsWith('SKIP')));
    return;
  }
  const runs = lines.filter((l) => /^(PASS|FAIL) /.test(l));
  t.check('devices: at least one engine ran', runs.length > 0, out.s.slice(-600));
  const fails = lines.filter((l) => l.startsWith('   x ')).map((l) => l.slice(5));
  for (const r of runs) {
    const [, engine, kind] = r.split(/\s+/);
    const mine = fails.filter((f) => f.startsWith(`${engine} `) && (kind === 'touch' ? /(phone|tablet)/.test(f) : !/(phone |tablet )/.test(f)));
    t.check(`devices: ${r.replace(/\s+/g, ' ').replace(/^(PASS|FAIL) /, '')}`, r.startsWith('PASS'), mine.slice(0, 6).join(' | '));
  }
  t.check('devices: the run ended', /^devices: (pass|\d+ failure)/m.test(out.s) && (out.code === 0) === /^devices: pass/m.test(out.s), lines.slice(-3).join(' / '));
}
