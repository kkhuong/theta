// A small page for the tests of forms in node, which has none: elements that hold their children, attributes and listeners.
export class Node {
  constructor(tag) { Object.assign(this, { tag, dataset: {}, style: { setProperty() {} }, attrs: {}, kids: [], on: {}, className: '' }); }
  classList = { add() {}, remove() {}, toggle() {}, contains: () => false };
  append(...xs) { this.kids.push(...xs); }
  replaceChildren(...xs) { this.kids = xs; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  /** The page has no parents: what a field puts beside itself (`listField`) is not drawn. */
  after() {}
  remove() {}
  addEventListener(k, f) { (this.on[k] ??= []).push(f); }
  querySelectorAll() { return []; }
  set textContent(v) { this.kids = [String(v)]; }
  get textContent() { return this.kids.map((k) => (k instanceof Node ? k.textContent : k)).join(''); }
  all() { return [this, ...this.kids.flatMap((k) => (k instanceof Node ? k.all() : []))]; }
}
globalThis.Node = Node;
globalThis.window ??= { addEventListener() {}, matchMedia: () => ({ matches: false, addEventListener() {} }) };
globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {} };
globalThis.document = { createElement: (t) => new Node(t), createElementNS: (_, t) => new Node(t), addEventListener() {}, querySelectorAll: () => [], body: new Node('body'), documentElement: new Node('html') };
