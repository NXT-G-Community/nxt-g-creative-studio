// The small part of a browser that Penpot's own code touches while it runs without a page.
// Nothing is drawn here: the interface is never rendered, only the data layer and the layout engine run.

const noop = () => {};

class Style {
  setProperty(k, v) { this[k] = v; }
  getPropertyValue(k) { return this[k] ?? ''; }
  removeProperty(k) { delete this[k]; }
}

class Tokens extends Set {
  contains(x) { return this.has(x); }
  remove(...l) { l.forEach((x) => this.delete(x)); }
  add(...l) { l.forEach((x) => super.add(x)); return this; }
  toggle(x, on) { const want = on ?? !this.has(x); if (want) super.add(x); else this.delete(x); return want; }
}

class Node extends EventTarget {
  constructor(name = '#node', type = 1) {
    super();
    Object.assign(this, { nodeName: name.toUpperCase(), tagName: name.toUpperCase(), localName: name, nodeType: type, childNodes: [], parentNode: null, style: new Style(), dataset: {}, classList: new Tokens(), attrs: new Map(), textContent: '', innerHTML: '', namespaceURI: 'http://www.w3.org/1999/xhtml' });
  }
  get ownerDocument() { return globalThis.document; }
  get children() { return this.childNodes.filter((n) => n.nodeType === 1); }
  get firstChild() { return this.childNodes[0] ?? null; }
  get lastChild() { return this.childNodes.at(-1) ?? null; }
  get parentElement() { return this.parentNode; }
  get nextSibling() { const l = this.parentNode?.childNodes ?? []; return l[l.indexOf(this) + 1] ?? null; }
  get isConnected() { return true; }
  get sheet() { return (this.rules ??= { cssRules: [], insertRule: () => 0, deleteRule: noop, addRule: () => 0 }); }
  get clientWidth() { return 0; }
  get clientHeight() { return 0; }
  get offsetWidth() { return 0; }
  get offsetHeight() { return 0; }
  appendChild(n) { n.parentNode?.removeChild?.(n); n.parentNode = this; this.childNodes.push(n); if (n.localName === 'script' || n.localName === 'link') setTimeout(() => n.dispatchEvent(new Event('load')), 0); return n; }
  append(...l) { l.forEach((n) => typeof n === 'object' && this.appendChild(n)); }
  insertBefore(n, ref) { n.parentNode = this; const i = this.childNodes.indexOf(ref); this.childNodes.splice(i < 0 ? this.childNodes.length : i, 0, n); return n; }
  removeChild(n) { const i = this.childNodes.indexOf(n); if (i >= 0) this.childNodes.splice(i, 1); n.parentNode = null; return n; }
  remove() { this.parentNode?.removeChild(this); }
  contains() { return false; }
  setAttribute(k, v) { this.attrs.set(k, String(v)); if (k === 'id') this.id = String(v); }
  setAttributeNS(_, k, v) { this.setAttribute(k, v); }
  getAttribute(k) { return this.attrs.get(k) ?? null; }
  hasAttribute(k) { return this.attrs.has(k); }
  removeAttribute(k) { this.attrs.delete(k); }
  querySelector() { return null; }
  querySelectorAll() { return []; }
  getElementsByTagName() { return []; }
  closest() { return null; }
  matches() { return false; }
  cloneNode() { return new Node(this.localName, this.nodeType); }
  getBoundingClientRect() { return { x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0 }; }
  getContext() { return null; }
  focus() {}
  blur() {}
  click() {}
}

