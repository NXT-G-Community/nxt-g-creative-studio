// What a workspace window gets before the page is read: the fonts and colours of workspace-skin.css, and the loader while
// Penpot starts. It runs in the main frame, in one scope with bars3d.js, stage.js and our own pages (see windows.rs and
// studio/). The colours count only where our own screens are shown; a Penpot that we do not know stays as it is.
const CONFIG = __STUDIO_CONFIG__;
const SKIN = __STUDIO_SKIN__;
if (location.origin !== CONFIG.origin) return;

const LIMIT_MS = 40000;   // slow computers take long to start Penpot; a page that shows nothing by then is not helped by waiting
const SHORTEST_MS = 700;  // a loader that only flashes is worse than none
const FADE_MS = 260;

const style = (node, rules) => { for (const [name, value] of Object.entries(rules)) node.style.setProperty(name, value, 'important'); return node; };
const still = matchMedia('(prefers-reduced-motion: reduce)');

// An adopted stylesheet comes after all others of the page, so it wins where the selectors weigh the same.
const skin = new CSSStyleSheet();
skin.replaceSync(SKIN);
document.adoptedStyleSheets = [...document.adoptedStyleSheets, skin];

function loader() {
  const host = style(document.createElement('div'), { position: 'fixed', inset: '0', 'z-index': '2147483647', background: '#17171B', opacity: '1', transition: `opacity ${FADE_MS}ms` });
  host.setAttribute('aria-hidden', 'true');
  const canvas = style(document.createElement('canvas'), { display: 'block', width: '100%', height: '100%' });
  host.attachShadow({ mode: 'closed' }).append(canvas);
  document.documentElement.append(host);
  const play = Stage.play(canvas, { scene: 'loader', stage: 'ink', view: 62 });
  const started = performance.now();
  let watch = 0, gone = false;
  function end() {
    if (gone) return;
    gone = true;
    clearInterval(watch);
    style(host, { opacity: '0', 'pointer-events': 'none' });
    setTimeout(() => { play.stop(); host.remove(); }, still.matches ? 0 : FADE_MS);
  }
  /** Our own pages say when they can be seen. A page of Penpot first shows a loader of its own inside #app; the real page, also one with an error, has more than that. */
  const rendered = () => (Route.ours && Route.kind() ? document.documentElement.classList.contains('nx-shown') : Boolean(document.querySelector('#app :is(canvas, input, button, a, h1, h2, h3, p)')));
  /** The sign-in page of a gate in front of Penpot, or the message that the offline editor is missing. */
  const otherPage = () => document.readyState !== 'loading' && !document.getElementById('app');
  watch = setInterval(() => {
    const age = performance.now() - started;
    if (age > LIMIT_MS || otherPage() || (age > SHORTEST_MS && rendered())) end();
  }, 120);
  addEventListener('keydown', end, { once: true, capture: true });
}

/** The script of a window can run before there is anything of the page at all. */
function begin(what) {
  if (document.documentElement) return what();
  const seen = new MutationObserver(() => { if (document.documentElement) { seen.disconnect(); what(); } });
  seen.observe(document, { childList: true });
}

begin(loader);
