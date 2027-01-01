// The Postflop page, fresh and with a solved spot: a text that cannot be read stays and starts nothing (../refused.mjs).
import refused, { before } from '../refused.mjs';

export { before };
export const parts = 8;
export default (t) => refused(t, (page) => page === 'postflop');
