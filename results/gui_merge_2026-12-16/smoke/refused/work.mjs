// What starts work, seen at the network and not sent: for refused.mjs.

/** A job, a hand kept in memory, a report of the queue, a game, a round of Practice, or a calculation of a tool. */
const WORK = /^POST .*\/(jobs\/|live$|live\/[^/]+\/run$|report_queue|play_new|bubble_factors|icm$|equity$|nash$|my_hands|subtree_from$|practice_round$)/;
const QUESTION = /"action":"(list|result|remove|stop|clear)"|"estimate_only":true|"by":"\w+","hands":1[,}]/; // (The last: the leaks that Practice lists.)
const ABOUT_A_LIST = /"action":"(list|result|remove|stop|clear)"/;
/** The good number of a field, in the sizes fields take: its digits are found again in whatever is asked with it. */
export const DIGITS = '7131';
const operationOf = ({ line }) => line.replace(/^(\w+) .*\/api/, '$1 ');
/** A solve that starts closes the spot before it: here it has to stay for the next button. */
const CLOSES = /postflop_close|fs\/delete/;

/** The numbers of a request, those in its texts too; what stands in a name (pf7131-x) is none. */
const numbersIn = (body) => body.match(/(?<![\w.-])\d+(?:\.\d+)?(?![\w-])/g) ?? [];
/** 71.31 and 7131 are the same amount in two units. */
export const digitsOf = (number) => number.replace('.', '').replace(/^0+|0+$/g, '');
const answer = (body, status) => Promise.resolve(new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } }));

/** @param {any} t what harness.mjs gives a page script */
export function watchWork({ w, sleep }) {
  const real = globalThis.fetch;
  let started = [];
  let asked = [];
  let onTheirWay = 0;
  const watch = {
    /** What the test does now, for the report. */
    doing: '',
    /** Whether a field that is read shows the number looked for. (A stack that is refused in one field may stand in another.) */
    isOnScreen: () => false,
    /** Whether a field on screen is refused. */
    isBeside: () => false,
    /** true: work is sent and done. */
    letThrough: false,
    /** What `act` starts, after everything it asked for has come back. @param {() => unknown} act @param {number} [ms] */
    async startedBy(act, ms = 60) {
      started = [];
      await act();
      await watch.quiet(ms);
      return started;
    },
    /** What was asked since `watchFrom`, with a number in it that is written with `digits` (in chips or big blinds: the point moves), and
     *  that no field showed any more when it was asked. @param {string} digits */
    askedWith: (digits) => asked.filter(({ body, onScreen }) => !onScreen && numbersIn(body).some((number) => digitsOf(number) === digits)).map(({ line, during }) => `${line.replace(/^(\w+) .*\/api/, '$1 ')}${during ? ` (${during})` : ''}`),
    watchFrom() { asked = []; },
    /** The operations that were asked since with the good number of a field in them. */
    carriers: () => new Set(asked.filter(({ body }) => numbersIn(body).some((number) => digitsOf(number) === DIGITS)).map(operationOf)),
    /** Every operation that was asked since beside a refused field; lists of files and of what runs are none, nor is the reading of a range's text. */
    askedBeside: () => asked.filter((one) => one.beside && /^POST .*\/api\/(?!fs\/|library|model_list|report_queue|gtow_range$)/.test(one.line) && !ABOUT_A_LIST.test(one.body)).map((one) => `${operationOf(one)} ${one.body.slice(0, 160)}`),
    /** What was asked since of these operations beside a refused field, whatever stood in it. @param {Set<string>} operations */
    askedOf: (operations) => asked.filter((one) => one.beside && operations.has(operationOf(one)) && !ABOUT_A_LIST.test(one.body)).map((one) => `${operationOf(one)}${one.during ? ` (${one.during})` : ''} ${one.body.slice(0, 160)}`),
    /** Whether anything was asked that reads, and is no list of files. */
    askedSomething: () => asked.some(({ line }) => /^POST .*\/api\/(?!fs\/|library|model_list|report_queue)/.test(line)),
    /** Until nothing is on its way any more: a button may ask the server before it starts work. */
    async quiet(ms = 0) {
      await sleep(ms);
      for (let round = 0, still = 0; round < 300 && still < 3; round++) { await sleep(5); still = onTheirWay ? 0 : still + 1; }
    },
    stop() { globalThis.fetch = real; w.fetch = real; },
  };
  globalThis.fetch = (url, init) => {
    const line = `${init?.method || 'GET'} ${String(url.href ?? url)}`;
    const body = String(init?.body || '');
    asked.push({ line, body, onScreen: watch.isOnScreen(), beside: watch.isBeside(), during: watch.doing });
    if (!watch.letThrough && WORK.test(line) && !QUESTION.test(body)) {
      started.push(`${line.replace(/^(\w+) .*\/api/, '$1 ')} ${body.slice(0, 70)}`);
      return answer({ error: 'not in this test' }, 500);
    }
    if (!watch.letThrough && CLOSES.test(line)) return answer({ result: {} }, 200);
    onTheirWay++;
    return real(url, init).finally(() => { onTheirWay--; });
  };
  w.fetch = globalThis.fetch;
  return watch;
}
