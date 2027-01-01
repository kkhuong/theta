// What the app's elements are made of (js/ui.js `h`), and what the browser's own types do not know of this page.

/** Anything `h` puts into an element; nothing for null, undefined and false. */
export type Child = Node | string | number | bigint | boolean | null | undefined | readonly Child[];

/** The element an event comes from: a form control itself, else anything inside the element it is heard at. */
type From<El> = El extends HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement ? El : HTMLElement;

type Handlers<El> = {
  [K in keyof HTMLElementEventMap as `on${K}`]?: ((event: HTMLElementEventMap[K] & { currentTarget: El; target: From<El> }) => unknown) | null | false;
};

/** The attributes of `h`: listeners by `on…`, `style` and `dataset` as objects; null, undefined and false leave one out. */
export type Attrs<El = HTMLElement> = Handlers<El> & {
  class?: string | null | false;
  style?: string | Record<string, string | number | null | undefined> | null;
  dataset?: Record<string, string | number>;
  value?: string | number | null;
  [attribute: string]: unknown;
};

/** A dialog with work in it (ui.js `dialog`). */
export interface AppDialog extends HTMLDialogElement {
  /** Whether closing it loses work: asked, or true for a form once a field was edited. */
  dirty?: boolean | (() => boolean);
  edited?: boolean;
  asking?: boolean;
}

declare global {
  interface NumberConstructor {
    /** What passes is a number, never null. */
    isFinite(x: unknown): x is number;
    isInteger(x: unknown): x is number;
  }
  interface Window {
    /** Theta's own window (theta-desktop). */
    __TAURI_INTERNALS__?: { invoke(command: string, args?: object): Promise<unknown> };
    pieDesktop?: { openPath(path: string): void };
  }
}
