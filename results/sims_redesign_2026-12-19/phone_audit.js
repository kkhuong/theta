// Superseded by results/gui_merge_2026-12-16/smoke/device_audit.js (run by devices.mjs in every engine and size;
// results/sims_polish_2026-12-19). Kept as the stage 5 audit that produced the numbers in this folder's README.
// The phone / tablet audit (results/sims_redesign_2026-12-19/README.md, stage 5): evaluated in a page in headless
// Chrome (CDP Runtime.evaluate) at 390x844 (mobile) and 834x1194 (touch emulation): the page's sideways overflow
// (over), every visible control under 44px (grid cells and the card picker left out), and the elements that scroll
// sideways (only the strip should).
(() => { const W = innerWidth; const over = document.documentElement.scrollWidth - W;
const vis = (e) => { const r = e.getBoundingClientRect(); if (!(r.width > 0 && r.height > 0)) return false; let x = e; while (x && x !== document.body) { const cs = getComputedStyle(x); if (cs.display === 'none' || cs.visibility === 'hidden') return false; x = x.parentElement; } return true; };
const small = [...document.querySelectorAll('button, a[href], input, select, [role=tab]')].filter(vis).filter((e) => !String(e.className).startsWith('sm-cell') && !String(e.className).startsWith('sm-deck-c')).filter((e) => { const r = e.getBoundingClientRect(); return r.height < 44 || r.width < 44; }).map((e) => { const r = e.getBoundingClientRect(); return `${String(e.className || e.tagName).slice(0, 18)}:${(e.textContent || e.value || '').trim().slice(0, 12)}:${Math.round(r.width)}x${Math.round(r.height)}`; });
const scrollers = [...document.querySelectorAll('*')].filter((e) => e.scrollWidth > e.clientWidth + 1 && ['auto', 'scroll'].includes(getComputedStyle(e).overflowX)).map((e) => String(e.className).slice(0, 20));
return JSON.stringify({ W, over, nsmall: small.length, small: small.slice(0, 60), scrollers }); })()
