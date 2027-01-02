// theta app: the questions about a decision that take seconds on a flop: WHY (postflop_why) and every next card (postflop_turn_cards, postflop_river_cards), on the
// Sims screen and the Postflop page. While one is worked on, the spot answers nothing else. So they are asked after everything else of a decision, one after
// another, and given up for whatever else is asked.
//
//   const slow = slowQuestions();
//   slow.ask(operation, key, args, wanted)   -> promise of the answer, kept under `key`. Asked after PAUSE, when wanted() still holds. Another key of the
//                                               same operation gives it up: it rejects with an AbortError (isGivenUp), and the next ask starts again.
//   slow.before(() => run(...))              every other question to the spot: what runs is given up at once, and asked again PAUSE after the last of them
//                                               is answered.
//   slow.forget()                            the spot is another one now: what was answered is dropped, and what is asked given up.

import { run } from './api.js';

/** @import { Arguments, Answers } from '#types/operations' */
/** @import { Operation } from '#types/server' */
/** @typedef {{ operation: Operation, key: string, args: any, wanted: () => boolean, resolve: (answer: any) => void, reject: (why: unknown) => void }} Question (any: of whatever operation) */
/** @typedef {(operation: Operation, args: any, signal: AbortSignal) => Promise<any>} Send (any: the same) */

/** How long a decision is on screen before its slow questions are asked, in ms: who clicks through a line asks none. */
export const PAUSE = 300;

/** Whether a question ended because nobody waits for its answer any more. @param {unknown} e */
export const isGivenUp = (e) => e instanceof DOMException && e.name === 'AbortError';

/** @param {{ send?: Send, pause?: number }} [options] for tests */
export function slowQuestions({ send = (operation, args, signal) => run(operation, args, { signal }), pause = PAUSE } = {}) {
  /** @type {Map<string, Promise<any>>} (any: as above) */
  const answers = new Map();
  /** Those without an answer, in their turn. The first is the one that is asked. @type {Question[]} */
  let open = [];
  /** What hangs up on the question that is asked. @type {AbortController | null} */
  let asking = null;
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;
  /** How many other questions are not answered yet. */
  let others = 0;
  const nameOf = (/** @type {Operation} */ operation, /** @type {string} */ key) => `${operation}|${key}`;

  function stop() {
    clearTimeout(timer);
    asking?.abort();
    asking = null;
  }
  /** @param {Question} question @param {unknown} why */
  function fail(question, why) {
    open = open.filter((other) => other !== question);
    answers.delete(nameOf(question.operation, question.key));
    question.reject(why);
  }
  const giveUp = (/** @type {Question} */ question) => fail(question, new DOMException('given up for another question', 'AbortError'));

  function startAfterPause() {
    stop();
    if (open.length && !others) timer = setTimeout(next, pause);
  }
  async function next() {
    open.filter((question) => !question.wanted()).forEach(giveUp);
    const question = open[0];
    if (!question) return;
    const mine = new AbortController();
    asking = mine;
    try {
      const answer = await send(question.operation, question.args, mine.signal);
      if (asking !== mine) return;
      open = open.filter((other) => other !== question);
      question.resolve(answer);
    } catch (e) {
      if (asking !== mine) return;
      fail(question, e);
    }
    asking = null;
    next();
  }

  return {
    /**
     * @template {Operation} Name
     * @param {Name} operation @param {string} key @param {Arguments[Name]} args @param {() => boolean} wanted
     * @returns {Promise<Answers[Name]>}
     */
    ask(operation, key, args, wanted) {
      const name = nameOf(operation, key);
      const known = answers.get(name);
      if (known) return known;
      open.filter((question) => question.operation === operation).forEach(giveUp);
      const answer = new Promise((resolve, reject) => { open.push({ operation, key, args, wanted, resolve, reject }); });
      answers.set(name, answer);
      startAfterPause();
      return answer;
    },
    forget() {
      stop();
      open.forEach(giveUp);
      answers.clear();
    },
    /** @template Answer @param {() => Promise<Answer>} question @returns {Promise<Answer>} */
    async before(question) {
      others += 1;
      stop();
      try { return await question(); } finally { others -= 1; startAfterPause(); }
    },
  };
}
