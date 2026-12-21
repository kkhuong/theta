// Screenshots of the Sims Library mockups (README.md) with Playwright on the installed Google Chrome, at exact
// viewports: every page at 1440x900 and 1280x720, the homes and browsers also at the phone 390x844 (touch, 2x).
// Prints the device audit (../gui_merge_2026-12-16/smoke/device_audit.js) of each shot: sideways overflow, controls
// under 44px on touch, text over text, cut text, contrast.
//
//   node shots.mjs [page ...]        e.g. node shots.mjs a_spot b_browser
//
// playwright-core comes from the smoke folder's node_modules (SMOKE_DIR, default ../gui_merge_2026-12-16/smoke, then
// ~/Code/theta/results/gui_merge_2026-12-16/smoke for a worktree without it).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const smoke = [process.env.SMOKE_DIR, path.join(here, '../gui_merge_2026-12-16/smoke'), path.join(os.homedir(), 'Code/theta/results/gui_merge_2026-12-16/smoke')]
  .filter(Boolean).find((d) => fs.existsSync(path.join(d, 'node_modules/playwright-core')));
const req = createRequire(path.join(smoke, 'package.json'));
const pw = await import(pathToFileURL(req.resolve('playwright-core')).href).then((x) => (x.chromium ? x : x.default));
const AUDIT = fs.readFileSync(path.join(smoke, 'device_audit.js'), 'utf8').replace(/^\s*\/\/.*$/gm, '').trim();

const PAGES = process.argv.slice(2).length ? process.argv.slice(2) : ['a_home', 'a_browser', 'a_spot', 'b_home', 'b_browser', 'b_spot', 'c_home', 'c_browser', 'c_spot'];
const SIZES = [{ w: 1440, h: 900 }, { w: 1280, h: 720 }, { w: 390, h: 844, phone: true }];
fs.mkdirSync(path.join(here, 'png'), { recursive: true });
const browser = await pw.chromium.launch({ channel: 'chrome', headless: true });
for (const p of PAGES) {
  for (const s of SIZES) {
    if (s.phone && p.endsWith('_spot')) continue;
    const ctx = await browser.newContext({ viewport: { width: s.w, height: s.h }, deviceScaleFactor: s.phone ? 2 : 1, isMobile: !!s.phone, hasTouch: !!s.phone });
    const page = await ctx.newPage();
    await page.goto(pathToFileURL(path.join(here, `${p}.html`)).href);
    await page.waitForTimeout(300);
    const out = `png/${p}_${s.w}x${s.h}.png`;
    await page.screenshot({ path: path.join(here, out) });
    const a = await page.evaluate(`(${AUDIT})(${JSON.stringify({ touch: !!s.phone })})`);
    const n = (k) => (Array.isArray(a[k]) ? a[k].length : a[k] ? 1 : 0);
    console.log(`${out}  over ${a.over}  small ${n('small')}  overlap ${n('overlap')}  clipped ${n('clipped')}  contrast ${n('contrast')}`);
    if (process.env.DETAIL) console.log(JSON.stringify({ small: a.small, overlap: a.overlap, clipped: a.clipped, contrast: a.contrast }, null, 1).slice(0, 4000));
    await ctx.close();
  }
}
await browser.close();
