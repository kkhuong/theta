// What the web UI says for each part of an explanation, read from the UI itself (nothing retyped): `whymodel.js`, or,
// for a version of the UI before it, the tables in exploit.js and myhands.js.
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

export async function loadWords(jsDir) {
  const model = path.join(jsDir, 'whymodel.js');
  if (fs.existsSync(model)) {
    const m = await import(pathToFileURL(model).href);
    return { model: m, words: (part, ctx) => m.partWords(part, ctx) };
  }
  const read = (file, name) => {
    const text = fs.readFileSync(path.join(jsDir, file), 'utf8');
    const body = text.match(new RegExp(`const ${name} = ([\\[{][\\s\\S]*?\\n[\\]}]);`))[1];
    return new Function(`return ${body}`)();
  };
  const bet = Object.fromEntries([...read('exploit.js', 'REASONS'), ...read('exploit.js', 'COSTS')].map((x) => [x.key, x]));
  const call = read('myhands.js', 'CALL_WORDS');
  // Only My Hands had words of their own for a call.
  return { model: null, words: (part, ctx) => (ctx.closes && ctx.surface === 'hand' && call[part]) || bet[part] };
}

/** What a sentence claims, as tests on one pair of hands. `x`: { eq, now, river, base ('check' | 'call' | 'fold' | 'bet') }.
 *  Each returns null when true, else why it is false. A sentence with none of these phrases claims only the reply. */
const PHRASES = [
  [/worse hands|worse hand\b/i, (x) => (x.eq > 0.5 ? null : 'not a worse hand')],
  [/better hands|better hand\b/i, (x) => (x.eq <= 0.5 ? null : 'not a better hand')],
  [/you beat now/i, (x) => (x.now > 0 ? null : 'not beaten now')],
  [/ahead of you now|hands ahead of you/i, (x) => (x.now < 0 ? null : 'not ahead now')],
  [/catches up/i, (x) => (x.eq >= 0.02 ? null : 'cannot be caught (under 2 % equity)')],
  [/more than half the equity/i, (x) => (x.eq > 0.5 ? null : 'not the favourite')],
  [/at most half the equity/i, (x) => (x.eq <= 0.5 ? null : 'not the underdog')],
];
const SCENE = [
  [/seeing a card|outdraw|win by the river|by the river|see(s)? another card/i, (x) => (x.river ? 'no card to come on the river' : null)],
  [/\bthe check\b/i, (x) => (x.base === 'check' ? null : `compared with a ${x.base}, not a check`)],
];
export const pairClaims = (text) => PHRASES.filter(([re]) => re.test(text)).map((p) => p[1]);
export const sceneClaims = (text, x) => SCENE.filter(([re]) => re.test(text)).map((p) => p[1](x)).filter(Boolean);
