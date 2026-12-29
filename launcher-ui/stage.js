// Plays a scene of bars3d.js on a canvas. Used by the launcher, the splash screen, the setup window and the
// overlay in workspace windows, which is why it needs nothing but Bars3D.
const Stage = (() => {
  // seconds for one run, and whether it starts again
  const TIME = { loader: [4.2, true], idle: [9, true], install: [6.5, false], import: [5, false], update: [3.4, false], connect: [2.4, false] };
  const REST = { loader: 0.4, idle: 0.08 }; // the moment shown when the user asked for less motion

  /**
   * options: scene, stage ('ink' | 'paper'), view (units across the shorter side), x and y (centre, 0 to 1),
   * at (fixed moment 0 to 1, followed smoothly; for real progress), pointer (element whose pointer the bars follow).
   */
  function play(canvas, options) {
    const o = { stage: 'ink', view: 38, x: 0.5, y: 0.5, at: null, ...options };
    const still = matchMedia('(prefers-reduced-motion: reduce)');
    const cx = canvas.getContext('2d'), soft = document.createElement('canvas'), sx = soft.getContext('2d');
    const D = 'filter' in sx ? 3 : 14; // without a blur filter, a very small picture enlarged is soft as well
    let W = 0, H = 0, dpr = 1, t = o.from ?? 0, shown = o.at ?? 0, last = 0, raf = 0, px = 0, py = 0, tx = 0, ty = 0;
    const trace = (c, points) => { c.beginPath(); points.forEach(([x, y], i) => (i ? c.lineTo(x, y) : c.moveTo(x, y))); c.closePath(); };

    function size() {
      const box = canvas.getBoundingClientRect();
      dpr = Math.min(2.5, devicePixelRatio || 1); W = box.width; H = box.height;
      canvas.width = Math.max(1, Math.round(W * dpr)); canvas.height = Math.max(1, Math.round(H * dpr));
      soft.width = Math.max(1, Math.ceil(W / D)); soft.height = Math.max(1, Math.ceil(H / D));
      draw();
    }
    function draw() {
      if (!W || !H) return;
      const S = Bars3D.STAGE[o.stage], f = Bars3D.frame(o.scene, o.at === null ? t : shown, { stage: o.stage, px, py });
      const k = Math.min(W, H) / o.view, X = W * o.x, Y = H * o.y;
      sx.setTransform(1, 0, 0, 1, 0, 0); sx.clearRect(0, 0, soft.width, soft.height);
      sx.filter = `blur(${Math.max(1, k * 0.3)}px)`; sx.setTransform(k / D, 0, 0, k / D, X / D, Y / D); sx.fillStyle = S.shadow[0];
      for (const q of f.shadows) { sx.globalAlpha = q.o; trace(sx, q.points); sx.fill(); }
      sx.globalAlpha = 1;
      cx.setTransform(1, 0, 0, 1, 0, 0); cx.clearRect(0, 0, canvas.width, canvas.height);
      cx.imageSmoothingQuality = 'high'; cx.globalAlpha = S.shadow[1]; cx.drawImage(soft, 0, 0, canvas.width, canvas.height);
      cx.setTransform(k * dpr, 0, 0, k * dpr, X * dpr, Y * dpr);
      const paint = (q, alpha) => {
        const g = cx.createLinearGradient(...q.grad.from, ...q.grad.to);
        for (const [p, c] of q.grad.stops) g.addColorStop(Math.min(1, Math.max(0, p)), c);
        cx.globalAlpha = alpha; cx.fillStyle = g; trace(cx, q.points); cx.fill();
      };
      for (const b of f.bars) { paint(b, b.o); paint(b.face, b.o); }
      cx.globalAlpha = 1;
    }
    function tick(now) {
      raf = 0;
      if (!canvas.isConnected) return;
      const d = Math.min(0.05, last ? (now - last) / 1000 : 0), [seconds, again] = TIME[o.scene];
      last = now;
      px += (tx - px) * Math.min(1, d * 4); py += (ty - py) * Math.min(1, d * 4);
      if (o.at !== null) shown += (o.at - shown) * Math.min(1, d * 5);
      else if (t < 1) t = Math.min(1, t + d / seconds);
      else if (again) t = 0;
      draw();
      const busy = o.at !== null ? Math.abs(o.at - shown) > 0.0005 : t < 1 || again;
      if (busy || Math.abs(tx - px) + Math.abs(ty - py) > 0.002) wake();
    }
    function wake() {
      if (still.matches) {
        t = REST[o.scene] ?? 1; if (o.at !== null) shown = o.at;
        draw();
      } else if (!raf) raf = requestAnimationFrame(tick);
    }
    const observer = new ResizeObserver(size);
    observer.observe(canvas);
    const move = (event) => { if (still.matches) return; tx = (event.clientX / innerWidth) * 2 - 1; ty = (event.clientY / innerHeight) * 2 - 1; last ||= performance.now(); wake(); };
    if (o.pointer) o.pointer.addEventListener('pointermove', move);
    size(); wake();
    return {
      /** Other scene or stage; starts from the beginning unless `from` or `at` says otherwise. */
      show(next) { const same = next.scene === o.scene; Object.assign(o, { at: null }, next); if (!same || next.from !== undefined) t = next.from ?? 0; if (!same) shown = 0; last = 0; draw(); wake(); },
      /** Real progress, 0 to 1. */
      progress(value) { if (o.at === value) return; if (raf === 0) last = 0; o.at = value; wake(); },
      stop() { cancelAnimationFrame(raf); raf = 0; observer.disconnect(); o.pointer?.removeEventListener('pointermove', move); },
    };
  }
  return { play };
})();
