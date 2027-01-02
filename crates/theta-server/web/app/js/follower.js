// theta app: the one way to follow what the server works on, a job or a live hand, until it is over. A server that is away for a while (restarted, updated, the
// network gone) ends nothing: the work may go on there. It is asked again until it answers, and the page says so meanwhile. What a restart took away is answered
// with "is lost" then, as an error.
//
//   untilOver({ ask, isOver, onAnswer, onSilence, stopAgain, isLeft })    resolves to the last answer; never, once nobody watches
import { isOffline } from './problem.js';

/** What a page shows while nobody answers. */
export const SILENT = 'Theta is not answering. Trying again…';
/** Between two questions, ms: soon at first, for what is over at once; while nobody answers; and how long nobody may. */
const FIRST_WAIT_MS = 120;
const LONGEST_WAIT_MS = 500;
const SILENT_WAIT_MS = 1000;
const LONGEST_SILENCE_MS = 10 * 60 * 1000;

/** @param {number} ms */
export const sleep = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

/**
 * @template Answer
 * @param {{ ask: () => Promise<Answer>, isOver: (answer: Answer) => boolean, onAnswer?: (answer: Answer) => unknown, onSilence?: (() => unknown) | null, stopAgain?: () => Promise<unknown>, isLeft?: () => boolean }} work
 *   onSilence: says that nobody answers; without it a silence is an error at once. stopAgain: tells the server once more to stop, if it did not hear it. isLeft: nobody watches any more
 * @returns {Promise<Answer>}
 */
export async function untilOver({ ask, isOver, onAnswer, onSilence, stopAgain, isLeft = () => false }) {
  /** @returns {Promise<Answer>} the page that waits is gone, and nothing of it is to go on */
  const never = () => new Promise(() => {});
  let wait_ms = FIRST_WAIT_MS;
  /** @type {number | null} */
  let silent_since = null;
  for (;;) {
    if (isLeft()) return never();
    let answer;
    try {
      answer = await ask();
    } catch (error) {
      if (isLeft()) return never();
      silent_since ??= Date.now();
      if (!isOffline(error) || !onSilence || Date.now() - silent_since > LONGEST_SILENCE_MS) throw error;
      onSilence();
      await sleep(SILENT_WAIT_MS);
      continue;
    }
    if (isLeft()) return never();
    silent_since = null;
    if (isOver(answer)) return answer;
    onAnswer?.(answer);
    await stopAgain?.();
    await sleep(wait_ms);
    wait_ms = Math.min(wait_ms + 60, LONGEST_WAIT_MS);
  }
}
