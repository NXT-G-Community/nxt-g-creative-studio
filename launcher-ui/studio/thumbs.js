// The pictures of files at Home. The server keeps one per version of a file and forgets it with every change. A missing
// one is drawn here, one at a time and only for files that can be seen, and given back to the server.
const Thumbs = (() => {
  const shown = new Map(), made = new Map(), line = [], failed = new Map(), near = new Set(); let working = false, going = false; // failed: how often, and until when it is left alone; shown: the last picture of a file, kept until there is a newer one
  const mark = (f) => f.id + ':' + f.revn, resting = (f) => failed.get(mark(f))?.until > Date.now();
  const show = (node, src) => { const img = node.querySelector('img') ?? node.appendChild(Object.assign(document.createElement('img'), { alt: '', draggable: false, decoding: 'async' })); if (img.getAttribute('src') !== src) { img.onerror = () => { img.remove(); node.classList.remove('has'); }; img.src = src; } node.classList.add('has'); };
  const seen = new IntersectionObserver((all) => { for (const e of all) { e.target.near = e.isIntersecting; e.isIntersecting ? near.add(e.target) : near.delete(e.target); if (e.isIntersecting) want(e.target); } }, { rootMargin: '160px' });

  function want(node) {
    const f = node.file; if (!f || !f.edit || !node.near || f.thumb || made.has(mark(f)) || resting(f) || line.includes(node)) return; line.push(node); next();
  }
  async function next() {
    if (working || !going || !Engine.loaded()) return; const node = line.pop(), f = node?.file; if (!node) return; // the last one that came into view is looked at now
    if (!node.isConnected || !node.near || f.thumb || made.has(mark(f)) || resting(f)) return next(); working = true; let pause = 60;
    try {
      const { image, background } = await Engine.sketch(f.id, f.revn), img = new Image(); img.src = image; await img.decode();
      const c = Object.assign(document.createElement('canvas'), { width: img.naturalWidth, height: img.naturalHeight }), g = c.getContext('2d'); g.fillStyle = '#fff'; g.fillRect(0, 0, c.width, c.height); g.fillStyle = background; g.fillRect(0, 0, c.width, c.height); g.drawImage(img, 0, 0);
      const blob = await new Promise((r) => c.toBlob(r, 'image/webp', 0.9)), url = URL.createObjectURL(blob); made.set(mark(f), url); shown.set(f.id, url); if (node.isConnected && node.file.id === f.id) show(node, url);
      Server.call('create-file-thumbnail', { 'file-id': f.id, revn: f.revn, media: new File([blob], 'thumbnail.webp', { type: blob.type }) }, { form: true }).catch((e) => console.warn('[Studio] the picture stays on this computer:', e.message));
    } catch (e) { const n = (failed.get(mark(f))?.n ?? 0) + 1, rest = 6e4 * 2 ** Math.min(n - 1, 6); failed.set(mark(f), { n, until: Date.now() + rest }); setTimeout(() => { for (const x of near) x.isConnected ? want(x) : near.delete(x); }, rest + 100); pause = 5000; console.warn('[Studio] no picture for a file:', e?.message ?? e); }
    working = false; setTimeout(next, pause);
  }
  /** For Kit: `use: Thumbs.use, data: {id, revn, thumb, edit}`. */
  function use(node) {
    seen.observe(node);
    node.sync = (f) => { node.file = f; const src = f.thumb ? Server.picture(f.thumb) : made.get(mark(f)) ?? shown.get(f.id); if (src) { shown.set(f.id, src); show(node, src); } else { node.querySelector('img')?.remove(); node.classList.remove('has'); } want(node); };
  }
  /** Pictures are only made while Home is on screen: in the editor the computer has better things to do. */
  return { use, start() { going = true; next(); }, stop() { going = false; line.length = 0; } };
})();
