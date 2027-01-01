// Every other page of the app: a text that cannot be read stays and starts nothing (../refused.mjs).
import refused, { before } from '../refused.mjs';

export { before };
export const parts = 6;
export default (t) => refused(t, (page) => !['preflop', 'postflop'].includes(page));