class Storage {
  #m = new Map();
  get length() { return this.#m.size; }
  key(i) { return [...this.#m.keys()][i] ?? null; }
  getItem(k) { return this.#m.get(String(k)) ?? null; }
  setItem(k, v) { this.#m.set(String(k), String(v)); }
  removeItem(k) { this.#m.delete(String(k)); }
  clear() { this.#m.clear(); }
}

class Observer { observe() {} unobserve() {} disconnect() {} takeRecords() { return []; } }

class FontFace {
  constructor(family, source, props = {}) { Object.assign(this, { family, source, ...props, status: 'loaded' }); this.loaded = Promise.resolve(this); }
  load() { return Promise.resolve(this); }
}

/** A stand-in for the background worker: it only answers that it is ready. */
class Worker extends EventTarget {
  postMessage() {}
  terminate() {}
}

const set = (name, value) => Object.defineProperty(globalThis, name, { value, writable: true, configurable: true, enumerable: true });

export function installDom({ origin }) {
  // A plain console: the app freezes the built-in one, and Node's own `group` then fails.
  const out = globalThis.console; set('console', Object.fromEntries(['log', 'info', 'warn', 'error', 'debug', 'trace', 'dir', 'table', 'assert'].map((k) => [k, (...a) => out[k === 'assert' ? 'debug' : k](...a)]).concat(['group', 'groupCollapsed', 'groupEnd', 'time', 'timeEnd', 'timeLog', 'count', 'clear', 'profile', 'profileEnd', 'timeStamp'].map((k) => [k, noop]))));
  const url = new URL(origin);
  const loc = { href: url.href, origin: url.origin, protocol: url.protocol, host: url.host, hostname: url.hostname, port: url.port, pathname: url.pathname, search: url.search, hash: url.hash, reload: noop, assign: noop, replace: noop, toString: () => url.href };
  const doc = new Node('#document', 9);
  const make = (name) => new Node(String(name).toLowerCase());
  Object.assign(doc, {
    documentElement: make('html'), head: make('head'), body: make('body'), activeElement: null, cookie: '', readyState: 'complete', visibilityState: 'visible', hidden: false, title: '', compatMode: 'CSS1Compat', baseURI: url.href, URL: url.href, location: loc,
    fonts: Object.assign(new EventTarget(), { add: noop, delete: noop, check: () => true, load: () => Promise.resolve([]), ready: Promise.resolve(), status: 'loaded', forEach: noop, [Symbol.iterator]: () => [][Symbol.iterator]() }),
    createElement: make, createElementNS: (ns, name) => Object.assign(make(name), { namespaceURI: ns }), createTextNode: (t) => Object.assign(new Node('#text', 3), { textContent: t, data: t }), createDocumentFragment: () => new Node('#fragment', 11), createComment: () => new Node('#comment', 8), createRange: () => ({ setStart: noop, setEnd: noop, getClientRects: () => [], getBoundingClientRect: () => ({ width: 0, height: 0 }), createContextualFragment: () => new Node('#fragment', 11) }),
    getElementById: (id) => (id === 'app' ? doc.app : null), hasFocus: () => true, execCommand: () => false, createEvent: () => ({ initEvent: noop }), adoptNode: (n) => n, importNode: (n) => n, implementation: { createHTMLDocument: () => doc },
  });
  doc.app = make('div'); doc.defaultView = globalThis; doc.body.appendChild(doc.app); doc.scrollingElement = doc.documentElement;
  Object.defineProperty(doc, 'ownerDocument', { value: null });

  for (const c of ['Element', 'HTMLElement', 'SVGElement', 'HTMLCanvasElement', 'HTMLImageElement', 'HTMLInputElement', 'HTMLTextAreaElement', 'HTMLIFrameElement', 'HTMLAnchorElement', 'HTMLSelectElement', 'HTMLStyleElement', 'HTMLDialogElement', 'HTMLSpanElement', 'HTMLDivElement', 'HTMLBRElement', 'HTMLVideoElement', 'SVGSVGElement', 'Text', 'Comment', 'DocumentFragment', 'ShadowRoot', 'Document', 'CharacterData', 'Attr']) set(c, class extends Node {});
  for (const c of ['UIEvent', 'MouseEvent', 'KeyboardEvent', 'PointerEvent', 'WheelEvent', 'TouchEvent', 'FocusEvent', 'InputEvent', 'ClipboardEvent', 'DragEvent', 'CompositionEvent', 'HashChangeEvent', 'PopStateEvent', 'PageTransitionEvent', 'StorageEvent', 'ProgressEvent', 'AnimationEvent', 'TransitionEvent']) set(c, class extends Event {});
  for (const c of ['MutationObserver', 'ResizeObserver', 'IntersectionObserver']) set(c, Observer);
  set('Node', Node); set('window', globalThis); set('self', globalThis); set('top', globalThis); set('parent', globalThis); set('document', doc); set('location', loc); set('name', '');
  set('navigator', { userAgent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36', platform: 'Linux x86_64', language: 'en', languages: ['en'], onLine: true, maxTouchPoints: 0, hardwareConcurrency: 1, clipboard: { writeText: async () => {}, readText: async () => '', write: async () => {}, read: async () => [] }, vendor: 'Google Inc.', appVersion: '5.0', mediaDevices: {}, permissions: { query: async () => ({ state: 'denied' }) }, sendBeacon: () => true });
  set('localStorage', new Storage()); set('sessionStorage', new Storage());
  set('history', { state: null, length: 1, pushState: noop, replaceState: noop, back: noop, forward: noop, go: noop });
  set('screen', { width: 1920, height: 1080, availWidth: 1920, availHeight: 1080, colorDepth: 24 });
  Object.entries({ innerWidth: 1920, innerHeight: 1080, outerWidth: 1920, outerHeight: 1080, devicePixelRatio: 1, scrollX: 0, scrollY: 0, pageXOffset: 0, pageYOffset: 0, isSecureContext: true, closed: false }).forEach(([k, v]) => set(k, v));
  set('matchMedia', (media) => Object.assign(new EventTarget(), { media, matches: false, addListener: noop, removeListener: noop }));
  set('getComputedStyle', () => new Style()); set('getSelection', () => ({ rangeCount: 0, removeAllRanges: noop, addRange: noop, getRangeAt: () => null }));
  set('requestAnimationFrame', (f) => setTimeout(() => f(performance.now()), 0)); set('cancelAnimationFrame', (id) => clearTimeout(id));
  set('requestIdleCallback', (f) => setTimeout(() => f({ didTimeout: false, timeRemaining: () => 50 }), 0)); set('cancelIdleCallback', (id) => clearTimeout(id));
  for (const f of ['scrollTo', 'scroll', 'focus', 'blur', 'open', 'close', 'alert', 'confirm', 'prompt', 'print', 'postMessage']) set(f, noop);
  set('FontFace', FontFace); set('Worker', Worker); set('Image', class extends Node { constructor() { super('img'); } });
  set('customElements', { define: noop, get: () => undefined, whenDefined: () => new Promise(noop), upgrade: noop });
  set('DOMParser', class { parseFromString() { return doc; } }); set('XMLSerializer', class { serializeToString() { return ''; } });
  set('CSS', { escape: (s) => String(s), supports: () => false }); set('CSSStyleSheet', class { replaceSync() {} insertRule() {} });
  set('Path2D', class {}); set('ImageData', class { constructor(d, w, h) { Object.assign(this, { data: d, width: w, height: h }); } }); set('createImageBitmap', async () => { throw new Error('no images here'); });
  set('BroadcastChannel', class extends EventTarget { postMessage() {} close() {} });
  const events = new EventTarget();
  for (const f of ['addEventListener', 'removeEventListener', 'dispatchEvent']) set(f, events[f].bind(events));
}
