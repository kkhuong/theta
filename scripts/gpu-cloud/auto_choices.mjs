#!/usr/bin/env node
// What `auto` takes with a tuning file, against the times of scripts/device-times.mjs: for each cell timed on the CPU and the GPU, the same solve asked of `auto`
// (a few iterations: only the choice counts), and what a wrong choice costs. A gap under 10 % is no difference.
//
//   THETA_TUNING_FILE=FILE node scripts/gpu-cloud/auto_choices.mjs THETA_WEBSITE TIMES.jsonl
//
// The file is copied first: nothing is written to it. Without one (a rehearsal) auto has measured nothing.
import { spawn } from 'node:child_process';
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const [bin, times] = process.argv.slice(2);
if (!times) { console.error('usage: THETA_TUNING_FILE=FILE node auto_choices.mjs THETA_WEBSITE TIMES.jsonl'); process.exit(2); }
const scratch = mkdtempSync(join(tmpdir(), 'theta-choices-'));
const [given, file] = [process.env.THETA_TUNING_FILE, join(scratch, 'tuning.json')];
const has = given && existsSync(given);
if (has) copyFileSync(given, file);
const env = { ...process.env, THETA_TUNING_FILE: file, THETA_CACHE: 'off', THETA_HEAD_START: '0', THETA_COMPAT: 'fixed', THETA_NO_UPDATE_CHECK: '1', THETA_TUNE_BACKGROUND_WAIT: '99999' };
for (const k of ['THETA_DEVICE', 'THETA_BATCH_DEVICE', 'THETA_THREADS', 'THETA_TUNE']) delete env[k];
if (!has) env.THETA_TUNE = 'off';
const port = 21000 + (process.pid % 20000);
const server = spawn(bin, ['http', '--addr', `127.0.0.1:${port}`, '--root', scratch], { env, stdio: 'ignore' });
const end = (code) => { server.kill(); rmSync(scratch, { recursive: true, force: true }); process.exit(code); };
async function call(op, args) {
  const r = await (await fetch(`http://127.0.0.1:${port}/api/${op}`, { method: 'POST', body: JSON.stringify(args), signal: AbortSignal.timeout(600e3) })).json();
  if (r.error) throw new Error(typeof r.error === 'string' ? r.error : JSON.stringify(r.error));
  return r.result;
}
for (let i = 0; ; i++) {
  try { await fetch(`http://127.0.0.1:${port}/api/operations`); break; } catch (e) { if (i > 300) { console.error(e.message); end(1); } await new Promise((r) => setTimeout(r, 100)); }
}
const few = (op, a) => op === 'postflop_solve' || op.startsWith('postflop_lock') || op === 'postflop_play_as_model' ? { ...a, accuracy: 0, max_iterations: 4 } : { ...a, iterations: a.engine === 'monte_carlo' ? 2000 : 2 };
const rows = readFileSync(times, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((r) => r.cell && r.op !== 'postflop_report');
let [right, wrong, even, lost, best] = [0, 0, 0, 0, 0];
console.log('| Cell | CPU ms | GPU ms | auto | |\n|---|---|---|---|---|');
for (const [i, r] of rows.entries()) {
  const [c, g] = [r.devices.cpu?.wall_ms, r.devices.gpu?.wall_ms];
  let took, note = '';
  try {
    const handle = r.op === 'postflop_solve' ? `choice-${i}` : undefined;
    let a = await call(r.op, { ...few(r.op, r.args), device: 'auto', handle });
    if (r.after) a = await call(r.after[0], { ...few(...r.after), handle });
    const run = a.run || {}, fgs = run.fgs || a.fgs;
    took = r.op === 'nash' && fgs ? fgs.device : run.device || 'cpu';
    note = (r.op === 'nash' && fgs?.device_note) || run.device_note || '';
    if (handle) await call('postflop_close', { handle }).catch(() => {});
  } catch (e) { took = 'error'; note = e.message; }
  let verdict = 'not timed on both';
  if (c && g && !r.uneven) {
    const [mine, other] = took === 'gpu' ? [g, c] : [c, g];
    best += Math.min(c, g); lost += mine - Math.min(c, g);
    if (took === 'error') verdict = 'error';
    else if (Math.max(c, g) < 1.1 * Math.min(c, g)) { verdict = 'even'; even++; } else if (mine <= other) { verdict = 'right'; right++; } else { verdict = `**wrong, ${(mine / other).toFixed(2)}x**`; wrong++; }
  } else if (r.uneven) verdict = 'uneven work';
  console.log(`| ${r.cell} | ${c?.toFixed(1) ?? '–'} | ${g?.toFixed(1) ?? '–'} | ${took} | ${verdict}${note ? `: ${note.replace(/\s+/g, ' ').slice(0, 160)}` : ''} |`);
}
console.log(`\n${has ? 'tuned' : 'NO tuning file'}: ${right} right, ${even} even, ${wrong} wrong; time lost to wrong choices ${best ? (100 * lost / best).toFixed(1) : '–'} % of the best`);
end(0);
