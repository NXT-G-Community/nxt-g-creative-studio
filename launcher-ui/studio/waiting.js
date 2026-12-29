// What stands over the canvas while something is on its way: the moving mark while a file opens, and a small turning ring
// when another page of it takes longer than a moment.
const Waiting = (() => {
  const { h } = Kit, LONG = 20000; // after this it says so, and offers to load the window again
  const node = document.createElement('div'), canvas = document.createElement('canvas'), words = document.createElement('div'), ring = document.createElement('i');
  let play = null, due = 0, since = 0, file = false, live = false, late = false, seen = ''; // seen: the file whose page was here last; file: from the moment a file is asked for until its page is there
  words.className = 'opening-of'; words.setAttribute('role', 'status'); canvas.setAttribute('aria-hidden', 'true'); ring.className = 'turn'; node.append(canvas, words, ring);
  const mark = (yes) => { if (yes && !play) play = Stage.play(canvas, { scene: 'loader', stage: 'ink', view: 62, y: 0.42 }); else if (!yes && play) { play.stop(); play = null; } };
  const say = () => Kit.draw(words, !file ? [] : late ? [h('b', { key: 'what' }, 'This takes longer than usual'), h('p', { key: 'why' }, 'The server may be busy, or the connection is gone.'), h('div', { key: 'does' }, Kit.button('Load again', () => location.reload()))] : [h('b', { key: 'what' }, 'Opening your file')]);
  function turn(yes) { file = yes; since = 0; late = false; node.classList.toggle('file', yes); say(); mark(yes); }
  /** Looks again until the page can be shown. The mark stays from the click to the first page, a short wait after that stays unseen. */
  function look() {
    clearTimeout(due); if (!live) return; const bad = Engine.failed(); const id = Engine.file().id; if (!file && !bad && (Shell.mode === 'opening' || (id && id !== seen && !Engine.ready()))) turn(true); if (file && (bad || (Shell.mode !== 'opening' && Engine.ready()))) turn(false); // an error has a view of its own, see notices.js
    if (bad || (!file && Engine.ready())) { since = 0; if (!bad) seen = id; node.classList.remove('on'); if (bad) due = setTimeout(look, 400); return; }
    since ||= performance.now(); const age = performance.now() - since; if (file && !late && age > LONG) { late = true; say(); } if (file || age > 400) node.classList.add('on'); due = setTimeout(look, 80);
  }
  const stop = () => { live = false; seen = ''; clearTimeout(due); turn(false); node.classList.remove('on'); };
  Engine.on('file page panels', look);
  return { name: 'waiting', node, stop, look, start() { live = true; look(); requestAnimationFrame(() => Shell.shown()); } };
})();
