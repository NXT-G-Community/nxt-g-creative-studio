// Reading a font file, and new fonts in an open file: `Engine.fontFiles`. The names below belong to the build like all others, but without one of
// them only this part is missing, so they are looked at when they are needed and do not keep our panels away.
Engine.fontFiles = (() => {
  const { S, emit, find, core, get, list, uuid, deref, known, started, say } = Engine._, wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const OPENTYPE = '$shadow$js$shim$module$0opentype', FETCH = '$app$main$data$fonts$fetch_fonts', DB = '$app$main$fonts$fontsdb', LOADED = '$app$main$fonts$loaded', ENSURE = '$app$main$fonts$ensure_loaded_BANG_';
  let arrived, due = 0, windows = null; const there = new Promise((r) => { arrived = r; });

  /** The parser fills in every character a file claims to have, and 68 bytes can claim four thousand million. Nobody asks for them here, so it gets an empty table of characters. */
  function bare(buffer) {
    const end = buffer.byteLength, all = new Uint8Array(end + 28), v = new DataView(all.buffer), woff = new DataView(buffer).getUint32(0) === 0x774f4646, step = woff ? 20 : 16; all.set(new Uint8Array(buffer));
    [0, 1, 3, 10, 0, 12, 12, 0, 0, 16].forEach((n, i) => v.setUint16(end + 2 * i, n)); // one table of format 12 without a group
    for (let n = v.getUint16(woff ? 12 : 4), at = woff ? 44 : 12; n > 0 && at + step <= end; n--, at += step) if (v.getUint32(at) === 0x636d6170) { v.setUint32(at + (woff ? 4 : 8), end); v.setUint32(at + 12, 28); if (woff) v.setUint32(at + 8, 28); }
    return all.buffer;
  }
  /**
   * What a font file (ttf, otf or woff, as an ArrayBuffer) says about itself: {family, style, weight: 1 to 1000 | null, italic, variable: it holds more
   * styles than this one}. Null when the engine is not here yet: that is waited for once, ten seconds at most. Throws when the file is broken.
   */
  async function read(buffer) {
    if (!Engine.loaded()) { due ||= Date.now() + 10000; await Promise.race([there, wait(Math.max(0, due - Date.now()))]); }
    if (!Engine.loaded() || !known(OPENTYPE)) return null; const font = find(OPENTYPE, 1).parse(bare(buffer)), { os2, head, fvar } = font.tables ?? {};
    const name = (...keys) => { for (const k of keys) { const s = font.getEnglishName(k); if (typeof s === 'string' && s.trim()) return s.trim().slice(0, 250); } return ''; };
    return { family: name('preferredFamily', 'fontFamily'), style: name('preferredSubfamily', 'fontSubfamily'), weight: os2?.usWeightClass || null, italic: !!((os2?.fsSelection & 0x201) || (head?.macStyle & 2)), variable: (fvar?.axes?.length ?? 0) > 0 };
  }

  /** The fonts of the team that were shown in this window, by id, with what decides how they look. */
  const looks = () => { const db = deref(find(DB, 0)); return new Map(list(deref(find(LOADED, 0))).map(String).filter((id) => id.startsWith('custom-')).map((id) => { const f = core('get', db, id); return [id, f && JSON.stringify([get(f, 'family'), list(get(f, 'variants')).map((v) => [get(v, 'id'), String(get(v, 'app.main.fonts/woff1-file-id') ?? '')])])]; })); };
  /**
   * The engine reads the fonts of the team again, for the list of fonts and the canvas. It remembers which families it has shown but not which of their
   * styles, so a family that got other styles is taken out of that memory and shown once more.
   */
  async function again(team) {
    if (!Engine.loaded() || ![FETCH, DB, LOADED, ENSURE].every(known)) return false; const forget = (id) => { core('swap_BANG_', find(LOADED, 0), (s) => core('disj', s, id)); document.getElementById(id)?.remove(); };
    if (!S('current-file-id')) { if (Route.kind() === 'home') for (const id of looks().keys()) forget(id); return false; } if (Engine.file().team !== team) return false; // the next file shows them anew
    const was = looks(), db = () => deref(find(DB, 0)), before = db(); if (!emit(find(FETCH, 1)(uuid(team)))) return false;
    for (let i = 0; i < 150 && db() === before; i++) await wait(100); if (db() === before) return false;
    for (const [id, look] of looks()) if (look && was.has(id) && look !== was.get(id)) { forget(id); find(ENSURE, 1)(id); }
    return true;
  }
  const hear = (team) => again(team).catch((e) => { say(e); return false; });
  /** Fonts of this team were added, changed or deleted: every window of the app that has one of its files open reads them again. Resolves with whether this window did. */
  function fresh(team) { try { windows?.postMessage(team); } catch (e) { say(e); } return hear(team); }
  started(() => { arrived(); try { windows = new BroadcastChannel('nx-fonts'); windows.onmessage = (e) => { if (typeof e.data === 'string') hear(e.data); }; } catch (e) { say(e); } });
  return { read, fresh };
})();
