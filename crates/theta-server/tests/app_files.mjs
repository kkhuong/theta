// The app's scripts for the tests that read them as text: all of them, those of a page's parts too ("postflop/side.js").
import { readdirSync } from 'node:fs';

/** The names of the scripts below `folder`, sorted. */
export const appFiles = (folder) => readdirSync(folder, { recursive: true }).map((name) => name.replaceAll('\\', '/')).filter((name) => name.endsWith('.js')).sort();
